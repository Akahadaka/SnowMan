import { Injectable, computed, inject, signal } from '@angular/core';
import { BACKEND, describeError } from './backend.bridge';
import type { CatalogMod, CatalogSort, CatalogStatus, ModDetails } from './backend.types';
import { NotificationStore } from './notification.store';

export const CATALOG_PAGE_SIZE = 40;
export const SEARCH_DEBOUNCE_MS = 250;
/** Task key the backend reports catalogue progress under. */
export const CATALOG_TASK_KEY = 'catalog';

/** Searches and pages through the cached mod.io catalogue. Survives navigation between pages. */
@Injectable({ providedIn: 'root' })
export class CatalogStore {
  private readonly backend = inject(BACKEND);
  private readonly notifications = inject(NotificationStore);

  private readonly searchText = signal('');
  private readonly searchTags = signal<readonly string[]>([]);
  private readonly searchSort = signal<CatalogSort>('downloads');
  private readonly results = signal<readonly CatalogMod[]>([]);
  private readonly resultTotal = signal(0);
  private readonly searching = signal(false);
  private readonly loadingMore = signal(false);
  private readonly searchFailure = signal('');
  private readonly catalogStatus = signal<CatalogStatus | null>(null);
  private readonly syncing = signal(false);
  private readonly syncFailure = signal('');
  private readonly openedMod = signal<CatalogMod | null>(null);
  private readonly openedDetails = signal<ModDetails | null>(null);
  private readonly detailsFailure = signal('');

  /** Rises with every new search, so answers to earlier ones can be told apart and ignored. */
  private searchId = 0;
  private debounceTimer: ReturnType<typeof setTimeout> | undefined;
  private isStarted = false;
  private readonly detailsCache = new Map<number, ModDetails>();

  readonly text = this.searchText.asReadonly();
  readonly tags = this.searchTags.asReadonly();
  readonly sort = this.searchSort.asReadonly();
  readonly items = this.results.asReadonly();
  readonly total = this.resultTotal.asReadonly();
  readonly isSearching = this.searching.asReadonly();
  readonly isLoadingMore = this.loadingMore.asReadonly();
  readonly searchError = this.searchFailure.asReadonly();
  readonly status = this.catalogStatus.asReadonly();
  readonly isSyncing = this.syncing.asReadonly();
  /** Why the last refresh failed, or empty. */
  readonly syncError = this.syncFailure.asReadonly();
  readonly selectedMod = this.openedMod.asReadonly();
  readonly details = this.openedDetails.asReadonly();
  readonly detailsError = this.detailsFailure.asReadonly();
  readonly hasMore = computed(() => this.results().length < this.resultTotal());

  /**
   * Loads the first page the first time the Online page is opened. A new player has no catalogue yet,
   * so it is downloaded first.
   */
  async start(): Promise<void> {
    if (this.isStarted) {
      return;
    }
    this.isStarted = true;

    await this.backend.listenTo('progress', (task) => {
      // The backend may refresh by itself. Our own refresh reloads when its command returns.
      if (task.key === CATALOG_TASK_KEY && task.phase === 'done' && !this.syncing()) {
        void this.reload();
      }
    });
    await this.reload();
    if (this.catalogStatus()?.count === 0) {
      await this.sync();
    }
  }

  setText(text: string): void {
    this.searchText.set(text);
    clearTimeout(this.debounceTimer);
    this.debounceTimer = setTimeout(() => void this.search(), SEARCH_DEBOUNCE_MS);
  }

  setSort(sort: CatalogSort): void {
    this.searchSort.set(sort);
    void this.search();
  }

  toggleTag(tag: string): void {
    this.searchTags.update((tags) =>
      tags.includes(tag) ? tags.filter((other) => other !== tag) : [...tags, tag],
    );
    void this.search();
  }

  clearFilters(): void {
    this.searchText.set('');
    this.searchTags.set([]);
    void this.search();
  }

  /** Starts again from the first page. */
  async search(): Promise<void> {
    clearTimeout(this.debounceTimer);
    const id = ++this.searchId;
    this.searching.set(true);
    this.loadingMore.set(false);
    this.searchFailure.set('');

    try {
      const page = await this.fetchPage(0);
      if (id === this.searchId) {
        this.results.set(page.items);
        this.resultTotal.set(page.total);
      }
    } catch (error) {
      if (id === this.searchId) {
        this.results.set([]);
        this.resultTotal.set(0);
        this.searchFailure.set(describeError(error));
      }
    } finally {
      if (id === this.searchId) {
        this.searching.set(false);
      }
    }
  }

  async loadMore(): Promise<void> {
    if (this.searching() || this.loadingMore() || !this.hasMore()) {
      return;
    }

    const id = this.searchId;
    this.loadingMore.set(true);
    try {
      const page = await this.fetchPage(this.results().length);
      if (id === this.searchId) {
        const known = new Set(this.results().map((mod) => mod.modioId));
        const added = page.items.filter((mod) => !known.has(mod.modioId));
        this.results.update((items) => [...items, ...added]);
        // A page without anything new means the end, whatever the total claims.
        this.resultTotal.set(added.length > 0 ? page.total : this.results().length);
      }
    } catch (error) {
      if (id === this.searchId) {
        this.notifications.error(describeError(error));
      }
    } finally {
      if (id === this.searchId) {
        this.loadingMore.set(false);
      }
    }
  }

  /** Downloads the latest catalogue. */
  async sync(): Promise<void> {
    if (this.syncing()) {
      return;
    }
    this.syncing.set(true);
    this.syncFailure.set('');
    try {
      this.catalogStatus.set(await this.backend.invokeCommand('sync_catalog'));
      this.detailsCache.clear();
      await this.search();
    } catch (error) {
      this.syncFailure.set(describeError(error));
      // An empty page shows the failure itself.
      if (this.catalogStatus()?.count !== 0) {
        this.notifications.error(describeError(error));
      }
    } finally {
      this.syncing.set(false);
    }
  }

  async openDetails(mod: CatalogMod): Promise<void> {
    this.openedMod.set(mod);
    this.detailsFailure.set('');
    this.openedDetails.set(this.detailsCache.get(mod.modioId) ?? null);
    if (this.openedDetails()) {
      return;
    }

    const isStillOpen = () => this.openedMod()?.modioId === mod.modioId;
    try {
      const details = await this.backend.invokeCommand('mod_details', { modioId: mod.modioId });
      this.detailsCache.set(mod.modioId, details);
      if (isStillOpen()) {
        this.openedDetails.set(details);
      }
    } catch (error) {
      if (isStillOpen()) {
        this.detailsFailure.set(describeError(error));
      }
    }
  }

  closeDetails(): void {
    this.openedMod.set(null);
    this.openedDetails.set(null);
  }

  private async reload(): Promise<void> {
    try {
      this.catalogStatus.set(await this.backend.invokeCommand('catalog_status'));
    } catch (error) {
      this.notifications.error(describeError(error));
    }
    await this.search();
  }

  private fetchPage(offset: number) {
    return this.backend.invokeCommand('search_catalog', {
      query: {
        text: this.searchText().trim(),
        tags: [...this.searchTags()],
        sort: this.searchSort(),
        offset,
        limit: CATALOG_PAGE_SIZE,
      },
    });
  }
}
