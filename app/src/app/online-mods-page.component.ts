import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  OnInit,
  afterRenderEffect,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { CatalogSort } from './backend.types';
import { CatalogModCardComponent } from './catalog-mod-card.component';
import { CatalogModDialogComponent } from './catalog-mod-dialog.component';
import { CATALOG_TASK_KEY, CatalogStore } from './catalog.store';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { describeTask, formatTimeSince, pluralise } from './display-format';
import { IconComponent } from './icon.component';
import { ModioAccountPanelComponent } from './modio-account-panel.component';

const VISIBLE_TAGS = 10;

const SORTS: { value: CatalogSort; label: string }[] = [
  { value: 'downloads', label: 'Most downloaded' },
  { value: 'subscribers', label: 'Most subscribed' },
  { value: 'updated', label: 'Recently updated' },
  { value: 'name', label: 'Name' },
];

@Component({
  selector: 'app-online-mods-page',
  imports: [
    CatalogModCardComponent,
    CatalogModDialogComponent,
    DecodeEntitiesPipe,
    IconComponent,
    ModioAccountPanelComponent,
  ],
  templateUrl: './online-mods-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class OnlineModsPageComponent implements OnInit {
  protected readonly store = inject(AppStateStore);
  protected readonly catalog = inject(CatalogStore);
  private readonly loadMoreMarker = viewChild<ElementRef<HTMLElement>>('loadMoreMarker');

  protected readonly sorts = SORTS;
  protected readonly isHidingInstalled = signal(false);
  protected readonly isShowingAllTags = signal(false);

  protected readonly visibleMods = computed(() => {
    const items = this.catalog.items();
    const installed = this.store.installedByModioId();
    return this.isHidingInstalled() ? items.filter((mod) => !installed.has(mod.modioId)) : items;
  });

  /** The most used tags, plus any selected ones so that they can always be switched off. */
  protected readonly tags = computed(() => {
    const all = this.catalog.status()?.tags ?? [];
    const selected = this.catalog.tags();
    return this.isShowingAllTags()
      ? all
      : all.filter((tag, index) => index < VISIBLE_TAGS || selected.includes(tag.name));
  });
  protected readonly hiddenTagCount = computed(
    () => (this.catalog.status()?.tags.length ?? 0) - this.tags().length,
  );

  protected readonly isCatalogEmpty = computed(() => this.catalog.status()?.count === 0);
  protected readonly hasCredential = computed(() => {
    const account = this.store.state()?.account;
    return !!account && (account.signedIn || account.hasApiKey);
  });
  protected readonly canSync = computed(
    () => this.hasCredential() || !!this.store.state()?.account.hasBuiltInKey,
  );
  protected readonly syncText = computed(() => {
    const task = this.store.tasks().get(CATALOG_TASK_KEY);
    if (task && task.phase !== 'failed') {
      return describeTask(task);
    }
    return this.catalog.isSyncing() ? 'Refreshing the catalogue…' : '';
  });
  protected readonly freshness = computed(() => {
    const status = this.catalog.status();
    if (status?.count === 0) {
      return 'Not downloaded yet';
    }
    return status
      ? `${pluralise(status.count, 'mod')} · refreshed ${formatTimeSince(status.syncedAt, Date.now() / 1000)}`
      : '';
  });
  protected readonly resultSummary = computed(() =>
    this.catalog.isSearching() ? 'Searching…' : `${pluralise(this.catalog.total(), 'result')}`,
  );
  protected readonly isFiltered = computed(
    () => this.catalog.text().trim().length > 0 || this.catalog.tags().length > 0,
  );

  constructor() {
    // Observing afresh after each page makes the observer report again if the end is still in view.
    afterRenderEffect((onCleanup) => {
      const marker = this.loadMoreMarker()?.nativeElement;
      this.visibleMods();
      if (!marker || this.catalog.isLoadingMore() || this.catalog.isSearching()) {
        return;
      }
      const observer = new IntersectionObserver(
        (entries) => {
          if (entries.some((entry) => entry.isIntersecting)) {
            void this.catalog.loadMore();
          }
        },
        { root: marker.closest('[data-scroll-area]'), rootMargin: '400px' },
      );
      observer.observe(marker);
      onCleanup(() => observer.disconnect());
    });
  }

  ngOnInit(): void {
    void this.catalog.start();
  }

  protected setSort(value: string): void {
    this.catalog.setSort(value as CatalogSort);
  }
}
