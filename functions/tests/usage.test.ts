import { readFileSync } from 'node:fs';
import { logger } from 'firebase-functions/logger';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import {
  DAILY_LIMIT,
  relay,
  usage,
  type Counter,
  type Environment,
  type UsageRequest,
} from '../src/usage.js';

type Json = Record<string, unknown>;

const readJson = (name: string) =>
  JSON.parse(readFileSync(new URL(name, import.meta.url), 'utf8')) as unknown;

/** Shared with the tests of the app, which has to send exactly these. */
const EVENTS = readJson('events.json') as Json[];
/** The whole message for MESSAGE. The check by hand in the README posts it to Google. */
const GOOGLE_MESSAGE = readJson('google-message.json') as Json;

const SECRET = 'very-secret-value';
const NOON = Date.UTC(2027, 0, 1, 12);

const MESSAGE = {
  format: 1,
  client: '1234567890.987654321',
  session: 1122334455,
  elapsed_ms: 5300,
  version: '0.3.0',
  windows: '11',
  country: 'CA',
  event: { name: 'game_started', store: 'steam', mods: 'with', outcome: 'ok' },
};

/** What the platform makes of a request with this body. */
function request(body: unknown, changes: Partial<UsageRequest> = {}): UsageRequest {
  return {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body,
    rawBody: Buffer.from(JSON.stringify(body) ?? ''),
    ...changes,
  };
}

const fetchMock = vi.fn<typeof fetch>();
const logFailure = vi.fn<() => void>();
let counter: Counter;

function environment(changes: Partial<Environment> = {}): Environment {
  return {
    settings: { isOn: true, measurementId: 'G-TEST', apiSecret: SECRET },
    now: () => NOON,
    counter,
    fetch: fetchMock,
    logFailure,
    ...changes,
  };
}

const post = (body: unknown) => relay(request(body), environment());

const sentMessage = () =>
  JSON.parse(String(fetchMock.mock.calls[0]?.[1]?.body)) as Json & { device: Json };

beforeEach(() => {
  counter = { day: '', count: 0 };
  fetchMock.mockReset().mockImplementation(async () => new Response(null, { status: 204 }));
  logFailure.mockReset();
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

describe('the message to Google', () => {
  test('equals the example as a whole', async () => {
    expect(await post(MESSAGE)).toBe(204);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(sentMessage()).toEqual(GOOGLE_MESSAGE);
  });

  test('goes to the address in the EU as JSON, with the settings', async () => {
    await post(MESSAGE);
    const [url, options] = fetchMock.mock.calls[0]!;
    expect(String(url)).toBe(
      `https://region1.google-analytics.com/mp/collect?measurement_id=G-TEST&api_secret=${SECRET}`,
    );
    expect(options).toMatchObject({
      method: 'POST',
      headers: { 'content-type': 'application/json' },
    });
  });

  test.each(EVENTS)('has the fields of $name under the same names', async (event) => {
    expect(await post({ ...MESSAGE, event })).toBe(204);
    const { name, ...fields } = event;
    const params = {
      session_id: 1122334455,
      engagement_time_msec: 5300,
      app_version: '0.3.0',
      ...fields,
    };
    expect(sentMessage()).toEqual({ ...GOOGLE_MESSAGE, events: [{ name, params }] });
  });

  test('has no place at all if the country is missing', async () => {
    const { country: _, ...message } = MESSAGE;
    expect(await post(message)).toBe(204);
    const { user_location: __, ...expected } = GOOGLE_MESSAGE;
    expect(sentMessage()).toEqual(expected);
  });

  test('has no version of Windows if it is another one', async () => {
    expect(await post({ ...MESSAGE, windows: 'other' })).toBe(204);
    expect(sentMessage().device).toEqual({ category: 'desktop', operating_system: 'Windows' });
  });

  test('has the version of Windows if it is 10', async () => {
    expect(await post({ ...MESSAGE, windows: '10' })).toBe(204);
    expect(sentMessage().device['operating_system_version']).toBe('10');
  });
});

/** Every value of the table in the spec. */
const TABLE: Record<string, Record<string, string[]>> = {
  app_opened: {
    start_mode: ['window', 'background'],
    stores: ['none', 'steam', 'epic', 'both', 'other'],
    mod_count: ['0', '1_5', '6_20', '21_50', 'over_50'],
  },
  mod_installed: { mod_source: ['modio', 'file', 'game'], outcome: ['ok', 'failed'] },
  game_started: {
    store: ['steam', 'epic', 'other'],
    mods: ['with', 'without'],
    outcome: ['ok', 'failed'],
  },
  save_restored: { outcome: ['ok', 'failed'] },
  problem_met: { area: ['restore_game', 'catalogue', 'sign_in'] },
};

describe('what is accepted', () => {
  test('the shared examples have every event', () => {
    expect(EVENTS.map((event) => event['name']).sort()).toEqual(Object.keys(TABLE).sort());
  });

  const events = EVENTS.flatMap((event) =>
    Object.entries(TABLE[String(event['name'])] ?? {}).flatMap(([field, values]) =>
      values.map((value) => ({ ...event, [field]: value })),
    ),
  );
  test.each(events)('the event %j', async (event) => {
    expect(await post({ ...MESSAGE, event })).toBe(204);
  });

  test.each([
    { client: '1.2147483647' },
    { session: 1 },
    { session: 2147483647 },
    { elapsed_ms: 1 },
    { elapsed_ms: 300_000 },
    { version: '10.20.30' },
  ])('a message with %j', async (change) => {
    expect(await post({ ...MESSAGE, ...change })).toBe(204);
  });

  test('exactly 1 KB, and a content type with a character set', async () => {
    const headers = { 'content-type': 'Application/JSON; charset=utf-8' };
    const rawBody = Buffer.from(JSON.stringify(MESSAGE).padEnd(1024));
    expect(await relay(request(MESSAGE, { headers, rawBody }), environment())).toBe(204);
  });
});

/** Not right for any field. */
const WRONG_VALUES = [null, true, 0, -1, 1.5, 2 ** 31, '', 'nonsense', [], {}, ['ok']];

describe('what is refused with 400', () => {
  afterEach(() => {
    expect(fetchMock).not.toHaveBeenCalled();
    expect(counter.count).toBe(0);
  });

  test.each([
    { body: undefined },
    { body: null },
    { body: true },
    { body: 1 },
    { body: 'text' },
    { body: [] },
    { body: [MESSAGE] },
    { body: {} },
  ])('$body as the whole message', async ({ body }) => {
    expect(await post(body)).toBe(400);
  });

  const required = Object.keys(MESSAGE).filter((field) => field !== 'country');
  test.each(required)('a message without %s', async (field) => {
    const rest: Json = { ...MESSAGE };
    delete rest[field];
    expect(await post(rest)).toBe(400);
  });

  test.each(Object.keys(MESSAGE))('a message with a wrong %s', async (field) => {
    const own = MESSAGE[field as keyof typeof MESSAGE];
    for (const value of [...WRONG_VALUES, [own]]) {
      expect(await post({ ...MESSAGE, [field]: value }), JSON.stringify(value)).toBe(400);
    }
  });

  test.each([
    { format: 2 },
    { format: '1' },
    { client: 1234567890 },
    { client: '1234567890' },
    { client: '0.5' },
    { client: '5.0' },
    { client: '05.5' },
    { client: '2147483648.1' },
    { client: '1.2147483648' },
    { client: '1.2.3' },
    { client: '1.5\n' },
    { client: '-1.5' },
    { session: '1122334455' },
    { elapsed_ms: '5300' },
    { elapsed_ms: 300_001 },
    { version: '0.3' },
    { version: 'v0.3.0' },
    { version: '0.3.0-beta' },
    { version: '0.3.0\n' },
    { version: '1000.0.0' },
    { windows: 11 },
    { windows: '7' },
    { country: 'ca' },
    { country: 'CAN' },
    { country: 'other' },
    { country: 'CA\n' },
  ])('a message with %j', async (change) => {
    expect(await post({ ...MESSAGE, ...change })).toBe(400);
  });

  test.each(['path', 'ip_override', 'constructor', 'Format'])(
    'a message with the extra field %s',
    async (field) => {
      expect(await post({ ...MESSAGE, [field]: 'x' })).toBe(400);
    },
  );

  const fields = EVENTS.flatMap((event) =>
    Object.keys(event).map((field) => ({ name: event['name'], field, event })),
  );
  test.each(fields)('$name without $field', async ({ field, event }) => {
    const rest = { ...event };
    delete rest[field];
    expect(await post({ ...MESSAGE, event: rest })).toBe(400);
  });

  test.each(fields)('$name with a wrong $field', async ({ field, event }) => {
    for (const value of [...WRONG_VALUES, [event[field]]]) {
      const changed = { ...event, [field]: value };
      expect(await post({ ...MESSAGE, event: changed }), JSON.stringify(value)).toBe(400);
    }
  });

  test.each(EVENTS)('$name with an extra field', async (event) => {
    for (const extra of [{ path: 'x' }, { session_id: 1 }, { toString: 'ok' }]) {
      expect(await post({ ...MESSAGE, event: { ...event, ...extra } })).toBe(400);
    }
  });

  test.each(['page_view', 'constructor', '__proto__', 'toString'])(
    'the unknown event %s',
    async (name) => {
      expect(await post({ ...MESSAGE, event: { name } })).toBe(400);
    },
  );

  test('__proto__ as an extra field, also inside the event', async () => {
    const text = JSON.stringify(MESSAGE);
    const outside = text.replace('{', '{"__proto__":{},');
    const inside = text.replace('"event":{', '"event":{"__proto__":{},');
    expect(await post(JSON.parse(outside))).toBe(400);
    expect(await post(JSON.parse(inside))).toBe(400);
  });

  test('fields that are inherited and not in the message itself', async () => {
    expect(await post(JSON.parse(`{"__proto__":${JSON.stringify(MESSAGE)}}`))).toBe(400);
    expect(await post(Object.create(MESSAGE))).toBe(400);
  });
});

describe('what is refused before the message is read', () => {
  afterEach(() => {
    expect(fetchMock).not.toHaveBeenCalled();
    expect(counter.count).toBe(0);
  });

  test.each(['GET', 'HEAD', 'PUT', 'PATCH', 'DELETE', 'OPTIONS'])(
    'the method %s',
    async (method) => {
      expect(await relay(request(MESSAGE, { method }), environment())).toBe(405);
    },
  );

  test.each([undefined, 'text/plain', 'application/x-www-form-urlencoded', 'application/jsonp'])(
    'the content type %s',
    async (type) => {
      const headers = { 'content-type': type };
      expect(await relay(request(MESSAGE, { headers }), environment())).toBe(415);
    },
  );

  test('more than 1 KB, measured on the unpacked body and not taken from the header', async () => {
    const headers = { 'content-type': 'application/json', 'content-length': '10' };
    const rawBody = Buffer.from(JSON.stringify(MESSAGE).padEnd(1025));
    expect(await relay(request(MESSAGE, { headers, rawBody }), environment())).toBe(413);
  });

  test('everything while it is switched off', async () => {
    const settings = { isOn: false, measurementId: 'G-TEST', apiSecret: SECRET };
    expect(await relay(request(MESSAGE), environment({ settings }))).toBe(503);
  });
});

describe('the daily limit', () => {
  const postAt = (time: number) => relay(request(MESSAGE), environment({ now: () => time }));

  test('is 5,000 events, and begins again on the next day', async () => {
    expect(DAILY_LIMIT).toBe(5000);
    const lastMoment = Date.UTC(2027, 0, 1, 23, 59, 59, 999);
    for (let i = 0; i < DAILY_LIMIT; i++) expect(await postAt(NOON)).toBe(204);
    expect(await postAt(lastMoment)).toBe(429);
    expect(fetchMock).toHaveBeenCalledTimes(DAILY_LIMIT);

    expect(await postAt(lastMoment + 1)).toBe(204);
    expect(counter).toEqual({ day: '2027-01-02', count: 1 });
  });

  test('counts only what is sent', async () => {
    await post({ ...MESSAGE, format: 2 });
    await relay(request(MESSAGE, { method: 'GET' }), environment());
    expect(counter.count).toBe(0);
    await post(MESSAGE);
    expect(counter.count).toBe(1);
  });

  test('holds for requests that arrive together', async () => {
    counter = { day: '2027-01-01', count: DAILY_LIMIT - 1 };
    const answers = await Promise.all([post(MESSAGE), post(MESSAGE), post(MESSAGE)]);
    expect(answers).toEqual([204, 429, 429]);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
});

describe('when Google fails', () => {
  test('answers 502 if the request is rejected', async () => {
    fetchMock.mockRejectedValue(new TypeError('fetch failed'));
    expect(await post(MESSAGE)).toBe(502);
    expect(logFailure).toHaveBeenCalledExactlyOnceWith();
  });

  test('answers 502 if Google answers with an error', async () => {
    fetchMock.mockResolvedValue(new Response('no', { status: 500 }));
    expect(await post(MESSAGE)).toBe(502);
    expect(logFailure).toHaveBeenCalledExactlyOnceWith();
  });

  test('stops waiting after 3 seconds', async () => {
    const limit = new AbortController();
    const timeout = vi.spyOn(AbortSignal, 'timeout').mockReturnValue(limit.signal);
    // Never answers, and ends only when it is aborted, as the real one does.
    fetchMock.mockImplementation(
      (_, options) =>
        new Promise((_resolve, reject) => {
          options?.signal?.addEventListener('abort', () => reject(options.signal?.reason));
        }),
    );
    const answer = post(MESSAGE);
    expect(timeout).toHaveBeenCalledExactlyOnceWith(3000);
    limit.abort();
    expect(await answer).toBe(502);
    expect(logFailure).toHaveBeenCalledExactlyOnceWith();
  });
});

/** The function as Firebase calls it, with the settings in the environment and without network. */
describe('the function', () => {
  async function call(incoming: UsageRequest) {
    const response = { status: vi.fn(), end: vi.fn() };
    response.status.mockReturnValue(response);
    await usage(
      incoming as unknown as Parameters<typeof usage>[0],
      response as unknown as Parameters<typeof usage>[1],
    );
    expect(response.end).toHaveBeenCalledExactlyOnceWith();
    return response.status.mock.calls[0]?.[0] as number;
  }

  beforeEach(() => {
    vi.stubEnv('GA_MEASUREMENT_ID', 'G-TEST');
    vi.stubEnv('GA_API_SECRET', SECRET);
    vi.stubEnv('USAGE_ENABLED', 'true');
    vi.stubGlobal('fetch', fetchMock);
  });

  test('has the region and the limits of the spec, and only its own secret', () => {
    const { __endpoint } = usage as unknown as { __endpoint: Json };
    expect(__endpoint).toMatchObject({
      region: ['europe-west1'],
      maxInstances: 1,
      availableMemoryMb: 512,
      timeoutSeconds: 10,
    });
    expect(__endpoint['secretEnvironmentVariables']).toEqual([{ key: 'GA_API_SECRET' }]);
  });

  test('sends with the settings', async () => {
    expect(await call(request(MESSAGE))).toBe(204);
    expect(String(fetchMock.mock.calls[0]?.[0])).toContain(
      `measurement_id=G-TEST&api_secret=${SECRET}`,
    );
    expect(sentMessage()).toEqual(GOOGLE_MESSAGE);
  });

  test.each(['false', '', '1', 'TRUE', 'yes'])('is off if USAGE_ENABLED is "%s"', async (value) => {
    vi.stubEnv('USAGE_ENABLED', value);
    expect(await call(request(MESSAGE))).toBe(503);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  test('logs one fixed text on a failure, and otherwise nothing', async () => {
    const write = vi.spyOn(logger, 'write').mockImplementation(() => {});
    const methods = ['debug', 'error', 'info', 'log', 'warn'] as const;
    const consoles = methods.map((method) => vi.spyOn(console, method).mockReturnValue());

    await call(request(MESSAGE));
    await call(request({ ...MESSAGE, path: 'C:/Users/somebody' }));
    expect(write).not.toHaveBeenCalled();

    // The error holds the address, and with it the secret.
    fetchMock.mockRejectedValue(new Error(`https://example.invalid/?api_secret=${SECRET}`));
    expect(await call(request(MESSAGE))).toBe(502);
    expect(write.mock.calls).toEqual([
      [{ severity: 'ERROR', message: 'An event did not reach Google.', source: 'relay' }],
    ]);
    for (const method of consoles) expect(method).not.toHaveBeenCalled();
  });
});
