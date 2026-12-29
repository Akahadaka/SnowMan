/** Mirrors the serialised types in `src-tauri/src`. Keep both sides in step. */

export type StoreId = 'steam' | 'epic' | 'other';
export type LaunchMode = 'store' | 'direct';

/** One copy of the game on this computer. */
export interface Installation {
  id: string;
  store: StoreId;
  installPath: string;
  /** For lists: "Steam", "Epic" or "Other", with the folder where that alone does not tell which. */
  name: string;
  /** For sentences: "the Steam game", or "the game in D:\\Folder" if it is from no store. */
  phrase: string;
  /** The game is there now. */
  isFound: boolean;
  /** SnowMan found it by itself, so its store is known and it cannot be removed while it is there. */
  isDetected: boolean;
}

/** The values of the active installation, and those that count for all of them. */
export interface Settings {
  installPath: string;
  store: StoreId;
  /** Folder that holds the game's `.modio` directory (`…/SnowRunner/base/Mods`). */
  modsPath: string;
  /** The game's `user_profile.cfg` (Steam) or `user_profile.dat` (Epic). */
  profileConfigPath: string;
  launchMode: LaunchMode;
  smartMerge: boolean;
  backupSaves: boolean;
}

export type Strategy = 'pakOverlay' | 'modioPak' | 'wholePak' | 'gameDir' | 'unsupported';
export type ComponentKind = 'base' | 'addon' | 'variant';

/** A separately selectable part of a mod. `base` is always installed. */
export interface PlanComponent {
  id: string;
  label: string;
  kind: ComponentKind;
  /** Variants that share a group are mutually exclusive. Empty for base and addon. */
  group: string;
  strategy: Strategy;
  defaultOn: boolean;
  fileCount: number;
  /** Paks or folders this component changes, for example `initial.pak`. */
  targets: string[];
  /** What the readme in this part's own folder says. Absent if it has none. */
  notes?: string;
}

export interface InstallPlan {
  strategy: Strategy;
  components: PlanComponent[];
  /** 0 to 1: how sure the analyser is that it understood the archive. */
  confidence: number;
  warnings: string[];
  /** The mod's own readme, if it ships one. */
  readme: string;
  /** Can do harm (program code, complete game files), so it stays off until the user turns it on. */
  optIn: boolean;
}

/** One installed version of a mod. Profiles can use different ones, so a key can occur twice. */
export interface LibraryMod {
  /** Names the mod. Together with `fileId` it names the version. */
  key: string;
  name: string;
  summary: string;
  author: string;
  /** 0 for mods imported from disk. */
  modioId: number;
  fileId: number;
  /** What the author calls this version. Can be empty, and two can have the same. */
  version: string;
  thumbnailUrl: string;
  profileUrl: string;
  tags: string[];
  installedAt: string;
  sizeBytes: number;
  plan: InstallPlan;
  /** Set when there is a newer version. A profile that pinned this one does not want it. */
  updateAvailable: boolean;
}

export interface ProfileMod {
  key: string;
  /** The version that this profile uses. */
  fileId: number;
  /** Updates leave a pinned mod at its version. */
  pinned: boolean;
  enabled: boolean;
  /** Ids of the non-base components that are on. `null` means the plan's defaults. */
  selected: string[] | null;
}

export interface Profile {
  id: string;
  name: string;
  createdAt: string;
  /** Load order: later mods win. */
  mods: ProfileMod[];
}

/**
 * `waiting`: the session's game is restored. The Mods folder, which all installations share, waits
 * for the other game to close.
 */
export type SessionPhase = 'idle' | 'deploying' | 'starting' | 'running' | 'restoring' | 'waiting';

export interface Session {
  phase: SessionPhase;
  modded: boolean;
  message: string;
  /** Name of the installation it belongs to, or of the active one. Empty if there is none. */
  game: string;
  /** What sentences call it: "the Steam game", or "the game" if there is none. */
  phrase: string;
}

export interface AccountState {
  signedIn: boolean;
  email: string;
  hasApiKey: boolean;
  /** An API key was compiled into this build, so email sign-in works without the user's own key. */
  hasBuiltInKey: boolean;
}

/** Whether Steam has an update of the game waiting, or is installing one. */
export type GameUpdate = 'none' | 'waiting' | 'running';

export interface AppState {
  /** Grows with every snapshot. Events and command results can arrive out of order. */
  revision: number;
  installations: Installation[];
  /** Empty until the player has chosen one of several. */
  activeInstallationId: string;
  settings: Settings;
  profiles: Profile[];
  activeProfileId: string;
  library: LibraryMod[];
  session: Session;
  account: AccountState;
  /** False until the install path has been verified on disk. */
  gameReady: boolean;
  gameProblem: string;
  /** Empty unless the mods folder is one that the game does not use. */
  modsPathProblem: string;
  gameUpdate: GameUpdate;
  /** The last session could not put the game's files back; `restore_game` tries again. */
  needsRestore: boolean;
  /** The session's game is back to normal, and only the shared Mods folder is not. */
  onlyModsFolderLeft: boolean;
  dataPath: string;
  appVersion: string;
}

export interface CatalogMod {
  modioId: number;
  name: string;
  summary: string;
  author: string;
  profileUrl: string;
  thumbnailUrl: string;
  fileId: number;
  version: string;
  fileSize: number;
  tags: string[];
  /** Unix seconds. */
  dateUpdated: number;
  downloads: number;
  subscribers: number;
  /** The author tagged it as a manual install, so SnowMan works out the steps. */
  manual: boolean;
  installable: boolean;
}

export type CatalogSort = 'downloads' | 'updated' | 'subscribers' | 'name';

export interface CatalogQuery {
  text: string;
  /** Mods must carry every one of these tags. */
  tags: string[];
  sort: CatalogSort;
  offset: number;
  limit: number;
}

export interface CatalogPage {
  items: CatalogMod[];
  total: number;
}

export interface CatalogStatus {
  count: number;
  /** Unix seconds; 0 if never synced. */
  syncedAt: number;
  tags: { name: string; count: number }[];
}

export interface ModDetails {
  modioId: number;
  /** Plain text. */
  description: string;
  images: string[];
  dependencies: { modioId: number; name: string }[];
}

/** A version of a mod to choose from. */
export interface ModVersion {
  fileId: number;
  version: string;
  /** Plain text, with HTML entities. */
  changelog: string;
  /** Unix seconds; 0 when unknown. */
  dateAdded: number;
  fileSize: number;
  /** The one that updates lead to. */
  isNewest: boolean;
  /** On this computer, so that nothing has to be downloaded. */
  isInstalled: boolean;
}

export interface ModVersions {
  /** Newest first. */
  versions: ModVersion[];
  /** Why the list is not complete, or empty. */
  problem: string;
}

export interface FileConflict {
  target: string;
  /** Mod names in load order. The last one wins if the edits could not be merged. */
  mods: string[];
  merged: boolean;
}

export interface DeployPreview {
  files: number;
  paks: string[];
  conflicts: FileConflict[];
  /** Problems between mods that SnowMan has solved. */
  notes: string[];
  warnings: string[];
}

export interface TaskProgress {
  /** Key of the mod (`modio-<id>`, `local-<slug>`) or `catalog`. */
  key: string;
  label: string;
  phase: 'downloading' | 'extracting' | 'analysing' | 'syncing' | 'done' | 'failed';
  received: number;
  /** 0 when unknown. */
  total: number;
  error: string;
}

export interface ImportResult {
  installed: string[];
  /** Installed, but switched off: they can do harm or cannot be installed automatically. */
  leftOff: string[];
  failed: { name: string; error: string }[];
  /** Where the result differs from what was asked for. */
  notes: string[];
}

/** `installed`: in the same version. */
export type SharedModStatus = 'installed' | 'download' | 'unavailable';

/** What a profile code holds, before anything is downloaded. */
export interface SharedProfilePreview {
  /** Empty in codes from older versions of SnowMan. */
  name: string;
  mods: {
    name: string;
    version: string;
    pinned: boolean;
    enabled: boolean;
    status: SharedModStatus;
  }[];
}

export type LogSource = 'snowman' | 'mod' | 'game';

export interface LogFile {
  /** Its full path. Hand it back to read the log. */
  id: string;
  name: string;
  source: LogSource;
  /** Names of the mods it belongs to. Empty if that is not certain. */
  mods: string[];
  size: number;
  /** Unix seconds. */
  modified: number;
}

export interface LogText {
  text: string;
  /** The log is so long that its beginning was left out. */
  isTruncated: boolean;
}

/** Command name → [arguments, result]. Failures reject with a readable string. */
export interface Commands {
  get_state: [void, AppState];
  /** Looks for the game again and updates the list. */
  detect_games: [void, AppState];
  select_installation: [{ id: string }, AppState];
  /** Makes it the active one. A folder that is already listed is just made active. */
  add_installation: [{ installPath: string; store: StoreId }, AppState];
  /** For a game that was moved, unless it was detected and is still there. The rest stays. */
  change_installation_folder: [{ id: string; installPath: string }, AppState];
  remove_installation: [{ id: string }, AppState];
  /** Changes the active installation and the global settings. */
  update_settings: [{ settings: Settings }, AppState];
  create_profile: [{ name: string }, AppState];
  rename_profile: [{ id: string; name: string }, AppState];
  duplicate_profile: [{ id: string; name: string }, AppState];
  delete_profile: [{ id: string }, AppState];
  select_profile: [{ id: string }, AppState];
  export_profile: [{ id: string }, string];
  import_profile: [{ code: string; name: string }, ImportResult];
  inspect_profile: [{ code: string }, SharedProfilePreview];
  save_profile_file: [{ id: string; path: string }, null];
  /** The code inside a profile file. */
  read_profile_file: [{ path: string }, string];
  /** The code of a profile file that was opened from Explorer. Answers only once. */
  take_opened_profile: [void, string | null];
  set_mod_enabled: [{ key: string; enabled: boolean }, AppState];
  set_all_enabled: [{ enabled: boolean }, AppState];
  set_mod_selection: [{ key: string; selected: string[] | null }, AppState];
  move_mod: [{ key: string; toIndex: number }, AppState];
  /** Without `everywhere`, other profiles keep the mod. */
  remove_mod: [{ key: string; everywhere: boolean }, AppState];
  /** Installs the newest version, also in other profiles that have the mod and did not pin it. */
  install_modio: [{ modioId: number }, AppState];
  set_mod_pinned: [{ key: string; pinned: boolean }, AppState];
  mod_versions: [{ modioId: number }, ModVersions];
  /** Changes the active profile to one version. Pins it, unless it is the newest. */
  install_version: [{ modioId: number; fileId: number; version: string }, AppState];
  update_all: [void, ImportResult];
  /** Without `replace`, a mod of the same name is kept beside the new one. */
  import_local: [{ path: string; replace: boolean }, AppState];
  /** The name of the installed mod that importing this file would replace. */
  find_local_mod: [{ path: string }, string | null];
  import_game_mods: [void, ImportResult];
  search_catalog: [{ query: CatalogQuery }, CatalogPage];
  catalog_status: [void, CatalogStatus];
  sync_catalog: [void, CatalogStatus];
  mod_details: [{ modioId: number }, ModDetails];
  set_api_key: [{ apiKey: string }, AppState];
  request_email_code: [{ email: string }, null];
  exchange_email_code: [{ email: string; code: string }, AppState];
  sign_out: [void, AppState];
  preview_deploy: [void, DeployPreview];
  launch_game: [{ modded: boolean }, AppState];
  /** Gives up on a session that cannot be restored. */
  forget_session: [void, AppState];
  restore_game: [void, AppState];
  open_folder: [{ which: 'game' | 'data' | 'mods' | 'saveBackups' | 'mod'; key?: string }, null];
  open_url: [{ url: string }, null];
  open_steam_downloads: [void, null];
  list_logs: [void, LogFile[]];
  /** Only for logs that `list_logs` returns. */
  read_log: [{ id: string }, LogText];
  /** Selects the log in Explorer. */
  show_log: [{ id: string }, null];
}

/** Events the backend emits. */
export interface BackendEvents {
  'state-changed': AppState;
  progress: TaskProgress;
  /** Ask for it with `take_opened_profile`. */
  'profile-opened': null;
}
