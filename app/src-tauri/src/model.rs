//! Types shared with the UI. Keep in step with `src/app/backend.types.ts`.

use crate::analyse::InstallPlan;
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
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMod {
    pub key: String,
    pub name: String,
    pub summary: String,
    pub author: String,
    /// 0 for mods imported from disk.
    pub modio_id: i64,
    pub file_id: i64,
    pub version: String,
    pub thumbnail_url: String,
    pub profile_url: String,
    pub tags: Vec<String>,
    pub installed_at: String,
    pub size_bytes: u64,
    pub plan: InstallPlan,
    #[serde(default)]
    pub update_available: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMod {
    pub key: String,
    pub enabled: bool,
    pub selected: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub created_at: String,
    /// Load order: later mods win.
    pub mods: Vec<ProfileMod>,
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
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub phase: SessionPhase,
    pub modded: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountState {
    pub signed_in: bool,
    pub email: String,
    pub has_api_key: bool,
    pub has_built_in_key: bool,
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

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    /// Grows with every snapshot. Events and command results can arrive out of order.
    pub revision: u64,
    pub settings: Settings,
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
    pub needs_restore: bool,
    pub data_path: String,
    pub app_version: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SharedModStatus {
    Installed,
    /// Installed in another version, which importing replaces in every profile.
    OtherVersion,
    Download,
    /// Comes from the other player's computer, so it cannot be downloaded.
    Unavailable,
}

#[derive(Clone, Debug, Serialize)]
pub struct SharedModPreview {
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub status: SharedModStatus,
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

/// What a shared profile holds, before anything is downloaded.
#[derive(Clone, Debug, Serialize)]
pub struct SharedProfilePreview {
    pub name: String,
    pub mods: Vec<SharedModPreview>,
}
