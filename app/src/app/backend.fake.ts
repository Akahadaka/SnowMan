import type { AppBridges } from './app.config';
import type { BackendBridge, CommandName, CommandResult } from './backend.bridge';
import {
  FAKE_INSTALLATIONS,
  createFakeCatalog,
  createFakeGameSettings,
  createFakeState,
  nameInstallations,
  planFor,
} from './backend.fake-data';
import { FakeLogs } from './backend.fake-logs';
import { FakeSaves } from './backend.fake-saves';
import type {
  AppState,
  BackendEvents,
  CatalogMod,
  Commands,
  ImportResult,
  Installation,
  LibraryMod,
  ModVersion,
  KnownProfile,
  Profile,
  ProfileCopy,
  Session,
  SharedModStatus,
  TaskProgress,
  UsageData,
} from './backend.types';
import type { DialogBridge } from './dialog.bridge';
import { listInstalledMods } from './installed-mods';
import { moveProfileMod } from './load-order';

type FakeCommands = {
  [N in CommandName]: (args: Commands[N][0]) => CommandResult<N> | Promise<CommandResult<N>>;
};

const fileLabel = (path: string) =>
  path
    .split('\\')
    .at(-1)
    ?.replace(/\.\w+$/, '') ?? 'Imported mod';
const localKey = (name: string) => `local-${name.toLowerCase().replace(/\W+/g, '-')}`;

const switchOff = ({ id, formerId }: UsageData): UsageData => ({
  isOn: false,
  isSending: false,
  isNoticeDue: false,
  id: '',
  formerId: id || formerId,
});

const NEXUS_PAGES = 'https://www.nexusmods.com/snowrunner/mods/';
const BAD_PAGE = `That is not the page of a SnowRunner mod on Nexus Mods. It looks like this: ${NEXUS_PAGES}53`;
/** The stored form of a page, nothing for nothing, or `null`. The real backend is stricter. */
const findNexusPage = (page: string): string | null => {
  const number = /^https:\/\/(?:www\.)?nexusmods\.com\/snowrunner\/mods\/(\d+)/.exec(
    page.trim(),
  )?.[1];
  return number ? NEXUS_PAGES + number : page.trim() && null;
};

const NOTHING_DONE: ImportResult = {
  installed: [],
  leftOff: [],
  failed: [],
  notes: [],
  toFetch: [],
  toCompare: [],
  removed: [],
};

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/**
 * An in-memory backend for trying the UI in a browser. Never part of a production build.
 *
 * Open the app with `?fake=<scenario>` to start somewhere else:
 * `setup` (game not found), `empty` (nothing installed, no catalogue, no credentials),
 * `broken` (the game folder is wrong), `running` (a modded session is open), `unrestored` (the last
 * session's files could not be put back), `update` or `updating` (Steam has or installs an update of
 * the game), `shared` (started by opening a newer version of the active profile, which was changed
 * here), `back` (the same, but the profile is the player's own, shared back), `two` (Steam and Epic, Steam in use),
 * `choose` (both, none in use yet), `copies` (games with long names, one of them gone), `waiting`
 * (the Mods folder waits for the other game), `untidy` (only the Mods folder is not restored),
 * `recovering` (SnowMan was interrupted while it went back to a save), `stuck` (the same, but it
 * cannot finish that), `foreign` (as `two`, and the Epic game has a version.dll of its own),
 * `reshade` (an add-on is on, and the ReShade in the game folder does not load it),
 * `notice` (usage data is on and the player sees the notice for the first time), `unanswered` (the
 * same in a later run, when something was sent), or `unsaved` (the same, but no choice about it can
 * be saved).
 */
export function createFakeBridges(scenario: string): AppBridges {
  const backend = new FakeBackend(scenario);
  return { backend, dialogs: fakeDialogs };
}

const fakeDialogs: DialogBridge = {
  pickFolder: async () => 'D:\\Games\\SnowRunner',
  pickModArchive: async () => 'C:\\Users\\driver\\Downloads\\Heavy Winch.zip',
  pickProfileConfig: async () => 'C:\\Users\\driver\\Documents\\user_profile.cfg',
  pickSharedProfile: async () => 'C:\\Users\\driver\\Downloads\\Co-op.snowman',
  saveSharedProfile: async (fileName) => `C:\\Users\\driver\\Desktop\\${fileName}`,
};

const SHARED_CODE = `SNOWMAN1:${btoa('a shared profile')}`;

class FakeBackend implements BackendBridge {
  private state: AppState;
  private catalog: CatalogMod[];
  private syncedAt: number;
  private openedProfile: string | null;
  /** What each installation keeps while another one is active. */
  private readonly gameSettings = new Map<
    string,
    ReturnType<typeof createFakeGameSettings> & { lastProfileId: string }
  >();
  private readonly logs: FakeLogs;
  private readonly saves: FakeSaves;
  private readonly listeners = new Map<string, Set<(payload: never) => void>>();
  /** Newest first. */
  private readonly copies: { copy: ProfileCopy; mods: Profile['mods'] }[] = [];

  constructor(private readonly scenario: string) {
    this.state = createFakeState(scenario);
    this.logs = new FakeLogs(scenario);
    this.saves = new FakeSaves(
      scenario,
      () => this.state,
      (status) => this.emit('saves-changed', status),
    );
    this.catalog = scenario === 'empty' ? [] : createFakeCatalog();
    this.openedProfile = scenario === 'shared' || scenario === 'back' ? SHARED_CODE : null;
    this.syncedAt = scenario === 'empty' ? 0 : Math.floor(Date.now() / 1000) - 7300;
  }

  readonly invokeCommand: BackendBridge['invokeCommand'] = async (name, ...params) => {
    await wait(60);
    const command = this.commands[name] as (args: unknown) => unknown;
    return structuredClone(await command(params[0])) as never;
  };

  readonly listenTo: BackendBridge['listenTo'] = async (name, handler) => {
    const handlers = this.listeners.get(name) ?? new Set();
    handlers.add(handler);
    this.listeners.set(name, handlers);
    return () => handlers.delete(handler);
  };

  private readonly commands: FakeCommands = {
    get_state: () => this.state,

    detect_games: async () => {
      await wait(700);
      const { installations } = this.state;
      const isKnown = (id: string) => installations.some((game) => game.id === id);
      return this.setInstallations([
        ...installations,
        ...FAKE_INSTALLATIONS.filter((game) => !isKnown(game.id)),
      ]);
    },
    select_installation: ({ id }) => {
      this.requireIdle();
      return this.activate(id);
    },
    add_installation: ({ installPath, store }) => {
      this.requireIdle();
      const { installations } = this.state;
      const known = installations.find(
        (game) => game.installPath.toLowerCase() === installPath.toLowerCase(),
      );
      if (known) {
        return this.activate(known.id);
      }
      const id = crypto.randomUUID();
      this.setInstallations([
        ...installations,
        { id, store, installPath, name: '', phrase: '', isFound: true, isDetected: false },
      ]);
      return this.activate(id);
    },
    change_installation_folder: ({ id, installPath }) => {
      this.requireIdle();
      const { isDetected, isFound } = this.findInstallation(id);
      if (isDetected && isFound) {
        throw 'SnowMan found this game by itself, so its folder is known.';
      }
      const own = this.gameSettings.get(id);
      if (own) {
        this.gameSettings.set(id, { ...own, installPath });
      }
      this.setInstallations(
        this.state.installations.map((game) =>
          game.id === id ? { ...game, installPath, isFound: true, isDetected: false } : game,
        ),
      );
      if (id !== this.state.activeInstallationId) {
        return this.state;
      }
      const settings = { ...this.state.settings, installPath };
      return this.patch({ settings, gameReady: true, gameProblem: '' });
    },
    remove_installation: ({ id }) => {
      this.requireIdle();
      const { isDetected, isFound } = this.findInstallation(id);
      if (isDetected && isFound) {
        throw 'SnowMan found this game by itself, so it stays in the list.';
      }
      this.gameSettings.delete(id);
      const left = this.state.installations.filter((game) => game.id !== id);
      this.setInstallations(left);
      return id === this.state.activeInstallationId
        ? this.activate(left.length === 1 ? left[0].id : '')
        : this.state;
    },

    update_settings: ({ settings }) => {
      this.requireIdle();
      const active = this.state.installations.find(
        (game) => game.id === this.state.activeInstallationId,
      );
      if (!active) {
        const { modsPath, smartMerge, backupSaves, copySaves } = settings;
        return this.patch({
          settings: { ...this.state.settings, modsPath, smartMerge, backupSaves, copySaves },
        });
      }
      if (active.isDetected) {
        const { store, installPath } = active;
        return this.patch({ settings: { ...settings, store, installPath } });
      }
      const { store } = settings;
      this.setInstallations(
        this.state.installations.map((game) => (game === active ? { ...game, store } : game)),
      );
      return this.patch({ settings });
    },

    create_profile: ({ name }) => this.addProfile(name, []),
    rename_profile: ({ id, name }) => this.patchProfile(id, { name: name.trim() }),
    duplicate_profile: ({ id, name }) =>
      this.addProfile(name, structuredClone(this.findProfile(id).mods)),
    delete_profile: ({ id }) => {
      if (this.state.profiles.length === 1) {
        throw 'You need at least one profile.';
      }
      this.copyProfile(this.findProfile(id), 'delete');
      const profiles = this.state.profiles.filter((profile) => profile.id !== id);
      this.patch({
        profiles,
        activeProfileId:
          this.state.activeProfileId === id ? profiles[0].id : this.state.activeProfileId,
      });
      return this.prune();
    },
    select_profile: ({ id }) => this.patch({ activeProfileId: this.findProfile(id).id }),
    export_profile: () => SHARED_CODE,
    save_profile_file: () => null,
    read_profile_file: () => SHARED_CODE,
    take_opened_profile: () => {
      const code = this.openedProfile;
      this.openedProfile = null;
      return code;
    },
    inspect_profile: ({ code }) => {
      if (!code.startsWith('SNOWMAN1:')) {
        throw 'That is not a SnowMan profile code.';
      }
      const statuses: SharedModStatus[] = ['installed', 'download', 'byHand', 'samePage'];
      return {
        name: 'Alaska crew',
        sharedAt: new Date(Date.now() - 3_600_000).toISOString(),
        known: this.findKnown(),
        mods: this.catalog.slice(0, 9).map((mod, index) => ({
          name: mod.name,
          version: mod.version,
          pinned: index % 4 === 1,
          enabled: index !== 5,
          status: statuses[index % statuses.length],
          page: index % 4 === 3 || index === 2 ? `${NEXUS_PAGES}${index + 1}` : '',
          hasChecksum: index !== 2 && index !== 6,
        })),
      };
    },
    import_profile: async ({ code, name }): Promise<ImportResult> => {
      if (!code.startsWith('SNOWMAN1:')) {
        throw 'That is not a SnowMan profile code.';
      }
      await wait(900);
      const mods = this.state.library.slice(0, 3).map((mod, index) => ({
        key: mod.key,
        fileId: mod.fileId,
        pinned: index === 1,
        enabled: index < 2,
        selected: null,
      }));
      this.addProfile(name, mods);
      return {
        installed: this.state.library.slice(0, 2).map((mod) => mod.name),
        leftOff: this.state.library.slice(2, 3).map((mod) => mod.name),
        failed: [{ name: 'Frozen Trails', error: 'The author removed this mod from mod.io.' }],
        notes: [
          'Longer Winch: the shared version 1.0 is no longer on mod.io. You have 1.1, not pinned, so playing together may not work.',
        ],
        toFetch: [
          { name: 'Crew paint', page: '', hasChecksum: false, here: [] },
          { name: 'Night Driving', page: `${NEXUS_PAGES}80`, hasChecksum: false, here: [] },
        ],
        toCompare: [
          {
            name: 'Ultrawide HUD 1.1',
            page: `${NEXUS_PAGES}81`,
            hasChecksum: true,
            here: ['Ultrawide HUD 1.0'],
          },
        ],
        removed: [],
      };
    },
    update_profile: async ({ id, way, drop }): Promise<ImportResult> => {
      const profile = this.findProfile(id);
      this.copyProfile(profile, 'update');
      await wait(900);
      const [first, ...rest] = profile.mods;
      const isGone = way === 'match' || drop.includes(first?.key);
      this.patchProfile(id, { mods: isGone ? rest : profile.mods });
      const name = this.state.library.find((mod) => mod.key === first?.key)?.name ?? '';
      return {
        ...NOTHING_DONE,
        installed: this.state.library.slice(1, 3).map((mod) => mod.name),
        removed: isGone && name ? [name] : [],
        notes: isGone
          ? []
          : [
              `Different from the shared profile, as you wanted: ${name}. Playing together needs the same mods, so share this profile with the others if you keep it like this.`,
            ],
      };
    },
    list_profile_copies: () => this.copies.map(({ copy }) => copy),
    restore_profile: async ({ copy: id, name }): Promise<ImportResult> => {
      const found = this.copies.find(({ copy }) => copy.id === id);
      if (!found) {
        throw 'This copy no longer exists.';
      }
      await wait(900);
      this.addProfile(name, structuredClone(found.mods));
      return {
        ...NOTHING_DONE,
        installed: this.state.library
          .filter((mod) => found.mods.some((entry) => entry.key === mod.key))
          .map((mod) => mod.name),
      };
    },

    set_mod_enabled: ({ key, enabled }) => this.patchMod(key, { enabled }),
    set_all_enabled: ({ enabled }) =>
      this.patchActiveMods((mods) => mods.map((mod) => ({ ...mod, enabled }))),
    set_mod_selection: ({ key, selected }) => this.patchMod(key, { selected }),
    move_mod: ({ key, toIndex }) =>
      this.patchActiveMods((mods) => moveProfileMod(mods, key, toIndex)),
    remove_mod: ({ key, everywhere }) => {
      if (!everywhere) {
        this.patchActiveMods((mods) => mods.filter((mod) => mod.key !== key));
        return this.prune();
      }
      return this.patch({
        library: this.state.library.filter((mod) => mod.key !== key),
        profiles: this.state.profiles.map((profile) => ({
          ...profile,
          mods: profile.mods.filter((mod) => mod.key !== key),
        })),
      });
    },
    set_mod_pinned: ({ key, pinned }) => this.patchMod(key, { pinned }),
    mod_versions: async ({ modioId }) => {
      await wait(500);
      return { versions: this.listVersions(modioId), problem: '' };
    },
    install_version: async ({ modioId, fileId }) => {
      const key = `modio-${modioId}`;
      const version = this.listVersions(modioId).find((entry) => entry.fileId === fileId);
      const mod = this.state.library.find((entry) => entry.key === key);
      if (!version || !mod) {
        throw 'This mod is no longer on mod.io.';
      }
      if (!version.isInstalled) {
        await this.simulateInstall(key, mod.name, version.fileSize);
      }
      const entry = this.findProfile(this.state.activeProfileId).mods.find((m) => m.key === key);
      const updateAvailable = this.listVersions(modioId).some(
        (v) => v.isNewest && v.fileId > fileId,
      );
      this.addVersion({ ...mod, fileId, version: version.version, updateAvailable });
      if (entry?.fileId === fileId) {
        return this.state;
      }
      this.patchMod(key, { fileId, pinned: !version.isNewest });
      return version.isNewest ? this.moveUnpinned(key, fileId) : this.prune();
    },

    install_modio: async ({ modioId }) => {
      const mod = this.catalog.find((entry) => entry.modioId === modioId);
      const key = `modio-${modioId}`;
      if (!mod) {
        throw 'This mod is no longer on mod.io.';
      }
      if (
        this.findProfile(this.state.activeProfileId).mods.some((m) => m.key === key && m.pinned)
      ) {
        throw 'This mod is pinned in this profile, so it stays at its version. Unpin it to update it.';
      }
      await this.simulateInstall(key, mod.name, mod.fileSize);
      if (mod.name.includes('Broken')) {
        const error = 'The download is damaged. Try again later.';
        this.emitProgress({ key, label: mod.name, phase: 'failed', error });
        throw error;
      }
      return this.install(mod);
    },
    update_all: async () => {
      const outdated = listInstalledMods(this.state)
        .filter((item) => item.canUpdate)
        .map((item) => item.mod);
      for (const mod of outdated) {
        await this.simulateInstall(mod.key, mod.name, mod.sizeBytes);
        const newest = this.catalog.find((entry) => entry.modioId === mod.modioId);
        if (newest) {
          const { fileId, version } = newest;
          this.addVersion({ ...mod, fileId, version, updateAvailable: false });
          this.moveUnpinned(mod.key, fileId);
        }
      }
      return { ...NOTHING_DONE, installed: outdated.map((mod) => mod.name) };
    },
    inspect_import: ({ path, page }) => {
      const name = fileLabel(path);
      const wanted = findNexusPage(page);
      const keysOf = (isWanted: (mod: LibraryMod) => boolean) =>
        this.state.library.filter((mod) => mod.modioId <= 0 && isWanted(mod)).map((mod) => mod.key);
      return {
        name,
        pageError: wanted === null ? BAD_PAGE : '',
        sameName: keysOf((mod) => mod.name === name),
        samePage: keysOf((mod) => !!wanted && mod.page === wanted),
      };
    },
    import_local: async ({ path, replaces, page }) => {
      const wanted = findNexusPage(page);
      if (wanted === null) {
        throw BAD_PAGE;
      }
      await wait(800);
      const old = this.state.library.find((mod) => mod.key === replaces);
      const isTaken = this.state.library.some(
        (mod) => mod !== old && mod.modioId <= 0 && mod.name === fileLabel(path),
      );
      const name = fileLabel(path) + (isTaken ? ' (2)' : '');
      const key = old?.key ?? localKey(`${name} ${this.state.revision}`);
      const source = { modioId: 0, fileId: 0, version: '', profileUrl: '', author: '' };
      this.install({ ...createFakeCatalog()[2], ...source, name }, key);
      return this.setPage(key, wanted || old?.page || '');
    },
    set_mod_page: ({ key, page }) => {
      const wanted = findNexusPage(page);
      if (wanted === null) {
        throw BAD_PAGE;
      }
      return this.setPage(key, wanted);
    },
    import_game_mods: async () => {
      await wait(800);
      this.install(this.catalog[9] ?? createFakeCatalog()[9]);
      return { ...NOTHING_DONE, installed: [this.state.library.at(-1)?.name ?? ''] };
    },

    search_catalog: async ({ query }) => {
      await wait(120);
      const words = query.text.toLowerCase().split(/\s+/).filter(Boolean);
      const items = this.catalog
        .filter((mod) => query.tags.every((tag) => mod.tags.includes(tag)))
        .filter((mod) =>
          words.every((word) => `${mod.name} ${mod.author}`.toLowerCase().includes(word)),
        )
        .sort((a, b) => {
          switch (query.sort) {
            case 'name':
              return a.name.localeCompare(b.name);
            case 'updated':
              return b.dateUpdated - a.dateUpdated;
            default:
              return b[query.sort] - a[query.sort];
          }
        });
      return {
        items: items.slice(query.offset, query.offset + query.limit),
        total: items.length,
      };
    },
    catalog_status: () => this.describeCatalog(),
    sync_catalog: async () => {
      for (let received = 0; received <= 4300; received += 430) {
        this.emitProgress({ key: 'catalog', phase: 'syncing', received, total: 4300 });
        await wait(150);
      }
      this.catalog = createFakeCatalog();
      this.syncedAt = Math.floor(Date.now() / 1000);
      this.emitProgress({ key: 'catalog', phase: 'done' });
      return this.describeCatalog();
    },
    mod_details: async ({ modioId }) => {
      await wait(300);
      const mod = this.catalog.find((entry) => entry.modioId === modioId);
      if (!mod) {
        throw 'mod.io did not answer. Check your connection.';
      }
      return {
        modioId,
        description: `${mod.summary}\n\nWhat it changes:\n- Engine torque &amp; fuel use\n- Suspension height\n- Winch range\n\nTested on the current game version. Works in co-op when every player has it.`,
        images: [mod.thumbnailUrl, createFakeCatalog()[3].thumbnailUrl],
        dependencies:
          modioId % 3 === 0 ? [{ modioId: this.catalog[1].modioId, name: 'Shared Tyre Pack' }] : [],
      };
    },

    set_api_key: ({ apiKey }) =>
      this.patch({ account: { ...this.state.account, hasApiKey: apiKey.trim().length > 0 } }),
    request_email_code: async () => {
      await wait(400);
      return null;
    },
    exchange_email_code: ({ email, code }) => {
      if (code.trim().length !== 5) {
        throw 'That code is not right. Check the email and try again.';
      }
      return this.patch({ account: { ...this.state.account, signedIn: true, email } });
    },
    sign_out: () => this.patch({ account: { ...this.state.account, signedIn: false, email: '' } }),

    usage_notice_shown: () => null,
    report_ui_error: () => null,
    set_crash_reports: ({ enabled }) => {
      const { crashReports } = this.state;
      if (!crashReports) {
        throw 'This SnowMan sends no crash reports.';
      }
      const isSending = enabled && this.scenario !== 'notice';
      return this.patch({ crashReports: { isOn: enabled, isSending, isNoticeDue: false } });
    },
    set_usage_data: ({ enabled }) => {
      const { usage } = this.state;
      if (!usage) {
        throw 'This SnowMan sends no usage data.';
      }
      const isUnsaved = this.scenario === 'unsaved';
      if (!enabled) {
        const state = this.patch({ usage: switchOff(usage) });
        if (isUnsaved) {
          throw 'Usage data is off, but your choice could not be saved. It lasts only until SnowMan is closed.';
        }
        return state;
      }
      if (isUnsaved) {
        throw 'Your choice could not be saved, so nothing has changed. Try again in a moment.';
      }
      const isSending = this.scenario !== 'notice';
      return this.patch({
        usage: { isOn: true, isSending, isNoticeDue: false, id: usage.id, formerId: '' },
      });
    },

    preview_deploy: async () => {
      await wait(700);
      return {
        files: 214,
        paks: ['initial.pak', 'shared_textures.pak'],
        conflicts: [
          {
            target: 'initial.pak › [media]\\classes\\trucks\\kamaz_65222.xml',
            mods: ['Realistic Engines', 'Mud &amp; Tyres Overhaul'],
            merged: true,
          },
          {
            target: 'initial.pak › [media]\\classes\\winches\\w_default.xml',
            mods: ['Longer Winch', 'Realistic Engines', 'Truck Tweaks Bundle'],
            merged: false,
          },
        ],
        notes: [
          'The loader of Walk Mode is installed as version.dll, because SnowMap needs the name dinput8.dll.',
        ],
        warnings: ['“Season 4 Full Pak” was made for an older version of the game.'],
      };
    },
    launch_game: ({ modded }) => {
      void this.simulateSession(modded);
      return this.state;
    },
    restore_game: async () => {
      this.patch({ needsRestore: false });
      this.setSession({ phase: 'restoring', modded: true, message: '' });
      await wait(1500);
      // Until now it says what is being restored.
      this.state = { ...this.state, onlyModsFolderLeft: false };
      return this.setSession({ phase: 'idle', modded: false, message: 'Game files restored.' });
    },

    forget_session: () => this.patch({ needsRestore: false, onlyModsFolderLeft: false }),

    open_folder: () => null,
    open_url: () => null,
    open_steam_downloads: () => null,
    list_logs: () => this.logs.list(this.state.settings.installPath),
    read_log: ({ id }) => this.logs.read(id, this.state.settings.installPath),
    show_log: () => null,

    list_saves: ({ folderId }) => this.saves.list(folderId),
    saves_status: () => this.saves.getStatus(),
    copy_last_save: ({ folderId, slot }) => this.saves.copyLast(folderId, slot),
    go_back_to_save: ({ id }) => this.saves.goBack(id),
    cancel_going_back: () => this.saves.cancel(),
    give_up_going_back: () => this.saves.giveUp(),
    name_save_copy: ({ id, name }) => this.saves.name(id, name),
    delete_save_copy: ({ id }) => this.saves.delete(id),
    dismiss_save_notice: () => this.saves.dismiss(),
    auto_start: () => this.saves.getAutoStart(),
    start_with_windows: ({ enabled }) => this.saves.startWithWindows(enabled),
    start_with_game: ({ installationId, isWanted }) =>
      this.saves.startWithGame(installationId, isWanted),
  };

  private emit<N extends keyof BackendEvents>(name: N, payload: BackendEvents[N]): void {
    for (const handler of this.listeners.get(name) ?? []) {
      handler(structuredClone(payload) as never);
    }
  }

  private emitProgress(task: Partial<TaskProgress> & Pick<TaskProgress, 'key' | 'phase'>): void {
    this.emit('progress', { label: '', received: 0, total: 0, error: '', ...task });
  }

  private patch(patch: Partial<AppState>): AppState {
    this.state = { ...this.state, ...patch, revision: this.state.revision + 1 };
    this.emit('state-changed', this.state);
    this.saves.followSession();
    return this.state;
  }

  private setSession(session: Omit<Session, 'game' | 'phrase'>): AppState {
    const { game, phrase } = this.state.session;
    return this.patch({ session: { ...session, game, phrase } });
  }

  private requireIdle(): void {
    if (this.state.session.phase !== 'idle' || this.state.needsRestore) {
      throw 'Wait until the game has closed and its files are restored.';
    }
  }

  private findInstallation(id: string): Installation {
    const game = this.state.installations.find((candidate) => candidate.id === id);
    if (!game) {
      throw 'That installation is no longer in the list.';
    }
    return game;
  }

  /** A new name for one can come from a change of another. */
  private setInstallations(games: Installation[]): AppState {
    const installations = nameInstallations(games);
    const active = installations.find((game) => game.id === this.state.activeInstallationId);
    return this.patch({
      installations,
      session: {
        ...this.state.session,
        game: active?.name ?? '',
        phrase: active?.phrase ?? 'the game',
      },
    });
  }

  /** Puts the settings of the active installation away and takes out those of another one. */
  private activate(id: string): AppState {
    const { installations, activeInstallationId, activeProfileId, profiles, settings } = this.state;
    if (installations.some((game) => game.id === activeInstallationId)) {
      const { store, installPath, profileConfigPath, launchMode } = settings;
      this.gameSettings.set(activeInstallationId, {
        store,
        installPath,
        profileConfigPath,
        launchMode,
        lastProfileId: activeProfileId,
      });
    }
    const game = id ? this.findInstallation(id) : undefined;
    const { lastProfileId, ...own } = this.gameSettings.get(id) ?? {
      ...createFakeGameSettings(game),
      lastProfileId: '',
    };
    const hasProfile = profiles.some((profile) => profile.id === lastProfileId);
    return this.patch({
      activeInstallationId: id,
      activeProfileId: hasProfile ? lastProfileId : activeProfileId,
      settings: { ...settings, ...own },
      session: {
        ...this.state.session,
        game: game?.name ?? '',
        phrase: game?.phrase ?? 'the game',
      },
      gameReady: !!game?.isFound,
      gameProblem: game && !game.isFound ? `initial.pak was not found in ${game.installPath}.` : '',
    });
  }

  private copyProfile({ name, mods }: Profile, reason: ProfileCopy['reason']): void {
    if (mods.length) {
      const madeAt = Math.floor(Date.now() / 1000);
      const copy = { id: crypto.randomUUID(), name, madeAt, reason, modCount: mods.length };
      this.copies.unshift({ copy, mods: structuredClone(mods) });
    }
  }

  /** The profile that the shared one belongs to, in the scenarios about that. */
  private findKnown(): KnownProfile | null {
    if (this.scenario !== 'shared' && this.scenario !== 'back') {
      return null;
    }
    const { id, name, mods } = this.findProfile(this.state.activeProfileId);
    const hasBase = this.scenario === 'shared';
    const [own, updated, off] = mods.map(
      ({ key }) => this.state.library.find((mod) => mod.key === key)?.name ?? key,
    );
    return {
      id,
      name,
      isCertain: true,
      isOlder: false,
      knownAt: new Date(Date.now() - 5 * 86_400_000).toISOString(),
      isChangedSince: !hasBase,
      hasBase,
      canMerge: true,
      changes: [
        { name: 'Frozen Trails', kind: 'added', from: '', to: '2.1' },
        { name: updated, kind: 'version', from: '1.0', to: '1.1' },
        { name: off, kind: 'switchedOn', from: '', to: '' },
        { name: own, kind: 'removed', from: '1.0', to: '' },
        { name: '', kind: 'order', from: '', to: '' },
      ],
      ownChanges: [
        { key: mods[0]?.key ?? '', name: own, kind: 'added', isKept: true },
        ...(hasBase
          ? ([
              { key: '', name: off, kind: 'switchedOff', isKept: true },
              { key: '', name: updated, kind: 'options', isKept: false },
            ] as const)
          : []),
      ],
    };
  }

  private findProfile(id: string): Profile {
    const profile = this.state.profiles.find((candidate) => candidate.id === id);
    if (!profile) {
      throw 'That profile no longer exists.';
    }
    return profile;
  }

  private addProfile(name: string, mods: Profile['mods']): AppState {
    const id = crypto.randomUUID();
    const createdAt = new Date().toISOString();
    return this.patch({
      profiles: [...this.state.profiles, { id, name: name.trim(), createdAt, mods }],
      activeProfileId: id,
    });
  }

  private patchProfile(id: string, patch: Partial<Profile>): AppState {
    return this.patch({
      profiles: this.state.profiles.map((profile) =>
        profile.id === id ? { ...profile, ...patch } : profile,
      ),
    });
  }

  private patchActiveMods(change: (mods: Profile['mods']) => Profile['mods']): AppState {
    const id = this.state.activeProfileId;
    return this.patchProfile(id, { mods: change(this.findProfile(id).mods) });
  }

  private patchMod(key: string, patch: Partial<Profile['mods'][number]>): AppState {
    return this.patchActiveMods((mods) =>
      mods.map((mod) => (mod.key === key ? { ...mod, ...patch } : mod)),
    );
  }

  private install(mod: CatalogMod, key = `modio-${mod.modioId}`): AppState {
    const { fileId } = mod;
    this.addVersion({
      key,
      name: mod.name,
      summary: mod.summary,
      author: mod.author,
      modioId: mod.modioId,
      fileId,
      version: mod.version,
      thumbnailUrl: mod.thumbnailUrl,
      profileUrl: mod.profileUrl,
      tags: mod.tags,
      installedAt: new Date().toISOString(),
      sizeBytes: mod.fileSize,
      plan: planFor(mod.manual ? 'pakOverlay' : 'modioPak'),
      updateAvailable: false,
    });
    this.patchActiveMods((mods) =>
      mods.some((other) => other.key === key)
        ? mods
        : [...mods, { key, fileId, pinned: false, enabled: true, selected: null }],
    );
    return this.moveUnpinned(key, fileId);
  }

  private setPage(key: string, page: string): AppState {
    return this.patch({
      library: this.state.library.map((mod) =>
        mod.key === key ? { ...mod, page: page || undefined } : mod,
      ),
    });
  }

  private addVersion(mod: LibraryMod): void {
    const others = this.state.library.filter(
      (other) => other.key !== mod.key || other.fileId !== mod.fileId,
    );
    this.patch({ library: [...others, mod] });
  }

  /** Updates a mod in every profile that did not pin it. */
  private moveUnpinned(key: string, fileId: number): AppState {
    this.patch({
      profiles: this.state.profiles.map((profile) => ({
        ...profile,
        mods: profile.mods.map((mod) =>
          mod.key === key && !mod.pinned ? { ...mod, fileId } : mod,
        ),
      })),
    });
    return this.prune();
  }

  /** Drops versions that no profile uses, unless no version of that mod is used. */
  private prune(): AppState {
    const used = this.state.profiles.flatMap((profile) => profile.mods);
    return this.patch({
      library: this.state.library.filter((mod) => {
        const uses = used.filter((entry) => entry.key === mod.key);
        return !uses.length || uses.some((entry) => entry.fileId === mod.fileId);
      }),
    });
  }

  private listVersions(modioId: number): ModVersion[] {
    const newest = this.catalog.find((mod) => mod.modioId === modioId);
    const installed = this.state.library.filter((mod) => mod.modioId === modioId);
    const known: ModVersion[] = installed.map((mod) => ({
      fileId: mod.fileId,
      version: mod.version,
      changelog: '',
      dateAdded: 1_755_000_000,
      fileSize: mod.sizeBytes,
      isNewest: mod.fileId === newest?.fileId,
      isInstalled: true,
    }));
    if (newest && !known.some((version) => version.isNewest)) {
      known.push({
        fileId: newest.fileId,
        version: newest.version,
        changelog: 'Tuned for the current game &amp; its new trailers.\nFixes the rear axle.',
        dateAdded: newest.dateUpdated,
        fileSize: newest.fileSize,
        isNewest: true,
        isInstalled: false,
      });
    }
    const older = ['0.9', '0.8', ''].map((version, index) => ({
      fileId: modioId - index,
      version,
      changelog: index ? '' : 'First version with working headlights.',
      dateAdded: 1_750_000_000 - index * 3_000_000,
      fileSize: 5_100_000,
      isNewest: false,
      isInstalled: false,
    }));
    return [
      ...known,
      ...older.filter((version) => !known.some((other) => other.fileId === version.fileId)),
    ].sort((a, b) => b.fileId - a.fileId);
  }

  private async simulateInstall(key: string, label: string, total: number): Promise<void> {
    for (let step = 0; step <= 10; step++) {
      const received = Math.round((total * step) / 10);
      this.emitProgress({ key, label, phase: 'downloading', received, total });
      await wait(120);
    }
    this.emitProgress({ key, label, phase: 'extracting' });
    await wait(400);
    this.emitProgress({ key, label, phase: 'analysing' });
    await wait(400);
    this.emitProgress({ key, label, phase: 'done' });
  }

  private async simulateSession(modded: boolean): Promise<void> {
    if (modded) {
      this.setSession({ phase: 'deploying', modded, message: 'Patching initial.pak' });
      await wait(1500);
    }
    this.setSession({
      phase: 'starting',
      modded,
      message: `Waiting for ${this.state.session.phrase} to start`,
    });
    await wait(1500);
    this.setSession({ phase: 'running', modded, message: '' });
  }

  private describeCatalog() {
    const counts = new Map<string, number>();
    for (const tag of this.catalog.flatMap((mod) => mod.tags)) {
      counts.set(tag, (counts.get(tag) ?? 0) + 1);
    }
    return {
      count: this.catalog.length,
      syncedAt: this.syncedAt,
      tags: [...counts].map(([name, count]) => ({ name, count })).sort((a, b) => b.count - a.count),
    };
  }
}
