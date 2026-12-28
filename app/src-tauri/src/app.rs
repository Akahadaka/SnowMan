//! Ties the parts together. Knows nothing about windows or Tauri, so it can be tested on its own.

use crate::analyse::{ComponentKind, InstallPlan, PlanFile, Strategy, Target, GAME_EDITS};
use crate::archive;
use crate::catalog::Catalog;
use crate::deploy::{self, DeployMod, Places, Prepared};
use crate::error::{Context, Result};
use crate::game::{self, GameFolders};
use crate::game_index::{self, GameIndex};
use crate::library::{read_profile_code, version_folder, Library, Reach, SharedMod, SharedOutcome};
use crate::logs::{self, LogPlaces, ModFiles};
use crate::model::{
    AccountState, AppState, CatalogMod, DeployPreview, DetectedGame, GameUpdate, ImportFailure,
    ImportResult, LibraryMod, LogFile, LogText, ModDetails, ModVersion, ModVersions, Session,
    SessionPhase, Settings, SharedModPreview, SharedModStatus, SharedProfilePreview, TaskPhase,
    TaskProgress,
};
use crate::modio::{self, Credentials};
use crate::secrets::{self, Secret};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Mod folders need a number. These lie far above any that mod.io has given out.
const LOCAL_ID_BASE: i64 = 900_000_000;
const SAVE_BACKUPS_KEPT: usize = 10;
const MAX_LOG: u64 = 1 << 20;
const MAX_PROFILE_FILE: u64 = 1 << 20;
/// How often to look whether the game or an update of it runs.
const POLL: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 2000 });
const GAME_IS_UPDATED: &str = "Steam is updating SnowRunner, which replaces the modded files, so the mods were taken out first. Let Steam finish, then press Start modded again. If Steam starts the game by itself, close it: it runs without your mods.";

/// What [`App::watch_game_version`] has seen of the game.
#[derive(Default)]
pub struct GameWatch {
    seen: Option<String>,
    /// The version that the plans were last renewed for.
    renewed: Option<String>,
}

pub enum Event {
    State(Box<AppState>),
    Progress(TaskProgress),
    /// A profile file was opened from Explorer. The UI fetches it when it is ready.
    ProfileOpened,
}

type Emit = Box<dyn Fn(Event) + Send + Sync>;

pub struct App {
    pub data: PathBuf,
    documents: PathBuf,
    secret_service: String,
    library: Mutex<Library>,
    credentials: Mutex<Credentials>,
    session: Mutex<Session>,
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
    emit: Emit,
}

/// The full plan with its file lists, kept beside the mod's files.
#[derive(Serialize, Deserialize)]
struct SavedPlan {
    /// Identifies the game version the plan was made for.
    game: String,
    plan: InstallPlan,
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
        emit: Emit,
    ) -> Result<Self> {
        fs::create_dir_all(data.join("mods")).context(|| "Cannot create SnowMan's data folder")?;
        let catalog = Catalog::open(&data)?;
        let app = Self {
            library: Mutex::new(Library::load(&data)?),
            credentials: Mutex::new(secrets::load(&secret_service)),
            session: Mutex::default(),
            busy: Mutex::default(),
            switched_off: Mutex::default(),
            files: Mutex::default(),
            revision: Mutex::default(),
            opened_profile: Mutex::default(),
            data,
            documents,
            secret_service,
            catalog,
            emit,
        };
        app.log("SnowMan started");
        app.remove_leftovers();
        app.find_game_on_first_start();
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

    fn find_game_on_first_start(&self) {
        if !lock(&self.library).settings.install_path.is_empty() {
            return;
        }
        if let Some(found) = self.detect_games().into_iter().next() {
            let mut library = lock(&self.library);
            library.settings.install_path = found.install_path;
            library.settings.store = found.store;
            library.settings.mods_path = found.mods_path;
            library.settings.profile_config_path = found.profile_config_path;
            let _ = library.save(&self.data);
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
        let folders = game::folders(&library.settings.install_path);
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
        let session = lock(&self.session).clone();
        let credentials = lock(&self.credentials).clone();
        let problem = game::folders(&library.settings.install_path).err();
        let mut mods = library.mods.clone();
        for item in &mut mods {
            item.update_available = item.modio_id > 0
                && self
                    .newest_known(&library, item.modio_id)
                    .is_some_and(|newest| newest > item.file_id);
        }
        AppState {
            revision: *revision,
            game_update: game::update_state(&library.settings),
            mods_path_problem: game::mods_path_problem(
                &library.settings.mods_path,
                &self.documents,
            ),
            needs_restore: session.phase == SessionPhase::Idle && deploy::has_journal(&self.data),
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
        state
    }

    /// Changes the library, saves it and tells the UI. Nothing is kept if the change fails.
    pub fn edit(&self, change: impl FnOnce(&mut Library) -> Result<()>) -> Result<AppState> {
        {
            let mut library = lock(&self.library);
            let mut next = library.clone();
            change(&mut next)?;
            next.save(&self.data)?;
            *library = next;
        }
        Ok(self.changed())
    }

    pub fn settings(&self) -> Settings {
        lock(&self.library).settings.clone()
    }

    pub fn detect_games(&self) -> Vec<DetectedGame> {
        game::detect(&self.documents)
    }

    pub fn update_settings(&self, settings: Settings) -> Result<AppState> {
        self.require_idle()?;
        self.edit(|l| {
            l.settings = settings;
            Ok(())
        })
    }

    pub fn session(&self) -> Session {
        lock(&self.session).clone()
    }

    fn set_session(&self, phase: SessionPhase, modded: bool, message: &str) -> AppState {
        *lock(&self.session) = Session {
            phase,
            modded,
            message: message.into(),
        };
        if !message.is_empty() {
            self.log(message);
        }
        self.changed()
    }

    fn require_idle(&self) -> Result<()> {
        if self.session().phase == SessionPhase::Idle && !deploy::has_journal(&self.data) {
            return Ok(());
        }
        Err("Wait until the game has closed and its files are restored.".into())
    }

    fn game(&self) -> Result<(Settings, GameFolders)> {
        let settings = self.settings();
        let folders = game::folders(&settings.install_path)?;
        Ok((settings, folders))
    }

    /// Tells the UI when Steam announces, starts or finishes an update of the game, and analyses the
    /// mods again when the game has changed. Never returns.
    pub fn watch_game(&self) {
        let mut watch = GameWatch::default();
        let mut known = game::update_state(&self.settings());
        loop {
            std::thread::sleep(POLL * 2);
            let now = game::update_state(&self.settings());
            if now != known {
                known = now;
                self.log(&format!("Steam update of the game: {now:?}"));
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
            .and_then(|(_, folders)| game_version(&folders))
            .ok()
            .filter(|_| is_settled);
        let is_new = version.is_some() && version == watch.seen && version != watch.renewed;
        let are_free = || {
            let game = self.game();
            game.is_ok_and(|(_, folders)| game_index::are_paks_free(&folders.paks))
        };
        if is_new && are_free() {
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
        let plan = write_plan(staging, files, &origin.name, folders)?;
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
            folder: String::new(),
            version: origin.version.clone(),
            thumbnail_url: origin.thumbnail_url.clone(),
            profile_url: origin.profile_url.clone(),
            tags: origin.tags.clone(),
            installed_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            size_bytes: archive::folder_size(files),
            plan: plan.summary(),
            update_available: false,
        };

        let _files = lock(&self.files);
        self.require_idle()?;
        // Never on top of an older copy: whatever happens here, the library names a complete folder.
        item.folder = self.unused_folder(&version_folder(&origin.key, origin.file_id));
        let place = self.mod_folder(&item);
        rename_patiently(staging, &place)?;
        self.log(&format!(
            "Installed {} {} as {:?}",
            item.name, item.version, item.plan.strategy
        ));
        let result = self.edit(|l| {
            l.put_mod(item);
            l.place(&origin.key, origin.file_id, reach)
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
        let has_file = |file: &PlanFile| folder.join("files").join(&file.source).is_file();
        read_plan(&folder).is_some_and(|p| {
            p.plan
                .components
                .iter()
                .flat_map(|c| &c.files)
                .all(has_file)
        })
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

    /// The installed mod that importing this file or folder would replace.
    pub fn find_local_mod(&self, path: &str) -> Option<String> {
        let key = local_key(&local_name(Path::new(path)).ok()?);
        lock(&self.library).newest(&key).map(|m| m.name.clone())
    }

    /// Imports an archive or folder. Without `replace`, a mod of the same name is kept beside it.
    pub fn import_local(&self, path: &str, replace: bool) -> Result<AppState> {
        self.game()?;
        let source = Path::new(path);
        let wanted = local_name(source)?;
        let mut name = wanted.clone();
        let mut number = 2;
        while !replace && lock(&self.library).newest(&local_key(&name)).is_some() {
            name = format!("{wanted} ({number})");
            number += 1;
        }
        let origin = Origin {
            key: local_key(&name),
            name,
            summary: "Imported from this computer.".into(),
            author: String::new(),
            modio_id: 0,
            file_id: 0,
            version: String::new(),
            thumbnail_url: String::new(),
            profile_url: String::new(),
            tags: Vec::new(),
            record: None,
        };
        let _busy = self.start(&origin.key, "This mod is already being installed.")?;
        self.progress(&origin.key, &origin.name, TaskPhase::Extracting, 0, 0);
        let profile = self.active_profile();
        let result = self.install(&origin, Reach::Update(Some(&profile)), |_, files| {
            archive::import(source, files)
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
        let status = |wanted: &SharedMod| {
            if wanted.id <= 0 {
                return SharedModStatus::Unavailable;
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
                .map(|wanted| SharedModPreview {
                    status: status(wanted),
                    name: wanted.name.clone(),
                    version: wanted.version.clone(),
                    pinned: wanted.pinned,
                    enabled: wanted.enabled,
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
        for wanted in shared.mods {
            let error = match self.fetch_shared(&wanted, &profile) {
                Ok(note) => {
                    result.notes.extend(note);
                    None
                }
                Err(error) => Some(error),
            };
            let key = modio_key(wanted.id);
            if lock(&self.library).is_in_profile(&profile, &key) {
                let mut added = SharedOutcome::default();
                self.edit(|l| {
                    added = l.add_shared(&profile, &key, &wanted)?;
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
                    name: wanted.name,
                    error,
                });
            }
        }
        Ok(result)
    }

    /// Adds a shared mod to a profile, in the same version if possible. Other profiles keep theirs.
    /// Returns what is different, if anything.
    fn fetch_shared(&self, wanted: &SharedMod, profile: &str) -> Result<Option<String>> {
        if wanted.id <= 0 {
            return Err(
                "This mod is not from mod.io. Ask for the file and import it yourself.".into(),
            );
        }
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
    /// Returns whether an enabled mod had to be switched off.
    fn renew_plan(&self, item: &LibraryMod, folders: &GameFolders, version: &str) -> Result<bool> {
        let folder = self.mod_folder(item);
        if read_plan(&folder).is_some_and(|p| p.game == version) {
            return Ok(false);
        }
        // With half of the files replaced, a good mod can look like one that does not fit.
        if game::update_state(&self.settings()) == GameUpdate::Running {
            return Err("Steam is updating SnowRunner. Let it finish first.".into());
        }
        let plan = write_plan(&folder, &folder.join("files"), &item.name, folders)
            .context(|| format!("{} is damaged. Reinstall it", item.name))?;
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
        let mut switched_off = std::mem::take(&mut *lock(&self.switched_off));
        for entry in &library.active().mods {
            let Some(item) = library.find(&entry.key, entry.file_id) else {
                continue;
            };
            match self.renew_plan(item, folders, &version) {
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
            let library = lock(&self.library).clone();
            let Some(item) = library.find(&key, file_id) else {
                continue;
            };
            let result = game_version(&folders).and_then(|v| self.renew_plan(item, &folders, &v));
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
            let is_old = read_plan(&self.mod_folder(&item)).is_some_and(|p| p.game != version);
            if is_old {
                self.renew_plan(&item, &folders, &version)?;
                return Err("The options of this mod were just renewed. Please check them.".into());
            }
        }
        self.edit(|l| l.set_selection(key, selected))
    }

    pub fn set_enabled(&self, key: &str, enabled: bool) -> Result<AppState> {
        let item = self.active_version(key);
        if let Some(item) = item.filter(|m| enabled && m.plan.strategy == Strategy::Unsupported) {
            // The game or SnowMan may have been updated since this was decided.
            if let (Ok(()), Ok((_, folders))) = (self.require_idle(), self.game()) {
                self.renew_plan(&item, &folders, &game_version(&folders)?)?;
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
            let selected = entry.selected.as_deref();
            let modio_id = if item.modio_id > 0 {
                item.modio_id
            } else {
                LOCAL_ID_BASE + i64::from(crc32fast::hash(item.key.as_bytes()) % 99_999_999)
            };
            let (base, options): (Vec<_>, Vec<_>) = plan
                .components
                .into_iter()
                .filter(|c| InstallPlan::is_on(c, selected))
                // The edits beside a mod pak can be switched off, but are a base to their own options.
                .partition(|c| c.kind == ComponentKind::Base || c.id == GAME_EDITS);
            mods.push(DeployMod {
                folder: item.folder.clone(),
                name: item.name.clone(),
                pinned: entry.pinned,
                root,
                base_files: base.iter().map(|c| c.files.len()).sum(),
                files: base
                    .into_iter()
                    .chain(options)
                    .flat_map(|c| c.files)
                    .collect(),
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

    /// Puts the mods in place, ready for the game to start.
    pub fn begin_session(&self, modded: bool) -> Result<()> {
        let _files = lock(&self.files);
        self.require_idle()?;
        if game::is_running() {
            return Err("SnowRunner is already running. Close it first.".into());
        }
        let (settings, folders) = self.game()?;
        if modded {
            match game::update_state(&settings) {
                GameUpdate::None => {}
                GameUpdate::Waiting => {
                    return Err("Steam has an update for SnowRunner waiting, which would replace the modded files. Install it in Steam's downloads first, then start again.".into());
                }
                GameUpdate::Running => {
                    return Err("Steam has started to update SnowRunner. Let it finish in Steam's downloads, then start again.".into());
                }
            }
        }
        let places = Places {
            data: &self.data,
            game: &folders,
            mods_path: &settings.mods_path,
            profile_config_path: &settings.profile_config_path,
        };
        if !modded {
            // Vanilla also means without the mods from the game's own browser.
            if let Err(error) = deploy::apply(Prepared::default(), &places) {
                self.log(&error);
            }
            self.set_session(
                SessionPhase::Starting,
                false,
                "Starting the game without mods",
            );
            return Ok(());
        }
        self.set_session(SessionPhase::Deploying, true, "Preparing the mods");
        let result = (|| {
            if settings.backup_saves {
                self.back_up_saves(&settings)?;
            }
            let switched_off = self.renew_plans(&folders)?;
            if !switched_off.is_empty() {
                return Err(format!(
                    "{} Start again to play without.",
                    describe_switched_off(&switched_off)
                ));
            }
            let mods = self.deploy_mods()?;
            let prepared = deploy::prepare(&mods, &folders, settings.smart_merge)?;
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
            deploy::apply(prepared, &places)?;
            Ok(notes)
        })();
        match result {
            Ok(notes) => {
                let message = format!(
                    "The mods are in place. Starting the game. {}",
                    notes.join(" ")
                );
                self.set_session(SessionPhase::Starting, true, message.trim());
                Ok(())
            }
            Err(error) => {
                self.log(&error);
                self.set_session(SessionPhase::Idle, false, "");
                Err(error)
            }
        }
    }

    /// Whether SnowMan has to stay open to put the game back afterwards.
    pub fn has_open_session(&self) -> bool {
        self.session().phase != SessionPhase::Idle && deploy::has_journal(&self.data)
    }

    /// Follows the game until it closes, then restores. Blocks for the whole session.
    pub fn follow_game(&self, modded: bool, already_running: bool) {
        const START_LIMIT: Duration = Duration::from_secs(300);
        // Read now: “Restore now” removes the journal.
        let must_restore = modded || deploy::has_journal(&self.data);
        let started = Instant::now();
        let mut running = already_running;
        let mut is_late = false;
        let mut updating = 0;
        let mut must_retry = false;
        while !running {
            // "Restore now" was used.
            if self.session().phase != SessionPhase::Starting {
                return;
            }
            if !is_late && started.elapsed() > START_LIMIT {
                if !must_restore {
                    break;
                }
                // Steam may be updating the game first. Taking the mods away now would let it start
                // without them, with a save that needs them.
                is_late = true;
                self.set_session(
                    SessionPhase::Starting,
                    modded,
                    "The game has not started yet. SnowMan keeps waiting for it. Use “Restore now” if you do not want to play.",
                );
            }
            running = game::is_running();
            if !running {
                // Twice in a row: Steam also checks the files briefly before a normal start.
                let is_updating = game::update_state(&self.settings()) == GameUpdate::Running;
                updating = if is_updating { updating + 1 } else { 0 };
                if modded && (updating >= 2 || must_retry) {
                    let Err(error) = self.try_restore(GAME_IS_UPDATED) else {
                        return;
                    };
                    // Steam holds a file. The session stays open, so that a game that starts now is
                    // still followed and restored.
                    self.log(&error);
                    must_retry = true;
                    self.set_session(
                        SessionPhase::Starting,
                        true,
                        "Steam is updating SnowRunner. SnowMan takes the mods out as soon as it can.",
                    );
                }
                std::thread::sleep(POLL);
            }
        }
        if running {
            self.log("The game is running");
            self.set_session(SessionPhase::Running, modded, "");
            // Steam can start the game twice; only a lasting absence means it was closed.
            let mut absent = 0;
            while absent < 3 {
                std::thread::sleep(POLL);
                absent = if game::is_running() { 0 } else { absent + 1 };
                if self.session().phase != SessionPhase::Running {
                    return;
                }
            }
        }
        if must_restore {
            self.restore_patiently("The game has closed. Its files are back to normal.");
        } else {
            self.set_session(SessionPhase::Idle, false, "");
        }
    }

    /// The game can hold its files for a moment after it has closed.
    fn restore_patiently(&self, message: &str) {
        for attempt in 1.. {
            match self.try_restore(message) {
                Ok(_) => return,
                Err(error) if attempt == 10 => {
                    self.set_session(
                        SessionPhase::Idle,
                        false,
                        &format!("The game files could not be restored: {error} Use Restore to try again."),
                    );
                    return;
                }
                Err(error) => {
                    self.log(&error);
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
    }

    /// Gives up on a session that cannot be restored, for example because its drive is gone for good.
    pub fn forget_session(&self) -> Result<AppState> {
        let _files = lock(&self.files);
        if self.session().phase != SessionPhase::Idle || game::is_running() {
            return Err("Wait until the game has closed.".into());
        }
        deploy::forget(&self.data)?;
        self.log("The interrupted session was given up");
        Ok(self.changed())
    }

    pub fn restore(&self, message: &str) -> Result<AppState> {
        if game::is_running() {
            return Err("SnowRunner is still running. Close it first.".into());
        }
        let result = self.try_restore(message);
        if result.is_err() {
            // The error itself goes to whoever asked.
            self.set_session(SessionPhase::Idle, false, "");
        }
        result
    }

    /// The session stays in its restoring phase when this fails.
    fn try_restore(&self, message: &str) -> Result<AppState> {
        let _files = lock(&self.files);
        if game::is_running() {
            return Err("SnowRunner is still running.".into());
        }
        self.set_session(SessionPhase::Restoring, true, "Restoring the game files");
        let notes = deploy::restore(&self.data)?;
        let message = if notes.is_empty() {
            message.to_string()
        } else {
            format!("{message} {}", notes.join(" "))
        };
        Ok(self.set_session(SessionPhase::Idle, false, &message))
    }

    /// Finishes a session that SnowMan did not see the end of. Returns true if the game still runs.
    pub fn recover(&self) -> bool {
        if !deploy::has_journal(&self.data) {
            return false;
        }
        if game::is_running() {
            self.set_session(SessionPhase::Running, true, "");
            return true;
        }
        self.log("Restoring after an interrupted session");
        self.restore_patiently(
            "The last session was interrupted. The game files are back to normal.",
        );
        false
    }

    /// Zips the save folder, keeping the last few copies.
    fn back_up_saves(&self, settings: &Settings) -> Result<()> {
        let config = Path::new(&settings.profile_config_path);
        let Some(saves) = config.parent().filter(|_| config.is_file()) else {
            return Ok(());
        };
        let folder = self.data.join("backups").join("saves");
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
    if GENERIC.contains(&name.to_lowercase().as_str()) {
        if let Some(parent) = text(source.parent().and_then(Path::file_name)) {
            return Ok(format!("{parent} - {name}"));
        }
    }
    Ok(name)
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

fn game_version(folders: &GameFolders) -> Result<String> {
    /// Raise this when plans hold something new, so that installed mods get it too.
    const PLAN_FORMAT: u32 = 3;
    // A new version of SnowMan may know better, too.
    Ok(format!(
        "{}-{}-{PLAN_FORMAT}",
        game_index::version_of(&folders.paks)?,
        env!("CARGO_PKG_VERSION")
    ))
}

fn read_plan(folder: &Path) -> Option<SavedPlan> {
    serde_json::from_slice(&fs::read(folder.join("plan.json")).ok()?).ok()
}

fn write_plan(folder: &Path, files: &Path, title: &str, game: &GameFolders) -> Result<InstallPlan> {
    // First: if the game changes meanwhile, the plan has to count as an old one.
    let version = game_version(game)?;
    let index = GameIndex::cached(&game.paks)?;
    let saved = SavedPlan {
        game: version,
        plan: archive::plan(files, title, &index)?,
    };
    let bytes = serde_json::to_vec(&saved).context(|| "Cannot save the mod's plan")?;
    deploy::write_atomic(&folder.join("plan.json"), &bytes)?;
    Ok(saved.plan)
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
