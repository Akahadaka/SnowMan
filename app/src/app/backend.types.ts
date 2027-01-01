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
  /** Copy every save that the game makes. */
  copySaves: boolean;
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
  /** Where the player got an imported mod: its page on Nexus Mods, if they said so. */
  page?: string;
  /** The checksum of the imported file. Folders have none, nor do imports by an older SnowMan. */
  sha256?: string;
}

/** What importing a file would mean, before it is done. */
export interface ImportInspection {
  name: string;
  /** Why the page cannot be used. */
  pageError: string;
  /** The keys of the imported mods with the same name. */
  sameName: string[];
  /** The keys of the imported mods from the same page. */
  samePage: string[];
}

/** A mod of a shared profile that another player imported from a file. */
export interface FileByHand {
  /** What it is called there. */
  name: string;
  /** Its page on Nexus Mods. Without one, only the other player has the file. */
  page: string;
  /** Without one, it is only recognised by its page, and without that not at all. */
  hasChecksum: boolean;
  /** The names of the mods here that come from the same page. */
  here: string[];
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

/** Rust also keeps in it where it was shared and when it was changed, which the UI has no use for. */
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
}

/** Whether Steam has an update of the game waiting, or is installing one. */
export type GameUpdate = 'none' | 'waiting' | 'running';

/** The player's choice about crash reports. */
export interface CrashReportState {
  isOn: boolean;
  /** On, and this run may send: the notice was on screen in an earlier one. */
  isSending: boolean;
  isNoticeDue: boolean;
}

/** An error in the window that nobody has caught, without its text. */
export interface UiErrorReport {
  name: string;
  /** Angular's number for it. */
  code: number | null;
  /** Only the calls. */
  stack: string;
  /** The ids of the source maps, by the name of the script. */
  debugIds: Record<string, string>;
}

/** The player's choice about usage data. Texts are empty if there is no such id. */
export interface UsageData {
  isOn: boolean;
  /** It is on, and the notice was on screen in an earlier run, so this run may send. */
  isSending: boolean;
  /** The current notice waits for an answer. */
  isNoticeDue: boolean;
  /** Made right before the first request, so it exists only if something may have been sent. */
  id: string;
  /** The id that switching off has deleted. Kept until SnowMan is closed or it is switched on. */
  formerId: string;
}

/** Why the ReShade add-ons that are switched on will do nothing. */
export interface ReshadeProblem {
  /** `normalBuild`: it is there, but the build of it that loads no add-ons. */
  kind: 'missing' | 'normalBuild';
  /** The names of the mods that need it. */
  mods: readonly string[];
}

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
  reshadeProblem: ReshadeProblem | null;
  gameUpdate: GameUpdate;
  /** The last session could not put the game's files back; `restore_game` tries again. */
  needsRestore: boolean;
  /** The session's game is back to normal, and only the shared Mods folder is not. */
  onlyModsFolderLeft: boolean;
  dataPath: string;
  appVersion: string;
  /** `null` if this build has nowhere to send usage data to. */
  usage: UsageData | null;
  /** `null` if this build has nowhere to send crash reports to. */
  crashReports: CrashReportState | null;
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
  /** Mods of the shared profile that only the player can get. */
  toFetch: FileByHand[];
  /** Mods that are used because they come from the same page. They can be another file. */
  toCompare: FileByHand[];
  /** Taken out of the profile, because the shared one no longer has them. */
  removed: string[];
}

/**
 * `installed`: in the same version. `byHand`: another player imported it from a file, and it is not
 * here. `samePage`: the same, but a mod from the same page is here.
 */
export type SharedModStatus = 'installed' | 'download' | 'byHand' | 'samePage';

export interface SharedModPreview {
  name: string;
  version: string;
  pinned: boolean;
  enabled: boolean;
  status: SharedModStatus;
  /** Its page on Nexus Mods, if it has one. */
  page: string;
  /** Without one, it is only recognised by its page, and without that not at all. */
  hasChecksum: boolean;
}

/** What a profile code holds, before anything is downloaded. */
export interface SharedProfilePreview {
  /** Empty in codes from older versions of SnowMan. */
  name: string;
  /** Also empty in codes from older versions. */
  sharedAt: string;
  /** The profile here that it can update. */
  known: KnownProfile | null;
  mods: SharedModPreview[];
}

/**
 * `order` is the load order, which belongs to no mod in particular. `file`: another file of a mod that
 * was imported by hand, which only the player can get.
 */
export type ModChangeKind =
  | 'added'
  | 'removed'
  | 'version'
  | 'switchedOn'
  | 'switchedOff'
  | 'options'
  | 'pinned'
  | 'unpinned'
  | 'file'
  | 'order';

/** What becoming the shared profile would change about a mod. */
export interface ModChange {
  name: string;
  kind: ModChangeKind;
  /** The version here. Empty if it has none, or the mod is not in the profile. */
  from: string;
  /** The shared version. */
  to: string;
}

/** What the player has changed, and the shared profile has not. */
export interface OwnChange {
  /** Of a mod that only the player has. Empty for the others. */
  key: string;
  name: string;
  kind: ModChangeKind;
  /** Merging keeps it. Otherwise the other player has changed the same. */
  isKept: boolean;
}

export interface KnownProfile {
  id: string;
  name: string;
  /** Otherwise it only has the same name. */
  isCertain: boolean;
  /** The shared one is from before `knownAt`. */
  isOlder: boolean;
  /** When the one that was imported last was shared, or when the profile was changed. */
  knownAt: string;
  /** `knownAt` is when the profile was changed. */
  isChangedSince: boolean;
  /** It is known what was imported last, so also what the player has changed since. */
  hasBase: boolean;
  canMerge: boolean;
  changes: ModChange[];
  ownChanges: OwnChange[];
}

/** `match`: it becomes the shared one. `merge`: the player's own changes stay where possible. */
export type UpdateWay = 'match' | 'merge';

export type CopyReason = 'change' | 'update' | 'delete';

/** An earlier copy of a profile. */
export interface ProfileCopy {
  id: string;
  name: string;
  /** Unix seconds. */
  madeAt: number;
  reason: CopyReason;
  modCount: number;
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

export type SaveDifficulty = 'normal' | 'hard' | 'newGamePlus';

/**
 * Why a copy was made. `saved`: the game saved. `found`: it was there when SnowMan started or before a
 * start of the game. `beforeGoingBack`: the slot as it was when the player went back to another one.
 * `mixed`: something wrote to the slot while it was being replaced, or the player gave up an
 * interrupted change, so it may not fit together.
 */
export type SaveReason = 'saved' | 'found' | 'beforeGoingBack' | 'mixed';

/** How the mods differ from those of the save before it. */
export interface SaveModChange {
  added: string[];
  removed: string[];
  updated: string[];
}

/** One slot at one moment. */
export interface SaveCopy {
  id: string;
  /** From 1, as the game shows them. */
  slot: number;
  /** Unix seconds. */
  madeAt: number;
  reason: SaveReason;
  /** Given by the player, which also keeps it for good. Or empty. */
  name: string;
  /** False if there was no save that can be read. Then the next fields are empty or 0. */
  isReadable: boolean;
  /** Name of the map, or its code if unknown. */
  map: string;
  rank: number;
  money: number;
  difficulty: SaveDifficulty;
  /** Compared with the save before it. Null if there is none in this career. */
  moneyChange: number | null;
  /** In metres. */
  distanceChange: number | null;
  /** The game's folder holds exactly this. At most one per slot. */
  isInFolder: boolean;
  /** The slot no longer comes from this one, because the player went back to an earlier one. */
  isUndone: boolean;
  /** Saves before it were not copied: SnowMan was closed, copying was off, or it did not work. */
  isAfterGap: boolean;
  /** The first of another career in this slot. */
  isNewGame: boolean;
  /** Null if nothing changed, or if that is unknown. */
  modChange: SaveModChange | null;
  /** Whether SnowMan knows with which mods this was played. */
  areModsKnown: boolean;
  /** Mods that this save was played with and that are off now. Their trucks can disappear. */
  modsOffNow: string[];
  /** Mods that are on now and were not there, or in another version, when this was saved. */
  modsNewNow: string[];
}

export interface SaveSlot {
  slot: number;
  /** The game has a save in it now. */
  isInUse: boolean;
  difficulty: SaveDifficulty;
}

/** An account's saves with one store. */
export interface SaveFolder {
  id: string;
  /** The installation's name for lists, for example "Steam". */
  name: string;
  /** For sentences: "the Steam game". */
  phrase: string;
}

export interface SaveList {
  /** Those of all installations. Empty until a game has made its first save. */
  folders: SaveFolder[];
  /** The one that the rest is about. Empty if there is none. */
  folderId: string;
  /** The game of this folder runs. */
  isRunning: boolean;
  /** Why something is not copied, or empty. For example a full drive or a damaged slot. */
  problem: string;
  /** Slots in use or with copies, in order. */
  slots: SaveSlot[];
  /** The slot played last. 0 if there is none. */
  lastSlot: number;
  /** Of all slots, newest first. */
  copies: SaveCopy[];
  /** Unix seconds; 0 if there is none. */
  lastCopyAt: number;
}

/**
 * `waitingForGame`: until it is closed. `waitingForStore`: 30 seconds more, for the cloud.
 * `recovering`: SnowMan was interrupted and undoes what it had begun. Only this can be given up.
 */
export type GoingBackPhase = 'waitingForGame' | 'waitingForStore' | 'working' | 'recovering';

/** A copy that SnowMan goes back to as soon as it can. */
export interface GoingBack {
  phase: GoingBackPhase;
  copyId: string;
  slot: number;
  /** Unix seconds. */
  madeAt: number;
  map: string;
  /** What is happening, in a sentence. */
  message: string;
  canCancel: boolean;
}

/** How going back ended. Stays until it is dismissed or the game is started. */
export interface SaveNotice {
  isError: boolean;
  message: string;
  /** The save that was put back belongs to the installation that is active now. */
  canStart: boolean;
}

/** What every page shows about the saves. */
export interface SavesStatus {
  /** Grows with every status, as events and results can arrive out of order. */
  revision: number;
  goingBack: GoingBack | null;
  notice: SaveNotice | null;
}

/** A small file in the folder of a game from Epic, which starts SnowMan together with that game. */
export interface EpicStarter {
  installationId: string;
  /** As in `Installation`. */
  name: string;
  isOn: boolean;
  /** Why the switch cannot be used, for the player. Empty if it can. */
  problem: string;
}

/** Ways to have SnowMan copy saves also when the player starts the game elsewhere. */
export interface AutoStart {
  /** The line for Steam's launch options. Empty if no installation is from Steam. */
  steamLaunchOption: string;
  isStartedWithWindows: boolean;
  /** One for each installation from Epic. */
  epicStarters: EpicStarter[];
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
  /** `drop`: the keys of own mods that a merge should not keep. */
  update_profile: [{ code: string; id: string; way: UpdateWay; drop: string[] }, ImportResult];
  /** Newest first. */
  list_profile_copies: [void, ProfileCopy[]];
  /** Makes a new profile from an earlier copy. */
  restore_profile: [{ copy: string; name: string }, ImportResult];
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
  /** `replaces` is the key of the imported mod whose place the file takes. `page` can be empty. */
  import_local: [{ path: string; replaces: string | null; page: string }, AppState];
  /** Imports nothing. */
  inspect_import: [{ path: string; page: string }, ImportInspection];
  /** An empty page removes it. Only imported mods can have one. */
  set_mod_page: [{ key: string; page: string }, AppState];
  import_game_mods: [void, ImportResult];
  search_catalog: [{ query: CatalogQuery }, CatalogPage];
  catalog_status: [void, CatalogStatus];
  sync_catalog: [void, CatalogStatus];
  mod_details: [{ modioId: number }, ModDetails];
  set_api_key: [{ apiKey: string }, AppState];
  request_email_code: [{ email: string }, null];
  exchange_email_code: [{ email: string; code: string }, AppState];
  sign_out: [void, AppState];
  /** The notice is on the screen, so the next run may send. */
  usage_notice_shown: [void, null];
  /**
   * Also the answer to the notice. It rejects if the choice cannot be saved: switching on then
   * changes nothing, but switching off still counts until SnowMan is closed.
   */
  set_usage_data: [{ enabled: boolean }, AppState];
  /** As `set_usage_data`. */
  set_crash_reports: [{ enabled: boolean }, AppState];
  /** Sends it, if the player allows that. */
  report_ui_error: [{ error: UiErrorReport }, null];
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
  /** Without an id, or with one that is gone, that of the active installation. */
  list_saves: [{ folderId: string | null }, SaveList];
  saves_status: [void, SavesStatus];
  /** Copies the slot as it is now, if that is not stored yet. Returns the id of that copy. */
  copy_last_save: [{ folderId: string; slot: number }, string];
  /** Goes back at once, or as soon as the game has closed. */
  go_back_to_save: [{ id: string }, SavesStatus];
  cancel_going_back: [void, SavesStatus];
  /** Leaves a slot as it is whose change was interrupted. It may hold parts of two saves then. */
  give_up_going_back: [void, null];
  /** With an empty name, SnowMan may clean the copy up again when its time comes. */
  name_save_copy: [{ id: string; name: string }, null];
  delete_save_copy: [{ id: string }, null];
  dismiss_save_notice: [void, SavesStatus];
  auto_start: [void, AutoStart];
  start_with_windows: [{ enabled: boolean }, AutoStart];
  /** Only for installations from Epic. */
  start_with_game: [{ installationId: string; isWanted: boolean }, AutoStart];
}

/** Events the backend emits. */
export interface BackendEvents {
  'state-changed': AppState;
  progress: TaskProgress;
  /** Ask for it with `take_opened_profile`. */
  'profile-opened': null;
  /** The list of saves or the status has changed. Ask for the list again with `list_saves`. */
  'saves-changed': SavesStatus;
}
