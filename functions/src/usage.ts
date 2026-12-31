// The relay for usage data: checks an event from SnowMan and passes it on to Google Analytics.
// See plan/spec-26-usage-analytics.md. What is not in its table does not get through.

import { onRequest } from 'firebase-functions/https';
import { logger } from 'firebase-functions/logger';
import { defineBoolean, defineSecret, defineString } from 'firebase-functions/params';

/** Not REGION: this one is next to Google's address in the EU. Released apps know it, so it stays. */
const USAGE_REGION = 'europe-west1';

const GOOGLE_URL = 'https://region1.google-analytics.com/mp/collect';
/** Shorter than the 5 seconds that the app waits. */
const GOOGLE_TIMEOUT_MS = 3000;

/** Limits false data, not cost: it is counted in memory, so a restart begins again. */
export const DAILY_LIMIT = 5000;

/** A rule for valid messages. It does not protect memory, as the platform unpacks the body first. */
const MAX_BYTES = 1024;
const MAX_ID = 2 ** 31 - 1;
const MAX_ELAPSED_MS = 300_000;

/** Every event with its fields, and every value they can have. Google gets the same names. */
const EVENTS = new Map<unknown, Record<string, readonly string[]>>([
  [
    'app_opened',
    {
      start_mode: ['window', 'background'],
      stores: ['none', 'steam', 'epic', 'both', 'other'],
      mod_count: ['0', '1_5', '6_20', '21_50', 'over_50'],
    },
  ],
  ['mod_installed', { mod_source: ['modio', 'file', 'game'], outcome: ['ok', 'failed'] }],
  [
    'game_started',
    {
      store: ['steam', 'epic', 'other'],
      mods: ['with', 'without'],
      outcome: ['ok', 'failed'],
    },
  ],
  ['save_restored', { outcome: ['ok', 'failed'] }],
  ['problem_met', { area: ['restore_game', 'catalogue', 'sign_in'] }],
]);

/** The part of a request that is looked at. */
export interface UsageRequest {
  method: string;
  headers: Record<string, string | string[] | undefined>;
  body: unknown;
  rawBody?: Buffer;
}

export interface Counter {
  day: string;
  count: number;
}

export interface Environment {
  settings: { isOn: boolean; measurementId: string; apiSecret: string };
  now: () => number;
  counter: Counter;
  fetch: typeof fetch;
  /** Gets no details, because the error of a request can hold the address with the secret. */
  logFailure: () => void;
}

/** Handles one request and returns the status to answer with. The app only looks for success. */
export async function relay(request: UsageRequest, environment: Environment): Promise<number> {
  const { settings, now, counter } = environment;
  if (!settings.isOn) return 503;
  if (request.method !== 'POST') return 405;
  if (!isJson(request.headers['content-type'])) return 415;
  if ((request.rawBody?.length ?? 0) > MAX_BYTES) return 413;

  const message = toGoogleMessage(request.body);
  if (!message) return 400;
  if (!countOne(counter, now())) return 429;

  const address = new URL(GOOGLE_URL);
  address.searchParams.set('measurement_id', settings.measurementId);
  address.searchParams.set('api_secret', settings.apiSecret);
  try {
    // Waits, because a function gets no processor time after it has answered.
    const response = await environment.fetch(address, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(message),
      signal: AbortSignal.timeout(GOOGLE_TIMEOUT_MS),
    });
    if (response.ok) return 204;
  } catch {
    // The same as an answer with an error.
  }
  environment.logFailure();
  return 502;
}

function isJson(contentType: string | string[] | undefined): boolean {
  return String(contentType).split(';')[0]?.trim().toLowerCase() === 'application/json';
}

/** Counts an event that is about to be sent, unless the limit of the day (UTC) is reached. */
function countOne(counter: Counter, time: number): boolean {
  const day = new Date(time).toISOString().slice(0, 10);
  if (counter.day !== day) {
    counter.day = day;
    counter.count = 0;
  }
  if (counter.count >= DAILY_LIMIT) return false;
  counter.count += 1;
  return true;
}

/** Builds the message anew from checked values. Null if anything in the body is not as expected. */
function toGoogleMessage(body: unknown): object | null {
  if (!isObject(body)) return null;
  const { format, client, session, elapsed_ms, version, windows, country, event } = body;
  const fields = ['format', 'client', 'session', 'elapsed_ms', 'version', 'windows', 'event'];
  const hasCountry = Object.hasOwn(body, 'country');
  if (!hasExactly(body, hasCountry ? [...fields, 'country'] : fields)) return null;

  if (format !== 1 || !isClient(client)) return null;
  if (!isWholeNumber(session, MAX_ID) || !isWholeNumber(elapsed_ms, MAX_ELAPSED_MS)) return null;
  if (!isText(version, /^\d{1,3}\.\d{1,3}\.\d{1,3}$/)) return null;
  if (windows !== '10' && windows !== '11' && windows !== 'other') return null;
  if (hasCountry && !isText(country, /^[A-Z]{2}$/)) return null;
  if (!isEvent(event)) return null;

  const { name, ...eventFields } = event;
  return {
    client_id: client,
    consent: { ad_user_data: 'DENIED', ad_personalization: 'DENIED' },
    ...(hasCountry && { user_location: { country_id: country } }),
    device: {
      category: 'desktop',
      operating_system: 'Windows',
      ...(windows !== 'other' && { operating_system_version: windows }),
    },
    events: [
      {
        name,
        params: {
          session_id: session,
          engagement_time_msec: elapsed_ms,
          app_version: version,
          ...eventFields,
        },
      },
    ],
  };
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** Looks at the object's own fields only, so nothing inherited counts as sent. */
function hasExactly(value: object, fields: string[]): boolean {
  return (
    Object.keys(value).length === fields.length &&
    fields.every((field) => Object.hasOwn(value, field))
  );
}

/** Every field is one of the known texts, so an event that passes can be sent as it is. */
function isEvent(event: unknown): event is Record<string, string> {
  if (!isObject(event) || !Object.hasOwn(event, 'name')) return false;
  const fields = EVENTS.get(event['name']);
  return (
    fields !== undefined &&
    hasExactly(event, ['name', ...Object.keys(fields)]) &&
    Object.entries(fields).every(([field, values]) => values.includes(event[field] as string))
  );
}

function isWholeNumber(value: unknown, max: number): value is number {
  return Number.isInteger(value) && (value as number) >= 1 && (value as number) <= max;
}

function isText(value: unknown, pattern: RegExp): value is string {
  return typeof value === 'string' && pattern.test(value);
}

/** Two whole numbers with a full stop in between, without leading zeros. */
function isClient(value: unknown): value is string {
  return (
    isText(value, /^[1-9]\d{0,9}\.[1-9]\d{0,9}$/) &&
    value.split('.').every((part) => isWholeNumber(Number(part), MAX_ID))
  );
}

const apiSecret = defineSecret('GA_API_SECRET');
const measurementId = defineString('GA_MEASUREMENT_ID');
/** Only the text "true" is on. */
const isEnabled = defineBoolean('USAGE_ENABLED');

const counter: Counter = { day: '', count: 0 };

export const usage = onRequest(
  {
    region: USAGE_REGION,
    maxInstances: 1,
    memory: '512MiB',
    timeoutSeconds: 10,
    secrets: [apiSecret],
  },
  async (request, response) => {
    const status = await relay(request, {
      settings: {
        isOn: isEnabled.value(),
        measurementId: measurementId.value(),
        apiSecret: apiSecret.value(),
      },
      now: Date.now,
      counter,
      fetch,
      // The log exclusion in the README keeps entries with this source, and drops all others.
      logFailure: () =>
        logger.write({
          severity: 'ERROR',
          message: 'An event did not reach Google.',
          source: 'relay',
        }),
    });
    response.status(status).end();
  },
);
