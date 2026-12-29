import { gunzipSync } from 'node:zlib';
import { beforeEach, describe, expect, it } from 'vitest';
import { publishCatalogue, type Api, type Store } from '../src/catalogue-publisher.js';

type Json = Record<string, any>;

class MemoryStore implements Store {
  readonly files = new Map<string, Buffer>();
  writes: string[] = [];
  failOn = '';

  async read(name: string) {
    return this.files.get(name);
  }
  async write(name: string, content: Buffer) {
    if (this.failOn && name.includes(this.failOn)) {
      throw new Error('storage is down');
    }
    this.writes.push(name);
    this.files.set(name, content);
  }
  async remove(name: string) {
    this.files.delete(name);
  }
  async list(prefix: string) {
    return [...this.files.keys()].filter((name) => name.startsWith(prefix));
  }
  json(name: string): Json {
    return JSON.parse(gunzipSync(this.files.get(name)!).toString());
  }
  catalogueIds(): number[] {
    return this.json('v1/catalogue.json.gz').mods.map((mod: Json) => mod.id);
  }
}

const file = (mod: number, id: number) => ({
  id,
  mod_id: mod,
  filesize: 10,
  version: `v${id}`,
  changelog: 'New',
  download: {
    binary_url: `https://g-306.modapi.io/v1/games/306/mods/${mod}/files/${id}/download`,
    date_expires: 99,
  },
});

const author = {
  id: 5,
  name_id: 'olga',
  username: 'Olga',
  date_online: 1700000000,
  date_joined: 1600000000,
  avatar: { original: 'https://image.modcdn.io/face.png' },
  timezone: 'Europe/Berlin',
  language: 'de',
  profile_url: 'https://mod.io/u/olga',
};

const mod = (id: number, more: Json = {}): Json => ({
  id,
  game_id: 306,
  name: `Mod ${id}`,
  summary: 'S',
  description_plaintext: 'Long text',
  submitted_by: author,
  profile_url: `https://mod.io/g/snowrunner/m/${id}`,
  logo: { thumb_320x180: 'https://thumb.modcdn.io/x.png', original: 'https://x' },
  modfile: file(id, id * 10),
  tags: [{ name: 'Vehicle', date_added: 1 }],
  date_updated: 100,
  stats: { downloads_total: 3, subscribers_total: 2, date_expires: 9 },
  dependencies: false,
  media: { images: [{ original: 'https://image.modcdn.io/a.png' }] },
  ...more,
});
const mods1To = (last: number) => Array.from({ length: last }, (_, i) => mod(i + 1));

let mods: Json[];
let store: MemoryStore;
let asked: string[];
let time: number;
let broken: string;

const api: Api = {
  async readAll<T>(path: string, query: Record<string, string> = {}): Promise<T[]> {
    asked.push(path);
    time += 1000;
    if (broken && path.includes(broken)) {
      throw new Error('mod.io is down');
    }
    if (path === '/games/306/mods') {
      return structuredClone(mods) as T[];
    }
    const id = Number(path.split('/')[4]);
    if (broken === 'broken ones' && mods.find((entry) => entry['id'] === id)?.['broken']) {
      throw new Error('mod.io is down');
    }
    if (path.endsWith('/dependencies')) {
      return [{ mod_id: 1, name: 'Mod 1', submitted_by: author }] as T[];
    }
    expect(query['platform_status']).toBe('live_and_approved');
    return [file(id, id * 10), file(id, id * 10 - 1)] as T[];
  },
};

const run = (seconds = 1000) =>
  publishCatalogue({
    api,
    store,
    now: () => time,
    deadline: time + seconds * 1000,
    log: () => undefined,
  });
const path = (id: number) => `v1/mods/${id}.json.gz`;

beforeEach(() => {
  mods = [mod(1), mod(2), mod(3, { dependencies: true })];
  store = new MemoryStore();
  asked = [];
  time = 1_800_000_000_000;
  broken = '';
});

describe('publishCatalogue', () => {
  it('publishes the list and everything about each mod', async () => {
    await run();
    const list = store.json('v1/catalogue.json.gz');
    expect(list['format']).toBe(1);
    expect(list['source']).toEqual({ name: 'mod.io', url: 'https://mod.io/g/snowrunner' });
    expect(list['generated_at']).toBe(1_800_000_000);
    expect(list['mods'][2]).toEqual({
      id: 3,
      name: 'Mod 3',
      summary: 'S',
      submitted_by: { username: 'Olga' },
      profile_url: 'https://mod.io/g/snowrunner/m/3',
      logo: { thumb_320x180: 'https://thumb.modcdn.io/x.png' },
      modfile: {
        id: 30,
        version: 'v30',
        filesize: 10,
        download: { binary_url: 'https://g-306.modapi.io/v1/games/306/mods/3/files/30/download' },
      },
      tags: [{ name: 'Vehicle' }],
      date_updated: 100,
      stats: { downloads_total: 3, subscribers_total: 2 },
      dependencies: true,
    });
    const details = store.json(path(3));
    expect(details['record']).toMatchObject({ id: 3, description_plaintext: 'Long text' });
    expect(details['files'].map((f: Json) => f['id'])).toEqual([30, 29]);
    expect(details['dependencies']).toEqual([{ mod_id: 1, name: 'Mod 1' }]);
    expect(asked.filter((p) => p.endsWith('/dependencies'))).toHaveLength(1);
  });

  it('keeps private details of authors out of every file', async () => {
    await run();
    for (const name of store.files.keys()) {
      expect(JSON.stringify(store.json(name))).not.toMatch(
        /Berlin|face\.png|1700000000|1600000000|"de"/,
      );
    }
    const { submitted_by } = store.json(path(1))['record'];
    expect(submitted_by).toMatchObject({ username: 'Olga', date_online: 0 });
  });

  it('spreads the first fill over several runs, mods that need others first', async () => {
    await run(3);
    expect(store.catalogueIds()).toEqual([3]);
    await run();
    expect(store.catalogueIds()).toEqual([1, 2, 3]);
  });

  it('writes only what changed', async () => {
    await run();
    store.writes = [];
    mods[0]!['stats'].downloads_total = 50;
    await run();
    expect(store.writes.filter((name) => name.startsWith('v1/mods/'))).toEqual([]);
    expect(store.json('v1/catalogue.json.gz')['mods'][0].stats.downloads_total).toBe(50);

    mods[1] = mod(2, { date_updated: 101, name: 'Renamed' });
    asked = [];
    await run();
    expect(asked[1]).toBe('/games/306/mods/2/files');
    expect(store.json(path(2))['record'].name).toBe('Renamed');
  });

  it('checks unchanged mods again, the ones waiting longest first', async () => {
    mods = mods1To(120);
    await run();
    asked = [];
    await run();
    const first = asked.slice(1);
    expect(first).toHaveLength(50);
    asked = [];
    await run();
    expect(asked.slice(1).filter((p) => first.includes(p))).toEqual([]);
  });

  it('removes mods that are gone, also files that an interrupted run left', async () => {
    mods = mods1To(12);
    await run();
    store.files.set(path(99), store.files.get(path(1))!);
    mods.pop();
    await run();
    expect(store.catalogueIds()).toEqual(mods.map((entry) => entry['id']));
    expect(await store.list('v1/mods/')).toHaveLength(11);
  });

  it('changes nothing if the list is missing, empty or much shorter', async () => {
    mods = mods1To(10);
    await run();
    const before = new Map(store.files);
    broken = '/games/306/mods';
    await expect(run()).rejects.toThrow('down');
    broken = '';
    for (const length of [7, 0]) {
      mods = mods1To(length);
      await expect(run()).rejects.toThrow('fewer');
    }
    expect(store.files).toEqual(before);
    store = new MemoryStore();
    await expect(run()).rejects.toThrow('fewer');
  });

  it('goes on when one mod cannot be read, and tries it again', async () => {
    broken = '/mods/2/';
    await run();
    expect(store.catalogueIds()).toEqual([1, 3]);
    broken = '';
    await run();
    expect(store.catalogueIds()).toEqual([1, 2, 3]);
  });

  it('keeps an older copy of a mod that cannot be read', async () => {
    await run();
    mods[1] = mod(2, { date_updated: 101 });
    broken = '/mods/2/';
    await run();
    expect(store.catalogueIds()).toEqual([1, 2, 3]);
    broken = '';
    asked = [];
    await run();
    expect(asked[1]).toBe('/games/306/mods/2/files');
  });

  it('stops asking when mod.io fails for every mod, but still publishes the list', async () => {
    mods = mods1To(50);
    await run();
    mods.pop();
    mods[0]!['stats'].downloads_total = 99;
    broken = '/files';
    asked = [];
    await expect(run()).rejects.toThrow('in a row');
    expect(asked.length).toBeLessThan(10);
    expect(store.catalogueIds()).toHaveLength(49);
    expect(store.json('v1/catalogue.json.gz')['mods'][0].stats.downloads_total).toBe(99);
    expect(store.files.has(path(50))).toBe(false);
  });

  it('is not held up by mods that can never be read', async () => {
    mods = mods1To(12);
    for (const bad of mods.slice(0, 6)) {
      bad['stats'].downloads_total = 1000;
      bad['broken'] = true;
    }
    broken = 'broken ones';
    await expect(run()).rejects.toThrow('in a row');
    await expect(run()).rejects.toThrow('in a row');
    expect(store.catalogueIds()).toEqual([7, 8, 9, 10, 11, 12]);
  });

  it('keeps the whole list when its own notes are lost', async () => {
    mods = mods1To(20);
    await run();
    store.files.delete('state.json.gz');
    await run(5);
    expect(store.catalogueIds()).toHaveLength(20);
    store.files.delete('state.json.gz');
    mods = mods1To(10);
    await expect(run()).rejects.toThrow('fewer');
  });

  it('accepts a much shorter list once, when the owner says so', async () => {
    mods = mods1To(10);
    await run();
    mods = mods1To(4);
    store.files.set('accept-fewer-mods', Buffer.from(''));
    await run();
    expect(store.catalogueIds()).toEqual([1, 2, 3, 4]);
    expect(store.files.has('accept-fewer-mods')).toBe(false);
  });

  it('never lists a mod without its file, whatever storage does', async () => {
    store.failOn = 'mods/2';
    await expect(run()).rejects.toThrow('storage');
    expect(store.files.has('v1/catalogue.json.gz')).toBe(false);
    store.failOn = '';
    await run();
    store.files.delete(path(2));
    await run();
    expect(store.files.has(path(2))).toBe(true);
  });
});
