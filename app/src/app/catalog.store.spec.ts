import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TestBridge, createStore, deferred } from './backend.test-bridge';
import type { CatalogMod, CatalogPage, CatalogQuery, ModDetails } from './backend.types';
import { CATALOG_PAGE_SIZE, CatalogStore, SEARCH_DEBOUNCE_MS } from './catalog.store';

const mod = (modioId: number): CatalogMod => ({
  modioId,
  name: `Mod ${modioId}`,
  summary: '',
  author: '',
  profileUrl: '',
  thumbnailUrl: '',
  fileId: 1,
  version: '1',
  fileSize: 1,
  tags: [],
  dateUpdated: 1,
  downloads: 1,
  subscribers: 1,
  manual: false,
  installable: true,
});

const range = (from: number, to: number) =>
  Array.from({ length: to - from }, (_, i) => mod(from + i));
const ids = (store: CatalogStore) => store.items().map((item) => item.modioId);
const emptyStatus = { count: 0, syncedAt: 0, tags: [] };

function setUp() {
  const backend = new TestBridge().on('catalog_status', () => emptyStatus);
  return { backend, ...createStore(CatalogStore, backend) };
}

describe('CatalogStore', () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it('ignores answers to earlier searches', async () => {
    const { backend, store } = setUp();
    const slow = deferred<CatalogPage>();
    const fast = deferred<CatalogPage>();
    backend.on('search_catalog', ({ query }: { query: CatalogQuery }) =>
      query.sort === 'name' ? slow.promise : fast.promise,
    );

    store.setSort('name');
    store.setSort('updated');
    fast.resolve({ items: [mod(2)], total: 1 });
    await vi.runAllTimersAsync();
    expect(store.isSearching()).toBe(false);

    slow.resolve({ items: [mod(1)], total: 1 });
    await vi.runAllTimersAsync();
    expect(ids(store)).toEqual([2]);
  });

  it('searches once typing pauses', async () => {
    const { backend, store } = setUp();
    backend.on('search_catalog', () => ({ items: [], total: 0 }));

    store.setText('mu');
    vi.advanceTimersByTime(SEARCH_DEBOUNCE_MS - 1);
    store.setText(' mud ');
    vi.advanceTimersByTime(SEARCH_DEBOUNCE_MS - 1);
    expect(backend.callsTo('search_catalog')).toHaveLength(0);

    await vi.advanceTimersByTimeAsync(1);
    expect(backend.callsTo('search_catalog')).toMatchObject([{ query: { text: 'mud' } }]);
  });

  it('pages without duplicates and stops at the end', async () => {
    const { backend, store } = setUp();
    const total = CATALOG_PAGE_SIZE + 5;
    backend.on('search_catalog', ({ query }: { query: CatalogQuery }) => ({
      // The second page overlaps by one, as if the catalogue changed in between.
      items: query.offset === 0 ? range(0, 40) : range(39, total),
      total,
    }));

    await store.search();
    expect(store.hasMore()).toBe(true);
    await Promise.all([store.loadMore(), store.loadMore()]);
    expect(backend.callsTo('search_catalog')).toHaveLength(2);
    expect(ids(store)).toEqual(range(0, total).map((item) => item.modioId));
    expect(store.hasMore()).toBe(false);
  });

  it('drops a page that belongs to a replaced search', async () => {
    const { backend, store } = setUp();
    const nextPage = deferred<CatalogPage>();
    backend.on('search_catalog', ({ query }: { query: CatalogQuery }) =>
      query.offset > 0 ? nextPage.promise : { items: range(0, 40), total: 80 },
    );

    await store.search();
    const more = store.loadMore();
    await store.search();
    nextPage.resolve({ items: range(40, 80), total: 80 });
    await more;
    expect(store.items()).toHaveLength(40);
    expect(store.isLoadingMore()).toBe(false);
  });

  it('toggles tags and clears every filter', async () => {
    const { backend, store } = setUp();
    backend.on('search_catalog', () => ({ items: [], total: 0 }));
    store.toggleTag('Truck');
    store.toggleTag('Sound');
    store.toggleTag('Truck');
    expect(store.tags()).toEqual(['Sound']);
    store.clearFilters();
    expect(store.tags()).toEqual([]);
    await vi.runAllTimersAsync();
  });

  it('shows a failed search in place of results', async () => {
    const { store } = setUp();
    await store.search();
    expect(store.searchError()).toBe('No handler for search_catalog');
    expect(store.isSearching()).toBe(false);
  });

  it('reloads when the backend refreshes the catalogue by itself', async () => {
    const { backend, store } = setUp();
    backend.on('search_catalog', () => ({ items: [], total: 0 }));
    backend.on('catalog_status', () => ({ ...emptyStatus, count: 8 }));
    await store.start();
    await store.start();
    expect(backend.callsTo('sync_catalog')).toHaveLength(0);
    expect(backend.callsTo('search_catalog')).toHaveLength(1);

    backend.on('catalog_status', () => ({ ...emptyStatus, count: 9 }));
    backend.emit('progress', {
      key: 'catalog',
      label: '',
      phase: 'done',
      received: 0,
      total: 0,
      error: '',
    });
    await vi.runAllTimersAsync();
    expect(store.status()?.count).toBe(9);
    expect(backend.callsTo('search_catalog')).toHaveLength(2);
  });

  it('downloads the catalogue by itself the first time', async () => {
    const { backend, store } = setUp();
    backend.on('search_catalog', () => ({ items: [mod(1)], total: 1 }));
    backend.on('sync_catalog', () => ({ ...emptyStatus, count: 1 }));
    await store.start();
    expect(backend.callsTo('sync_catalog')).toHaveLength(1);
    expect(store.status()?.count).toBe(1);
    expect(ids(store)).toEqual([1]);
  });

  it('can try again when the first download fails', async () => {
    const { backend, store } = setUp();
    backend.on('search_catalog', () => ({ items: [], total: 0 }));
    backend.on('sync_catalog', () => Promise.reject('Offline.'));
    await store.start();
    expect(store.isSyncing()).toBe(false);
    expect(store.syncError()).toBe('Offline.');

    backend.on('sync_catalog', () => ({ ...emptyStatus, count: 1 }));
    await store.sync();
    expect(store.syncError()).toBe('');
    expect(store.status()?.count).toBe(1);
  });

  it('shows the details of the mod that is open, and caches them', async () => {
    const { backend, store } = setUp();
    const answers = new Map([1, 2].map((id) => [id, deferred<ModDetails>()]));
    backend.on('mod_details', ({ modioId }: { modioId: number }) => answers.get(modioId)?.promise);

    const first = store.openDetails(mod(1));
    const second = store.openDetails(mod(2));
    answers.get(2)?.resolve({ modioId: 2, description: 'two', images: [], dependencies: [] });
    answers.get(1)?.resolve({ modioId: 1, description: 'one', images: [], dependencies: [] });
    await Promise.all([first, second]);
    expect(store.details()?.description).toBe('two');

    await store.openDetails(mod(1));
    expect(store.details()?.description).toBe('one');
    expect(backend.callsTo('mod_details')).toHaveLength(2);
  });
});
