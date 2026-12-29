import { Injectable, computed, inject, signal } from '@angular/core';
import { AppStateStore } from './app-state.store';
import {
  BACKEND,
  describeError,
  type CommandName,
  type CommandParams,
  type CommandResult,
} from './backend.bridge';
import type { AutoStart, SaveList, SavesStatus } from './backend.types';
import { NotificationStore } from './notification.store';

/**
 * Knows for every page whether SnowMan is going back to a save, and holds the list of saves while
 * its page is open. As in `AppStateStore`, a failed action is a notification and resolves to
 * `false`.
 */
@Injectable({ providedIn: 'root' })
export class SavesStore {
  private readonly backend = inject(BACKEND);
  private readonly notifications = inject(NotificationStore);
  private readonly app = inject(AppStateStore);

  private readonly status = signal<SavesStatus | null>(null);
  private readonly current = signal<SaveList | null>(null);
  private readonly listFailure = signal('');
  private readonly autoStartWays = signal<AutoStart | null>(null);
  private readonly pending = signal<ReadonlySet<CommandName>>(new Set());

  private listening: Promise<void> | null = null;
  private isOpen = false;
  /** Rises with every question for the list, so that late answers can be ignored. */
  private listId = 0;
  /** The answer to the newest question. Resolves to whether the list is up to date. */
  private newestLoad = Promise.resolve(false);
  /** The folder that the player has chosen, or null for that of the active installation. */
  private wantedFolder: string | null = null;
  /** The value of `wantedFolder` that led to the list that is shown. */
  private shownFolder: string | null = null;
  /** What the list depended on in the state of the app when it was asked for. */
  private context = { installation: '', rest: '', autoStart: '' };

  readonly goingBack = computed(() => this.status()?.goingBack ?? null);
  readonly notice = computed(() => this.status()?.notice ?? null);
  /** Null until it is loaded. */
  readonly list = this.current.asReadonly();
  /** Why there is no list at all. */
  readonly listError = this.listFailure.asReadonly();
  readonly autoStart = this.autoStartWays.asReadonly();

  /** Asks for the status and follows it. Can be called again. */
  async start(): Promise<void> {
    try {
      // Listen first, so a change between the two calls is not missed.
      this.listening ??= this.listen();
      await this.listening;
    } catch (error) {
      this.listening = null;
      this.notifications.error(describeError(error));
      return;
    }
    await this.follow('saves_status');
  }

  /** The page is open: loads the list of the active installation, and keeps it up to date. */
  open(): Promise<boolean> {
    this.isOpen = true;
    this.wantedFolder = null;
    this.shownFolder = null;
    this.current.set(null);
    this.listFailure.set('');
    this.context = this.readContext();
    return this.refresh();
  }

  close(): void {
    this.isOpen = false;
    this.listId++;
    this.newestLoad = Promise.resolve(false);
  }

  /** Resolves to whether the list is up to date now. */
  refresh(): Promise<boolean> {
    return this.load();
  }

  chooseFolder(id: string): Promise<boolean> {
    this.wantedFolder = id;
    return this.load();
  }

  isPending(name: CommandName): boolean {
    return this.pending().has(name);
  }

  /** Resolves to the id of the copy, or to null if there is none. */
  async copyLast(folderId: string, slot: number): Promise<string | null> {
    const id = await this.run('copy_last_save', { folderId, slot });
    if (id === undefined) {
      return null;
    }
    await this.load();
    return id;
  }

  nameCopy(id: string, name: string): Promise<boolean> {
    return this.change('name_save_copy', { id, name });
  }

  deleteCopy(id: string): Promise<boolean> {
    return this.change('delete_save_copy', { id });
  }

  goBack(id: string): Promise<boolean> {
    return this.follow('go_back_to_save', { id });
  }

  cancelGoingBack(): Promise<boolean> {
    return this.follow('cancel_going_back');
  }

  /** The new status comes with `saves-changed`. */
  async giveUpGoingBack(): Promise<boolean> {
    return (await this.run('give_up_going_back')) !== undefined;
  }

  dismissNotice(): Promise<boolean> {
    return this.follow('dismiss_save_notice');
  }

  loadAutoStart(): Promise<boolean> {
    return this.followAutoStart('auto_start');
  }

  setStartWithWindows(enabled: boolean): Promise<boolean> {
    return this.followAutoStart('start_with_windows', { enabled });
  }

  /** For an installation from Epic. */
  setStartWithGame(installationId: string, isWanted: boolean): Promise<boolean> {
    return this.followAutoStart('start_with_game', { installationId, isWanted });
  }

  // Plumbing

  private async listen(): Promise<void> {
    await this.backend.listenTo('saves-changed', (status) => {
      this.applyStatus(status);
      this.refreshOpenPage();
    });
    await this.backend.listenTo('state-changed', () => this.followApp());
  }

  private followApp(): void {
    const before = this.context;
    this.context = this.readContext();
    // Not before a page has asked for it.
    if (this.autoStart() && this.context.autoStart !== before.autoStart) {
      void this.loadAutoStart();
    }
    if (this.context.installation !== before.installation) {
      this.wantedFolder = null;
    } else if (this.context.rest === before.rest) {
      return;
    }
    this.refreshOpenPage();
  }

  /**
   * The warnings about mods depend on the profile, and whether the game runs on the session. The
   * ways to start with a game depend on the session too, and on the installations.
   */
  private readContext(): typeof this.context {
    const state = this.app.state();
    return {
      installation: state?.activeInstallationId ?? '',
      rest: `${state?.activeProfileId}/${state?.session.phase}`,
      autoStart: JSON.stringify([state?.session.phase, state?.installations]),
    };
  }

  private refreshOpenPage(): void {
    if (this.isOpen) {
      void this.load();
    }
  }

  /** A question that a newer one has overtaken ends as that one does. */
  private load(): Promise<boolean> {
    this.newestLoad = this.askForList();
    return this.newestLoad;
  }

  private async askForList(): Promise<boolean> {
    const id = ++this.listId;
    const folderId = this.wantedFolder;
    try {
      const list = await this.backend.invokeCommand('list_saves', { folderId });
      if (id !== this.listId) {
        return this.newestLoad;
      }
      this.shownFolder = folderId;
      this.current.set(list);
      this.listFailure.set('');
      return true;
    } catch (error) {
      if (id !== this.listId) {
        return this.newestLoad;
      }
      this.wantedFolder = this.shownFolder;
      if (this.current()) {
        this.notifications.error(describeError(error));
      } else {
        this.listFailure.set(describeError(error));
      }
      return false;
    }
  }

  private applyStatus(status: SavesStatus): void {
    if (status.revision >= (this.status()?.revision ?? 0)) {
      this.status.set(status);
    }
  }

  private async change<N extends 'name_save_copy' | 'delete_save_copy'>(
    name: N,
    ...params: CommandParams<N>
  ): Promise<boolean> {
    if ((await this.run(name, ...params)) === undefined) {
      return false;
    }
    await this.load();
    return true;
  }

  private async follow<
    N extends 'saves_status' | 'go_back_to_save' | 'cancel_going_back' | 'dismiss_save_notice',
  >(name: N, ...params: CommandParams<N>): Promise<boolean> {
    const status = await this.run(name, ...params);
    if (!status) {
      return false;
    }
    this.applyStatus(status as SavesStatus);
    return true;
  }

  private async followAutoStart<N extends 'auto_start' | 'start_with_windows' | 'start_with_game'>(
    name: N,
    ...params: CommandParams<N>
  ): Promise<boolean> {
    const ways = await this.run(name, ...params);
    if (!ways) {
      return false;
    }
    this.autoStartWays.set(ways as AutoStart);
    return true;
  }

  /** Resolves to `undefined` if the command failed. */
  private async run<N extends CommandName>(
    name: N,
    ...params: CommandParams<N>
  ): Promise<CommandResult<N> | undefined> {
    this.setPending(name, true);
    try {
      return await this.backend.invokeCommand(name, ...params);
    } catch (error) {
      this.notifications.error(describeError(error));
      return undefined;
    } finally {
      this.setPending(name, false);
    }
  }

  private setPending(name: CommandName, isPending: boolean): void {
    this.pending.update((names) => {
      const others = [...names].filter((other) => other !== name);
      return new Set(isPending ? [...others, name] : others);
    });
  }
}
