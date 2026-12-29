const API = 'https://g-306.modapi.io/v1';
const PAGE_SIZE = 100;
/** 40 a minute. The key allows 60, and its owner uses it too. */
const MILLISECONDS_BETWEEN_REQUESTS = 1500;
const LONGEST_WAIT_SECONDS = 120;
const MOST_WAITS = 5;

export interface Surroundings {
  fetch: (url: URL, init: RequestInit) => Promise<Response>;
  now: () => number;
  sleep: (milliseconds: number) => Promise<unknown>;
}

const REAL: Surroundings = {
  fetch: (url, init) => fetch(url, init),
  now: Date.now,
  sleep: (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds)),
};

/**
 * Reads lists from mod.io without going over the key's limit. The key is part of each address, so
 * errors name only the path and never carry the original error or answer.
 */
export class ModioApi {
  private nextRequestAt = 0;

  constructor(
    private readonly key: string,
    /** No waiting beyond this moment, so that what was read can still be used. */
    private readonly giveUpAt: number = Infinity,
    private readonly surroundings: Surroundings = REAL,
  ) {}

  /** All entries of a list. Fails if the list changes meanwhile, as entries could be missing then. */
  async readAll<T>(path: string, query: Record<string, string> = {}): Promise<T[]> {
    const entries: T[] = [];
    let total: number | undefined;
    do {
      const page = await this.read(path, { ...query, _offset: String(entries.length) });
      const { data, result_total: count } = (page ?? {}) as { data?: T[]; result_total?: number };
      if (!Array.isArray(data) || typeof count !== 'number') {
        throw new Error(`The answer to ${path} could not be read.`);
      }
      if (total !== undefined && total !== count) {
        throw new Error(`The list ${path} changed while it was read.`);
      }
      if (data.length === 0 && entries.length < count) {
        throw new Error(`The list ${path} ended early.`);
      }
      total = count;
      entries.push(...data);
    } while (entries.length < total);
    return entries;
  }

  private async read(path: string, query: Record<string, string>): Promise<unknown> {
    const url = new URL(API + path);
    url.search = new URLSearchParams({
      ...query,
      _limit: String(PAGE_SIZE),
      api_key: this.key,
    }).toString();

    for (let waits = 0; ; waits++) {
      const response = await this.send(path, url);
      if (response.status === 429) {
        // 0 stands for a rolling limit of one minute.
        const seconds = Number(response.headers.get('retry-after')) || 60;
        if (seconds > LONGEST_WAIT_SECONDS) {
          throw new Error(`mod.io asks to wait for ${seconds} seconds.`);
        }
        const isTooLate = this.surroundings.now() + seconds * 1000 > this.giveUpAt;
        if (waits === MOST_WAITS || isTooLate) {
          throw new Error('mod.io stayed busy.');
        }
        await this.surroundings.sleep(seconds * 1000);
        continue;
      }
      if (!response.ok) {
        throw new Error(`mod.io answered ${path} with ${response.status}.`);
      }
      return response.json().catch(() => undefined);
    }
  }

  private async send(path: string, url: URL): Promise<Response> {
    const { fetch, now, sleep } = this.surroundings;
    const wait = this.nextRequestAt - now();
    if (wait > 0) {
      await sleep(wait);
    }
    this.nextRequestAt = now() + MILLISECONDS_BETWEEN_REQUESTS;
    try {
      return await fetch(url, {
        // Without the platform, files for consoles come back too.
        headers: { 'X-Modio-Platform': 'Windows', 'User-Agent': 'SnowMan-catalogue' },
        // Another address must not get the key.
        redirect: 'error',
        signal: AbortSignal.timeout(30_000),
      });
    } catch {
      throw new Error(`mod.io could not be reached for ${path}.`);
    }
  }
}
