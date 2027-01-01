import { Injectable, computed, inject, signal } from '@angular/core';
import { BACKEND, describeError, type CommandParams, type CommandResult } from './backend.bridge';
import type {
  AppState,
  Commands,
  DeployPreview,
  ImportInspection,
  ImportResult,
  LibraryMod,
  ModVersion,
  ModVersions,
  ProfileCopy,
  Settings,
  SharedProfilePreview,
  StoreId,
  TaskProgress,
  UpdateWay,
} from './backend.types';
import { hasOptions } from './component-selection';
import { decodeHtmlEntities } from './html-entities';
import { findActiveProfile, listInstalledMods, listModsOutsideProfile } from './installed-mods';
import {
  describeSwitchLock,
  findActiveInstallation,
  nameActiveGame,
  nameSessionGame,
} from './installations';
import { describeLaunchReadiness } from './launch-readiness';
import { moveProfileMod } from './load-order';
import { announceNewInstallations } from './new-installations';
import { NotificationStore } from './notification.store';

/** Commands whose result is the whole new state. */
type StateCommand = {
  [N in keyof Commands]: Commands[N][1] extends AppState ? N : never;
}[keyof Commands];

const PRIVACY_PAGE = 'https://snowrunner-mod-manager.web.app/privacy/';

/** Commands that change the state, but return a report about it instead. */
type ReportCommand = {
  [N in keyof Commands]: Commands[N][1] extends ImportResult ? N : never;
}[keyof Commands];

export type OpenFolderTarget = Commands['open_folder'][0]['which'];

export interface ImportReport {
  title: string;
  result: ImportResult;
}

export const modioKey = (modioId: number): string => `modio-${modioId}`;

/**
 * Mirrors the backend's state and wraps every command that changes it.
 *
 * Actions never reject: a failure becomes a notification and the action resolves to `false`, or
 * `null` where it would return a value.
 */
@Injectable({ providedIn: 'root' })
export class AppStateStore {
  private readonly backend = inject(BACKEND);
  private readonly notifications = inject(NotificationStore);

  private readonly current = signal<AppState | null>(null);
  private readonly taskMap = signal<ReadonlyMap<string, TaskProgress>>(new Map());
  private readonly pendingKeys = signal<ReadonlySet<string>>(new Set());
  private readonly loadFailure = signal('');
  private readonly openReports = signal<readonly ImportReport[]>([]);
  /** Opening the same file again is a new request, so equal codes count as a change. */
  private readonly importCode = signal<string | null>(null, { equal: () => false });
  private installationQueue: Promise<unknown> = Promise.resolve();
  /** The installation that the player has asked for, while the switch to it is not through. */
  private wantedInstallationId = '';
  private isListening = false;

  readonly state = this.current.asReadonly();
  readonly loadError = this.loadFailure.asReadonly();
  /** Unfinished and failed tasks by key. Finished ones are removed. */
  readonly tasks = this.taskMap.asReadonly();

  /** What long jobs did, oldest first. Kept here, because the page that started one may be gone. */
  readonly reports = this.openReports.asReadonly();

  /** The profile code to import, empty to ask for one, or `null` while the dialog is closed. */
  readonly importRequest = this.importCode.asReadonly();

  readonly activeProfile = computed(() => {
    const state = this.current();
    return state ? findActiveProfile(state) : null;
  });
  readonly installedMods = computed(() => {
    const state = this.current();
    return state ? listInstalledMods(state) : [];
  });
  /** Mods that only other profiles use. */
  readonly modsOutsideProfile = computed(() => {
    const state = this.current();
    return state ? listModsOutsideProfile(state) : [];
  });
  readonly installedByModioId = computed(
    () =>
      new Map(
        this.installedMods()
          .filter((item) => item.mod.modioId > 0)
          .map((item) => [item.mod.modioId, item]),
      ),
  );
  readonly installations = computed(() => this.current()?.installations ?? []);
  readonly activeInstallation = computed(() => {
    const state = this.current();
    return state ? findActiveInstallation(state) : null;
  });
  /** How sentences call the game that the next launch changes: “the Steam game”. */
  readonly activeGame = computed(() => {
    const state = this.current();
    return state ? nameActiveGame(state) : '';
  });
  /** The same for the game that a session has changed, which stays the same if another is active. */
  readonly sessionGame = computed(() => {
    const state = this.current();
    return state ? nameSessionGame(state) : '';
  });
  /** Why the installations cannot be changed now, or empty. */
  readonly switchLock = computed(() => {
    const state = this.current();
    return state ? describeSwitchLock(state) : '';
  });
  readonly launchReadiness = computed(() => {
    const state = this.current();
    return state ? describeLaunchReadiness(state) : null;
  });
  readonly sessionPhase = computed(() => this.current()?.session.phase ?? 'idle');
  /** While a session is open the game's files belong to it, so mods must not change. */
  readonly isLocked = computed(() => this.sessionPhase() !== 'idle');
  readonly updateCount = computed(
    () => this.installedMods().filter((item) => item.canUpdate).length,
  );

  async load(): Promise<void> {
    this.loadFailure.set('');
    try {
      if (!this.isListening) {
        // Listen first, so a change between the two calls is not missed.
        await this.backend.listenTo('state-changed', (state) => this.applyState(state));
        await this.backend.listenTo('progress', (task) => this.applyProgress(task));
        await this.backend.listenTo('profile-opened', () => void this.takeOpenedProfile());
        this.isListening = true;
      }
      this.applyState(await this.backend.invokeCommand('get_state'));
      await this.takeOpenedProfile();
    } catch (error) {
      this.loadFailure.set(describeError(error));
    }
  }

  /** For what the backend changes without an event about it. */
  async refresh(): Promise<void> {
    const state = await this.ask('get_state', 'get_state');
    if (state) {
      this.applyState(state);
    }
  }

  /** True while the given task key or command name is in progress. */
  isPending(key: string): boolean {
    return this.pendingKeys().has(key) || this.isTaskRunning(key);
  }

  // Launching

  /** Starts the game that was chosen when this was called, once every change before it is through. */
  async launch(modded: boolean): Promise<boolean> {
    const wanted = this.wantedInstallationId || this.activeInstallation()?.id;
    // Set before it is this one's turn, so that the buttons cannot be pressed twice.
    this.setPending('launch_game', true);
    const isStarted = await this.inOrder(async () => {
      if (this.activeInstallation()?.id === wanted) {
        return this.change('launch_game', 'launch_game', { modded });
      }
      this.notifications.info(
        `Nothing was started, because ${this.activeGame()} is in use now. Press Start again to play it.`,
      );
      return false;
    });
    this.setPending('launch_game', false);
    return isStarted;
  }

  restoreGame(): Promise<boolean> {
    return this.change('restore_game', 'restore_game');
  }

  forgetSession(): Promise<boolean> {
    return this.change('forget_session', 'forget_session');
  }

  previewDeploy(): Promise<DeployPreview | null> {
    return this.ask('preview_deploy', 'preview_deploy');
  }

  // Profiles

  selectProfile(id: string): Promise<boolean> {
    return this.change('select_profile', 'select_profile', { id });
  }

  createProfile(name: string): Promise<boolean> {
    return this.change('create_profile', 'create_profile', { name });
  }

  renameProfile(id: string, name: string): Promise<boolean> {
    return this.change('rename_profile', 'rename_profile', { id, name });
  }

  duplicateProfile(id: string, name: string): Promise<boolean> {
    return this.change('duplicate_profile', 'duplicate_profile', { id, name });
  }

  deleteProfile(id: string): Promise<boolean> {
    return this.change('delete_profile', 'delete_profile', { id });
  }

  exportProfile(id: string): Promise<string | null> {
    return this.ask('export_profile', 'export_profile', { id });
  }

  saveProfileFile(id: string, path: string): Promise<boolean> {
    return this.succeeds('save_profile_file', 'save_profile_file', { id, path });
  }

  readProfileFile(path: string): Promise<string | null> {
    return this.ask('read_profile_file', 'read_profile_file', { path });
  }

  /** Resolves to a sentence if the code is not usable, since that is no surprise while typing. */
  async inspectProfile(code: string): Promise<SharedProfilePreview | string> {
    try {
      return await this.backend.invokeCommand('inspect_profile', { code });
    } catch (error) {
      return describeError(error);
    }
  }

  openImport(code = ''): void {
    this.importCode.set(code);
  }

  closeImport(): void {
    this.importCode.set(null);
  }

  importProfile(code: string, name: string): Promise<boolean> {
    return this.reportOn('Import profile', 'import_profile', { code, name });
  }

  /** `drop` are the keys of own mods that a merge should not keep. */
  updateProfile(
    code: string,
    id: string,
    way: UpdateWay,
    drop: readonly string[],
  ): Promise<boolean> {
    const params = { code, id, way, drop: [...drop] };
    return this.reportOn('Update profile', 'update_profile', params);
  }

  listProfileCopies(): Promise<ProfileCopy[] | null> {
    return this.ask('list_profile_copies', 'list_profile_copies');
  }

  /** Makes a new profile from an earlier copy. */
  restoreProfile(copy: string, name: string): Promise<boolean> {
    return this.reportOn('Restore profile', 'restore_profile', { copy, name });
  }

  // Mods

  setModEnabled(key: string, enabled: boolean): Promise<boolean> {
    return this.change('set_mod_enabled', `enable:${key}`, { key, enabled });
  }

  /** Mods that can do harm stay off until the user turns them on knowingly. */
  addToProfile(mod: LibraryMod): Promise<boolean> {
    return this.setModEnabled(mod.key, !mod.plan.optIn);
  }

  setAllEnabled(enabled: boolean): Promise<boolean> {
    return this.change('set_all_enabled', 'set_all_enabled', { enabled });
  }

  setModSelection(key: string, selected: string[] | null): Promise<boolean> {
    return this.change('set_mod_selection', `select:${key}`, { key, selected });
  }

  /** Reorders at once, so a dropped row does not jump back while the backend saves. */
  async moveMod(key: string, toIndex: number): Promise<boolean> {
    const before = this.current();
    if (!before) {
      return false;
    }

    const optimistic: AppState = {
      ...before,
      profiles: before.profiles.map((profile) =>
        profile.id === before.activeProfileId
          ? { ...profile, mods: moveProfileMod(profile.mods, key, toIndex) }
          : profile,
      ),
    };
    this.current.set(optimistic);

    const moved = await this.change('move_mod', `move:${key}`, { key, toIndex });
    if (!moved && this.current() === optimistic) {
      this.current.set(before);
    }
    return moved;
  }

  /** Without `everywhere`, other profiles keep the mod. */
  removeMod(key: string, everywhere: boolean): Promise<boolean> {
    return this.change('remove_mod', key, { key, everywhere });
  }

  /** Updates leave a pinned mod at its version. */
  setModPinned(key: string, pinned: boolean): Promise<boolean> {
    return this.change('set_mod_pinned', `pin:${key}`, { key, pinned });
  }

  /** Never fails: `problem` then says why there is nothing to choose from. */
  async listVersions(modioId: number): Promise<ModVersions> {
    try {
      return await this.backend.invokeCommand('mod_versions', { modioId });
    } catch (error) {
      return { versions: [], problem: describeError(error) };
    }
  }

  installVersion(
    modioId: number,
    { fileId, version }: Pick<ModVersion, 'fileId' | 'version'>,
  ): Promise<boolean> {
    const params = { modioId, fileId, version };
    return this.change('install_version', modioKey(modioId), params);
  }

  async installMod(modioId: number): Promise<boolean> {
    const isNew = !this.installedByModioId().has(modioId);
    const isInstalled = await this.change('install_modio', modioKey(modioId), { modioId });
    const mod = this.installedByModioId().get(modioId)?.mod;
    if (isInstalled && isNew && mod && hasOptions(mod.plan)) {
      const name = decodeHtmlEntities(mod.name);
      this.notifications.info(`${name} has options. Choose them on the Installed page.`);
    }
    return isInstalled;
  }

  updateAllMods(): Promise<boolean> {
    return this.reportOn('Update all mods', 'update_all');
  }

  /** What importing a file would mean. `page` is its page on Nexus Mods, or empty. */
  inspectImport(path: string, page: string): Promise<ImportInspection | null> {
    return this.ask('inspect_import', 'inspect_import', { path, page });
  }

  /** `replaces` is the key of the mod whose place the file takes, or `null` for a new mod. */
  importLocalMod(path: string, replaces: string | null, page: string): Promise<boolean> {
    return this.change('import_local', 'import_local', { path, replaces, page });
  }

  /** Resolves to a sentence if the page was refused, for the dialog that asked for it. */
  async setModPage(key: string, page: string): Promise<string> {
    try {
      this.applyState(await this.backend.invokeCommand('set_mod_page', { key, page }));
      return '';
    } catch (error) {
      return describeError(error);
    }
  }

  importGameMods(): Promise<boolean> {
    return this.reportOn('Import mods from the game', 'import_game_mods');
  }

  closeReport(): void {
    this.openReports.update((reports) => reports.slice(1));
  }

  // Settings and account

  /** Looks for the game again. Resolves to false if that failed, not if nothing was found. */
  detectGames(): Promise<boolean> {
    return this.inOrder(() => this.change('detect_games', 'detect_games'));
  }

  async selectInstallation(id: string): Promise<boolean> {
    this.wantedInstallationId = id;
    const isSelected = await this.inOrder(() =>
      this.change('select_installation', 'select_installation', { id }),
    );
    if (this.wantedInstallationId === id) {
      this.wantedInstallationId = '';
    }
    return isSelected;
  }

  addInstallation(installPath: string, store: StoreId): Promise<boolean> {
    const params = { installPath, store };
    return this.inOrder(() => this.change('add_installation', 'add_installation', params));
  }

  /** For a game that the player has moved. */
  changeInstallationFolder(id: string, installPath: string): Promise<boolean> {
    const params = { id, installPath };
    return this.inOrder(() =>
      this.change('change_installation_folder', 'change_installation_folder', params),
    );
  }

  removeInstallation(id: string): Promise<boolean> {
    return this.inOrder(() => this.change('remove_installation', 'remove_installation', { id }));
  }

  /** Saves some settings, keeping the rest. */
  updateSettings(patch: Partial<Settings>): Promise<boolean> {
    return this.inOrder(async () => {
      const settings = this.current()?.settings;
      return settings
        ? this.change('update_settings', 'update_settings', { settings: { ...settings, ...patch } })
        : false;
    });
  }

  setApiKey(apiKey: string): Promise<boolean> {
    return this.change('set_api_key', 'set_api_key', { apiKey });
  }

  requestEmailCode(email: string): Promise<boolean> {
    return this.succeeds('request_email_code', 'request_email_code', { email });
  }

  exchangeEmailCode(email: string, code: string): Promise<boolean> {
    return this.change('exchange_email_code', 'exchange_email_code', { email, code });
  }

  signOut(): Promise<boolean> {
    return this.change('sign_out', 'sign_out');
  }

  // Usage data and crash reports

  /** Not in order with changes of the settings, because switching off must not wait for a search. */
  async setUsageData(enabled: boolean): Promise<boolean> {
    const isSaved = await this.change('set_usage_data', 'set_usage_data', { enabled });
    if (!isSaved) {
      // Switching off works for this run even so, and the event about it may still be on its way.
      await this.refresh();
    }
    return isSaved;
  }

  /** As `setUsageData`. */
  async setCrashReports(enabled: boolean): Promise<boolean> {
    const isSaved = await this.change('set_crash_reports', 'set_crash_reports', { enabled });
    if (!isSaved) {
      await this.refresh();
    }
    return isSaved;
  }

  /** Failing is no news for the player: nothing is sent, and the notice comes back. */
  async reportUsageNotice(): Promise<void> {
    await this.backend.invokeCommand('usage_notice_shown').catch(() => undefined);
  }

  openPrivacyPage(): Promise<void> {
    return this.openUrl(PRIVACY_PAGE);
  }

  // Opening things outside the app

  async openFolder(which: OpenFolderTarget, key?: string): Promise<void> {
    await this.run('open_folder', 'open_folder', key === undefined ? { which } : { which, key });
  }

  async openUrl(url: string): Promise<void> {
    await this.run('open_url', 'open_url', { url });
  }

  async openSteamDownloads(): Promise<void> {
    await this.run('open_steam_downloads', 'open_steam_downloads');
  }

  // Plumbing

  /**
   * The backend takes the settings as a whole, and they belong to the active installation, as does
   * a launch. One change at a time stops quick ones from undoing each other or reaching the wrong
   * installation.
   */
  private inOrder(change: () => Promise<boolean>): Promise<boolean> {
    const result = this.installationQueue.then(change);
    this.installationQueue = result;
    return result;
  }

  private async takeOpenedProfile(): Promise<void> {
    const code = await this.ask('take_opened_profile', 'take_opened_profile');
    if (code) {
      this.openImport(code);
    }
  }

  private async succeeds<N extends keyof Commands>(
    name: N,
    pendingKey: string,
    ...params: CommandParams<N>
  ): Promise<boolean> {
    return (await this.run(name, pendingKey, ...params)) !== undefined;
  }

  private async change<N extends StateCommand>(
    name: N,
    pendingKey: string,
    ...params: CommandParams<N>
  ): Promise<boolean> {
    const result = await this.run(name, pendingKey, ...params);
    if (result === undefined) {
      return false;
    }
    this.applyState(result as AppState);
    return true;
  }

  private async ask<N extends keyof Commands>(
    name: N,
    pendingKey: string,
    ...params: CommandParams<N>
  ): Promise<CommandResult<N> | null> {
    return (await this.run(name, pendingKey, ...params)) ?? null;
  }

  private async reportOn<N extends ReportCommand>(
    title: string,
    name: N,
    ...params: CommandParams<N>
  ): Promise<boolean> {
    const result = await this.run(name, name, ...params);
    await this.refresh();
    if (!result) {
      return false;
    }
    this.openReports.update((reports) => [...reports, { title, result: result as ImportResult }]);
    return true;
  }

  /** Resolves to `undefined` if the command failed. */
  private async run<N extends keyof Commands>(
    name: N,
    pendingKey: string,
    ...params: CommandParams<N>
  ): Promise<CommandResult<N> | undefined> {
    this.dropTask(pendingKey);
    this.setPending(pendingKey, true);
    try {
      return await this.backend.invokeCommand(name, ...params);
    } catch (error) {
      this.notifications.error(describeError(error));
      return undefined;
    } finally {
      this.setPending(pendingKey, false);
      if (this.isTaskRunning(pendingKey)) {
        // The command is over, so a task that never reported its end must not spin forever.
        this.dropTask(pendingKey);
      }
    }
  }

  private applyState(state: AppState): void {
    if (state.revision < (this.current()?.revision ?? 0)) {
      return;
    }
    const wasBusy = this.isLocked();
    this.current.set(state);
    const news = announceNewInstallations(state);
    if (news) {
      this.notifications.info(news);
    }
    if (wasBusy && state.session.phase === 'idle' && state.session.message) {
      if (state.needsRestore) {
        this.notifications.error(state.session.message);
      } else {
        this.notifications.info(state.session.message);
      }
    }
  }

  private applyProgress(task: TaskProgress): void {
    if (task.phase === 'done') {
      this.dropTask(task.key);
    } else {
      this.taskMap.update((tasks) => new Map(tasks).set(task.key, task));
    }
  }

  private isTaskRunning(key: string): boolean {
    const task = this.taskMap().get(key);
    return task !== undefined && task.phase !== 'failed';
  }

  private dropTask(key: string): void {
    if (this.taskMap().has(key)) {
      this.taskMap.update((tasks) => new Map([...tasks].filter(([other]) => other !== key)));
    }
  }

  private setPending(key: string, isPending: boolean): void {
    this.pendingKeys.update((keys) => {
      const next = new Set(keys);
      if (isPending) {
        next.add(key);
      } else {
        next.delete(key);
      }
      return next;
    });
  }
}
