import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  OnInit,
  afterRenderEffect,
  computed,
  inject,
  linkedSignal,
  signal,
  viewChild,
} from '@angular/core';
import type { LogSource } from './backend.types';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { formatBytes, formatTimeSince, pluralise } from './display-format';
import { IconComponent } from './icon.component';
import { parseLog, splitMatches } from './log-lines';
import { LogStore } from './log.store';
import { NotificationStore } from './notification.store';

const REFRESH_MS = 3000;
/** More rows than this at once would make the page slow. */
const LINES_PER_STEP = 2000;
/** Closer to the end than this counts as being at the end, in pixels. */
const END_MARGIN = 24;

const SOURCE_LABELS: Readonly<Record<LogSource, string>> = {
  mod: 'Mods',
  snowman: 'SnowMan',
  game: 'SnowRunner',
};

/** Shows the logs of SnowMan, of mods and of the game, and follows them while they grow. */
@Component({
  selector: 'app-logs-page',
  imports: [DecodeEntitiesPipe, IconComponent],
  templateUrl: './logs-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class LogsPageComponent implements OnInit {
  protected readonly logs = inject(LogStore);
  private readonly notifications = inject(NotificationStore);
  private readonly destroyRef = inject(DestroyRef);
  private readonly viewport = viewChild<ElementRef<HTMLElement>>('viewport');

  protected readonly sourceLabels = SOURCE_LABELS;
  protected readonly formatBytes = formatBytes;
  protected readonly pluralise = pluralise;
  protected readonly splitMatches = splitMatches;

  protected readonly search = signal('');
  protected readonly isProblemsOnly = signal(false);
  private readonly now = signal(Date.now() / 1000);
  /** The store can also change this, when a log is gone. */
  private readonly selectedId = computed(() => this.logs.selected()?.id ?? null);
  private readonly lineLimit = linkedSignal({
    source: this.selectedId,
    computation: () => LINES_PER_STEP,
  });
  private shownId: string | null = null;
  /** Distance of the view from the end of the log. New lines are followed while it is 0. */
  private distanceFromEnd = 0;
  private isAddingEarlier = false;

  private readonly lines = computed(() =>
    parseLog(this.logs.content()?.text ?? '', this.logs.firstLine()),
  );
  protected readonly problemCount = computed(
    () => this.lines().filter((line) => line.level !== 'info').length,
  );
  protected readonly matchingLines = computed(() => {
    const search = this.search().toLowerCase();
    return this.lines().filter(
      (line) =>
        (!this.isProblemsOnly() || line.level !== 'info') &&
        (!search || (line.time + line.text).toLowerCase().includes(search)),
    );
  });
  protected readonly visibleLines = computed(() => this.matchingLines().slice(-this.lineLimit()));
  protected readonly hiddenCount = computed(
    () => this.matchingLines().length - this.visibleLines().length,
  );
  protected readonly isFiltered = computed(() => !!this.search() || this.isProblemsOnly());

  constructor() {
    afterRenderEffect(() => {
      this.visibleLines();
      const id = this.selectedId();
      if (id !== this.shownId) {
        // Every log opens at its end.
        this.shownId = id;
        this.distanceFromEnd = 0;
      }
      const viewport = this.viewport()?.nativeElement;
      if (viewport && (this.distanceFromEnd === 0 || this.isAddingEarlier)) {
        viewport.scrollTop = viewport.scrollHeight - viewport.clientHeight - this.distanceFromEnd;
      }
      this.isAddingEarlier = false;
    });
  }

  ngOnInit(): void {
    this.refresh();
    const timer = setInterval(() => {
      if (!document.hidden) {
        this.refresh();
      }
    }, REFRESH_MS);
    this.destroyRef.onDestroy(() => clearInterval(timer));
  }

  protected timeSince(seconds: number): string {
    return formatTimeSince(seconds, this.now());
  }

  protected setSearch(text: string): void {
    this.distanceFromEnd = 0;
    this.search.set(text);
  }

  protected setProblemsOnly(isOn: boolean): void {
    this.distanceFromEnd = 0;
    this.isProblemsOnly.set(isOn);
  }

  protected clearFilters(): void {
    this.setSearch('');
    this.setProblemsOnly(false);
  }

  protected rememberPosition(viewport: HTMLElement): void {
    const distance = viewport.scrollHeight - viewport.clientHeight - viewport.scrollTop;
    this.distanceFromEnd = distance < END_MARGIN ? 0 : distance;
  }

  /** The lines that were on screen stay where they are. */
  protected showEarlier(): void {
    this.isAddingEarlier = true;
    this.lineLimit.update((limit) => limit + LINES_PER_STEP);
  }

  protected async copy(text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      this.notifications.success('Log copied.');
    } catch {
      this.notifications.error('The clipboard is not available. Select the text and copy it.');
    }
  }

  private refresh(): void {
    this.now.set(Date.now() / 1000);
    void this.logs.refresh();
  }
}
