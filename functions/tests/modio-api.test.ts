import { describe, expect, it } from 'vitest';
import { ModioApi } from '../src/modio-api.js';

const KEY = 'secret0key';

/** Answers in turn, and records what was asked and how long was slept. */
function setUp(answers: (() => Response | Error)[], giveUpAt = Infinity) {
  const asked: URL[] = [];
  const slept: number[] = [];
  let time = 0;
  const api = new ModioApi(KEY, giveUpAt, {
    fetch: async (url) => {
      asked.push(new URL(String(url)));
      const answer = answers.shift()?.() ?? new Error('nothing left');
      if (answer instanceof Error) {
        throw answer;
      }
      return answer;
    },
    now: () => time,
    sleep: async (ms) => {
      slept.push(ms);
      time += ms;
    },
  });
  return { api, asked, slept };
}

const page =
  (data: unknown[], total = data.length) =>
  () =>
    Response.json({ data, result_total: total });
const busy = (after?: string) => () =>
  new Response('{}', { status: 429, headers: after === undefined ? {} : { 'retry-after': after } });

describe('ModioApi', () => {
  it('reads every page', async () => {
    const { api, asked } = setUp([page([1, 2], 3), page([3], 3)]);
    expect(await api.readAll('/mods', { _sort: 'id' })).toEqual([1, 2, 3]);
    expect(asked.map((url) => url.searchParams.get('_offset'))).toEqual(['0', '2']);
    expect(asked[0]?.searchParams.get('_sort')).toBe('id');
  });

  it('refuses a list that changed or ended early while it was read', async () => {
    const changed = setUp([page([1], 3), page([2], 2)]);
    await expect(changed.api.readAll('/mods')).rejects.toThrow('changed');
    const short = setUp([page([1], 3), page([], 3)]);
    await expect(short.api.readAll('/mods')).rejects.toThrow('early');
    const broken = setUp([() => Response.json({ hello: 1 })]);
    await expect(broken.api.readAll('/mods')).rejects.toThrow('could not be read');
  });

  it('sends at most 40 requests a minute', async () => {
    const { api, slept } = setUp([page([1], 3), page([2], 3), page([3], 3)]);
    await api.readAll('/mods');
    expect(slept.reduce((sum, ms) => sum + ms, 0)).toBeGreaterThanOrEqual(3000);
  });

  it('waits as long as mod.io says', async () => {
    for (const [header, seconds] of [
      ['7', 7],
      ['0', 60],
      [undefined, 60],
    ] as const) {
      const { api, slept } = setUp([busy(header), page([1])]);
      expect(await api.readAll('/mods')).toEqual([1]);
      expect(slept).toContain(seconds * 1000);
    }
  });

  it('gives up when the wait is long or does not end', async () => {
    await expect(setUp([busy('3600')]).api.readAll('/mods')).rejects.toThrow('3600');
    const forever = Array.from({ length: 10 }, () => busy('1'));
    const { api, slept } = setUp(forever);
    await expect(api.readAll('/mods')).rejects.toThrow('busy');
    expect(slept.filter((ms) => ms === 1000)).toHaveLength(5);
  });

  it('does not wait beyond the end of the run', async () => {
    const { api, slept } = setUp([busy('60'), page([1])], 30_000);
    await expect(api.readAll('/mods')).rejects.toThrow('busy');
    expect(slept).toEqual([]);
  });

  it('never puts the key into an error', async () => {
    const failures = [
      () => new Error(`cannot open https://x/?api_key=${KEY}`),
      () => new Response(`bad key ${KEY}`, { status: 401 }),
      () => new Response(`not json ${KEY}`),
    ];
    for (const failure of failures) {
      const error = await setUp([failure])
        .api.readAll('/mods')
        .then(
          () => undefined,
          (e: unknown) => e as Error,
        );
      expect(error).toBeInstanceOf(Error);
      expect(`${error?.stack} ${String(error?.cause)}`).not.toContain(KEY);
    }
  });
});
