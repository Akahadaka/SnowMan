import { Injectable, computed, inject, signal } from '@angular/core';
import { BACKEND, describeError } from './backend.bridge';
import type { LogFile, LogSource, LogText } from './backend.types';
import { NotificationStore } from './notification.store';

export interface LogGroup {
  source: LogSource;
  files: LogFile[];
}

/** Mods first: their logs are the ones that are hard to find otherwise. */
const SOURCES: readonly LogSource[] = ['mod', 'snowman', 'game'];

const newestFirst = (a: LogFile, b: LogFile) =>
  b.modified - a.modified || a.name.localeCompare(b.name);

/** Lists the logs and holds the one that is being read. Remembers it between visits to the page. */
@Injectable({ providedIn: 'root' })
export class LogStore {
  private readonly backend = inject(BACKEND);
  private readonly notifications = inject(NotificationStore);

  private readonly files = signal<readonly LogFile[]>([]);
  private readonly loaded = signal(false);
  private readonly selectedId = signal<string | null>(null);
  private readonly text = signal<LogText | null>(null);
  private readonly listFailure = signal('');
  private readonly readFailure = signal('');

  /** Rises with every choice and every read, so that late answers can be ignored. */
  private readId = 0;
  /** The version of the log that `text` holds. */
  private readVersion = '';
  private isRefreshing = false;

  readonly isLoaded = this.loaded.asReadonly();
  readonly content = this.text.asReadonly();
  readonly listError = this.listFailure.asReadonly();
  readonly readError = this.readFailure.asReadonly();

  readonly selected = computed(
    () => this.files().find((file) => file.id === this.selectedId()) ?? null,
  );
  readonly emptyCount = computed(() => this.files().filter((file) => file.size === 0).length);
  readonly groups = computed<LogGroup[]>(() =>
    SOURCES.map((source) => ({
      source,
      files: this.files()
        .filter((file) => file.source === source && file.size > 0)
        .sort(newestFirst),
    })).filter((group) => group.files.length > 0),
  );

  /** Looks for new logs, and reads the chosen one again if it has changed. Called repeatedly. */
  async refresh(): Promise<void> {
    if (this.isRefreshing) {
      return;
    }
    this.isRefreshing = true;
    try {
      this.files.set(await this.backend.invokeCommand('list_logs'));
      this.listFailure.set('');
      if (!this.selected()) {
        const newest = this.files()
          .filter((file) => file.size > 0)
          .sort(newestFirst)
          .at(0);
        this.choose(newest?.id ?? null);
      }
      await this.read();
    } catch (error) {
      this.listFailure.set(describeError(error));
    } finally {
      this.loaded.set(true);
      this.isRefreshing = false;
    }
  }

  async select(id: string): Promise<void> {
    if (id !== this.selectedId()) {
      this.choose(id);
      await this.read();
    }
  }

  async showInExplorer(id: string): Promise<void> {
    try {
      await this.backend.invokeCommand('show_log', { id });
    } catch (error) {
      this.notifications.error(describeError(error));
    }
  }

  private choose(id: string | null): void {
    this.readId++;
    this.selectedId.set(id);
    this.text.set(null);
    this.readFailure.set('');
    this.readVersion = '';
  }

  private async read(): Promise<void> {
    const file = this.selected();
    const version = file ? `${file.size}/${file.modified}` : '';
    if (!file || version === this.readVersion) {
      return;
    }

    const id = ++this.readId;
    try {
      const text = await this.backend.invokeCommand('read_log', { id: file.id });
      if (id === this.readId) {
        this.text.set(text);
        this.readFailure.set('');
        this.readVersion = version;
      }
    } catch (error) {
      if (id === this.readId) {
        this.readFailure.set(describeError(error));
      }
    }
  }
}
