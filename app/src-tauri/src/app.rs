//! Ties the parts together. Knows nothing about windows or Tauri, so it can be tested on its own.

use crate::analyse::{
    is_add_on, ComponentKind, InstallPlan, PlanFile, Strategy, Target, GAME_EDITS,
};
use crate::archive;
use crate::catalog::Catalog;
use crate::deploy::{self, DeployMod, InUse, JournalGame, Places, Prepared};
use crate::error::{Context, Result};
use crate::game::{self, Computer, GameFolders};
use crate::game_index::{self, GameIndex};
use crate::game_starter;
use crate::installations::{
    find_profile_file, is_inside, is_store_shared, name_of, phrase_of, store_name,
    SavedInstallation,
};
use crate::library::{read_profile_code, version_folder, Library, Reach, SharedMod, SharedOutcome};
use crate::logs::{self, LogPlaces, ModFiles};
use crate::model::{
    AccountState, AppState, CatalogMod, DeployPreview, DetectedGame, EpicStarter, FileByHand,
    GameUpdate, ImportFailure, ImportInspection, ImportResult, Installation, LaunchMode,
    LibraryMod, LogFile, LogText, ModDetails, ModVersion, ModVersions, Profile, ReshadeProblem,
    ReshadeProblemKind, SavesStatus, Session, SessionPhase, Settings, SharedModPreview,
    SharedModStatus, SharedProfilePreview, StoreId, TaskPhase, TaskProgress,
};
use crate::modio::{self, Credentials};
use crate::nexus_page;
use crate::reshade::{self, Build};
use crate::secrets::{self, Secret};
use crate::shared_imports::{describe_file, find_matches, Match};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

#[path = "save_watch.rs"]
mod save_watch;
use save_watch::Saves;

const SAVE_BACKUPS_KEPT: usize = 10;
const MAX_LOG: u64 = 1 << 20;
const MAX_PROFILE_FILE: u64 = 1 << 20;
/// How often to look whether the game or an update of it runs.
const POLL: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 2000 });
/// Pause between attempts to restore files that something still holds.
const RETRY: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 1000 });
const GAME_IS_UPDATED: &str = "Steam is updating SnowRunner, which replaces the modded files, so the mods were taken out first. Let Steam finish, then press Start modded again. If Steam starts the game by itself, close it: it runs without your mods.";

const EPIC_CLOUD: &str = "If Epic reports a cloud sync conflict, choose “Use local saves”, unless you have played on another PC since.";

/// What [`App::watch_game_version`] has seen: the folder of the paks, and their sizes and dates.
type Seen = Option<(PathBuf, String)>;

#[derive(Default)]
pub struct GameWatch {
    seen: Seen,
    /// The version that the plans were last renewed for.
    renewed: Seen,
}

/// The installation that a session belongs to, from its beginning to its end.
#[derive(Clone, Debug, Default)]
pub struct SessionGame {
    /// Tells one session from the next.
    number: u64,
    pub settings: Settings,
    name: String,
    /// "the Steam game".
    phrase: String,
    /// What the player has to know until the game has started.
    advice: String,
}

impl SessionGame {
    /// For the beginning of a sentence.
    fn capital(&self) -> String {
        capitalise(&self.phrase)
    }

    fn is_back_to_normal(&self) -> String {
        format!("The files of {} are back to normal.", self.phrase)
    }

    /// Without a store that is known, any other copy can belong to the same one.
    fn is_surely_of_another_store(&self, other: StoreId) -> bool {
        let own = self.settings.store;
        ![own, other].contains(&StoreId::Other) && own != other
    }
}

/// The session as the UI sees it, and what it is about.
#[derive(Default)]
struct Current {
    session: Session,
    game: Option<SessionGame>,
    /// A failed start left it to be followed, which nobody does yet.
    is_unfollowed: bool,
}

/// The SnowRunners that run, seen from a session.
struct Running {
    /// One of them is the session's own, or cannot be told from it.
    is_own: bool,
    /// One of them certainly is.
    is_certain: bool,
    /// What messages call them, each once.
    names: Vec<String>,
    /// The same without the session's own.
    others: Vec<String>,
    in_use: InUse,
}

impl Running {
    fn is_none(&self) -> bool {
        self.names.is_empty()
    }
}

/// How far a session could be undone.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Undone {
    Fully,
    /// Except for what another game that runs uses too.
    ButShared,
    /// Not at all, because the session's own game runs.
    Nothing,
}

pub enum Event {
    State(Box<AppState>),
    Progress(TaskProgress),
    /// A profile file was opened from Explorer. The UI fetches it when it is ready.
    ProfileOpened,
    /// The list of saves has changed, or what SnowMan is doing with them.
    Saves(SavesStatus),
}

type Emit = Box<dyn Fn(Event) + Send + Sync>;

pub struct App {
    pub data: PathBuf,
    documents: PathBuf,
    secret_service: String,
    library: Mutex<Library>,
    credentials: Mutex<Credentials>,
    computer: Computer,
    current: Mutex<Current>,
    /// Number of the last session.
    last_session: AtomicU64,
    /// Held by the one thread that waits for the other game.
    waiter: Mutex<()>,
    /// Games were found while a session kept the list from being corrected.
    is_correction_due: AtomicBool,
    /// A plan was made or kept without knowing all of the game.
    is_look_due: AtomicBool,
    pub catalog: Catalog,
    /// Keys being installed right now.
    busy: Mutex<HashSet<String>>,
    /// Mods that a new plan switched off, which the user has not been told about yet.
    switched_off: Mutex<Vec<String>>,
    /// Held while mod files or the game's files are changed.
    files: Mutex<()>,
    /// Number of the last state snapshot. Held while one is taken.
    revision: Mutex<u64>,
    /// A profile file that the UI has not asked for yet.
    opened_profile: Mutex<Option<PathBuf>>,
    saves: Saves,
    emit: Emit,
}

/// The full plan with its file lists, kept beside the mod's files.
#[derive(Serialize, Deserialize)]
struct SavedPlan {
    /// Identifies the game version the plan was made for, or is [`INCOMPLETE`].
    game: String,
    plan: InstallPlan,
}

/// Stands for the game version in a plan that was made while a pak could not be opened. It equals no
/// version, so the mod is analysed again as soon as all can be.
const INCOMPLETE: &str = "incomplete";

impl SavedPlan {
    fn is_complete(&self) -> bool {
        self.game != INCOMPLETE
    }

    /// Whether every file is there that the plan mentions.
    fn has_files(&self, files: &Path) -> bool {
        let mut wanted = self.plan.components.iter().flat_map(|c| &c.files);
        wanted.all(|file| files.join(&file.source).is_file())
    }

    fn save(&self, folder: &Path) -> Result<()> {
        let bytes = serde_json::to_vec(self).context(|| "Cannot save the mod's plan")?;
        deploy::write_atomic(&folder.join("plan.json"), &bytes)
    }
}

/// Why a mod is not replaced on the strength of an incomplete look at the game.
const CANNOT_TELL: &str = "Some files of the game cannot be opened at the moment, so SnowMan cannot tell whether this version fits the game. The mod stays as it is. Try again later.";

/// What the player has decided about a mod in one profile.
struct Choice {
    profile: String,
    is_enabled: bool,
    /// The optional parts that were there to choose from. Empty if the player left them alone.
    options: Vec<String>,
}

impl Choice {
    /// The choices in every profile that has the mod.
    fn all(library: &Library, key: &str) -> Vec<Self> {
        let read = |profile: &Profile| {
            let entry = profile.mods.iter().find(|m| m.key == key)?;
            let item = library.find(key, entry.file_id)?;
            let options = entry.selected.iter().flat_map(|_| option_ids(&item.plan));
            Some(Self {
                profile: profile.id.clone(),
                is_enabled: entry.enabled,
                options: options.map(String::from).collect(),
            })
        };
        library.profiles.iter().filter_map(read).collect()
    }

    /// Whether the mod is still on, and still has every part that the player decided about.
    fn is_kept(&self, library: &Library, key: &str) -> bool {
        let now = library.used_by(&self.profile, key);
        let has = |id: &String| now.is_some_and(|m| option_ids(&m.plan).any(|o| o == id));
        (!self.is_enabled || library.is_enabled(&self.profile, key)) && self.options.iter().all(has)
    }
}

fn option_ids(plan: &InstallPlan) -> impl Iterator<Item = &str> {
    let options = plan.components.iter();
    options
        .filter(|c| c.kind != ComponentKind::Base)
        .map(|c| c.id.as_str())
}

/// What is known about a mod before its files are.
struct Origin {
    key: String,
    name: String,
    summary: String,
    author: String,
    modio_id: i64,
    file_id: i64,
    version: String,
    thumbnail_url: String,
    profile_url: String,
    tags: Vec<String>,
    /// Page on Nexus Mods and checksum, for mods from this computer.
    page: String,
    sha256: String,
    /// The record mod.io returned, if any.
    record: Option<Value>,
}

impl From<CatalogMod> for Origin {
    fn from(m: CatalogMod) -> Self {
        Self {
            key: modio_key(m.modio_id),
            name: m.name,
            summary: m.summary,
            author: m.author,
            modio_id: m.modio_id,
            file_id: m.file_id,
            version: m.version,
            thumbnail_url: m.thumbnail_url,
            profile_url: m.profile_url,
            tags: m.tags,
            page: String::new(),
            sha256: String::new(),
            record: None,
        }
    }
}

fn modio_key(id: i64) -> String {
    format!("modio-{id}")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic in one command must not take the whole app down with it.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Frees a mod's key when its installation ends, however it ends.
struct Busy<'a>(&'a App, String);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        lock(&self.0.busy).remove(&self.1);
    }
}

impl App {
    pub fn new(
        data: PathBuf,
        documents: PathBuf,
        secret_service: String,
        computer: Computer,
        emit: Emit,
    ) -> Result<Self> {
        fs::create_dir_all(data.join("mods")).context(|| "Cannot create SnowMan's data folder")?;
        let catalog = Catalog::open(&data)?;
        let app = Self {
            library: Mutex::new(Library::load(&data)?),
            credentials: Mutex::new(secrets::load(&secret_service)),
            computer,
            current: Mutex::default(),
            last_session: AtomicU64::default(),
            waiter: Mutex::default(),
            is_correction_due: AtomicBool::default(),
            is_look_due: AtomicBool::default(),
            busy: Mutex::default(),
            switched_off: Mutex::default(),
            files: Mutex::default(),
            revision: Mutex::default(),
            opened_profile: Mutex::default(),
            saves: Saves::open(&data),
            data,
            documents,
            secret_service,
            catalog,
            emit,
        };
        app.log("SnowMan started");
        app.remove_leftovers();
        if let Err(error) = app.find_games() {
            app.log(&error);
        }
        Ok(app)
    }

    /// Folders of installations that were interrupted.
    fn remove_leftovers(&self) {
        for entry in fs::read_dir(self.data.join("mods"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.file_name().to_string_lossy().starts_with('.') {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    /// Looks for games on this computer and brings the list up to date.
    fn find_games(&self) -> Result<()> {
        let found = (self.computer.detect)(&self.documents);
        let _files = lock(&self.files);
        // What is known about the game of an open session stays as it is.
        let may_change = self.require_idle().is_ok();
        self.is_correction_due.store(!may_change, Ordering::Relaxed);
        let mut library = lock(&self.library);
        let mut next = library.clone();
        next.merge_found(&found, may_change);
        let is_same = next.installations == library.installations
            && next.active_installation == library.active_installation
            && next.settings == library.settings;
        if is_same {
            return Ok(());
        }
        for item in &next.installations {
            if library.installation(&item.id).is_none() {
                self.log(&format!("Found {:?} in {}", item.store, item.install_path));
            }
        }
        // Even if it cannot be saved: the next start finds the same again.
        *library = next;
        library.save(&self.data)
    }

    /// Corrects the installations if a session has kept that from being done, and has ended.
    fn correct_installations(&self) {
        if !self.is_correction_due.load(Ordering::Relaxed) || self.require_idle().is_err() {
            return;
        }
        if let Err(error) = self.detect_games() {
            self.log(&error);
        }
    }

    pub fn log(&self, line: &str) {
        let path = self.data.join("snowman.log");
        if path.metadata().is_ok_and(|m| m.len() > MAX_LOG) {
            let _ = fs::rename(&path, self.data.join("snowman.old.log"));
        }
        let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut f| writeln!(f, "{time}  {line}"));
    }

    /// The logs of SnowMan, of mods and of the game.
    pub fn list_logs(&self) -> Vec<LogFile> {
        let library = lock(&self.library).clone();
        let folders = game::folders(&self.game_of_session().settings.install_path);
        let places = LogPlaces {
            data: self.data.clone(),
            bin: folders.ok().map(|f| f.bin),
            documents: self.documents.clone(),
        };
        // All versions of a mod count as one: any of them can have written the log.
        let mut mods: BTreeMap<&str, ModFiles> = BTreeMap::new();
        for item in &library.mods {
            let Some(files) = self.files_in_game_folder(item) else {
                continue;
            };
            let newest = library.newest(&item.key).unwrap_or(item);
            let known = mods.entry(&item.key).or_insert_with(|| ModFiles {
                name: newest.name.clone(),
                readme: String::new(),
                files: Vec::new(),
            });
            known.files.extend(files);
            known.readme.push_str(&item.plan.readme);
            known.readme.push('\n');
        }
        let mods: Vec<ModFiles> = mods.into_values().collect();
        logs::list(&places, &mods)
    }

    /// What a version of a mod puts beside the game's program. Only such mods can write logs.
    fn files_in_game_folder(&self, item: &LibraryMod) -> Option<Vec<String>> {
        let mut components = item.plan.components.iter();
        if !components.any(|c| c.strategy == Strategy::GameDir) {
            return None;
        }
        let files = read_plan(&self.mod_folder(item))?
            .plan
            .components
            .into_iter()
            .flat_map(|c| c.files)
            .filter_map(|f| match f.target {
                Target::Game { path } => Some(path),
                _ => None,
            })
            .collect();
        Some(files)
    }

    /// Only finds listed logs, so that the UI cannot ask for any other file.
    pub fn log_path(&self, id: &str) -> Result<PathBuf> {
        self.list_logs()
            .into_iter()
            .find(|log| log.id == id)
            .map(|log| PathBuf::from(log.id))
            .ok_or_else(|| "This log no longer exists.".into())
    }

    pub fn read_log(&self, id: &str) -> Result<LogText> {
        logs::read(&self.log_path(id)?)
    }

    // ----- state

    pub fn state(&self) -> AppState {
        let mut revision = lock(&self.revision);
        *revision += 1;
        let library = lock(&self.library).clone();
        let (mut session, game) = {
            let current = lock(&self.current);
            (current.session.clone(), current.game.clone())
        };
        let needs_restore = session.phase == SessionPhase::Idle && deploy::has_journal(&self.data);
        let game = game.unwrap_or_else(|| self.game_to_restore(&library));
        session.game = game.name;
        session.phrase = game.phrase;
        let credentials = lock(&self.credentials).clone();
        let problem = game::folders(&library.settings.install_path).err();
        let reshade_problem = self.reshade_problem(&library);
        let mut mods = library.mods.clone();
        for item in &mut mods {
            item.update_available = item.modio_id > 0
                && self
                    .newest_known(&library, item.modio_id)
                    .is_some_and(|newest| newest > item.file_id);
        }
        AppState {
            revision: *revision,
            game_update: game::update_state(&game.settings),
            installations: describe_installations(&library.installations),
            active_installation_id: library.active_installation,
            mods_path_problem: game::mods_path_problem(
                &library.settings.mods_path,
                &self.documents,
            ),
            reshade_problem,
            needs_restore,
            only_mods_folder_left: deploy::is_only_mods_folder_left(&self.data),
            settings: library.settings,
            profiles: library.profiles,
            active_profile_id: library.active_profile_id,
            library: mods,
            session,
            account: AccountState {
                signed_in: credentials.token.is_some(),
                email: library.email,
                has_api_key: credentials.api_key.is_some(),
                has_built_in_key: modio::built_in_key().is_some(),
            },
            game_ready: problem.is_none(),
            game_problem: problem.unwrap_or_default(),
            data_path: self.data.to_string_lossy().into_owned(),
            app_version: env!("CARGO_PKG_VERSION").into(),
        }
    }

    /// Whether ReShade will load the add-ons of the active profile's enabled mods.
    fn reshade_problem(&self, library: &Library) -> Option<ReshadeProblem> {
        let folders = game::folders(&library.settings.install_path).ok()?;
        let mut needed_by = Vec::new();
        let mut mods = Vec::new();
        for entry in library.active().mods.iter().filter(|m| m.enabled) {
            let Some(item) = library.find(&entry.key, entry.file_id) else {
                continue;
            };
            if item.plan.strategy != Strategy::GameDir {
                continue;
            }
            // The library itself holds no file lists.
            let folder = self.mod_folder(item);
            let Some(saved) = read_plan(&folder) else {
                continue;
            };
            let (files, base_files) = chosen_files(saved.plan, entry.selected.as_deref());
            if files
                .iter()
                .any(|f| matches!(&f.target, Target::Game { path } if is_add_on(path)))
            {
                needed_by.push(item.name.clone());
            }
            mods.push(DeployMod {
                folder: item.folder.clone(),
                name: item.name.clone(),
                pinned: entry.pinned,
                root: folder.join("files"),
                files,
                base_files,
                modio_id: item.modio_id,
                modio_json: Vec::new(),
            });
        }
        if needed_by.is_empty() {
            return None;
        }
        let files = deploy::files_beside_the_game(&mods, &folders.bin);
        let files = files
            .iter()
            .map(|(name, path)| (name.as_str(), path.as_path()));
        let kind = match reshade::loaded_build(files) {
            Some(Build::AddOn) => return None,
            Some(Build::Normal) => ReshadeProblemKind::NormalBuild,
            None => ReshadeProblemKind::Missing,
        };
        Some(ReshadeProblem {
            kind,
            mods: needed_by,
        })
    }

    /// The version that updates lead to: mod.io's current file when it was last seen, or else the
    /// newest one on this computer.
    fn newest_known(&self, library: &Library, id: i64) -> Option<i64> {
        self.catalog
            .get(id)
            .filter(|c| c.installable)
            .map(|c| c.file_id)
            .or_else(|| library.newest(&modio_key(id)).map(|m| m.file_id))
    }

    fn changed(&self) -> AppState {
        let state = self.state();
        (self.emit)(Event::State(Box::new(state.clone())));
        self.renew_notice();
        state
    }

    /// Changes the library, saves it and tells the UI. Nothing is kept if the change fails.
    pub fn edit(&self, change: impl FnOnce(&mut Library) -> Result<()>) -> Result<AppState> {
        {
            let mut library = lock(&self.library);
            let mut next = library.clone();
            change(&mut next)?;
            next.refresh_settings();
            next.save(&self.data)?;
            *library = next;
        }
        Ok(self.changed())
    }

    pub fn settings(&self) -> Settings {
        lock(&self.library).settings.clone()
    }

    pub fn update_settings(&self, settings: Settings) -> Result<AppState> {
        let _files = lock(&self.files);
        self.require_idle()?;
        let active = lock(&self.library).active_installation.clone();
        self.edit_installation(&active, |l| l.change_settings(settings.clone()))?;
        self.fill_in_profile_file()?;
        Ok(self.state())
    }

    // ----- installations

    /// Looks for games again.
    pub fn detect_games(&self) -> Result<AppState> {
        self.find_games()?;
        Ok(self.changed())
    }

    /// Goes to another installation. Changes no file of any game.
    pub fn select_installation(&self, id: &str) -> Result<AppState> {
        // The same lock as for starting, so that a session never gets half of each.
        let _files = lock(&self.files);
        self.require_idle()?;
        self.edit(|l| l.select_installation(id))?;
        self.fill_in_profile_file()?;
        Ok(self.state())
    }

    /// Adds a folder that the player chose and goes to it.
    pub fn add_installation(&self, install_path: &str, store: StoreId) -> Result<AppState> {
        let install_path = game::text(Some(PathBuf::from(install_path.trim())));
        let found = (self.computer.detect)(&self.documents);
        let _files = lock(&self.files);
        self.require_idle()?;
        let known = found
            .iter()
            .find(|g| game::is_same_game(&g.install_path, &install_path));
        let chosen = known.cloned().unwrap_or_else(|| DetectedGame {
            store,
            profile_config_path: find_profile_file(store, &install_path, &found, &self.documents),
            mods_path: game::text(Some(game::game_mods_path(&self.documents))),
            install_path,
        });
        self.edit(|l| l.add_installation(&chosen, known.is_some()))?;
        self.fill_in_profile_file()?;
        Ok(self.state())
    }

    /// Follows a game that the player has moved. Changes no file of any game, except for the starter.
    pub fn change_installation_folder(&self, id: &str, install_path: &str) -> Result<AppState> {
        let install_path = game::text(Some(PathBuf::from(install_path.trim())));
        let _files = lock(&self.files);
        self.require_idle()?;
        self.edit_installation(id, |l| l.change_folder(id, &install_path))?;
        self.fill_in_profile_file()?;
        Ok(self.state())
    }

    /// Takes an installation out of the list. Changes no file of any game, except for the starter.
    pub fn remove_installation(&self, id: &str) -> Result<AppState> {
        let _files = lock(&self.files);
        self.require_idle()?;
        self.edit_installation(id, |l| l.remove_installation(id))
    }

    /// Changes an installation. If its folder is then no longer that of a game from Epic, SnowMan's starter
    /// is removed from it first: nothing could switch that off any more. The caller holds `files`.
    fn edit_installation(
        &self,
        id: &str,
        change: impl Fn(&mut Library) -> Result<()>,
    ) -> Result<AppState> {
        let mut next = lock(&self.library).clone();
        let item = next.installation(id).cloned();
        change(&mut next)?;
        if let Some(item) = item {
            let keeps_switch = next.installations.iter().any(|i| {
                i.store == StoreId::Epic && game::is_same_game(&i.install_path, &item.install_path)
            });
            let bin = game::folders(&item.install_path).map(|f| f.bin);
            if let Some(bin) = bin.ok().filter(|b| !keeps_switch && game_starter::is_in(b)) {
                self.require_closed(&item)?;
                game_starter::take_out(&bin)?;
            }
        }
        self.edit(change)
    }

    /// The game makes its profile file when it first runs, which can be after SnowMan found it.
    fn fill_in_profile_file(&self) -> Result<()> {
        let active = lock(&self.library).active_game().cloned();
        let Some(item) = active.filter(|i| !i.has_profile_file()) else {
            return Ok(());
        };
        let found = (self.computer.detect)(&self.documents);
        let path = find_profile_file(item.store, &item.install_path, &found, &self.documents);
        if path.is_empty() || path == item.profile_config_path {
            return Ok(());
        }
        self.edit(|l| {
            l.set_profile_file(&item.id, &path);
            Ok(())
        })
        .map(|_| ())
    }

    // ----- starting with the game from Epic

    /// The switches for the games from Epic, as they are on the disk.
    pub fn epic_starters(&self) -> Vec<EpicStarter> {
        let list = lock(&self.library).installations.clone();
        list.iter()
            .filter(|item| item.store == StoreId::Epic)
            .map(|item| {
                let (is_on, problem) = match game::folders(&item.install_path) {
                    // A mod can have its place until the game is restored.
                    Ok(folders) if self.has_session_of(item) => {
                        (game_starter::has_text(&folders.bin), String::new())
                    }
                    Ok(folders) => (
                        game_starter::is_in(&folders.bin),
                        game_starter::find_problem(&folders.bin).into(),
                    ),
                    Err(problem) => (false, problem),
                };
                EpicStarter {
                    installation_id: item.id.clone(),
                    name: name_of(&list, item.store, &item.install_path),
                    is_on,
                    problem,
                }
            })
            .collect()
    }

    /// Whether an installation has a session that is not over, or still has to be restored.
    fn has_session_of(&self, item: &SavedInstallation) -> bool {
        if self.require_idle().is_ok() {
            return false;
        }
        let path = self.game_of_session().settings.install_path;
        // Without a name it can be any.
        path.is_empty() || game::is_same_folder(&path, &item.install_path)
    }

    /// The caller holds `files`, so that no session begins meanwhile.
    fn require_closed(&self, item: &SavedInstallation) -> Result<()> {
        let is_it = |program: &Option<PathBuf>| {
            let is_inside = |program| is_inside(program, &item.install_path);
            program.as_deref().is_none_or(is_inside)
        };
        if (self.computer.running)().iter().any(is_it) {
            return Err("Close the game first.".into());
        }
        if self.has_session_of(item) {
            return self.require_idle();
        }
        Ok(())
    }

    /// Switches on or off that a game from Epic starts SnowMan, which is `program`.
    pub fn start_with_game(&self, id: &str, is_wanted: bool, program: &Path) -> Result<()> {
        let _files = lock(&self.files);
        let item = lock(&self.library).installation(id).cloned();
        let item = item.ok_or("That installation is no longer in the list.")?;
        if item.store != StoreId::Epic {
            return Err("This game is not from Epic.".into());
        }
        self.require_closed(&item)?;
        let bin = game::folders(&item.install_path)?.bin;
        if is_wanted {
            game_starter::put_in(&bin, program)?;
        } else {
            game_starter::take_out(&bin)?;
        }
        let what = if is_wanted { "now" } else { "no longer" };
        self.log(&format!(
            "The game in {} {what} starts SnowMan",
            item.install_path
        ));
        Ok(())
    }

    /// Brings the starters up to date after a new version of SnowMan, or a move of its `program`.
    pub fn renew_starters(&self, program: &Path) {
        let _files = lock(&self.files);
        let list = lock(&self.library).installations.clone();
        for item in list.iter().filter(|i| self.require_closed(i).is_ok()) {
            let Ok(folders) = game::folders(&item.install_path) else {
                continue;
            };
            match game_starter::renew(&folders.bin, program) {
                Ok(true) => self.log(&format!("Renewed the starter in {}", item.install_path)),
                Ok(false) => {}
                Err(error) => self.log(&error),
            }
        }
    }

    // ----- the session

    pub fn session(&self) -> Session {
        lock(&self.current).session.clone()
    }

    fn set_session(&self, phase: SessionPhase, modded: bool, message: &str) -> AppState {
        self.set_session_if(|_| true, phase, modded, message);
        self.state()
    }

    /// Takes a session one step further, unless it is over by now or somebody else has done so.
    fn step(
        &self,
        game: &SessionGame,
        from: &[SessionPhase],
        to: SessionPhase,
        modded: bool,
        message: &str,
    ) -> bool {
        let is_expected = |current: &Current| {
            from.contains(&current.session.phase)
                && current.game.as_ref().map(|g| g.number) == Some(game.number)
        };
        self.set_session_if(is_expected, to, modded, message)
    }

    fn set_session_if(
        &self,
        is_expected: impl FnOnce(&Current) -> bool,
        phase: SessionPhase,
        modded: bool,
        message: &str,
    ) -> bool {
        {
            let mut current = lock(&self.current);
            if !is_expected(&current) {
                return false;
            }
            current.session = Session {
                phase,
                modded,
                message: message.into(),
                ..Session::default()
            };
            if phase == SessionPhase::Idle {
                current.is_unfollowed = false;
                current.game = None;
            }
        }
        if !message.is_empty() {
            self.log(message);
        }
        self.changed();
        true
    }

    /// The phase of a session, or `None` if it is over.
    fn phase_of(&self, game: &SessionGame) -> Option<SessionPhase> {
        let current = lock(&self.current);
        let is_same = current.game.as_ref().map(|g| g.number) == Some(game.number);
        is_same.then_some(current.session.phase)
    }

    /// Makes an installation the one that the session belongs to.
    fn open_session(&self, mut game: SessionGame) -> SessionGame {
        game.number = self.last_session.fetch_add(1, Ordering::Relaxed) + 1;
        lock(&self.current).game = Some(game.clone());
        game
    }

    /// The installation that the journal names, whichever is active. Without a name in it, or without
    /// a journal, the active one.
    fn game_to_restore(&self, library: &Library) -> SessionGame {
        let list = &library.installations;
        let owner = deploy::journal_game(&self.data);
        let listed = owner.as_ref().map_or_else(
            || library.active_game(),
            |o| {
                let is_owner =
                    |i: &&SavedInstallation| game::is_same_folder(&i.install_path, &o.install_path);
                list.iter().find(is_owner)
            },
        );
        let (store, install_path) = match (listed, owner) {
            (Some(item), _) => (item.store, item.install_path.clone()),
            // The list was lost together with a damaged `state.json`.
            (None, Some(owner)) => (owner.store, owner.install_path),
            (None, None) => {
                return SessionGame {
                    phrase: "the game".into(),
                    ..SessionGame::default()
                }
            }
        };
        SessionGame {
            number: 0,
            advice: String::new(),
            name: name_of(list, store, &install_path),
            phrase: phrase_of(list, store, &install_path),
            settings: Settings {
                store,
                profile_config_path: listed
                    .map_or(String::new(), |i| i.profile_config_path.clone()),
                launch_mode: listed.map_or(LaunchMode::default(), |i| i.launch_mode),
                install_path,
                ..library.settings.clone()
            },
        }
    }

    /// Sorts the games that run. One counts as another only if that is certain: taking the session's
    /// own game for another one would change files that it has open.
    fn who_runs(&self, own: &SessionGame) -> Running {
        let list = lock(&self.library).installations.clone();
        let own_path = &own.settings.install_path;
        let mut running = Running {
            is_own: false,
            is_certain: false,
            names: Vec::new(),
            others: Vec::new(),
            in_use: InUse::default(),
        };
        for program in (self.computer.running)() {
            let is_at = |install_path: &str| {
                program
                    .as_ref()
                    .is_some_and(|program| is_inside(program, install_path))
            };
            let owner = list.iter().find(|i| is_at(&i.install_path));
            let is_own = own_path.is_empty() || is_at(own_path) || owner.is_none();
            let name = owner.map_or("SnowRunner".into(), |i| {
                phrase_of(&list, i.store, &i.install_path)
            });
            running.is_own |= is_own;
            running.is_certain |= is_at(own_path);
            running.in_use.mods_folder = true;
            if let Some(owner) = owner.filter(|_| !is_own) {
                let profile = PathBuf::from(&owner.profile_config_path);
                running.in_use.profiles.push(profile);
                running.in_use.any_profile |=
                    !owner.has_profile_file() && !own.is_surely_of_another_store(owner.store);
            }
            if !is_own && !running.others.contains(&name) {
                running.others.push(name.clone());
            }
            if !running.names.contains(&name) {
                running.names.push(name);
            }
        }
        running
    }

    fn require_idle(&self) -> Result<()> {
        let phase = self.session().phase;
        if phase == SessionPhase::Waiting {
            return Err(
                "Close the other game first. SnowMan still has to put back what both games share."
                    .into(),
            );
        }
        if phase == SessionPhase::Idle && !deploy::has_journal(&self.data) {
            return Ok(());
        }
        Err("Wait until the game has closed and its files are restored.".into())
    }

    /// Steam's plans for the game of the session, or else for the active one.
    fn game_update(&self) -> GameUpdate {
        let game = lock(&self.current).game.clone();
        game::update_state(&game.map_or_else(|| self.settings(), |g| g.settings))
    }

    fn game(&self) -> Result<(Settings, GameFolders)> {
        let settings = self.settings();
        let folders = game::folders(&settings.install_path)?;
        Ok((settings, folders))
    }

    /// What changes without SnowMan and is shown to the player.
    fn what_to_watch(&self) -> (GameUpdate, Option<ReshadeProblem>) {
        let library = lock(&self.library).clone();
        (self.game_update(), self.reshade_problem(&library))
    }

    /// Tells the UI when Steam announces, starts or finishes an update of the game, or when the player
    /// installs ReShade, and analyses the mods again when the game has changed. Never returns.
    pub fn watch_game(&self) {
        let mut watch = GameWatch::default();
        let mut known = self.what_to_watch();
        loop {
            std::thread::sleep(POLL * 2);
            let now = self.what_to_watch();
            if now != known {
                if now.0 != known.0 {
                    self.log(&format!("Steam update of the game: {:?}", now.0));
                }
                known = now;
                self.changed();
            }
            self.watch_game_version(&mut watch);
        }
    }

    /// Renews the plans once the game's files have changed and then stayed the same for one round.
    fn watch_game_version(&self, watch: &mut GameWatch) {
        // During a session the files differ because of the mods, and during an update they may not
        // belong together yet.
        let is_settled = self.require_idle().is_ok()
            && game::update_state(&self.settings()) != GameUpdate::Running;
        let version = self
            .game()
            .ok()
            .filter(|_| is_settled)
            // Only sizes and dates: this is asked every few seconds.
            .and_then(|(_, folders)| Some((game_index::version_of(&folders.paks).ok()?, folders)))
            .map(|(version, folders)| (folders.paks, version));
        let is_due = version != watch.renewed || self.is_look_due.load(Ordering::Relaxed);
        let is_new = version.is_some() && version == watch.seen && is_due;
        let are_free = || {
            let game = self.game();
            game.is_ok_and(|(_, folders)| game_index::are_paks_free(&folders.paks))
        };
        if is_new && are_free() {
            self.is_look_due.store(false, Ordering::Relaxed);
            self.renew_old_plans();
            watch.renewed.clone_from(&version);
        }
        watch.seen = version;
    }

    // ----- account

    pub fn set_secret(&self, secret: Secret, value: Option<&str>) -> Result<()> {
        secrets::save(&self.secret_service, secret, value)?;
        *lock(&self.credentials) = secrets::load(&self.secret_service);
        Ok(())
    }

    pub fn set_api_key(&self, key: &str) -> Result<AppState> {
        let key = key.trim();
        if !key.is_empty() {
            if !key.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Err("That does not look like a mod.io API key.".into());
            }
            // Find out now rather than at the first search.
            let candidate = Credentials {
                token: None,
                api_key: Some(key.into()),
            };
            modio::list_mods(0, None, &candidate)?;
        }
        self.set_secret(Secret::ApiKey, Some(key).filter(|k| !k.is_empty()))?;
        Ok(self.changed())
    }

    pub fn request_email_code(&self, email: &str) -> Result<()> {
        if !email.contains('@') {
            return Err("Enter a valid email address.".into());
        }
        let credentials = lock(&self.credentials).clone();
        modio::request_email_code(email.trim(), &credentials)
    }

    pub fn exchange_email_code(&self, email: &str, code: &str) -> Result<AppState> {
        let credentials = lock(&self.credentials).clone();
        let token = modio::exchange_email_code(code.trim(), &credentials)?;
        self.set_secret(Secret::Token, Some(&token))?;
        self.edit(|l| {
            l.email = email.trim().into();
            Ok(())
        })
    }

    pub fn sign_out(&self) -> Result<AppState> {
        self.set_secret(Secret::Token, None)?;
        self.edit(|l| {
            l.email.clear();
            Ok(())
        })
    }

    // ----- catalogue

    fn progress(&self, key: &str, label: &str, phase: TaskPhase, received: u64, total: u64) {
        (self.emit)(Event::Progress(TaskProgress {
            key: key.into(),
            label: label.into(),
            phase,
            received,
            total,
            error: String::new(),
        }));
    }

    fn finish<T>(&self, key: &str, label: &str, result: &Result<T>) {
        match result {
            Ok(_) => self.progress(key, label, TaskPhase::Done, 0, 0),
            Err(error) => {
                self.log(&format!("{label}: {error}"));
                (self.emit)(Event::Progress(TaskProgress {
                    key: key.into(),
                    label: label.into(),
                    phase: TaskPhase::Failed,
                    received: 0,
                    total: 0,
                    error: error.clone(),
                }));
            }
        }
    }

    pub fn sync_catalog(&self) -> Result<()> {
        let _busy = self.start("catalog", "The catalogue is already being refreshed.")?;
        let credentials = lock(&self.credentials).clone();
        let result = self.catalog.sync(&credentials, |received, total| {
            self.progress(
                "catalog",
                "",
                TaskPhase::Syncing,
                received.into(),
                total.into(),
            );
        });
        self.finish("catalog", "Catalogue", &result);
        result?;
        // Updates may have become available.
        self.changed();
        Ok(())
    }

    /// Looks for updates in the background, at most once a day. Failing is no news: the user may be
    /// offline.
    pub fn refresh_old_catalog(&self) {
        const DAY: i64 = 24 * 3600;
        let credentials = lock(&self.credentials).clone();
        let is_old = self
            .catalog
            .status()
            .is_ok_and(|s| s.count > 0 && chrono::Utc::now().timestamp() - s.synced_at > DAY);
        if !credentials.can_read() || !is_old {
            return;
        }
        let Ok(_busy) = self.start("catalog", "") else {
            return;
        };
        match self.catalog.sync(&credentials, |_, _| {}) {
            Ok(()) => {
                self.finish("catalog", "Catalogue", &Ok(()));
                self.changed();
            }
            Err(error) => self.log(&format!("Catalogue: {error}")),
        }
    }

    pub fn mod_details(&self, id: i64) -> Result<ModDetails> {
        let credentials = lock(&self.credentials).clone();
        if !credentials.can_read() {
            let known = self
                .catalog
                .get(id)
                .ok_or("This mod is no longer on mod.io.")?;
            return Ok(ModDetails {
                modio_id: id,
                description: known.summary,
                images: Vec::new(),
                dependencies: Vec::new(),
            });
        }
        let record = modio::fetch_mod(id, &credentials)?;
        let images = record["media"]["images"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|i| i["original"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Ok(ModDetails {
            modio_id: id,
            description: record["description_plaintext"]
                .as_str()
                .unwrap_or_default()
                .into(),
            images,
            dependencies: if record["dependencies"] == json!(true) {
                modio::fetch_dependencies(id, &credentials)?
            } else {
                Vec::new()
            },
        })
    }

    // ----- installing

    fn start(&self, key: &str, message: &str) -> Result<Busy<'_>> {
        if lock(&self.busy).insert(key.into()) {
            Ok(Busy(self, key.into()))
        } else {
            Err(message.into())
        }
    }

    /// Unpacks a mod into a temporary folder, works out its plan, and only then gives it to the
    /// profiles that `reach` names, which need not include the active one by then.
    fn install(
        &self,
        origin: &Origin,
        reach: Reach,
        fill: impl FnOnce(&Path, &Path) -> Result<()>,
    ) -> Result<()> {
        let (_, folders) = self.game()?;
        self.require_idle()?;
        let staging = self.data.join("mods").join(format!(".new-{}", origin.key));
        let _ = fs::remove_dir_all(&staging);
        let files = staging.join("files");
        fs::create_dir_all(&files).context(|| "Cannot create the mod's folder")?;
        let result = fill(&staging, &files)
            .and_then(|()| self.finish_install(origin, reach, &folders, &staging, &files));
        let _ = fs::remove_dir_all(&staging);
        self.clean_up();
        result
    }

    fn finish_install(
        &self,
        origin: &Origin,
        reach: Reach,
        folders: &GameFolders,
        staging: &Path,
        files: &Path,
    ) -> Result<()> {
        self.progress(&origin.key, &origin.name, TaskPhase::Analysing, 0, 0);
        let mut plan = make_plan(files, &origin.name, folders)?;
        if !plan.is_complete() {
            self.is_look_due.store(true, Ordering::Relaxed);
            // The same file from mod.io again, whose plan may say more.
            let library = lock(&self.library);
            let same = library.find(&origin.key, origin.file_id);
            let same = same.filter(|m| m.modio_id > 0).map(|m| self.mod_folder(m));
            if let Some(old) = same.and_then(|folder| read_plan(&folder)) {
                // What gets unpacked depends on the game, too.
                if !old.has_files(files) {
                    return Err(CANNOT_TELL.into());
                }
                plan = old;
            }
        }
        plan.save(staging)?;
        if let Some(record) = &origin.record {
            deploy::write_atomic(&staging.join("modio.json"), record.to_string().as_bytes())?;
        }
        let mut item = LibraryMod {
            key: origin.key.clone(),
            name: origin.name.clone(),
            summary: origin.summary.clone(),
            author: origin.author.clone(),
            modio_id: origin.modio_id,
            file_id: origin.file_id,
            local_id: 0,
            folder: String::new(),
            version: origin.version.clone(),
            thumbnail_url: origin.thumbnail_url.clone(),
            profile_url: origin.profile_url.clone(),
            tags: origin.tags.clone(),
            installed_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            size_bytes: archive::folder_size(files),
            plan: plan.plan.summary(),
            update_available: false,
            page: origin.page.clone(),
            sha256: origin.sha256.clone(),
        };

        let _files = lock(&self.files);
        self.require_idle()?;
        let old = lock(&self.library)
            .newest(&origin.key)
            .filter(|m| m.modio_id <= 0 && origin.modio_id <= 0)
            .cloned();
        if let Some(old) = old {
            let is_usable = |plan: &InstallPlan| plan.strategy != Strategy::Unsupported;
            // The player may no longer have the file of the old one.
            if is_usable(&old.plan) && !is_usable(&plan.plan) {
                if !plan.is_complete() {
                    return Err(CANNOT_TELL.into());
                }
                let reason = plan.plan.warnings.first().map_or("", String::as_str);
                return Err(format!(
                    "This file cannot be installed, so “{}” stays as it is. {reason}",
                    old.name
                ));
            }
            let folder = self.mod_folder(&old);
            if let Some(old) = read_plan(&folder) {
                keep_add_on_settings(&old.plan, &folder.join("files"), &plan.plan, files)?;
            }
        }
        // Never on top of an older copy: whatever happens here, the library names a complete folder.
        item.folder = self.unused_folder(&version_folder(&origin.key, origin.file_id));
        let place = self.mod_folder(&item);
        rename_patiently(staging, &place)?;
        self.log(&format!(
            "Installed {} {} as {:?}",
            item.name, item.version, item.plan.strategy
        ));
        let result = self.edit(|l| {
            let before = Choice::all(l, &origin.key);
            if item.modio_id <= 0 && item.page.is_empty() {
                // Read only now, as the player may have changed it during the import.
                item.page = l
                    .newest(&origin.key)
                    .map_or_else(String::new, |m| m.page.clone());
            }
            l.put_mod(item);
            l.place(&origin.key, origin.file_id, reach)?;
            if !plan.is_complete() && !before.iter().all(|c| c.is_kept(l, &origin.key)) {
                return Err(CANNOT_TELL.into());
            }
            Ok(())
        });
        if result.is_err() {
            let _ = fs::remove_dir_all(&place);
        }
        result.map(|_| ())
    }

    fn mod_folder(&self, item: &LibraryMod) -> PathBuf {
        self.data.join("mods").join(&item.folder)
    }

    fn unused_folder(&self, name: &str) -> String {
        let mut folder = name.to_string();
        let mut number = 2;
        while self.data.join("mods").join(&folder).exists() {
            folder = format!("{name}-{number}");
            number += 1;
        }
        folder
    }

    /// Deletes the folders of versions that are no longer installed. What cannot be deleted now is
    /// tried again after the next change. The caller must not hold `files`.
    pub fn clean_up(&self) {
        let _files = lock(&self.files);
        let discarded = lock(&self.library).discarded.clone();
        // The game's folder can hold links to these files during a session.
        if discarded.is_empty() || self.require_idle().is_err() {
            return;
        }
        let mods_path = self.settings().mods_path;
        let is_done = |name: &String| {
            // Anything but the name of a folder directly below `mods` would delete something else.
            let mut parts = Path::new(name).components();
            let is_name = matches!(parts.next(), Some(Component::Normal(part)) if part == &**name);
            if !is_name || lock(&self.library).uses_folder(name) {
                return true;
            }
            let folder = self.data.join("mods").join(name);
            let old = self.data.join("mods").join(format!(".old-{name}"));
            let _ = fs::remove_dir_all(&old);
            // Moved first, so that a locked file cannot leave half a mod behind.
            if folder.exists() && fs::rename(&folder, &old).is_err() {
                return false;
            }
            let _ = fs::remove_dir_all(&old);
            deploy::clear_stash(&mods_path, name);
            true
        };
        let done: Vec<String> = discarded.into_iter().filter(is_done).collect();
        if !done.is_empty() {
            let forget = |l: &mut Library| {
                l.discarded.retain(|name| !done.contains(name));
                Ok(())
            };
            if let Err(error) = self.edit(forget) {
                self.log(&error);
            }
        }
    }

    fn active_profile(&self) -> String {
        lock(&self.library).active().id.clone()
    }

    pub fn install_modio(&self, id: i64) -> Result<AppState> {
        self.game()?;
        self.require_idle()?;
        let profile = self.active_profile();
        if lock(&self.library).is_pinned(&profile, &modio_key(id)) {
            return Err("This mod is pinned in this profile, so it stays at its version. Unpin it to update it.".into());
        }
        let before = lock(&self.library).users(&modio_key(id));
        if self.install_one_modio(id, Reach::Update(Some(&profile)), None)? {
            self.add_dependencies_to_moved(id, &profile, &before);
            self.add_dependencies(id, &profile, &mut HashSet::from([id]))?;
        }
        Ok(self.state())
    }

    /// Who changes when a profile chooses a version. Unlike a choice, an update leaves the mod alone
    /// if it gets pinned while the download is running.
    fn reach_of_choice<'a>(&self, profile: &'a str, id: i64, file_id: i64) -> Reach<'a> {
        let key = modio_key(id);
        let library = lock(&self.library);
        let is_newest = self.newest_known(&library, id) == Some(file_id);
        if library.used_by(profile, &key).map(|m| m.file_id) == Some(file_id) {
            // This repairs it, which says nothing about the pin.
            Reach::Only(profile, None)
        } else if is_newest && !library.is_pinned(profile, &key) {
            Reach::Update(Some(profile))
        } else {
            Reach::Only(profile, Some(!is_newest))
        }
    }

    /// Changes the active profile to one particular version of a mod. An older one is pinned, or the
    /// next update would undo the choice. The newest one is not, and is an update like any other.
    pub fn install_version(&self, id: i64, file_id: i64, version: &str) -> Result<AppState> {
        self.game()?;
        self.require_idle()?;
        let key = modio_key(id);
        let profile = self.active_profile();
        let reach = self.reach_of_choice(&profile, id, file_id);
        let before = lock(&self.library).users(&key);
        let wanted = SharedMod {
            id,
            // Only a label, for as long as mod.io has not told the name.
            name: lock(&self.library)
                .newest(&key)
                .map_or(key.clone(), |m| m.name.clone()),
            file: file_id,
            version: version.into(),
            pinned: false,
            enabled: true,
            selected: None,
            page: String::new(),
            sha256: String::new(),
        };
        let has_dependencies = self.install_one_modio(id, reach, Some(&wanted))?;
        if matches!(reach, Reach::Only(_, Some(false))) {
            // The pin has ended, and from here on it is an update.
            self.edit(|l| l.place(&key, file_id, Reach::Update(None)))?;
            self.clean_up();
        }
        self.add_dependencies_to_moved(id, &profile, &before);
        match self.add_dependencies(id, &profile, &mut HashSet::from([id])) {
            // A version that was here already also works without a connection.
            Err(error) if !has_dependencies => self.log(&error),
            result => result?,
        }
        Ok(self.state())
    }

    /// The versions of a mod: all that mod.io has, if it can be asked, and those on this computer.
    pub fn mod_versions(&self, id: i64) -> ModVersions {
        let credentials = lock(&self.credentials).clone();
        let (mut versions, problem) = match modio::list_files(id, &credentials) {
            Ok(files) => {
                // The mod's own record says which file is the current one.
                match self.look_up(id) {
                    Ok(_) => drop(self.changed()),
                    Err(error) => self.log(&error),
                }
                (files, String::new())
            }
            Err(error) => (Vec::new(), error),
        };
        let library = lock(&self.library).clone();
        let key = modio_key(id);
        let known = self.catalog.get(id).filter(|c| c.installable);
        let known = known.map(|c| ModVersion {
            file_id: c.file_id,
            version: c.version,
            file_size: c.file_size,
            ..ModVersion::default()
        });
        let installed = library
            .mods
            .iter()
            .filter(|m| m.key == key)
            .map(|m| ModVersion {
                file_id: m.file_id,
                version: m.version.clone(),
                file_size: m.size_bytes,
                ..ModVersion::default()
            });
        for version in installed.chain(known) {
            if versions.iter().all(|v| v.file_id != version.file_id) {
                versions.push(version);
            }
        }
        let newest = self.newest_known(&library, id);
        for version in &mut versions {
            version.is_newest = newest == Some(version.file_id);
            version.is_installed = library.find(&key, version.file_id).is_some();
        }
        versions.sort_by_key(|v| std::cmp::Reverse(v.file_id));
        ModVersions { versions, problem }
    }

    /// Adds what a mod needs to the other profiles that an update of it has moved. `before` says which
    /// version they had. Failures are only logged: the user is looking at `active`.
    fn add_dependencies_to_moved(&self, id: i64, active: &str, before: &[(String, i64)]) {
        let moved = lock(&self.library).moved(&modio_key(id), before);
        for profile in moved.iter().filter(|p| *p != active) {
            if let Err(error) = self.add_dependencies(id, profile, &mut HashSet::from([id])) {
                self.log(&error);
            }
        }
    }

    fn add_dependencies(&self, id: i64, profile: &str, seen: &mut HashSet<i64>) -> Result<()> {
        let credentials = lock(&self.credentials).clone();
        if !credentials.can_read() {
            return Ok(());
        }
        // The mod itself is installed; a missing extra is reported but does not undo that.
        let mut failed = Vec::new();
        let dependencies = modio::fetch_dependencies(id, &credentials).map_err(|error| {
            format!("Installed, but the mods it needs could not be looked up. {error}")
        })?;
        for dependency in dependencies {
            if !seen.insert(dependency.modio_id) {
                continue;
            }
            if self
                .add_dependency(dependency.modio_id, id, profile, seen)
                .is_err()
            {
                failed.push(dependency.name);
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Installed, but these required mods failed: {}.",
                failed.join(", ")
            ))
        }
    }

    /// Adds a mod that another one needs, before it in the load order: later mods win.
    fn add_dependency(
        &self,
        id: i64,
        needed_by: i64,
        profile: &str,
        seen: &mut HashSet<i64>,
    ) -> Result<()> {
        let key = modio_key(id);
        let (was_there, is_outdated) = {
            let library = lock(&self.library);
            let own = library.newest(&key).map(|m| m.file_id);
            (
                library.is_in_profile(profile, &key),
                own < self.newest_known(&library, id),
            )
        };
        // Nobody asked for an update of this mod, so other profiles keep their version of it.
        let has_dependencies = if was_there || !is_outdated {
            self.reuse(id, profile)?
                || self.install_one_modio(id, Reach::Only(profile, None), None)?
        } else {
            match self.install_one_modio(id, Reach::Only(profile, None), None) {
                Ok(has_dependencies) => has_dependencies,
                Err(error) => self.reuse(id, profile)?.then_some(true).ok_or(error)?,
            }
        };
        if !was_there {
            self.edit(|l| l.move_before(profile, &key, &modio_key(needed_by)))?;
        }
        if has_dependencies {
            self.add_dependencies(id, profile, seen)?;
        }
        Ok(())
    }

    /// Adds a mod that is already installed, or is being installed right now, to a profile. Returns
    /// false if it has to be downloaded.
    fn reuse(&self, id: i64, profile: &str) -> Result<bool> {
        let key = modio_key(id);
        self.wait_until_free(&key);
        if lock(&self.library).newest(&key).is_none() {
            return Ok(false);
        }
        self.edit(|l| l.add_to_profile(profile, &key))?;
        Ok(true)
    }

    /// Waits for an installation of the same mod.
    fn wait_until_free(&self, key: &str) {
        while lock(&self.busy).contains(key) {
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    /// Installs the newest file, or exactly the `wanted` one, unless it is here already. Returns
    /// whether mod.io lists other mods that this one needs.
    fn install_one_modio(&self, id: i64, reach: Reach, wanted: Option<&SharedMod>) -> Result<bool> {
        let key = modio_key(id);
        let _busy = self.start(&key, "This mod is already being installed.")?;
        let mut label = self
            .catalog
            .get(id)
            .map(|m| m.name)
            .or_else(|| wanted.map(|w| w.name.clone()))
            .unwrap_or_else(|| key.clone());
        self.progress(&key, &label, TaskPhase::Downloading, 0, 0);
        let result = self.download_and_install(id, reach, wanted, &mut label);
        self.finish(&key, &label, &result);
        result
    }

    /// What mod.io or the catalogue knows about a mod's newest file.
    fn look_up(&self, id: i64) -> Result<(CatalogMod, Option<Value>)> {
        let credentials = lock(&self.credentials).clone();
        if credentials.can_read() {
            let record = modio::fetch_mod(id, &credentials)?;
            let entry = modio::parse_mod(&record).ok_or("mod.io sent an incomplete record.")?;
            self.catalog.save(std::slice::from_ref(&entry))?;
            Ok((entry, Some(record)))
        } else {
            let entry = self
                .catalog
                .get(id)
                .ok_or("This mod is not in the catalogue.")?;
            Ok((entry, None))
        }
    }

    /// The same for one particular file. Downloads are public, so this works without a key and for a
    /// player who has no catalogue yet.
    fn look_up_file(&self, wanted: &SharedMod) -> Result<(CatalogMod, Option<Value>)> {
        let (mut entry, mut record) = match self.look_up(wanted.id) {
            Ok(found) => found,
            Err(error) => {
                self.log(&format!("{}: {error}", wanted.name));
                let entry = CatalogMod {
                    modio_id: wanted.id,
                    name: wanted.name.clone(),
                    ..CatalogMod::default()
                };
                (entry, None)
            }
        };
        if entry.file_id == wanted.file {
            return Ok((entry, record));
        }
        if let Some(known) = &mut record {
            let credentials = lock(&self.credentials).clone();
            known["modfile"] = modio::fetch_file(wanted.id, wanted.file, &credentials)?;
        }
        entry.file_id = wanted.file;
        entry.version.clone_from(&wanted.version);
        entry.download_url = modio::file_url(wanted.id, wanted.file);
        entry.installable = true;
        Ok((entry, record))
    }

    fn download_and_install(
        &self,
        id: i64,
        reach: Reach,
        wanted: Option<&SharedMod>,
        label: &mut String,
    ) -> Result<bool> {
        let has_file = |found: (CatalogMod, Option<Value>)| {
            if found.0.installable {
                Ok(found)
            } else {
                Err("The author has not published a PC file for this mod.".to_string())
            }
        };
        let key = modio_key(id);
        if let Some(wanted) = wanted {
            if self.use_installed(&key, wanted.file, reach)? {
                return Ok(false);
            }
        }
        let (entry, record) = match wanted {
            Some(wanted) => self.look_up_file(wanted).and_then(has_file)?,
            None => match self.look_up(id).and_then(has_file) {
                Ok(found) => found,
                Err(error) => {
                    // The newest version may be here already, for another profile.
                    let newest = self.newest_known(&lock(&self.library), id);
                    return match newest {
                        Some(file) if self.use_installed(&key, file, reach)? => Ok(false),
                        _ => Err(error),
                    };
                }
            },
        };
        label.clone_from(&entry.name);
        let has_dependencies = record
            .as_ref()
            .is_some_and(|r| r["dependencies"] == json!(true));

        if self.use_installed(&key, entry.file_id, reach)? {
            return Ok(has_dependencies);
        }

        let url = entry.download_url.clone();
        let mut origin = Origin::from(entry);
        origin.record = record;
        self.install(&origin, reach, |staging, files| {
            let download = staging.join("download");
            let mut last = Instant::now();
            modio::download(&url, &download, |received, total| {
                if last.elapsed() > Duration::from_millis(150) || received == total {
                    last = Instant::now();
                    self.progress(&key, &origin.name, TaskPhase::Downloading, received, total);
                }
            })
            .map_err(|error| match wanted {
                Some(_) => modio::for_one_version(error),
                None => error,
            })?;
            self.progress(&key, &origin.name, TaskPhase::Extracting, 0, 0);
            archive::unpack(&download, files)?;
            fs::remove_file(&download).context(|| "Cannot remove the download")
        })?;
        Ok(has_dependencies)
    }

    /// Uses a version that is on this computer, if it is and its files are. Asking for the version
    /// that the profile uses already is a wish to have it repaired, so that is left to a download.
    fn use_installed(&self, key: &str, file_id: i64, reach: Reach) -> Result<bool> {
        let profile = match reach {
            Reach::Update(id) => id,
            Reach::Only(id, _) => Some(id),
        };
        let found = {
            let library = lock(&self.library);
            let is_in_use = profile
                .and_then(|id| library.used_by(id, key))
                .is_some_and(|m| m.file_id == file_id);
            library.find(key, file_id).filter(|_| !is_in_use).cloned()
        };
        if !found.is_some_and(|item| self.is_intact(&item)) {
            return Ok(false);
        }
        self.edit(|l| l.place(key, file_id, reach))?;
        self.clean_up();
        Ok(true)
    }

    /// Whether every file is there that the version's plan mentions.
    fn is_intact(&self, item: &LibraryMod) -> bool {
        let folder = self.mod_folder(item);
        read_plan(&folder).is_some_and(|p| p.has_files(&folder.join("files")))
    }

    pub fn update_all(&self) -> Result<ImportResult> {
        self.require_idle()?;
        // Those of the active profile, which are the ones the user sees and counts.
        let state = self.state();
        let outdated: Vec<LibraryMod> = {
            let library = lock(&self.library);
            state
                .library
                .into_iter()
                .filter(|m| {
                    let id = &state.active_profile_id;
                    let own = library.used_by(id, &m.key).map(|own| own.file_id);
                    m.update_available && own == Some(m.file_id) && !library.is_pinned(id, &m.key)
                })
                .collect()
        };
        let mut result = ImportResult::default();
        let profile = state.active_profile_id;
        let names = |library: &Library| -> Vec<(String, String)> {
            let mods = library.profile(&profile).map_or(&[][..], |p| &p.mods);
            mods.iter()
                .filter_map(|m| {
                    Some((
                        m.key.clone(),
                        library.used_by(&profile, &m.key)?.name.clone(),
                    ))
                })
                .collect()
        };
        let before = names(&lock(&self.library));
        let mut seen = HashSet::new();
        for item in outdated {
            // It may have been uninstalled while the others were being updated.
            if lock(&self.library).newest(&item.key).is_none() {
                continue;
            }
            let was_on = lock(&self.library).is_enabled(&profile, &item.key);
            let users = lock(&self.library).users(&item.key);
            let outcome = self
                .install_one_modio(item.modio_id, Reach::Update(None), None)
                .and_then(|has_dependencies| {
                    if !has_dependencies {
                        return Ok(());
                    }
                    self.add_dependencies_to_moved(item.modio_id, &profile, &users);
                    // A mod that is off needs nothing.
                    if !lock(&self.library).is_enabled(&profile, &item.key) {
                        return Ok(());
                    }
                    seen.insert(item.modio_id);
                    self.add_dependencies(item.modio_id, &profile, &mut seen)
                });
            let now = lock(&self.library)
                .used_by(&profile, &item.key)
                .map(|m| m.file_id);
            if outcome.is_ok() && now == Some(item.file_id) {
                // Pinned while it was being downloaded.
                continue;
            }
            let is_left_off = was_on && !lock(&self.library).is_enabled(&profile, &item.key);
            if is_left_off {
                result.left_off.push(item.name.clone());
            }
            match outcome {
                Ok(()) if is_left_off => {}
                Ok(()) => result.installed.push(item.name),
                Err(error) => result.failed.push(ImportFailure {
                    name: item.name,
                    error,
                }),
            }
        }
        // Mods that an update needs and that were not in the profile yet.
        let library = lock(&self.library);
        for (key, name) in names(&library) {
            if before.iter().any(|(known, _)| *known == key) {
                continue;
            }
            if library.is_enabled(&profile, &key) {
                result.installed.push(name);
            } else {
                result.left_off.push(name);
            }
        }
        drop(library);
        Ok(result)
    }

    /// What importing this file or folder would mean. `page` can be empty.
    pub fn inspect_import(&self, path: &str, page: &str) -> Result<ImportInspection> {
        let name = local_name(Path::new(path))?;
        let (page, page_error) = match read_page(page) {
            Ok(page) => (page, String::new()),
            Err(error) => (String::new(), error),
        };
        let library = lock(&self.library);
        let keys_of = |is_wanted: &dyn Fn(&LibraryMod) -> bool| -> Vec<String> {
            let imported = library.mods.iter().filter(|m| m.modio_id <= 0);
            let wanted = imported.filter(|m| is_wanted(m));
            wanted.map(|m| m.key.clone()).collect()
        };
        Ok(ImportInspection {
            same_name: keys_of(&|m| m.name == name),
            same_page: keys_of(&|m| !page.is_empty() && m.page == page),
            name,
            page_error,
        })
    }

    /// Changes the page of an imported mod. An empty one removes it.
    pub fn set_page(&self, key: &str, page: &str) -> Result<AppState> {
        let page = read_page(page)?;
        self.edit(|l| l.set_page(key, &page))
    }

    /// Imports an archive or folder, as a new mod or in the place of the one that it `replaces`.
    pub fn import_local(&self, path: &str, replaces: Option<&str>, page: &str) -> Result<AppState> {
        self.game()?;
        let source = Path::new(path);
        let page = read_page(page)?;
        let old = replaces
            .map(|key| {
                let library = lock(&self.library);
                let old = library.newest(key).cloned();
                old.ok_or("The mod to replace is no longer installed.")
            })
            .transpose()?;
        if old.as_ref().is_some_and(|m| m.modio_id > 0) {
            return Err("Only a mod that was imported can be replaced by a file.".into());
        }
        let name = free_name(&lock(&self.library), &local_name(source)?, replaces);
        let mut origin = Origin {
            key: replaces.map_or_else(|| local_key(&name), Into::into),
            name,
            summary: "Imported from this computer.".into(),
            author: String::new(),
            modio_id: 0,
            file_id: 0,
            version: String::new(),
            thumbnail_url: String::new(),
            profile_url: String::new(),
            tags: Vec::new(),
            page,
            sha256: String::new(),
            record: None,
        };
        let _busy = self.start(&origin.key, "This mod is already being installed.")?;
        if old.is_none() && lock(&self.library).newest(&origin.key).is_some() {
            return Err(
                "This mod has just been installed. Import the file again to add it twice.".into(),
            );
        }
        self.progress(&origin.key, &origin.name, TaskPhase::Extracting, 0, 0);
        let profile = self.active_profile();
        let result = checksum(source).and_then(|sha256| {
            origin.sha256 = sha256;
            self.install(&origin, Reach::Update(Some(&profile)), |_, files| {
                archive::import(source, files)
            })
        });
        self.finish(&origin.key, &origin.name, &result);
        result?;
        Ok(self.state())
    }

    /// Takes over the mods that were installed through the game's own mod browser.
    pub fn import_game_mods(&self) -> Result<ImportResult> {
        self.require_idle()?;
        let (settings, _) = self.game()?;
        let folder = deploy::modio_folder(&settings.mods_path)?;
        let profile = self.active_profile();
        let mut result = ImportResult::default();
        for id in deploy::installed_ids(&folder) {
            let source = folder.join(id.to_string());
            let Some(record) = fs::read(source.join("modio.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            else {
                continue;
            };
            let Some(entry) = modio::parse_mod(&record) else {
                continue;
            };
            if lock(&self.library).newest(&modio_key(id)).is_some() {
                continue;
            }
            let mut origin = Origin::from(entry);
            origin.record = Some(record);
            let name = origin.name.clone();
            let outcome = self
                .start(&origin.key, "This mod is already being installed.")
                .and_then(|_busy| {
                    self.progress(&origin.key, &name, TaskPhase::Extracting, 0, 0);
                    let outcome = self.install(&origin, Reach::Only(&profile, None), |_, files| {
                        link_folder(&source, files)
                    });
                    self.finish(&origin.key, &name, &outcome);
                    outcome
                });
            match outcome {
                Ok(()) => result.installed.push(name),
                Err(error) => result.failed.push(ImportFailure { name, error }),
            }
        }
        Ok(result)
    }

    pub fn export_profile(&self, id: &str) -> Result<String> {
        lock(&self.library).export_profile(id)
    }

    pub fn save_profile_file(&self, id: &str, path: &str) -> Result<()> {
        let code = self.export_profile(id)?;
        deploy::write_atomic(Path::new(path), code.as_bytes())
    }

    /// Returns the code in a profile file.
    pub fn read_profile_file(path: &Path) -> Result<String> {
        let mut code = String::new();
        fs::File::open(path)
            .and_then(|f| f.take(MAX_PROFILE_FILE).read_to_string(&mut code))
            .context(|| format!("Cannot read {}", path.display()))?;
        read_profile_code(&code)?;
        Ok(code.trim().into())
    }

    /// Remembers a profile file that the program was started with, and tells the UI.
    pub fn open_profile_file(&self, arguments: impl Iterator<Item = PathBuf>) {
        let is_profile = |p: &PathBuf| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("snowman"))
        };
        if let Some(path) = arguments.into_iter().find(is_profile) {
            *lock(&self.opened_profile) = Some(path);
            (self.emit)(Event::ProfileOpened);
        }
    }

    pub fn take_opened_profile(&self) -> Result<Option<String>> {
        let path = lock(&self.opened_profile).take();
        path.map(|p| Self::read_profile_file(&p)).transpose()
    }

    /// Lists what a shared profile holds. Downloads nothing.
    pub fn inspect_profile(&self, code: &str) -> Result<SharedProfilePreview> {
        let shared = read_profile_code(code)?;
        let library = lock(&self.library);
        let matches = find_matches(&shared.mods, &library.mods);
        let status = |wanted: &SharedMod, found: &Option<Match>| {
            if wanted.id <= 0 {
                return match found {
                    Some(found) if found.is_same_file => SharedModStatus::Installed,
                    Some(_) => SharedModStatus::SamePage,
                    None => SharedModStatus::ByHand,
                };
            }
            let key = modio_key(wanted.id);
            // A code from an older SnowMan does not say which version, so any will do.
            let own = if wanted.file == 0 {
                library.newest(&key)
            } else {
                library.find(&key, wanted.file)
            };
            own.map_or(SharedModStatus::Download, |_| SharedModStatus::Installed)
        };
        Ok(SharedProfilePreview {
            mods: shared
                .mods
                .iter()
                .zip(&matches)
                .map(|(wanted, found)| SharedModPreview {
                    status: status(wanted, found),
                    name: wanted.name.clone(),
                    version: wanted.version.clone(),
                    pinned: wanted.pinned,
                    enabled: wanted.enabled,
                    page: wanted.page.clone(),
                    has_checksum: !wanted.sha256.is_empty(),
                })
                .collect(),
            name: shared.name,
        })
    }

    pub fn import_profile(&self, code: &str, name: &str) -> Result<ImportResult> {
        self.game()?;
        self.require_idle()?;
        let shared = read_profile_code(code)?;
        // The user can switch to another profile while this goes on.
        let mut profile = String::new();
        self.edit(|l| {
            profile = l.add_profile(name, Vec::new())?;
            Ok(())
        })?;
        let mut result = ImportResult::default();
        let matches = find_matches(&shared.mods, &lock(&self.library).mods);
        for (wanted, found) in shared.mods.iter().zip(&matches) {
            let is_from_modio = wanted.id > 0;
            let fetched = match found {
                _ if is_from_modio => self.fetch_shared(wanted, &profile),
                Some(found) => self
                    .edit(|l| l.add_to_profile(&profile, &found.key))
                    .map(|_| None),
                None => {
                    let library = lock(&self.library);
                    let file = describe_file(wanted, &matches, &library.mods);
                    result.to_fetch.push(file);
                    continue;
                }
            };
            let error = match fetched {
                Ok(note) => {
                    result.notes.extend(note);
                    None
                }
                Err(error) => Some(error),
            };
            if let Some(found) = found
                .as_ref()
                .filter(|m| !m.is_same_file && error.is_none())
            {
                let library = lock(&self.library);
                result.to_compare.push(FileByHand {
                    here: library
                        .newest(&found.key)
                        .map(|m| m.name.clone())
                        .into_iter()
                        .collect(),
                    ..describe_file(wanted, &matches, &library.mods)
                });
            }
            let key = found
                .as_ref()
                .map_or_else(|| modio_key(wanted.id), |m| m.key.clone());
            if lock(&self.library).is_in_profile(&profile, &key) {
                let mut added = SharedOutcome::default();
                self.edit(|l| {
                    added = l.add_shared(&profile, &key, wanted)?;
                    Ok(())
                })?;
                if added.options_differ {
                    result.notes.push(format!(
                        "{}: some of the shared options do not exist here. Check its options.",
                        wanted.name
                    ));
                }
                if added.is_left_off {
                    result.left_off.push(wanted.name.clone());
                } else if error.is_none() {
                    result.installed.push(wanted.name.clone());
                }
            }
            if let Some(error) = error {
                result.failed.push(ImportFailure {
                    name: wanted.name.clone(),
                    error,
                });
            }
        }
        Ok(result)
    }

    /// Adds a shared mod from mod.io to a profile, in the same version if possible. Other profiles
    /// keep theirs. Returns what is different, if anything.
    fn fetch_shared(&self, wanted: &SharedMod, profile: &str) -> Result<Option<String>> {
        if wanted.file == 0 {
            // A code from an older SnowMan, which does not say more.
            if !self.reuse(wanted.id, profile)?
                && self.install_one_modio(wanted.id, Reach::Only(profile, None), None)?
            {
                self.add_dependencies(wanted.id, profile, &mut HashSet::from([wanted.id]))?;
            }
            return Ok(None);
        }
        let key = modio_key(wanted.id);
        self.wait_until_free(&key);
        // The list is complete as it is: what a mod needs is in it, unless the player removed it.
        let exactly = Reach::Only(profile, Some(wanted.pinned));
        let Err(error) = self.install_one_modio(wanted.id, exactly, Some(wanted)) else {
            return Ok(None);
        };
        // Any other version is better than nothing. Authors delete old files, and then the newest one
        // is what the others will move to.
        let is_gone = modio::is_gone(&error);
        let newest = if is_gone {
            self.install_one_modio(wanted.id, Reach::Only(profile, None), None)
                .map(|_| ())
                .map_err(|e| format!("The shared version is no longer on mod.io. The newest: {e}"))
        } else {
            // Trying again can still give the right version.
            Err(error)
        };
        if let Err(error) = newest {
            if !self.reuse(wanted.id, profile)? {
                return Err(error);
            }
        }
        let version = lock(&self.library)
            .used_by(profile, &key)
            .map_or(String::new(), |m| m.version.clone());
        Ok(Some(format!(
            "{}: the shared version {} {}. You have {}{}, so playing together may not work.",
            wanted.name,
            name_version(&wanted.version),
            if is_gone {
                "is no longer on mod.io"
            } else {
                "could not be downloaded"
            },
            name_version(&version),
            if wanted.pinned { ", not pinned" } else { "" }
        )))
    }

    /// Uninstalls a mod in every version, or only takes it out of the active profile. If no other
    /// profile has it, that is the same.
    pub fn remove_mod(&self, key: &str, everywhere: bool) -> Result<AppState> {
        self.require_idle()?;
        let _busy = self.start(key, "This mod is being installed.")?;
        self.edit(|l| {
            if l.newest(key).is_none() {
                return Err("That mod is no longer installed.".into());
            }
            let active = l.active().id.clone();
            let mut others = l.profiles.iter().filter(|p| p.id != active);
            if !everywhere && others.any(|p| l.is_in_profile(&p.id, key)) {
                return l.remove_from_profile(&active, key);
            }
            l.remove_mod(key);
            Ok(())
        })?;
        self.clean_up();
        Ok(self.state())
    }

    pub fn delete_profile(&self, id: &str) -> Result<AppState> {
        self.edit(|l| l.delete_profile(id))?;
        // Versions that only this profile used have gone with it.
        self.clean_up();
        Ok(self.state())
    }

    // ----- playing

    /// Files can move when the game is updated, so plans are made again for every version of it.
    /// Returns whether an enabled mod had to be switched off. Without a version, because a pak cannot
    /// be opened, the plan stays as it is.
    fn renew_plan(
        &self,
        item: &LibraryMod,
        folders: &GameFolders,
        version: Option<&str>,
    ) -> Result<bool> {
        let Some(version) = version else {
            self.is_look_due.store(true, Ordering::Relaxed);
            return Ok(false);
        };
        let folder = self.mod_folder(item);
        if read_plan(&folder).is_some_and(|p| p.game == version) {
            return Ok(false);
        }
        // With half of the files replaced, a good mod can look like one that does not fit.
        if game::update_state(&self.settings()) == GameUpdate::Running {
            return Err("Steam is updating SnowRunner. Let it finish first.".into());
        }
        let saved = make_plan(&folder.join("files"), &item.name, folders)
            .context(|| format!("{} is damaged. Reinstall it", item.name))?;
        if !saved.is_complete() {
            self.is_look_due.store(true, Ordering::Relaxed);
            return Ok(false);
        }
        saved.save(&folder)?;
        let plan = saved.plan;
        let is_off = plan.strategy == Strategy::Unsupported || (plan.opt_in && !item.plan.opt_in);
        self.edit(|l| {
            l.renew_plan(&item.key, item.file_id, plan.summary());
            Ok(())
        })?;
        Ok(is_off)
    }

    /// Renews the active profile's plans. Returns the names of mods that were switched off by it.
    fn renew_plans(&self, folders: &GameFolders) -> Result<Vec<String>> {
        let library = lock(&self.library).clone();
        let version = game_version(folders)?;
        if version.is_none() {
            self.log("Some paks of the game cannot be opened, so the mods are not analysed again");
        }
        let mut switched_off = std::mem::take(&mut *lock(&self.switched_off));
        for entry in &library.active().mods {
            let Some(item) = library.find(&entry.key, entry.file_id) else {
                continue;
            };
            match self.renew_plan(item, folders, version.as_deref()) {
                Ok(is_off) if is_off && entry.enabled => switched_off.push(item.name.clone()),
                Ok(_) => {}
                Err(error) if entry.enabled => return Err(error),
                Err(error) => self.log(&error),
            }
        }
        Ok(switched_off)
    }

    /// Renews every plan that an older SnowMan made, or that was made for an older game. Without
    /// this, a mod's options would only be up to date after the first modded session.
    pub fn renew_old_plans(&self) {
        let versions: Vec<(String, i64)> = lock(&self.library)
            .mods
            .iter()
            .map(|m| (m.key.clone(), m.file_id))
            .collect();
        for (key, file_id) in versions {
            // No session may start meanwhile: it would put mods into the files that are read here.
            let _files = lock(&self.files);
            let (Ok(()), Ok((_, folders)), Ok(_busy)) =
                (self.require_idle(), self.game(), self.start(&key, ""))
            else {
                continue;
            };
            if self.game_update() == GameUpdate::Running {
                continue;
            }
            let library = lock(&self.library).clone();
            let Some(item) = library.find(&key, file_id) else {
                continue;
            };
            let result = game_version(&folders)
                .and_then(|version| self.renew_plan(item, &folders, version.as_deref()));
            match result {
                Ok(is_off) => {
                    let mut active = library.active().mods.iter();
                    if is_off && active.any(|m| m.key == key && m.file_id == file_id && m.enabled) {
                        lock(&self.switched_off).push(item.name.clone());
                    }
                }
                Err(error) => self.log(&error),
            }
        }
    }

    pub fn set_selection(&self, key: &str, selected: Option<&[String]>) -> Result<AppState> {
        let item = self.active_version(key);
        if let (Some(item), Ok(()), Ok((_, folders))) = (item, self.require_idle(), self.game()) {
            let version = game_version(&folders)?;
            let made_for = || read_plan(&self.mod_folder(&item)).map(|p| p.game);
            let before = made_for();
            if before.is_some() && version.is_some() && before != version {
                self.renew_plan(&item, &folders, version.as_deref())?;
                // The plan stays as it is while a pak cannot be opened.
                if made_for() != before {
                    return Err(
                        "The options of this mod were just renewed. Please check them.".into(),
                    );
                }
            }
        }
        self.edit(|l| l.set_selection(key, selected))
    }

    pub fn set_enabled(&self, key: &str, enabled: bool) -> Result<AppState> {
        let item = self.active_version(key);
        if let Some(item) = item.filter(|m| enabled && m.plan.strategy == Strategy::Unsupported) {
            // The game or SnowMan may have been updated since this was decided.
            if let (Ok(()), Ok((_, folders))) = (self.require_idle(), self.game()) {
                self.renew_plan(&item, &folders, game_version(&folders)?.as_deref())?;
            }
        }
        self.edit(|l| l.set_enabled(key, enabled))
    }

    /// The version of a mod that the active profile uses, or would use if it had the mod.
    fn active_version(&self, key: &str) -> Option<LibraryMod> {
        let library = lock(&self.library);
        library
            .used_by(&library.active().id, key)
            .or_else(|| library.newest(key))
            .cloned()
    }

    pub fn set_pinned(&self, key: &str, pinned: bool) -> Result<AppState> {
        self.edit(|l| l.set_pinned(key, pinned))
    }

    /// What the active profile's enabled mods install.
    fn deploy_mods(&self) -> Result<Vec<DeployMod>> {
        let library = lock(&self.library).clone();
        let mut mods = Vec::new();
        for entry in library.active().mods.iter().filter(|m| m.enabled) {
            let Some(item) = library.find(&entry.key, entry.file_id) else {
                continue;
            };
            let folder = self.mod_folder(item);
            let root = folder.join("files");
            let plan = read_plan(&folder)
                .ok_or_else(|| format!("{} is damaged. Reinstall it.", item.name))?
                .plan;
            if plan.strategy == Strategy::Unsupported {
                continue;
            }
            let modio_id = if item.modio_id > 0 {
                item.modio_id
            } else {
                item.local_id
            };
            let (files, base_files) = chosen_files(plan, entry.selected.as_deref());
            mods.push(DeployMod {
                folder: item.folder.clone(),
                name: item.name.clone(),
                pinned: entry.pinned,
                root,
                files,
                base_files,
                modio_id,
                modio_json: fs::read(folder.join("modio.json"))
                    .unwrap_or_else(|_| game_record(item, modio_id).to_string().into_bytes()),
            });
        }
        Ok(mods)
    }

    pub fn preview_deploy(&self) -> Result<DeployPreview> {
        // While a session is open the paks already contain the mods.
        self.require_idle()?;
        let (settings, folders) = self.game()?;
        let switched_off = self.renew_plans(&folders)?;
        let mods = self.deploy_mods()?;
        let prepared = deploy::prepare(&mods, &folders, settings.smart_merge)?;
        let notes = deploy::describe_game_copies(&prepared, &settings.mods_path, false);
        let pinned = deploy::describe_game_copies(&prepared, &settings.mods_path, true);
        let mut preview = prepared.preview;
        preview.warnings.splice(0..0, pinned);
        preview.warnings.extend(notes);
        if !switched_off.is_empty() {
            preview.warnings.push(describe_switched_off(&switched_off));
        }
        Ok(preview)
    }

    /// Nothing may be deployed while any SnowRunner runs: the Mods folder belongs to all of them.
    fn require_no_game(&self) -> Result<()> {
        let running = (self.computer.running)();
        if running.is_empty() {
            return Ok(());
        }
        let list = lock(&self.library).installations.clone();
        let known = running.iter().flatten().find_map(|program| {
            list.iter()
                .find(|item| is_inside(program, &item.install_path))
        });
        Err(match known {
            Some(item) if item.store == StoreId::Other => format!(
                "SnowRunner in {} is running. Close it first.",
                item.install_path
            ),
            Some(item) => {
                let is_shared = is_store_shared(&list, item.store, &item.install_path);
                let place = format!(" in {}", item.install_path);
                format!(
                    "SnowRunner from {}{} is running. Close it first.",
                    store_name(item.store),
                    if is_shared { &place } else { "" }
                )
            }
            None => "SnowRunner is already running. Close it first.".into(),
        })
    }

    /// Puts the mods in place, ready for the game to start. Returns the installation to start.
    pub fn begin_session(&self, modded: bool) -> Result<SessionGame> {
        let _files = lock(&self.files);
        self.require_idle()?;
        self.require_no_game()?;
        if let Err(error) = self.fill_in_profile_file() {
            self.log(&error);
        }
        let active = self.game_to_restore(&lock(&self.library).clone());
        let settings = &active.settings;
        let folders = game::folders(&settings.install_path)?;
        if modded {
            match game::update_state(settings) {
                GameUpdate::None => {}
                GameUpdate::Waiting => {
                    return Err("Steam has an update for SnowRunner waiting, which would replace the modded files. Install it in Steam's downloads first, then start again.".into());
                }
                GameUpdate::Running => {
                    return Err("Steam has started to update SnowRunner. Let it finish in Steam's downloads, then start again.".into());
                }
            }
        }
        // Held until the game is told to start, so that nothing else happens to its saves.
        let (_saves, uncopied) = self.prepare_saves(settings)?;
        let mut game = self.open_session(active.clone());
        let places = Places {
            data: &self.data,
            game: &folders,
            mods_path: &settings.mods_path,
            profile_config_path: &settings.profile_config_path,
            owner: JournalGame {
                store: settings.store,
                install_path: settings.install_path.clone(),
            },
            called: &game.phrase,
        };
        if !modded {
            // Vanilla also means without the mods from the game's own browser.
            if let Err(error) = deploy::apply(Prepared::default(), &places) {
                // What was changed until then is undone after the session.
                self.log(&error);
            }
            self.note_playing(settings, false);
            let mut message = vec![format!("Starting {} without mods", game.phrase)];
            message.extend(uncopied);
            self.set_session(SessionPhase::Starting, false, &message.join(". "));
            return Ok(game);
        }
        self.set_session(SessionPhase::Deploying, true, "Preparing the mods");
        match self.deploy_active_profile(settings, &folders, &places) {
            Ok((mut notes, advice)) => {
                self.note_playing(settings, true);
                notes.extend(uncopied);
                notes.push(advice.clone());
                game.advice = advice;
                let message = format!(
                    "The mods are in place. Starting {}. {}",
                    game.phrase,
                    notes.join(" ")
                );
                self.set_session(SessionPhase::Starting, true, message.trim());
                Ok(game)
            }
            Err(error) => Err(self.undo_failed_start(error)),
        }
    }

    /// Returns what the player should know about the mods that are now in place, and about the start.
    fn deploy_active_profile(
        &self,
        settings: &Settings,
        folders: &GameFolders,
        places: &Places,
    ) -> Result<(Vec<String>, String)> {
        if settings.backup_saves {
            self.back_up_saves(settings)?;
        }
        let switched_off = self.renew_plans(folders)?;
        if !switched_off.is_empty() {
            return Err(format!(
                "{} Start again to play without.",
                describe_switched_off(&switched_off)
            ));
        }
        let mods = self.deploy_mods()?;
        let prepared = deploy::prepare(&mods, folders, settings.smart_merge)?;
        self.log(&format!(
            "Deploying {} mod(s), {} file(s)",
            mods.len(),
            prepared.preview.files
        ));
        for note in &prepared.preview.notes {
            self.log(note);
        }
        // The game would play its own version, which it keeps up to date.
        let pinned = deploy::describe_game_copies(&prepared, &settings.mods_path, true);
        if !pinned.is_empty() {
            return Err(pinned.join(" "));
        }
        let mut notes = deploy::describe_game_copies(&prepared, &settings.mods_path, false);
        notes.extend(prepared.preview.warnings.iter().cloned());
        let is_profile_changed = deploy::apply(prepared, places)?;
        let has_cloud =
            settings.store == StoreId::Epic && settings.launch_mode == LaunchMode::Store;
        // Epic syncs that file with the saves, and sees a change that was not made in the game.
        let is_asked = is_profile_changed && has_cloud;
        Ok((notes, if is_asked { EPIC_CLOUD } else { "" }.into()))
    }

    /// Returns the error for whoever asked for the start. The caller holds `files`, and
    /// [`App::finish_failed_start`] has to follow.
    fn undo_failed_start(&self, error: String) -> String {
        self.log(&error);
        let problem = if deploy::has_journal(&self.data) {
            match self.restore_now("") {
                Ok(Undone::Fully | Undone::ButShared) => return error,
                Ok(Undone::Nothing) => {
                    let problem = "Restoring has to wait until the game is closed.";
                    self.set_session(SessionPhase::Running, true, problem);
                    lock(&self.current).is_unfollowed = true;
                    return format!("{error} {problem}");
                }
                Err(problem) => format!("Restoring also failed: {problem}"),
            }
        } else {
            String::new()
        };
        self.set_session(SessionPhase::Idle, false, "");
        format!("{error} {problem}").trim().into()
    }

    /// Follows the session's game until it closes, then restores. Blocks until there is nothing left to
    /// do, which includes waiting for another game that uses the Mods folder.
    pub fn follow_game(&self, game: &SessionGame, modded: bool, already_running: bool) {
        // Read now: “Restore now” removes the journal.
        let must_restore = modded || deploy::has_journal(&self.data);
        if already_running || self.wait_for_start(game, modded, must_restore) {
            self.follow_running_game(game, modded, must_restore);
        }
        self.finish_waiting();
    }

    /// Returns whether the session's game runs. If not, the session is over, or only waiting.
    fn wait_for_start(&self, game: &SessionGame, modded: bool, must_restore: bool) -> bool {
        // Epic's question can still be open, and holds up the start.
        let tell = |message: &str| {
            let message = format!("{message} {}", game.advice);
            self.step(game, &[Starting], Starting, modded, message.trim());
        };
        let mut uncertain = 0;
        const START_LIMIT: Duration = Duration::from_secs(300);
        use SessionPhase::{Idle, Restoring, Starting};
        let started = Instant::now();
        let mut is_late = false;
        let mut is_other_told = false;
        let mut updating = 0;
        let mut must_retry = false;
        loop {
            // "Restore now" was used.
            if self.phase_of(game) != Some(Starting) {
                return false;
            }
            if !is_late && started.elapsed() > START_LIMIT {
                if !must_restore {
                    self.step(game, &[Starting], Idle, false, "");
                    return false;
                }
                // Steam may be updating the game first. Taking the mods away now would let it start
                // without them, with a save that needs them.
                is_late = true;
                let message = format!("{} has not started yet. SnowMan keeps waiting for it. Use “Restore now” if you do not want to play.", game.capital());
                tell(&message);
            }
            let now = self.who_runs(game);
            if now.is_own {
                // Any game has no path for a moment while it closes.
                uncertain += 1;
                if now.is_certain || uncertain >= 3 {
                    return true;
                }
                std::thread::sleep(POLL);
                continue;
            }
            uncertain = 0;
            if !now.others.is_empty() && !is_other_told {
                is_other_told = true;
                let other = capitalise(&now.others.join(" and "));
                let mut message = format!("{other} was started, not {}.", game.phrase);
                if modded {
                    message += &format!(" The mods are in {}.", game.phrase);
                }
                tell(&message);
            }
            // Twice in a row: Steam also checks the files briefly before a normal start.
            let is_updating = game::update_state(&game.settings) == GameUpdate::Running;
            updating = if is_updating { updating + 1 } else { 0 };
            if modded && (updating >= 2 || must_retry) {
                match self.restore_if_current(game, GAME_IS_UPDATED) {
                    Ok(Undone::Fully | Undone::ButShared) => return false,
                    // It started just now.
                    Ok(Undone::Nothing) => {
                        self.step(game, &[Restoring], Starting, true, "");
                        continue;
                    }
                    Err(error) => {
                        // Steam holds a file. The session stays open, so that a game that starts now
                        // is still followed and restored.
                        self.log(&error);
                        must_retry = true;
                        self.step(
                            game,
                            &[Restoring],
                            Starting,
                            true,
                            "Steam is updating SnowRunner. SnowMan takes the mods out as soon as it can.",
                        );
                    }
                }
            }
            std::thread::sleep(POLL);
        }
    }

    fn follow_running_game(&self, game: &SessionGame, modded: bool, must_restore: bool) {
        use SessionPhase::{Idle, Restoring, Running, Starting};
        self.log(&format!("{} is running", game.capital()));
        loop {
            // From running or restoring if it was started again before it could be restored.
            if !self.step(game, &[Starting, Running, Restoring], Running, modded, "") {
                return;
            }
            let mut others = Vec::new();
            // Steam can start the game twice; only a lasting absence means it was closed.
            let mut absent = 0;
            while absent < 3 {
                std::thread::sleep(POLL);
                let now = self.who_runs(game);
                absent = if now.is_own { 0 } else { absent + 1 };
                if self.phase_of(game) != Some(Running) {
                    return;
                }
                if now.is_own && now.others != others {
                    others = now.others;
                    let message = if others.is_empty() {
                        String::new()
                    } else {
                        format!("{} is running too.", capitalise(&others.join(" and ")))
                    };
                    self.step(game, &[Running], Running, modded, &message);
                }
            }
            if !must_restore {
                self.step(game, &[Running], Idle, false, "");
                return;
            }
            let done = format!(
                "{} has closed. Its files are back to normal.",
                game.capital()
            );
            if self.restore_patiently(game, &done) != Undone::Nothing {
                return;
            }
        }
    }

    /// Does what a start that failed has left to do.
    pub fn finish_failed_start(&self) {
        // Taken by one thread only. Another session, which refused the start, has its own already.
        let game = {
            let mut current = lock(&self.current);
            let is_unfollowed = std::mem::take(&mut current.is_unfollowed);
            current.game.clone().filter(|_| is_unfollowed)
        };
        match game {
            Some(game) => self.follow_game(&game, true, true),
            None => self.finish_waiting(),
        }
    }

    /// Puts back what the games share once no SnowRunner runs any more, and then does what had to wait
    /// for the end of the session. Returns at once if nothing is needed.
    pub fn finish_waiting(&self) {
        self.wait_for_others();
        self.correct_installations();
    }

    fn wait_for_others(&self) {
        use SessionPhase::{Restoring, Waiting};
        // A second thread waits here, and then finds nothing left to do.
        let _only_one = lock(&self.waiter);
        let Some(game) = lock(&self.current).game.clone() else {
            return;
        };
        let mut names: Option<Vec<String>> = None;
        let mut absent = 0;
        loop {
            match self.phase_of(&game) {
                Some(Waiting) => {}
                // “Restore now”, which ends in one of the other phases.
                Some(Restoring) => {
                    std::thread::sleep(POLL);
                    continue;
                }
                _ => return,
            }
            let now = self.who_runs(&game);
            if now.is_none() {
                absent += 1;
            } else {
                absent = 0;
                if names.as_ref().is_some_and(|names| *names != now.names) {
                    let message = self.describe_waiting(&game, &now, "");
                    self.step(&game, &[Waiting], Waiting, true, &message);
                }
                names = Some(now.names);
            }
            // Steam can start the game twice; only a lasting absence means it was closed.
            if absent >= 3 {
                let done = "The other game has closed. Everything is back to normal.";
                if self.restore_patiently(&game, done) == Undone::Nothing {
                    // The session's own game was started again between two attempts.
                    let now = self.who_runs(&game);
                    let message = self.describe_waiting(&game, &now, "");
                    self.step(&game, &[Waiting, Restoring], Waiting, true, &message);
                    names = Some(now.names);
                    absent = 0;
                }
            } else {
                std::thread::sleep(POLL);
            }
        }
    }

    /// The game can hold its files for a moment after it has closed. Gives up after a while; the player
    /// can then use Restore.
    fn restore_patiently(&self, game: &SessionGame, done: &str) -> Undone {
        for _ in 1..10 {
            match self.restore_if_current(game, done) {
                Ok(undone) => return undone,
                Err(error) => {
                    self.log(&error);
                    std::thread::sleep(RETRY);
                }
            }
        }
        self.restore_if_current(game, done).unwrap_or_else(|error| {
            let message = if deploy::is_only_mods_folder_left(&self.data) {
                format!(
                    "The Mods folder could not be restored: {error} Use Restore to try again. {} is back to normal.",
                    game.capital()
                )
            } else {
                format!(
                    "The files of {} could not be restored: {error} Use Restore to try again.",
                    game.phrase
                )
            };
            let from = [SessionPhase::Restoring];
            self.step(game, &from, SessionPhase::Idle, false, &message);
            Undone::Fully
        })
    }

    /// Gives up on a session that cannot be restored, for example because its drive is gone for good.
    pub fn forget_session(&self) -> Result<AppState> {
        {
            let _files = lock(&self.files);
            if self.session().phase != SessionPhase::Idle || !(self.computer.running)().is_empty() {
                return Err("Wait until the game has closed.".into());
            }
            deploy::forget(&self.data)?;
        }
        self.log("The interrupted session was given up");
        self.correct_installations();
        Ok(self.changed())
    }

    /// Restores at the player's wish, or after a failed start, which `why` then says. If the session
    /// is waiting afterwards, [`App::finish_waiting`] has to follow.
    pub fn restore(&self, why: &str) -> Result<AppState> {
        let _files = lock(&self.files);
        let game = self.game_of_session();
        let done = if deploy::is_only_mods_folder_left(&self.data) {
            format!("{why} The Mods folder is back to normal.")
        } else {
            format!("{why} {}", game.is_back_to_normal())
        };
        match self.restore_now(done.trim()) {
            Ok(Undone::Nothing) => Err(format!(
                "{} is still running. Close it first.",
                game.capital()
            )),
            Ok(_) => Ok(self.state()),
            Err(error) => {
                // The error itself goes to whoever asked.
                self.set_session(SessionPhase::Idle, false, "");
                Err(error)
            }
        }
    }

    /// The game of the open session, or else the one that still has to be restored.
    fn game_of_session(&self) -> SessionGame {
        let current = lock(&self.current).game.clone();
        current.unwrap_or_else(|| self.game_to_restore(&lock(&self.library).clone()))
    }

    /// Restores a session, unless it is over by now: then the files belong to nobody, or to the next.
    fn restore_if_current(&self, game: &SessionGame, done: &str) -> Result<Undone> {
        let _files = lock(&self.files);
        if self.phase_of(game).is_none() {
            return Ok(Undone::Fully);
        }
        self.restore_now(done)
    }

    /// Undoes as much of the session as the running games allow. The caller holds `files`. After an
    /// error the session stays in its restoring phase.
    fn restore_now(&self, done: &str) -> Result<Undone> {
        let game = self.game_of_session();
        let now = self.who_runs(&game);
        let is_only_mods_folder_left = deploy::is_only_mods_folder_left(&self.data);
        if now.is_own && !is_only_mods_folder_left {
            return Ok(Undone::Nothing);
        }
        let game = if game.number == 0 {
            self.open_session(game)
        } else {
            game
        };
        if now.is_none() || !is_only_mods_folder_left {
            let message = if is_only_mods_folder_left {
                "Restoring the Mods folder".into()
            } else {
                format!("Restoring the files of {}", game.phrase)
            };
            self.set_session(SessionPhase::Restoring, true, &message);
        }
        let restored = deploy::restore(&self.data, &now.in_use)?;
        if restored.is_waiting {
            let so_far = if done == GAME_IS_UPDATED { done } else { "" };
            let message = self.describe_waiting(&game, &now, so_far);
            let message = format!("{message} {}", restored.notes.join(" "));
            self.set_session(SessionPhase::Waiting, true, message.trim());
            return Ok(Undone::ButShared);
        }
        let message = format!("{done} {}", restored.notes.join(" "));
        self.set_session(SessionPhase::Idle, false, message.trim());
        Ok(Undone::Fully)
    }

    /// Finishes a session that SnowMan did not see the end of. Returns its game if that still runs, and
    /// blocks while another one does.
    pub fn recover(&self) -> Option<SessionGame> {
        let game = {
            let _files = lock(&self.files);
            if !deploy::has_journal(&self.data) {
                return None;
            }
            let game = self.game_of_session();
            if game.number == 0 {
                self.open_session(game)
            } else {
                game
            }
        };
        self.log("Restoring after an interrupted session");
        let done = format!(
            "The last session was interrupted. {}",
            game.is_back_to_normal()
        );
        if self.restore_patiently(&game, &done) == Undone::Nothing {
            let from = [SessionPhase::Idle, SessionPhase::Restoring];
            self.step(&game, &from, SessionPhase::Running, true, "");
            return Some(game);
        }
        self.finish_waiting();
        None
    }

    /// Everything that a start of SnowMan has to do about a session that was interrupted.
    pub fn finish_interrupted_session(&self) {
        if !deploy::has_journal(&self.data) {
            return;
        }
        if let Some(game) = self.recover() {
            self.follow_game(&game, true, true);
        }
    }

    /// Says what is left to put back. `so_far` can say more about the rest.
    fn describe_waiting(&self, game: &SessionGame, running: &Running, so_far: &str) -> String {
        let is_profile_left = !deploy::is_only_mods_folder_left(&self.data);
        let so_far = match (so_far, is_profile_left) {
            ("", false) => format!("{} is back to normal.", game.capital()),
            ("", true) => format!(
                "{} is back to normal, except for its list of mods.",
                game.capital()
            ),
            _ => so_far.into(),
        };
        let rest = if is_profile_left {
            "puts back the list of mods, which that game may use too,"
        } else {
            "tidies the Mods folder"
        };
        let verb = if running.names.len() > 1 { "are" } else { "is" };
        format!(
            "{so_far} SnowMan {rest} when {} {verb} closed.",
            running.names.join(" and ")
        )
    }

    /// Zips the save folder, keeping the last few copies of each account.
    fn back_up_saves(&self, settings: &Settings) -> Result<()> {
        let config = Path::new(&settings.profile_config_path);
        let Some(saves) = config.parent().filter(|_| config.is_file()) else {
            return Ok(());
        };
        let folder = self
            .data
            .join("backups")
            .join("saves")
            .join(account_folder(settings.store, saves));
        fs::create_dir_all(&folder).context(|| "Cannot create the backup folder")?;
        let name = chrono::Local::now()
            .format("saves-%Y%m%d-%H%M%S.zip")
            .to_string();
        let temp = folder.join("saves.tmp");
        let file = fs::File::create(&temp).context(|| "Cannot back up your saves")?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        for path in archive::walk(saves)? {
            let relative = path
                .strip_prefix(saves)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            zip.start_file(relative, zip::write::SimpleFileOptions::default())
                .context(|| "Cannot back up your saves")?;
            let bytes = fs::read(&path).context(|| "Cannot read your saves")?;
            zip.write_all(&bytes)
                .context(|| "Cannot back up your saves")?;
        }
        zip.finish()
            .and_then(|mut f| f.flush().map_err(Into::into))
            .context(|| "Cannot back up your saves")?;
        fs::rename(&temp, folder.join(name)).context(|| "Cannot back up your saves")?;

        let mut backups: Vec<PathBuf> = archive::walk(&folder)?
            .into_iter()
            .filter(|p| archive::has_extension(p, "zip"))
            .collect();
        backups.sort();
        let surplus = backups.len().saturating_sub(SAVE_BACKUPS_KEPT);
        for old in &backups[..surplus] {
            let _ = fs::remove_file(old);
        }
        Ok(())
    }

    /// Where a folder button leads. Folders of SnowMan's own are created when missing.
    pub fn folder(&self, which: &str, key: Option<&str>) -> Result<PathBuf> {
        let settings = self.settings();
        let path = match which {
            "game" => PathBuf::from(settings.install_path),
            "mods" => PathBuf::from(settings.mods_path),
            "data" => self.data.clone(),
            "saveBackups" => {
                let path = self.data.join("backups").join("saves");
                fs::create_dir_all(&path).context(|| "Cannot create the backup folder")?;
                path
            }
            "mod" => {
                let key = key.ok_or("No mod was given.")?;
                let item = self
                    .active_version(key)
                    .ok_or("That mod is no longer installed.")?;
                self.mod_folder(&item).join("files")
            }
            _ => return Err("Unknown folder.".into()),
        };
        if path.is_dir() {
            Ok(path)
        } else {
            Err("That folder does not exist.".into())
        }
    }
}

fn capitalise(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// Names a folder for the save backups of one account of a store.
fn account_folder(store: StoreId, saves: &Path) -> String {
    let store = match store {
        StoreId::Steam => "steam",
        StoreId::Epic => "epic",
        StoreId::Other => "other",
    };
    let name = |path: Option<&Path>| -> String {
        path.and_then(Path::file_name)
            .map_or(String::new(), |n| n.to_string_lossy().into_owned())
    };
    // Steam: …/userdata/<id>/1465360/remote
    let app = saves.parent();
    let is_steam =
        name(Some(saves)).eq_ignore_ascii_case("remote") && name(app) == game::STEAM_APP_ID;
    let account = if is_steam {
        name(app.and_then(Path::parent))
    } else {
        name(Some(saves))
    };
    if !account.is_empty() && account.chars().all(|c| c.is_ascii_alphanumeric()) {
        return format!("{store}-{account}");
    }
    let path = game::text(Some(saves.into())).to_lowercase();
    format!("{store}-{:08x}", crc32fast::hash(path.as_bytes()))
}

/// The list as the UI gets it.
fn describe_installations(list: &[SavedInstallation]) -> Vec<Installation> {
    list.iter()
        .map(|item| Installation {
            id: item.id.clone(),
            store: item.store,
            install_path: item.install_path.clone(),
            name: name_of(list, item.store, &item.install_path),
            phrase: phrase_of(list, item.store, &item.install_path),
            is_found: game::folders(&item.install_path).is_ok(),
            is_detected: item.is_detected,
        })
        .collect()
}

fn describe_switched_off(names: &[String]) -> String {
    format!(
        "Switched off, because they no longer fit this version of the game: {}.",
        names.join(", ")
    )
}

fn name_version(version: &str) -> &str {
    if version.is_empty() {
        "without a number"
    } else {
        version
    }
}

/// What to call an imported file or folder.
fn local_name(source: &Path) -> Result<String> {
    /// Names that authors give to the file whatever the mod is.
    const GENERIC: [&str; 7] = ["pc", "mod", "mods", "files", "initial", "media", "[media]"];
    let text = |name: Option<&std::ffi::OsStr>| name.map(|n| n.to_string_lossy().into_owned());
    let name = if source.is_dir() {
        text(source.file_name())
    } else {
        text(source.file_stem())
    }
    .ok_or("Choose a mod archive or folder.")?;
    let name = nexus_page::tidy_file_name(&name);
    if GENERIC.contains(&name.to_lowercase().as_str()) {
        if let Some(parent) = text(source.parent().and_then(Path::file_name)) {
            return Ok(format!("{parent} - {name}"));
        }
    }
    Ok(name)
}

/// The stored form of a page that the player entered, or nothing if they left it out.
fn read_page(page: &str) -> Result<String> {
    if page.trim().is_empty() {
        Ok(String::new())
    } else {
        nexus_page::read(page)
    }
}

/// The name for an imported mod: that of its file, with a number if another imported mod has it.
fn free_name(library: &Library, wanted: &str, replaces: Option<&str>) -> String {
    let is_taken = |name: &str| {
        let mut others = library
            .mods
            .iter()
            .filter(|m| m.modio_id <= 0 && replaces != Some(&*m.key));
        others.any(|m| {
            // A mod keeps the key of its first name. A new one with that key would overwrite it.
            m.name == name || (replaces.is_none() && m.key == local_key(name))
        })
    };
    let mut name = wanted.to_string();
    let mut number = 2;
    while is_taken(&name) {
        name = format!("{wanted} ({number})");
        number += 1;
    }
    name
}

/// By which other players' SnowMan recognises a file. Empty for a folder.
fn checksum(source: &Path) -> Result<String> {
    if source.is_dir() {
        return Ok(String::new());
    }
    let mut hash = Sha256::new();
    fs::File::open(source)
        .and_then(|mut file| std::io::copy(&mut file, &mut hash))
        .context(|| format!("Cannot read {}", source.display()))?;
    Ok(format!("{:x}", hash.finalize()))
}

/// Takes the settings of a ReShade add-on over to its new version. They are tuned in the game, and
/// would be reset with every update otherwise. With shaders, such a file is a preset: the mod itself.
fn keep_add_on_settings(
    old: &InstallPlan,
    old_files: &Path,
    new: &InstallPlan,
    new_files: &Path,
) -> Result<()> {
    let targets = |plan: &InstallPlan| -> Vec<(String, String, String)> {
        let mut found = Vec::new();
        for component in &plan.components {
            for file in &component.files {
                if let Target::Game { path } = &file.target {
                    found.push((
                        component.id.clone(),
                        path.to_lowercase(),
                        file.source.clone(),
                    ));
                }
            }
        }
        found
    };
    let (old, new) = (targets(old), targets(new));
    let is_add_on_alone = |files: &[(String, String, String)]| {
        files.iter().any(|(_, path, _)| is_add_on(path))
            && !files.iter().any(|(_, path, _)| {
                archive::has_extension(Path::new(path), "fx")
                    || archive::has_extension(Path::new(path), "fxh")
            })
    };
    if !is_add_on_alone(&old) || !is_add_on_alone(&new) {
        return Ok(());
    }
    let count = |files: &[(String, String, String)], wanted: &str| {
        files.iter().filter(|(_, path, _)| path == wanted).count()
    };
    for (part, path, source) in new.iter().filter(|(_, path, _)| path.ends_with(".ini")) {
        let is_only_one = count(&old, path) == 1 && count(&new, path) == 1;
        let same = old
            .iter()
            .find(|(id, target, _)| target == path && (is_only_one || id == part));
        if let Some((_, _, tuned)) = same {
            let tuned = old_files.join(tuned);
            // Whatever is wrong with the old file, the new one is complete.
            if tuned.is_file() {
                let place = new_files.join(source);
                fs::copy(&tuned, &place)
                    .context(|| format!("Cannot keep the settings in {}", tuned.display()))?;
            }
        }
    }
    Ok(())
}

fn local_key(name: &str) -> String {
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(40)
        .collect();
    // The checksum tells names apart that share a slug, such as two in Cyrillic.
    format!(
        "local-{}-{:08x}",
        slug.trim_matches('-'),
        crc32fast::hash(name.as_bytes())
    )
}

/// What plans are made for. `None` while a pak cannot be opened.
fn game_version(folders: &GameFolders) -> Result<Option<String>> {
    /// Raise this when plans hold something new, so that installed mods get it too.
    const PLAN_FORMAT: u32 = 4;
    let content = game_index::content_of(&folders.paks)?;
    // A new version of SnowMan may know better, too.
    let snowman = env!("CARGO_PKG_VERSION");
    Ok(content.map(|content| format!("{content}-{snowman}-{PLAN_FORMAT}")))
}

/// The files that a selection installs, those of the base first, and how many belong to it.
fn chosen_files(plan: InstallPlan, selected: Option<&[String]>) -> (Vec<PlanFile>, usize) {
    let (base, options): (Vec<_>, Vec<_>) = plan
        .components
        .into_iter()
        .filter(|c| InstallPlan::is_on(c, selected))
        // The edits beside a mod pak can be switched off, but are a base to their own options.
        .partition(|c| c.kind == ComponentKind::Base || c.id == GAME_EDITS);
    let base_files = base.iter().map(|c| c.files.len()).sum();
    let files = base.into_iter().chain(options).flat_map(|c| c.files);
    (files.collect(), base_files)
}

fn read_plan(folder: &Path) -> Option<SavedPlan> {
    serde_json::from_slice(&fs::read(folder.join("plan.json")).ok()?).ok()
}

/// Analyses a mod with what can be read of the game.
fn make_plan(files: &Path, title: &str, game: &GameFolders) -> Result<SavedPlan> {
    // First: if the game changes meanwhile, the plan has to count as an old one.
    let version = game_version(game)?;
    let index = GameIndex::cached(&game.paks)?;
    Ok(SavedPlan {
        game: version
            .filter(|_| index.is_complete)
            .unwrap_or_else(|| INCOMPLETE.into()),
        plan: archive::plan(files, title, &index)?,
    })
}

/// Virus scanners briefly lock freshly written files.
fn rename_patiently(from: &Path, to: &Path) -> Result<()> {
    let mut result = fs::rename(from, to);
    for _ in 0..20 {
        if result.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        result = fs::rename(from, to);
    }
    result.context(|| format!("Cannot move {} (is a file in use?)", from.display()))
}

/// Links the game's copy of a mod when it is on the same drive, which needs no extra space.
fn link_folder(source: &Path, dest: &Path) -> Result<()> {
    for file in archive::walk(source)? {
        let relative = file
            .strip_prefix(source)
            .context(|| "Cannot read the mod")?;
        let to = dest.join(relative);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).context(|| "Cannot create the mod's folder")?;
        }
        if fs::hard_link(&file, &to).is_err() {
            fs::copy(&file, &to).context(|| format!("Cannot copy {}", file.display()))?;
        }
    }
    Ok(())
}

/// The record the game expects beside a mod's paks, built from what is known.
fn game_record(item: &LibraryMod, id: i64) -> Value {
    let logo = json!({
        "filename": "", "original": item.thumbnail_url, "thumb_320x180": item.thumbnail_url,
        "thumb_640x360": item.thumbnail_url, "thumb_1280x720": item.thumbnail_url
    });
    let tags: Vec<Value> = item
        .tags
        .iter()
        .map(|t| json!({ "name": t, "date_added": 0 }))
        .collect();
    json!({
        "id": id, "game_id": modio::GAME_ID, "status": 1, "visible": 1,
        "submitted_by": { "id": 0, "name_id": "", "username": item.author, "date_online": 0,
            "avatar": {}, "timezone": "", "language": "", "profile_url": "" },
        "date_added": 0, "date_updated": 0, "date_live": 0, "maturity_option": 0,
        "logo": logo, "homepage_url": null, "name": item.name, "name_id": item.key,
        "summary": item.summary, "description": "", "description_plaintext": "",
        "metadata_blob": null, "profile_url": item.profile_url,
        "media": { "youtube": [], "sketchfab": [], "images": [] },
        "modfile": { "id": item.file_id, "mod_id": id, "date_added": 0,
            "date_scanned": 0, "virus_status": 0, "virus_positive": 0, "virustotal_hash": null,
            "filesize": item.size_bytes, "filehash": { "md5": "" }, "filename": "",
            "version": item.version, "changelog": null, "metadata_blob": null,
            "download": { "binary_url": "", "date_expires": 0 } },
        "dependencies": false, "metadata_kvp": [], "tags": tags,
        "stats": { "mod_id": id, "downloads_total": 0, "subscribers_total": 0 }
    })
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
