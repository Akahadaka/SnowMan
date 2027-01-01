//! Types shared with the UI. Keep in step with `src/app/backend.types.ts`.

use crate::analyse::InstallPlan;
use crate::library::SharedMod;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StoreId {
    #[default]
    Steam,
    Epic,
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchMode {
    #[default]
    Store,
    Direct,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub install_path: String,
    pub store: StoreId,
    pub mods_path: String,
    pub profile_config_path: String,
    pub launch_mode: LaunchMode,
    pub smart_merge: bool,
    pub backup_saves: bool,
    /// Copy every save that the game makes.
    pub copy_saves: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            install_path: String::new(),
            store: StoreId::Steam,
            mods_path: String::new(),
            profile_config_path: String::new(),
            launch_mode: LaunchMode::Store,
            smart_merge: true,
            backup_saves: true,
            copy_saves: true,
        }
    }
}

/// One copy of the game on this computer, as the UI sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installation {
    pub id: String,
    pub store: StoreId,
    pub install_path: String,
    /// For lists: "Steam", "Epic" or "Other", with the folder where that alone does not tell which.
    pub name: String,
    /// For sentences: "the Steam game", or "the game in D:\\Folder" if it is from no store.
    pub phrase: String,
    /// The game is there now.
    pub is_found: bool,
    /// SnowMan found it by itself, so its store is known and it stays listed while it is there.
    pub is_detected: bool,
}

fn is_zero(number: &i64) -> bool {
    *number == 0
}

/// One installed version of a mod. Profiles can use different versions, so a key can occur twice.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMod {
    /// Names the mod. Together with `file_id` it names the version.
    pub key: String,
    pub name: String,
    pub summary: String,
    pub author: String,
    /// 0 for mods imported from disk.
    pub modio_id: i64,
    pub file_id: i64,
    /// Names the folder in the game's Mods folder of a mod that has no number from mod.io. 0 if it has.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub local_id: i64,
    /// Its folder below `mods`. Empty in a library from before there were versions.
    #[serde(default)]
    pub folder: String,
    /// What the author calls this version. Can be empty, and two can have the same.
    pub version: String,
    pub thumbnail_url: String,
    pub profile_url: String,
    pub tags: Vec<String>,
    pub installed_at: String,
    pub size_bytes: u64,
    pub plan: InstallPlan,
    #[serde(default)]
    pub update_available: bool,
    /// Where the player got an imported mod: its page on Nexus Mods, if they said so. Not the same as
    /// `profile_url`, which the game gets to see.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
    /// The checksum of the file that was imported. Folders have none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMod {
    pub key: String,
    /// The version that this profile uses.
    #[serde(default)]
    pub file_id: i64,
    /// Updates leave a pinned mod at its version.
    #[serde(default)]
    pub pinned: bool,
    pub enabled: bool,
    pub selected: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub created_at: String,
    /// The id under which it is shared, if it came from another player. See [`Profile::share_id`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub share_id: String,
    /// When its mods were last changed. Empty if that is not known.
    #[serde(default)]
    pub changed_at: String,
    /// What it was when it came from another player. Left out of the copy sent to the UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub received: Option<Received>,
    /// The ones before that, the newest last. Friends can still have them. Also left out for the UI.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub received_before: Vec<Received>,
    /// What was shared from here, the newest last. A profile that comes back is compared with it, and
    /// one's own file is recognised. Only the newest have their mods. Also left out for the UI.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sent: Vec<Received>,
    /// Load order: later mods win.
    pub mods: Vec<ProfileMod>,
}

impl Profile {
    /// When everything was shared that went into this profile, or came out of it. The newest first.
    pub fn history(&self) -> Vec<String> {
        let received = self
            .received
            .iter()
            .flat_map(|r| r.history.iter().chain([&r.at]));
        let all = received.chain(self.sent.iter().map(|s| &s.at));
        tidy_history(all.cloned().collect())
    }

    /// The id under which it is shared. A profile that was made here is shared under its own.
    pub fn share_id(&self) -> &str {
        if self.share_id.is_empty() {
            &self.id
        } else {
            &self.share_id
        }
    }
}

/// The newest first, each once, and not without end.
pub fn tidy_history(mut history: Vec<String>) -> Vec<String> {
    history.retain(|at| !at.is_empty());
    history.sort_unstable_by(|a, b| b.cmp(a));
    history.dedup();
    history.truncate(MAX_HISTORY);
    history
}

const MAX_HISTORY: usize = 20;

/// A shared profile as it was when it was imported last, or shared from here. It tells the player's
/// changes from those of the other player.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Received {
    /// When it was shared. Empty if that is not known.
    pub at: String,
    /// See [`Profile::history`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<String>,
    pub mods: Vec<ReceivedMod>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReceivedMod {
    pub shared: SharedMod,
    /// What the profile here got for it, which can differ. None if it could not be had.
    pub entry: Option<ProfileMod>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionPhase {
    #[default]
    Idle,
    Deploying,
    Starting,
    Running,
    Restoring,
    /// The session's game is restored. The shared Mods folder waits for the other game to close.
    Waiting,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub phase: SessionPhase,
    pub modded: bool,
    pub message: String,
    /// Name of the installation that the session belongs to, or of the active one.
    pub game: String,
    /// What sentences call it: "the Steam game", or "the game" if there is none.
    pub phrase: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountState {
    pub signed_in: bool,
    pub email: String,
    pub has_api_key: bool,
}

/// Whether the store is about to replace game files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GameUpdate {
    #[default]
    None,
    /// It will be installed before the game starts the next time.
    Waiting,
    Running,
}

/// Why the ReShade add-ons that are switched on will do nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReshadeProblemKind {
    Missing,
    /// It is there, but the build of it that loads no add-ons.
    NormalBuild,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReshadeProblem {
    pub kind: ReshadeProblemKind,
    /// The names of the mods that need it.
    pub mods: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    /// Grows with every snapshot. Events and command results can arrive out of order.
    pub revision: u64,
    /// The values of the active installation, and those that belong to all of them.
    pub settings: Settings,
    pub installations: Vec<Installation>,
    /// Empty until the player has chosen one of several.
    pub active_installation_id: String,
    pub profiles: Vec<Profile>,
    pub active_profile_id: String,
    pub library: Vec<LibraryMod>,
    pub session: Session,
    pub account: AccountState,
    pub game_ready: bool,
    pub game_problem: String,
    pub game_update: GameUpdate,
    /// Why mods packed as `.pak` would not load, if so.
    pub mods_path_problem: String,
    pub reshade_problem: Option<ReshadeProblem>,
    pub needs_restore: bool,
    /// The session's game is back to normal, and only the shared Mods folder is not.
    pub only_mods_folder_left: bool,
    pub data_path: String,
    pub app_version: String,
    /// `None` in a SnowMan that has no relay to send usage data to.
    pub usage: Option<UsageData>,
    /// `None` in a SnowMan that has no address to send crash reports to.
    pub crash_reports: Option<CrashReportState>,
}

/// The switch for usage data, and what the player has to know about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageData {
    pub is_on: bool,
    /// The switch is on, and this run may send: the notice was on screen in an earlier one.
    pub is_sending: bool,
    /// The player has not answered the notice yet.
    pub is_notice_due: bool,
    /// The random id that the data is sent under. Empty if there is none.
    pub id: String,
    /// The one that was deleted by switching off, for as long as this SnowMan runs.
    pub former_id: String,
}

/// The switch for crash reports, and what the player has to know about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReportState {
    pub is_on: bool,
    /// The switch is on, and this run may send: the notice was on screen in an earlier one.
    pub is_sending: bool,
    /// The player has not answered the notice yet.
    pub is_notice_due: bool,
}

/// A game that SnowMan found by itself. Not for the UI, which gets an [`Installation`].
#[derive(Clone, Debug, PartialEq)]
pub struct DetectedGame {
    pub store: StoreId,
    pub install_path: String,
    pub mods_path: String,
    pub profile_config_path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogMod {
    pub modio_id: i64,
    pub name: String,
    pub summary: String,
    pub author: String,
    pub profile_url: String,
    pub thumbnail_url: String,
    pub file_id: i64,
    pub version: String,
    pub file_size: u64,
    pub tags: Vec<String>,
    pub date_updated: i64,
    pub downloads: i64,
    pub subscribers: i64,
    pub manual: bool,
    pub installable: bool,
    #[serde(skip)]
    pub download_url: String,
    /// Whether it needs other mods.
    #[serde(skip)]
    pub has_dependencies: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CatalogSort {
    #[default]
    Downloads,
    Updated,
    Subscribers,
    Name,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogQuery {
    pub text: String,
    pub tags: Vec<String>,
    pub sort: CatalogSort,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct CatalogPage {
    pub items: Vec<CatalogMod>,
    pub total: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TagCount {
    pub name: String,
    pub count: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogStatus {
    pub count: u32,
    pub synced_at: i64,
    pub tags: Vec<TagCount>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub modio_id: i64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDetails {
    pub modio_id: i64,
    pub description: String,
    pub images: Vec<String>,
    pub dependencies: Vec<Dependency>,
}

/// A version of a mod to choose from.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModVersion {
    pub file_id: i64,
    pub version: String,
    /// Plain text.
    pub changelog: String,
    /// Unix seconds; 0 when unknown.
    pub date_added: i64,
    pub file_size: u64,
    /// The one that updates lead to.
    pub is_newest: bool,
    /// On this computer, so that nothing has to be downloaded.
    pub is_installed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ModVersions {
    /// Newest first.
    pub versions: Vec<ModVersion>,
    /// Why the list is not complete, if so.
    pub problem: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FileConflict {
    pub target: String,
    pub mods: Vec<String>,
    pub merged: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DeployPreview {
    pub files: usize,
    pub paks: Vec<String>,
    pub conflicts: Vec<FileConflict>,
    /// Problems between mods that SnowMan has solved.
    pub notes: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskPhase {
    Downloading,
    Extracting,
    Analysing,
    Syncing,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct TaskProgress {
    pub key: String,
    pub label: String,
    pub phase: TaskPhase,
    pub received: u64,
    pub total: u64,
    pub error: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportFailure {
    pub name: String,
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub installed: Vec<String>,
    /// Installed, but switched off: they can do harm or cannot be installed automatically.
    pub left_off: Vec<String>,
    pub failed: Vec<ImportFailure>,
    /// What differs from the profile that was shared.
    pub notes: Vec<String>,
    /// Mods of the shared profile that only the player can get.
    pub to_fetch: Vec<FileByHand>,
    /// Mods that are used because they come from the same page. They can be another file.
    pub to_compare: Vec<FileByHand>,
    /// Taken out of the profile, because the shared one no longer has them.
    pub removed: Vec<String>,
}

/// An imported mod of another player.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileByHand {
    /// What it is called there.
    pub name: String,
    /// Its page on Nexus Mods. Without one, only the other player has the file.
    pub page: String,
    /// Without one, it is only recognised by its page, and without that not at all.
    pub has_checksum: bool,
    /// The names of the mods here that come from the same page.
    pub here: Vec<String>,
}

/// What importing a file would mean, before it is done.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportInspection {
    pub name: String,
    pub page_error: String,
    /// The keys of the imported mods with the same name.
    pub same_name: Vec<String>,
    /// The keys of the imported mods from the same page.
    pub same_page: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SharedModStatus {
    /// In the same version.
    Installed,
    Download,
    /// Another player imported it, and it is not here.
    ByHand,
    /// The same, but there is a mod here from the same page.
    SamePage,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedModPreview {
    pub name: String,
    pub version: String,
    pub pinned: bool,
    pub enabled: bool,
    pub status: SharedModStatus,
    /// Its page on Nexus Mods, if it has one.
    pub page: String,
    /// Without one, it is only recognised by its page, and without that not at all.
    pub has_checksum: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LogSource {
    Snowman,
    Mod,
    Game,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogFile {
    /// Its full path. The UI hands it back to read the log.
    pub id: String,
    pub name: String,
    pub source: LogSource,
    /// Names of the mods it belongs to. Empty if that is not certain.
    pub mods: Vec<String>,
    pub size: u64,
    /// Unix seconds.
    pub modified: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogText {
    pub text: String,
    /// The log is so long that its beginning was left out.
    pub is_truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModChangeKind {
    Added,
    Removed,
    Version,
    SwitchedOn,
    SwitchedOff,
    Options,
    Pinned,
    Unpinned,
    /// Another file of a mod that was imported by hand, which only the player can get.
    File,
    /// Of the load order. It belongs to no mod in particular.
    Order,
}

/// What becoming the shared profile would change about a mod.
#[derive(Clone, Debug, Serialize)]
pub struct ModChange {
    pub name: String,
    pub kind: ModChangeKind,
    /// The version here. Empty if it has none, or the mod is not in the profile.
    pub from: String,
    /// The shared version.
    pub to: String,
}

impl ModChange {
    pub fn order() -> Self {
        Self {
            name: String::new(),
            kind: ModChangeKind::Order,
            from: String::new(),
            to: String::new(),
        }
    }
}

/// What the player has changed, and the shared profile has not.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnChange {
    /// Of a mod that only the player has. Empty for the others.
    pub key: String,
    pub name: String,
    pub kind: ModChangeKind,
    /// Merging keeps it. Otherwise the other player has changed the same.
    pub is_kept: bool,
}

/// The profile here that a shared one can update.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownProfile {
    pub id: String,
    pub name: String,
    /// Otherwise it only has the same name.
    pub is_certain: bool,
    /// The shared one is from before `known_at`.
    pub is_older: bool,
    /// When the one that was imported last was shared, or when the profile was changed.
    pub known_at: String,
    /// `known_at` is when the profile was changed.
    pub is_changed_since: bool,
    /// It is known what was imported last, so also what the player has changed since.
    pub has_base: bool,
    pub can_merge: bool,
    pub changes: Vec<ModChange>,
    pub own_changes: Vec<OwnChange>,
}

/// How to update a profile from a shared one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateWay {
    /// It becomes the shared one.
    Match,
    /// The player's changes stay where the other player has not changed the same.
    Merge,
}

/// Why a profile was copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CopyReason {
    Change,
    Update,
    Delete,
}

/// An earlier copy of a profile, as the UI lists it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileCopy {
    pub id: String,
    pub name: String,
    /// Unix seconds.
    pub made_at: i64,
    pub reason: CopyReason,
    pub mod_count: usize,
}

/// What a shared profile holds, before anything is downloaded.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedProfilePreview {
    pub name: String,
    /// Empty in codes from before.
    pub shared_at: String,
    /// The profile here that it can update.
    pub known: Option<KnownProfile>,
    pub mods: Vec<SharedModPreview>,
}

// ----- saves

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveDifficulty {
    #[default]
    Normal,
    Hard,
    NewGamePlus,
}

/// Why a copy of a save was made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveReason {
    /// The game saved.
    #[default]
    Saved,
    /// It was there when SnowMan started, or before a start of the game.
    Found,
    /// The slot as it was when the player went back to another copy.
    BeforeGoingBack,
    /// Something wrote to the slot while it was being replaced, or the player gave up an interrupted change.
    Mixed,
}

/// How the mods differ from those of the save before it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SaveModChange {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub updated: Vec<String>,
}

/// One slot at one moment, as the UI sees it. `backend.types.ts` explains the fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveCopy {
    pub id: String,
    /// From 1, as the game shows them.
    pub slot: u8,
    pub made_at: i64,
    pub reason: SaveReason,
    pub name: String,
    pub is_readable: bool,
    pub map: String,
    pub rank: i64,
    pub money: i64,
    pub difficulty: SaveDifficulty,
    pub money_change: Option<i64>,
    pub distance_change: Option<i64>,
    pub is_in_folder: bool,
    pub is_undone: bool,
    pub is_after_gap: bool,
    pub is_new_game: bool,
    pub mod_change: Option<SaveModChange>,
    pub are_mods_known: bool,
    pub mods_off_now: Vec<String>,
    pub mods_new_now: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSlot {
    pub slot: u8,
    pub is_in_use: bool,
    pub difficulty: SaveDifficulty,
}

/// An account's saves with one store.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SaveFolder {
    pub id: String,
    pub name: String,
    pub phrase: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveList {
    pub folders: Vec<SaveFolder>,
    pub folder_id: String,
    pub is_running: bool,
    pub problem: String,
    pub slots: Vec<SaveSlot>,
    pub last_slot: u8,
    /// Newest first.
    pub copies: Vec<SaveCopy>,
    pub last_copy_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GoingBackPhase {
    WaitingForGame,
    /// The game has closed, and the store may still be uploading its files.
    WaitingForStore,
    Working,
    /// Undoes one that was interrupted.
    Recovering,
}

/// A copy that SnowMan goes back to as soon as it can.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoingBack {
    pub phase: GoingBackPhase,
    pub copy_id: String,
    pub slot: u8,
    pub made_at: i64,
    pub map: String,
    pub message: String,
    pub can_cancel: bool,
}

/// How going back ended.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveNotice {
    pub is_error: bool,
    pub message: String,
    /// The save belongs to the installation that is active now.
    pub can_start: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavesStatus {
    /// Grows with every status.
    pub revision: u64,
    pub going_back: Option<GoingBack>,
    pub notice: Option<SaveNotice>,
}

/// A small file in the folder of a game from Epic, which starts SnowMan together with that game.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpicStarter {
    pub installation_id: String,
    /// As in [`Installation`].
    pub name: String,
    pub is_on: bool,
    /// Why the switch cannot be used, for the player. Empty if it can. A game that has to be closed first
    /// is not named here, as that does not last: changing the switch then fails with it.
    pub problem: String,
}

/// Ways to have SnowMan copy saves also when the player starts the game elsewhere.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoStart {
    pub steam_launch_option: String,
    pub is_started_with_windows: bool,
    /// One for each installation from Epic.
    pub epic_starters: Vec<EpicStarter>,
}
