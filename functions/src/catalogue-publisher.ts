import { createHash } from 'node:crypto';
import { promisify } from 'node:util';
import { gunzip, gzip } from 'node:zlib';

const FORMAT = 1;
const SOURCE = { name: 'mod.io', url: 'https://mod.io/g/snowrunner' };
const CATALOGUE = 'v1/catalogue.json.gz';
const MODS = 'v1/mods/';
const STATE = 'state.json.gz';
/** How many mods without a visible change are checked in each run. */
const RECHECKS = 50;
/** A shorter list than this share of the last one is taken for a fault of mod.io. */
const SMALLEST_SHARE = 0.8;
const MOST_FAILURES_IN_A_ROW = 5;

export interface ModFile {
  id: number;
  version: string | null;
  filesize: number;
  download: { binary_url: string; date_expires: number };
}

/** A mod as mod.io describes it. Only what is used here is listed. */
export interface ModRecord {
  id: number;
  name: string;
  summary: string;
  submitted_by: { id: number; name_id: string; username: string; profile_url: string };
  profile_url: string;
  logo: { thumb_320x180: string } | null;
  modfile: Partial<ModFile> | null;
  tags: { name: string }[];
  date_updated: number;
  stats: { downloads_total: number; subscribers_total: number };
  dependencies: boolean;
}

export interface Api {
  readAll<T>(path: string, query?: Record<string, string>): Promise<T[]>;
}

export interface Store {
  read(name: string): Promise<Buffer | undefined>;
  write(name: string, content: Buffer): Promise<void>;
  remove(name: string): Promise<void>;
  list(prefix: string): Promise<string[]>;
}

/** What was published about a mod, to see what has changed. */
interface Known {
  updated: number;
  file: number;
  checkedAt: number;
  hash: string;
}

interface State {
  mods: Record<string, Known>;
}

export interface Publication {
  api: Api;
  store: Store;
  now: () => number;
  /** No more mods are looked up after this moment. The next run goes on. */
  deadline: number;
  log: (message: string) => void;
}

/** Brings the published files up to date with mod.io. If it fails, running it again repairs it. */
export async function publishCatalogue(publication: Publication): Promise<void> {
  const { api, store, now, log } = publication;
  const startedAt = now();
  const state: State = (await readJson<State>(store, STATE)) ?? { mods: {} };

  const mods = await api.readAll<ModRecord>('/games/306/mods', { _sort: 'id' });
  const knownCount = Object.keys(state.mods).length;
  if (mods.length === 0 || mods.length < knownCount * SMALLEST_SHARE) {
    throw new Error(`mod.io lists far fewer mods than before: ${mods.length}, not ${knownCount}.`);
  }

  const published = new Set(await store.list(MODS));
  const isListed = new Set(mods.map((mod) => String(mod.id)));
  const known = new Map(
    Object.entries(state.mods).filter(([id]) => isListed.has(id) && published.has(modPath(id))),
  );
  try {
    await publishMods(publication, mods, known);
  } finally {
    await writeJson(store, STATE, { mods: Object.fromEntries(known) });
  }

  const listed = mods.filter((mod) => known.has(String(mod.id)));
  await writeJson(store, CATALOGUE, {
    format: FORMAT,
    source: SOURCE,
    generated_at: Math.floor(startedAt / 1000),
    mods: listed.map(summarise),
  });

  // Last, so that the catalogue never names a file that is not there.
  const gone = [...published].filter(
    (path) => !isListed.has(path.slice(MODS.length).split('.')[0]!),
  );
  for (const path of gone) {
    await store.remove(path);
  }
  log(`Listed ${listed.length} of ${mods.length} mods, removed ${gone.length}.`);
}

/** Looks up and publishes the mods that need it, and notes them in `known`. */
async function publishMods(
  { api, store, now, deadline, log }: Publication,
  mods: ModRecord[],
  known: Map<string, Known>,
): Promise<void> {
  let failuresInARow = 0;
  for (const mod of chooseMods(mods, known)) {
    if (now() >= deadline) {
      log('Out of time, the next run goes on.');
      return;
    }
    let details;
    try {
      details = await readDetails(api, mod);
    } catch (error) {
      log(`Mod ${mod.id}: ${error instanceof Error ? error.message : 'unknown error'}`);
      if (++failuresInARow >= MOST_FAILURES_IN_A_ROW) {
        throw new Error(`${failuresInARow} mods in a row could not be read.`);
      }
      continue;
    }
    failuresInARow = 0;

    const id = String(mod.id);
    // The numbers of downloads change all the time, and the catalogue has them.
    const lasting = { ...details, record: { ...details.record, stats: undefined } };
    const hash = createHash('sha256').update(JSON.stringify(lasting)).digest('hex');
    if (known.get(id)?.hash !== hash) {
      await writeJson(store, modPath(id), details);
    }
    known.set(id, {
      updated: mod.date_updated,
      file: mod.modfile?.id ?? 0,
      checkedAt: now(),
      hash,
    });
  }
}

/**
 * New and changed mods, then some of those checked longest ago: a file that was withdrawn or another
 * dependency need not change a mod's date. Mods that need others come first, then the popular ones.
 */
function chooseMods(mods: ModRecord[], known: ReadonlyMap<string, Known>): ModRecord[] {
  const isCurrent = (mod: ModRecord) => {
    const before = known.get(String(mod.id));
    return before?.updated === mod.date_updated && before.file === (mod.modfile?.id ?? 0);
  };
  const checkedAt = (mod: ModRecord) => known.get(String(mod.id))?.checkedAt ?? 0;
  const changed = mods
    .filter((mod) => !isCurrent(mod))
    .sort(
      (a, b) =>
        Number(b.dependencies) - Number(a.dependencies) ||
        b.stats.downloads_total - a.stats.downloads_total,
    );
  const oldest = mods.filter(isCurrent).sort((a, b) => checkedAt(a) - checkedAt(b));
  return [...changed, ...oldest.slice(0, RECHECKS)];
}

async function readDetails(api: Api, mod: ModRecord) {
  const path = `/games/306/mods/${mod.id}`;
  const files = await api.readAll<ModFile>(`${path}/files`, {
    // By default only the current file comes back.
    platform_status: 'live_and_approved',
    _sort: '-id',
  });
  const dependencies = mod.dependencies
    ? await api.readAll<{ mod_id: number; name: string }>(`${path}/dependencies`)
    : [];
  return {
    format: FORMAT,
    source: SOURCE,
    record: withoutPrivateDetails(mod),
    files: files.map(withoutExpiry),
    dependencies: dependencies.map(({ mod_id, name }) => ({ mod_id, name })),
  };
}

/** The game reads this record too, so every field stays, but some are empty. */
function withoutPrivateDetails(mod: ModRecord) {
  const { id, name_id, username, profile_url } = mod.submitted_by;
  return {
    ...mod,
    submitted_by: {
      id,
      name_id,
      username,
      date_online: 0,
      avatar: {},
      timezone: '',
      language: '',
      profile_url,
    },
    modfile: mod.modfile?.id ? withoutExpiry(mod.modfile as ModFile) : mod.modfile,
  };
}

/** The date differs in every answer, although the address does not expire. */
function withoutExpiry(file: ModFile): ModFile {
  return { ...file, download: { ...file.download, date_expires: 0 } };
}

/** What the app needs to browse. See `parse_mod` in the app's `modio.rs`. */
function summarise(mod: ModRecord) {
  const { modfile: file } = mod;
  return {
    id: mod.id,
    name: mod.name,
    summary: mod.summary,
    submitted_by: { username: mod.submitted_by.username },
    profile_url: mod.profile_url,
    logo: { thumb_320x180: mod.logo?.thumb_320x180 ?? '' },
    modfile: file?.id
      ? {
          id: file.id,
          version: file.version,
          filesize: file.filesize,
          download: { binary_url: file.download?.binary_url },
        }
      : {},
    tags: mod.tags.map(({ name }) => ({ name })),
    date_updated: mod.date_updated,
    stats: {
      downloads_total: mod.stats.downloads_total,
      subscribers_total: mod.stats.subscribers_total,
    },
    dependencies: mod.dependencies,
  };
}

const modPath = (id: string) => `${MODS}${id}.json.gz`;

async function readJson<T>(store: Store, name: string): Promise<T | undefined> {
  const content = await store.read(name);
  return content && (JSON.parse((await promisify(gunzip)(content)).toString()) as T);
}

async function writeJson(store: Store, name: string, value: unknown): Promise<void> {
  await store.write(name, await promisify(gzip)(JSON.stringify(value), { level: 9 }));
}
