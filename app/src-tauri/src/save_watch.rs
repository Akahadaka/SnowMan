//! The part of [`App`] that copies saves as the game makes them, and goes back to one once the game is
//! closed. "The game" is always the one that owns the save folder.

use super::{lock, App, Event, SessionGame};
use crate::deploy;
use crate::error::{Context, Result};
use crate::installations::{is_inside, name_of, phrase_of, SavedInstallation};
use crate::library::Library;
use crate::model::{
    GoingBack, GoingBackPhase, SaveFolder, SaveList, SaveNotice, SaveReason, SaveSlot, SavesStatus,
    SessionPhase, Settings, StoreId,
};
use crate::save_folder::{self, MapNames, Stamps};
use crate::save_list::{describe, SlotNow};
use crate::save_manager::{self, Failure, Recovered, Request};
use crate::save_store::{hashes, Draft, PlayedMod, SaveStore, StoredCopy};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const fn time(normal: u64, in_tests: u64) -> Duration {
    Duration::from_millis(if cfg!(test) { in_tests } else { normal })
}

/// How long a slot has to stay the same before it is copied. The game writes a save in several steps.
const QUIET: Duration = time(3_000, 40);
/// How long the store gets to upload its files after the game has closed. Steam began after 11 seconds.
const CLOUD_PAUSE: Duration = time(30_000, 700);
/// The game reads its saves about 44 seconds after its start. Until then map files that Steam brought
/// back can be removed.
const BEFORE_READING: Duration = time(35_000, 900);
/// A slot that cannot be copied for longer than this is worth a message.
const PATIENCE: Duration = time(20_000, 100);
/// A slot that still cannot be copied then does not keep SnowMan from closing.
const GIVE_UP: Duration = time(60_000, 1000);
/// How often in a row the game has to be gone, or not known for sure, until that counts.
const LASTING: u8 = 3;
/// The game's last files can have a later date than the moment when it was seen to close.
const LAST_FILES: i64 = 15;
const STORE_LIMIT: u64 = 2 << 30;
const FREE_SPACE: u64 = 500 << 20;

const FOLDER_GONE: &str =
    "The save folder of this copy is not there. Is the game still in SnowMan's list?";

/// What the save manager remembers. `work` is taken after `files`, never before it, and `board` last.
pub struct Saves {
    root: PathBuf,
    /// Held for a whole copy, clean-up or going back.
    work: Mutex<Work>,
    board: Mutex<Board>,
    playing: Mutex<Option<Playing>>,
    maps: Mutex<Option<MapNames>>,
}

pub(super) struct Work {
    store: SaveStore,
    folders: HashMap<String, Watched>,
    is_tidied: bool,
    /// The setting at the last look.
    may_copy: bool,
}

/// What every page shows, and what decides whether SnowMan can be closed.
#[derive(Default)]
struct Board {
    revision: u64,
    wish: Option<Wish>,
    /// Why an interrupted change is not undone yet.
    recovering: Option<GoingBack>,
    notice: Option<SaveNotice>,
    is_busy: bool,
    is_game_running: bool,
}

/// A copy that the player wants to go back to.
struct Wish {
    folder: String,
    shown: GoingBack,
}

#[derive(Default)]
struct Watched {
    slots: HashMap<u8, WatchedSlot>,
    has_looked: bool,
    game: Game,
    absent: u8,
    uncertain: u8,
    closed: Option<Instant>,
    /// Set for as long as files that Steam brought back can still be removed.
    opened: Option<Instant>,
    /// Why slots are not copied. 0 stands for the folder.
    problems: BTreeMap<u8, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Game {
    /// SnowMan has only just started.
    #[default]
    Unknown,
    Closed,
    Runs,
}

struct WatchedSlot {
    seen: Stamps,
    since: Instant,
    /// Nothing has to be done until it changes.
    is_done: bool,
    /// The slot equals the copy that it was last seen to equal.
    is_equal: bool,
    /// It was there when SnowMan first looked.
    is_found: bool,
}

/// Whether a game that uses a save folder runs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Runs {
    No,
    /// Windows does not say which game it is.
    Perhaps,
    Yes,
}

/// A save folder and the installations that use it.
#[derive(Clone)]
struct Place {
    id: String,
    saves: PathBuf,
    users: Vec<SavedInstallation>,
}

/// What SnowMan has started last. Kept on disk, as it can be closed meanwhile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Playing {
    folder: String,
    /// Unix seconds.
    started: i64,
    ended: Option<i64>,
    /// Empty without mods.
    mods: Vec<PlayedMod>,
}

/// Why a slot was not copied.
enum NotCopied {
    /// It may work the next time.
    Yet(String),
    /// It will not before the slot changes.
    Broken(String),
}

impl Saves {
    pub fn open(data: &Path) -> Self {
        let root = data.join("saves");
        let playing = fs::read(root.join("playing.json")).ok();
        Self {
            work: Mutex::new(Work {
                store: SaveStore::open(&root),
                folders: HashMap::new(),
                is_tidied: false,
                may_copy: false,
            }),
            board: Mutex::default(),
            playing: Mutex::new(playing.and_then(|b| serde_json::from_slice(&b).ok())),
            maps: Mutex::default(),
            root,
        }
    }

    fn save_playing(&self, playing: Playing) -> Result<()> {
        let mut own = lock(&self.playing);
        fs::create_dir_all(&self.root).context(|| "Cannot create the folder for saves")?;
        let bytes = serde_json::to_vec(&playing).context(|| "Cannot save what is played")?;
        *own = Some(playing);
        deploy::write_atomic(&self.root.join("playing.json"), &bytes)
    }

    /// The mods that a save of this time was played with, if SnowMan started that game.
    fn mods_at(&self, folder: &str, time: Option<SystemTime>) -> Option<Vec<PlayedMod>> {
        let playing = lock(&self.playing).clone()?;
        let time = time?.duration_since(UNIX_EPOCH).ok()?.as_secs();
        let time = i64::try_from(time).ok()?;
        let is_in = playing.folder == folder
            && time >= playing.started - 1
            && playing.ended.is_none_or(|end| time <= end + LAST_FILES);
        is_in.then_some(playing.mods)
    }

    fn status(&self) -> SavesStatus {
        let mut board = lock(&self.board);
        board.revision += 1;
        let wish = board.wish.as_ref().map(|w| w.shown.clone());
        SavesStatus {
            revision: board.revision,
            going_back: board.recovering.clone().or(wish),
            notice: board.notice.clone(),
        }
    }

    fn tell(&self, is_error: bool, can_start: bool, message: &str) {
        lock(&self.board).notice = Some(SaveNotice {
            is_error,
            can_start,
            message: message.into(),
        });
    }

    fn wished(&self) -> Option<(String, String)> {
        let board = lock(&self.board);
        let wish = board.wish.as_ref()?;
        Some((wish.shown.copy_id.clone(), wish.folder.clone()))
    }

    /// Copies that must not be cleaned up at the moment.
    fn in_use(&self) -> Vec<String> {
        let journal = save_manager::journal(&self.root).ok().flatten();
        let journal = journal.into_iter().flat_map(|j| [j.target, j.before]);
        journal.chain(self.wished().map(|(id, _)| id)).collect()
    }
}

impl Watched {
    /// Notes whether the game runs. Returns true when it has only just been started.
    fn note_game(&mut self, runs: Runs) -> bool {
        self.uncertain = if runs == Runs::Perhaps {
            self.uncertain.saturating_add(1)
        } else {
            0
        };
        self.absent = if runs == Runs::No {
            self.absent.saturating_add(1)
        } else {
            0
        };
        // Any game has no path for a moment while it closes.
        if runs == Runs::Yes || self.uncertain >= LASTING {
            let is_new = self.game == Game::Closed;
            if is_new {
                self.opened = Some(Instant::now());
            }
            self.game = Game::Runs;
            return is_new;
        }
        // Steam can start the game twice; only a lasting absence means it was closed.
        if self.absent >= LASTING && self.game == Game::Runs {
            self.game = Game::Closed;
            self.closed = Some(Instant::now());
            self.opened = None;
        } else if runs == Runs::No && self.game == Game::Unknown {
            self.game = Game::Closed;
        }
        false
    }

    fn is_cloud_busy(&self) -> bool {
        self.closed.is_some_and(|at| at.elapsed() < CLOUD_PAUSE)
    }

    /// Whether SnowMan has to stay open for this folder.
    fn is_busy(&self) -> bool {
        let is_pending = |s: &WatchedSlot| !s.is_done && s.since.elapsed() < GIVE_UP;
        let has_just_closed = self.closed.is_some_and(|at| at.elapsed() < QUIET * 3);
        self.game == Game::Runs || has_just_closed || self.slots.values().any(is_pending)
    }
}

impl App {
    /// Copies saves for as long as SnowMan runs. Never returns.
    pub fn watch_saves(&self) {
        loop {
            self.look_after_saves();
            std::thread::sleep(super::POLL);
        }
    }

    /// One round: finishes what was interrupted, copies what is new, and goes back if it is time to.
    pub(super) fn look_after_saves(&self) {
        let places = self.save_places();
        let running = (self.computer.running)();
        let mut work = lock(&self.saves.work);
        let mut has_changed = self.recover_save(&mut work, &places, &running);
        if !work.is_tidied && !save_manager::has_journal(&self.saves.root) {
            work.is_tidied = true;
            work.store.collect();
        }
        let may_copy = self.settings().copy_saves;
        if may_copy && !work.may_copy {
            // Those that were left alone are due now.
            let slots = work.folders.values_mut().flat_map(|f| f.slots.values_mut());
            slots.for_each(|slot| slot.is_done = false);
        }
        work.may_copy = may_copy;
        for place in &places {
            has_changed |= self.look_after_folder(&mut work, place, &running);
        }
        has_changed |= self.follow_wish(&mut work, &places);
        self.note_end_of_playing(&work, &places);
        {
            let mut board = lock(&self.saves.board);
            let is_running = |f: &Watched| f.game == Game::Runs;
            board.is_game_running = may_copy && work.folders.values().any(is_running);
            board.is_busy = (may_copy && work.folders.values().any(Watched::is_busy))
                || board.wish.is_some()
                || board.recovering.is_some();
        }
        drop(work);
        if has_changed {
            self.saves_changed();
        }
    }

    /// Whether a save is being played, copied or put back.
    pub fn has_save_work(&self) -> bool {
        lock(&self.saves.board).is_busy
    }

    /// Whether SnowMan has to stay open to put the game back, or to copy the saves of a game that runs.
    pub fn is_playing(&self) -> bool {
        self.session().phase != SessionPhase::Idle || lock(&self.saves.board).is_game_running
    }

    pub fn has_steam_game(&self) -> bool {
        let library = lock(&self.library);
        library
            .installations
            .iter()
            .any(|i| i.store == StoreId::Steam)
    }

    fn saves_changed(&self) -> SavesStatus {
        let status = self.saves.status();
        (self.emit)(Event::Saves(status.clone()));
        status
    }

    pub fn saves_status(&self) -> SavesStatus {
        self.saves.status()
    }

    /// The save folders of all installations, each once.
    fn save_places(&self) -> Vec<Place> {
        let library = lock(&self.library);
        let mut places: Vec<Place> = Vec::new();
        for item in &library.installations {
            let config = Path::new(&item.profile_config_path);
            let Some(saves) = config.parent().filter(|p| p.is_absolute() && p.is_dir()) else {
                continue;
            };
            let id = save_folder::folder_id(saves);
            match places.iter_mut().find(|p| p.id == id) {
                Some(place) => place.users.push(item.clone()),
                None => places.push(Place {
                    id,
                    saves: saves.into(),
                    users: vec![item.clone()],
                }),
            }
        }
        places
    }

    /// Whether a game that uses this save folder is among the running ones. If in doubt, perhaps.
    fn runs_for(&self, folder: &str, running: &[Option<PathBuf>]) -> Runs {
        let list = lock(&self.library).installations.clone();
        let folder_of = |item: &SavedInstallation| {
            let saves = Path::new(&item.profile_config_path).parent();
            saves
                .filter(|p| p.is_absolute())
                .map(save_folder::folder_id)
        };
        let users: Vec<StoreId> = list
            .iter()
            .filter(|item| folder_of(item).as_deref() == Some(folder))
            .map(|item| item.store)
            .collect();
        let mut result = Runs::No;
        for program in running {
            let owner = program
                .as_ref()
                .and_then(|p| list.iter().find(|item| is_inside(p, &item.install_path)));
            let runs = match owner.map(|item| (item, folder_of(item))) {
                Some((_, Some(own))) if own == folder => return Runs::Yes,
                Some((_, Some(_))) => Runs::No,
                // Where this one keeps its saves is not known yet.
                Some((item, None)) => {
                    let is_other = |store: &StoreId| {
                        ![*store, item.store].contains(&StoreId::Other) && *store != item.store
                    };
                    if !users.is_empty() && users.iter().all(is_other) {
                        Runs::No
                    } else {
                        Runs::Perhaps
                    }
                }
                None => Runs::Perhaps,
            };
            if runs == Runs::Perhaps {
                result = runs;
            }
        }
        result
    }

    /// Whether SnowMan is starting the game of this folder, follows it or puts its files back.
    fn has_session_for(&self, folder: &str) -> bool {
        use SessionPhase::{Deploying, Restoring, Running, Starting};
        let current = lock(&self.current);
        let is_open = [Deploying, Starting, Running, Restoring].contains(&current.session.phase);
        let is_own = |game: &SessionGame| {
            let saves = Path::new(&game.settings.profile_config_path).parent();
            saves.is_none_or(|p| save_folder::folder_id(p) == folder)
        };
        is_open && current.game.as_ref().is_none_or(is_own)
    }

    /// Whether files in the folder can be replaced: the game is closed, and so is its session.
    fn is_closed(&self, folder: &str) -> bool {
        !self.has_session_for(folder)
            && self.runs_for(folder, &(self.computer.running)()) == Runs::No
    }

    // ----- copying

    /// Returns whether the player can see a difference.
    fn look_after_folder(
        &self,
        work: &mut Work,
        place: &Place,
        running: &[Option<PathBuf>],
    ) -> bool {
        let runs = self.runs_for(&place.id, running);
        let watched = work.folders.entry(place.id.clone()).or_default();
        let before = (watched.game, watched.problems.clone());
        let is_first = watched.game == Game::Unknown;
        let has_just_started = watched.note_game(runs);
        let mut has_changed = has_just_started && self.drop_wish_of(&place.id);
        self.handle_returned_files(watched, place, is_first);

        let looked = match save_folder::look(&place.saves) {
            Ok(looked) => looked,
            Err(error) => {
                watched.problems.insert(0, error);
                return before.1 != watched.problems;
            }
        };
        watched.problems.remove(&0);
        watched.slots.retain(|slot, _| looked.contains_key(slot));
        watched.problems.retain(|slot, _| looked.contains_key(slot));
        let is_found = !std::mem::replace(&mut watched.has_looked, true);
        let journal = save_manager::journal(&self.saves.root);
        let is_replaced = |slot| match &journal {
            Ok(journal) => journal
                .as_ref()
                .is_some_and(|j| (&j.folder, j.slot) == (&place.id, slot)),
            Err(_) => true,
        };
        let mut due = Vec::new();
        for (slot, stamps) in looked {
            let known = watched.slots.entry(slot).or_insert_with(|| WatchedSlot {
                seen: Stamps::new(),
                since: Instant::now(),
                is_done: false,
                is_equal: false,
                is_found,
            });
            if known.seen != stamps {
                known.seen = stamps;
                known.since = Instant::now();
                known.is_done = false;
            }
            if !known.is_done && known.since.elapsed() >= QUIET && !is_replaced(slot) {
                due.push(slot);
            }
        }
        for slot in due {
            has_changed |= self.copy_when_due(work, place, slot);
        }
        let watched = work.folders.entry(place.id.clone()).or_default();
        has_changed || before != (watched.game, watched.problems.clone())
    }

    /// Copies a slot that has not changed for a while, and notes how that went.
    fn copy_when_due(&self, work: &mut Work, place: &Place, slot: u8) -> bool {
        let result = self.copy_slot(work, place, slot);
        let watched = work.folders.entry(place.id.clone()).or_default();
        let Some(known) = watched.slots.get_mut(&slot) else {
            return false;
        };
        let was_equal = known.is_equal;
        match result {
            Ok(outcome) => {
                known.is_done = true;
                known.is_equal = outcome.is_equal;
                if outcome.is_equal {
                    // Whatever comes next was made by the game.
                    known.is_found = false;
                }
                watched.problems.remove(&slot);
                outcome.is_new || was_equal != outcome.is_equal
            }
            Err(NotCopied::Broken(error)) => {
                known.is_done = true;
                known.is_equal = false;
                self.log(&format!("Slot {slot} was not copied: {error}"));
                watched
                    .problems
                    .insert(slot, format!("Slot {slot} is not copied: {error}."));
                true
            }
            Err(NotCopied::Yet(error)) => {
                known.is_equal = false;
                if known.since.elapsed() > PATIENCE {
                    let message = format!("Slot {slot} is not copied: {error}.");
                    if watched.problems.insert(slot, message.clone()) != Some(message.clone()) {
                        self.log(&message);
                    }
                }
                was_equal
            }
        }
    }

    /// Copies a slot as it is now, unless the same is stored already.
    fn copy_slot(
        &self,
        work: &mut Work,
        place: &Place,
        slot: u8,
    ) -> std::result::Result<Outcome, NotCopied> {
        let look = || {
            let slots = save_folder::look(&place.saves).map_err(NotCopied::Yet)?;
            Ok(slots.get(&slot).cloned().unwrap_or_default())
        };
        let stamps = look()?;
        let mut files = save_folder::read_slot(&place.saves, slot).map_err(NotCopied::Yet)?;
        if look()? != stamps {
            return Err(NotCopied::Yet("the game is writing to it".into()));
        }
        // What Steam brought back does not belong to this save, and is about to be removed.
        let returned = save_manager::returned_files(&self.saves.root, &place.id, &place.saves);
        files.retain(|name, _| !returned.contains_key(&name.to_lowercase()));

        let info = save_folder::read_info(slot, &files).map_err(NotCopied::Broken)?;
        let Some(info) = info else {
            // Nobody uses the slot.
            return Ok(Outcome::default());
        };
        let hashes = hashes(&files);
        let store = &mut work.store;
        if let Some(id) = store
            .find_same(&place.id, slot, &hashes)
            .map(|c| c.id.clone())
        {
            let is_new = store.now(&place.id, slot) != Some(&*id);
            store
                .set_now(&place.id, slot, &id)
                .map_err(NotCopied::Yet)?;
            return Ok(Outcome {
                is_equal: true,
                is_new,
            });
        }
        if !self.settings().copy_saves {
            return Ok(Outcome::default());
        }
        for (name, bytes) in &files {
            if !store.has_file(&hashes[name]) {
                save_folder::check_map_file(name, bytes).map_err(NotCopied::Broken)?;
            }
        }
        if (self.computer.free_space)(&self.data).is_some_and(|free| free < FREE_SPACE) {
            return Err(NotCopied::Yet(
                "the drive with SnowMan's data has less than 500 MB left".into(),
            ));
        }
        let written = stamps
            .iter()
            .filter(|(name, _)| !save_folder::is_map_file(name))
            .find_map(|(_, (_, time))| *time);
        let known = work.folders.get(&place.id).and_then(|f| f.slots.get(&slot));
        let is_found = known.is_none_or(|k| k.is_found);
        let now = chrono::Utc::now().timestamp();
        let made_at = info
            .saved_at
            // Of a save that was found, the game knows best when it was made.
            .filter(|at| *at <= now && (is_found || now - at < 600))
            .unwrap_or(now);
        let draft = Draft {
            folder: place.id.clone(),
            slot,
            made_at,
            reason: if is_found {
                SaveReason::Found
            } else {
                SaveReason::Saved
            },
            is_after_gap: is_found && store.now(&place.id, slot).is_some(),
            mods: self.saves.mods_at(&place.id, written),
            info: Some(info),
        };
        store.add(draft, &files).map_err(NotCopied::Yet)?;
        store.tidy(STORE_LIMIT, &self.saves.in_use());
        Ok(Outcome {
            is_equal: true,
            is_new: true,
        })
    }

    /// Steam downloads map files again that going back had removed, just before the game starts.
    fn handle_returned_files(&self, watched: &mut Watched, place: &Place, is_first: bool) {
        let root = &self.saves.root;
        let result = match (watched.game, watched.opened) {
            (Game::Runs, Some(at)) if at.elapsed() < BEFORE_READING => {
                save_manager::remove_returned_files(root, &place.id, &place.saves).map(|names| {
                    if !names.is_empty() {
                        let names = names.join(", ");
                        self.log(&format!("Removed what the store brought back: {names}"));
                    }
                })
            }
            // The game may have read them already, so now they are part of the save.
            (Game::Runs, opened) if opened.is_some() || is_first => {
                watched.opened = None;
                save_manager::accept_returned_files(root, &place.id, &place.saves)
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.log(&error);
        }
    }

    // ----- sessions

    /// Copies what is not stored yet before a game starts, and keeps everything else from the saves until
    /// the returned lock is dropped. The messages say what could not be copied; that is no reason not to
    /// play.
    pub(super) fn prepare_saves(
        &self,
        settings: &Settings,
    ) -> Result<(MutexGuard<'_, Work>, Vec<String>)> {
        let mut work = lock(&self.saves.work);
        let places = self.save_places();
        let place = self.place_of(&places, settings).cloned();
        if save_manager::has_journal(&self.saves.root) {
            self.recover_save(&mut work, &places, &(self.computer.running)());
            if save_manager::has_journal(&self.saves.root) {
                return Err("SnowMan was interrupted while it went back to an earlier save, and has to finish that first. See the Saves page.".into());
            }
        }
        let Some(place) = place else {
            return Ok((work, Vec::new()));
        };
        if self.saves.wished().is_some_and(|(_, f)| f == place.id) {
            return Err("SnowMan is about to go back to an earlier save. Wait until that is done, or cancel it.".into());
        }
        lock(&self.saves.board).notice = None;
        let mut problems = Vec::new();
        if settings.copy_saves {
            let looked = save_folder::look(&place.saves).unwrap_or_default();
            for (slot, stamps) in looked {
                let known = work.folders.get(&place.id).and_then(|f| f.slots.get(&slot));
                if known.is_some_and(|k| k.is_done && k.is_equal && k.seen == stamps) {
                    continue;
                }
                if let Err(NotCopied::Yet(error) | NotCopied::Broken(error)) =
                    self.copy_slot(&mut work, &place, slot)
                {
                    let problem = format!("Slot {slot} is not copied: {error}.");
                    self.log(&problem);
                    problems.push(problem);
                }
            }
        }
        Ok((work, problems))
    }

    /// Notes with which mods the game is started, so that its saves can be told apart later.
    pub(super) fn note_playing(&self, settings: &Settings, modded: bool) {
        let Some(saves) = Path::new(&settings.profile_config_path).parent() else {
            return;
        };
        let playing = Playing {
            folder: save_folder::folder_id(saves),
            started: chrono::Utc::now().timestamp(),
            ended: None,
            mods: if modded {
                active_mods(&lock(&self.library))
            } else {
                Vec::new()
            },
        };
        if let Err(error) = self.saves.save_playing(playing) {
            self.log(&error);
        }
    }

    fn note_end_of_playing(&self, work: &Work, places: &[Place]) {
        let Some(playing) = lock(&self.saves.playing).clone() else {
            return;
        };
        let is_known = places.iter().any(|p| p.id == playing.folder);
        let game = work.folders.get(&playing.folder).map(|f| f.game);
        let is_over = match self.session().phase {
            SessionPhase::Waiting => true,
            SessionPhase::Idle => !deploy::has_journal(&self.data),
            _ => false,
        };
        let is_closed = !is_known || game == Some(Game::Closed);
        if playing.ended.is_none() && is_over && is_closed {
            let ended = Some(chrono::Utc::now().timestamp());
            if let Err(error) = self.saves.save_playing(Playing { ended, ..playing }) {
                self.log(&error);
            }
        }
    }

    fn place_of<'a>(&self, places: &'a [Place], settings: &Settings) -> Option<&'a Place> {
        let saves = Path::new(&settings.profile_config_path).parent()?;
        let id = save_folder::folder_id(saves);
        places.iter().find(|p| p.id == id)
    }

    // ----- going back

    /// Goes back to a copy now, or as soon as the game has closed.
    pub fn go_back_to_save(&self, id: &str) -> Result<SavesStatus> {
        let places = self.save_places();
        let mut work = lock(&self.saves.work);
        if save_manager::has_journal(&self.saves.root) {
            return Err("SnowMan first has to finish going back to another save.".into());
        }
        let copy = work.store.get(id).ok_or("This copy no longer exists.")?;
        if !places.iter().any(|p| p.id == copy.folder) {
            return Err(FOLDER_GONE.into());
        }
        let level = copy.info.as_ref().map_or("", |i| &i.level);
        let wish = Wish {
            folder: copy.folder.clone(),
            shown: GoingBack {
                phase: GoingBackPhase::WaitingForGame,
                copy_id: id.into(),
                slot: copy.slot,
                made_at: copy.made_at,
                map: save_folder::map_name(&self.map_names(), level),
                message: String::new(),
                can_cancel: true,
            },
        };
        {
            let mut board = lock(&self.saves.board);
            board.wish = Some(wish);
            board.notice = None;
            // The window can be closed before the next round.
            board.is_busy = true;
        }
        self.follow_wish(&mut work, &places);
        drop(work);
        Ok(self.saves_changed())
    }

    /// Too late once the files are being replaced; then this waits until that is done.
    pub fn cancel_going_back(&self) -> SavesStatus {
        let _work = lock(&self.saves.work);
        if lock(&self.saves.board).wish.take().is_some() {
            self.log("Going back to an earlier save was cancelled");
        }
        self.saves_changed()
    }

    pub fn dismiss_save_notice(&self) -> SavesStatus {
        lock(&self.saves.board).notice = None;
        self.saves_changed()
    }

    /// Gives up on going back because the game was started again.
    fn drop_wish_of(&self, folder: &str) -> bool {
        let mut board = lock(&self.saves.board);
        let is_due =
            |w: &Wish| w.folder == folder && w.shown.phase == GoingBackPhase::WaitingForStore;
        if !board.wish.as_ref().is_some_and(is_due) {
            return false;
        }
        board.wish = None;
        board.notice = Some(SaveNotice {
            is_error: true,
            can_start: false,
            message: "The game was started again, so SnowMan has not gone back to the earlier save. Choose it again if you still want it.".into(),
        });
        true
    }

    /// Does what the player wished for if the game allows it. Returns whether something has changed.
    fn follow_wish(&self, work: &mut Work, places: &[Place]) -> bool {
        let Some((id, folder)) = self.saves.wished() else {
            return false;
        };
        let Some(place) = places.iter().find(|p| p.id == folder) else {
            lock(&self.saves.board).wish = None;
            self.saves.tell(true, false, FOLDER_GONE);
            return true;
        };
        let watched = work.folders.entry(folder.clone()).or_default();
        let is_open = watched.game == Game::Runs || !self.is_closed(&folder);
        let list = lock(&self.library).installations.clone();
        let game = place.users.first().map_or("the game".into(), |i| {
            phrase_of(&list, i.store, &i.install_path)
        });
        let (phase, message) = if is_open {
            (
                GoingBackPhase::WaitingForGame,
                format!(
                    "Quit {game} now, in any way you like. SnowMan then goes back to this save."
                ),
            )
        } else if watched.is_cloud_busy() {
            (
                GoingBackPhase::WaitingForStore,
                format!("Do not start {game} yet. SnowMan waits half a minute, in case the store is still uploading your saves."),
            )
        } else {
            (
                GoingBackPhase::Working,
                format!("Going back. Do not start {game} yet."),
            )
        };
        {
            let mut board = lock(&self.saves.board);
            let Some(wish) = board.wish.as_mut() else {
                return false;
            };
            let has_changed = wish.shown.message != message;
            wish.shown.phase = phase;
            wish.shown.message = message;
            wish.shown.can_cancel = phase != GoingBackPhase::Working;
            if phase != GoingBackPhase::Working {
                return has_changed;
            }
        }
        self.saves_changed();
        self.go_back_now(work, place, &id);
        true
    }

    fn go_back_now(&self, work: &mut Work, place: &Place, id: &str) {
        let copy = work.store.get(id).cloned();
        let request = Request {
            saves: &place.saves,
            target: id,
            made_at: chrono::Utc::now().timestamp(),
            is_closed: &|| self.is_closed(&place.id),
        };
        let root = &self.saves.root;
        let result = save_manager::go_back(&mut work.store, root, &request, &mut |_| true);
        lock(&self.saves.board).wish = None;
        match result {
            Ok(()) => {
                let message = copy.map_or("Done.".into(), |c| describe_done(&c));
                self.log(&message);
                self.saves.tell(false, self.is_active(&place.id), &message);
            }
            Err(failure) => {
                self.log(failure.message());
                self.saves.tell(true, false, failure.message());
                if let Failure::Unfinished(_) = failure {
                    self.note_recovering(failure.message());
                }
            }
        }
        self.look_anew(work, place);
    }

    /// After going back the slot is known, so that it does not have to be read again.
    fn look_anew(&self, work: &mut Work, place: &Place) {
        let slots = save_folder::look(&place.saves).unwrap_or_default();
        let watched = work.folders.entry(place.id.clone()).or_default();
        for (slot, stamps) in slots {
            if let Some(known) = watched.slots.get_mut(&slot) {
                if known.seen != stamps {
                    known.seen = stamps;
                    // Read all the same, but soon, and nothing else than a mark comes of it.
                    known.since = Instant::now();
                    known.is_done = false;
                    known.is_equal = true;
                }
            }
        }
    }

    fn is_active(&self, folder: &str) -> bool {
        let config = self.settings().profile_config_path;
        let saves = Path::new(&config).parent();
        saves.is_some_and(|p| save_folder::folder_id(p) == folder)
    }

    fn note_recovering(&self, message: &str) {
        let journal = save_manager::journal(&self.saves.root).ok().flatten();
        lock(&self.saves.board).recovering = Some(GoingBack {
            phase: GoingBackPhase::Recovering,
            copy_id: journal.as_ref().map_or(String::new(), |j| j.target.clone()),
            slot: journal.as_ref().map_or(0, |j| j.slot),
            made_at: 0,
            map: String::new(),
            message: message.into(),
            can_cancel: false,
        });
    }

    /// Finishes going back if SnowMan was stopped in the middle. Returns whether something has changed.
    fn recover_save(&self, work: &mut Work, places: &[Place], running: &[Option<PathBuf>]) -> bool {
        let root = &self.saves.root;
        let journal = match save_manager::journal(root) {
            Ok(None) => return lock(&self.saves.board).recovering.take().is_some(),
            Ok(Some(journal)) => journal,
            Err(error) => {
                return self.tell_recovering(&format!("{error}. SnowMan tries again."));
            }
        };
        let is_known = places.iter().any(|p| p.id == journal.folder);
        // A folder that is no longer in the list can belong to any game.
        let runs = if is_known || running.is_empty() {
            self.runs_for(&journal.folder, running)
        } else {
            Runs::Perhaps
        };
        if runs != Runs::No {
            return self.tell_recovering("Close the game without saving. SnowMan was interrupted while it went back to an earlier save, and has to finish that.");
        }
        let slot = journal.slot;
        let (is_error, message) = match save_manager::recover(&mut work.store, root) {
            Ok(None) => return false,
            Ok(Some(Recovered::New)) => {
                let copy = work.store.get(&journal.target);
                (false, copy.map_or("Done.".into(), describe_done))
            }
            Ok(Some(Recovered::Old)) => (
                true,
                format!("SnowMan was interrupted while it went back to an earlier save. Slot {slot} is as it was before."),
            ),
            Err(Failure::Unfinished(error)) => {
                return self.tell_recovering(&format!(
                    "Do not start the game yet. SnowMan was interrupted while it went back to an earlier save, and cannot put slot {slot} back yet: {error}"
                ));
            }
            Err(failure) => (true, failure.message().into()),
        };
        lock(&self.saves.board).recovering = None;
        self.log(&message);
        let can_start = !is_error && self.is_active(&journal.folder);
        self.saves.tell(is_error, can_start, &message);
        true
    }

    fn tell_recovering(&self, message: &str) -> bool {
        let is_told = |g: &GoingBack| g.message == message;
        if lock(&self.saves.board)
            .recovering
            .as_ref()
            .is_some_and(is_told)
        {
            return false;
        }
        self.log(message);
        self.note_recovering(message);
        true
    }

    // ----- the page

    fn map_names(&self) -> MapNames {
        let mut maps = lock(&self.saves.maps);
        if maps.is_none() {
            let folders = lock(&self.library)
                .installations
                .iter()
                .filter_map(|i| crate::game::folders(&i.install_path).ok())
                .collect::<Vec<_>>();
            // While Steam updates the game, the names come with the next look.
            *maps = folders
                .iter()
                .find_map(|f| save_folder::read_map_names(&f.paks).ok());
        }
        maps.clone().unwrap_or_default()
    }

    pub fn list_saves(&self, folder_id: Option<&str>) -> SaveList {
        let places = self.save_places();
        let (settings, active, list) = {
            let library = lock(&self.library);
            (
                library.settings.clone(),
                active_mods(&library),
                library.installations.clone(),
            )
        };
        let wanted = places.iter().find(|p| Some(&*p.id) == folder_id);
        let place = wanted
            .or_else(|| self.place_of(&places, &settings))
            .or(places.first());
        let folders = places
            .iter()
            .filter_map(|place| {
                let user = place.users.first()?;
                Some(SaveFolder {
                    id: place.id.clone(),
                    name: name_of(&list, user.store, &user.install_path),
                    phrase: phrase_of(&list, user.store, &user.install_path),
                })
            })
            .collect();
        let Some(place) = place else {
            return SaveList {
                folders,
                ..SaveList::default()
            };
        };
        let maps = self.map_names();
        let in_use = slots_in_use(&place.saves);
        let work = lock(&self.saves.work);
        let watched = work.folders.get(&place.id);
        let copies: Vec<&StoredCopy> = work
            .store
            .copies()
            .filter(|c| c.folder == place.id)
            .collect();
        let slots: Vec<u8> = (1..=10)
            .filter(|slot| in_use.contains_key(slot) || copies.iter().any(|c| c.slot == *slot))
            .collect();
        let now = slots
            .iter()
            .filter_map(|slot| {
                let known = watched.and_then(|w| w.slots.get(slot));
                let id = work.store.now(&place.id, *slot)?.to_string();
                let is_equal = known.is_some_and(|k| k.is_equal);
                Some((*slot, SlotNow { id, is_equal }))
            })
            .collect();
        let last_played = in_use.iter().max_by_key(|(_, (time, _))| time);
        let last_slot = last_played
            .map(|(slot, _)| *slot)
            .or_else(|| copies.last().map(|c| c.slot));
        let mut problems: Vec<String> = watched
            .iter()
            .flat_map(|w| w.problems.values().cloned())
            .collect();
        if settings.copy_saves && save_folder::is_another_account_newer(&place.saves) {
            problems.push("Another account on this PC has newer saves, which SnowMan does not copy. To change that, choose the profile config file of that account in Settings.".into());
        }
        SaveList {
            folders,
            folder_id: place.id.clone(),
            is_running: watched.is_some_and(|w| w.game == Game::Runs),
            problem: problems.join(" "),
            slots: slots
                .iter()
                .map(|slot| SaveSlot {
                    slot: *slot,
                    is_in_use: in_use.contains_key(slot),
                    difficulty: in_use
                        .get(slot)
                        .and_then(|(_, info)| info.as_ref())
                        .or_else(|| {
                            let mut last = copies.iter().rev().filter(|c| c.slot == *slot);
                            last.find_map(|c| c.info.as_ref())
                        })
                        .map(|i| i.difficulty)
                        .unwrap_or_default(),
                })
                .collect(),
            last_slot: last_slot.unwrap_or(0),
            last_copy_at: copies.last().map_or(0, |c| c.made_at),
            copies: describe(&copies, &now, &active, &maps),
        }
    }

    /// Copies a slot as it is now, and names the copy so that it stays.
    pub fn keep_last_save(&self, folder_id: &str, slot: u8, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Err("Give the save a name.".into());
        }
        let places = self.save_places();
        let place = places
            .iter()
            .find(|p| p.id == folder_id)
            .ok_or(FOLDER_GONE)?;
        let mut work = lock(&self.saves.work);
        let journal = save_manager::has_journal(&self.saves.root);
        if journal {
            return Err("SnowMan first has to finish going back to another save.".into());
        }
        match self.copy_slot(&mut work, place, slot) {
            Ok(outcome) if outcome.is_equal => {}
            Ok(_) if !self.settings().copy_saves => {
                return Err(
                    "SnowMan does not copy saves at the moment. Switch that on first.".into(),
                )
            }
            Ok(_) => return Err(format!("There is no save in slot {slot}.")),
            Err(NotCopied::Yet(error) | NotCopied::Broken(error)) => {
                return Err(format!("The save cannot be copied: {error}. Try again."))
            }
        }
        let id = work.store.now(folder_id, slot).map(String::from);
        work.store.rename(&id.ok_or("The copy is gone.")?, name)?;
        drop(work);
        self.saves_changed();
        Ok(())
    }

    pub fn name_save_copy(&self, id: &str, name: &str) -> Result<()> {
        lock(&self.saves.work).store.rename(id, name)?;
        self.saves_changed();
        Ok(())
    }

    pub fn delete_save_copy(&self, id: &str) -> Result<()> {
        {
            let mut work = lock(&self.saves.work);
            if self.saves.in_use().iter().any(|used| used == id) {
                return Err("SnowMan is going back to this save.".into());
            }
            work.store.delete(id)?;
        }
        self.saves_changed();
        Ok(())
    }
}

/// How copying a slot went.
#[derive(Default)]
struct Outcome {
    /// There is a copy now that equals the slot.
    is_equal: bool,
    /// The list looks different.
    is_new: bool,
}

/// The slots that have a career, with when each was saved last. Without more if a save is damaged.
fn slots_in_use(saves: &Path) -> BTreeMap<u8, (i64, Option<save_folder::SaveInfo>)> {
    let slots = save_folder::look(saves).unwrap_or_default();
    slots
        .into_iter()
        .filter_map(|(slot, stamps)| {
            let mut stamps = stamps.into_iter();
            let (name, (_, time)) = stamps.find(|(name, _)| !save_folder::is_map_file(name))?;
            let time = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            let time = time.map_or(0, |t| t.as_secs() as i64);
            let bytes = fs::read(saves.join(&name)).unwrap_or_default();
            match save_folder::read_info(slot, &save_folder::Files::from([(name, bytes)])) {
                Ok(Some(info)) => Some((slot, (info.saved_at.unwrap_or(time), Some(info)))),
                Ok(None) => None,
                Err(_) => Some((slot, (time, None))),
            }
        })
        .collect()
}

/// The mods that Start modded would use.
fn active_mods(library: &Library) -> Vec<PlayedMod> {
    let mods = library.active().mods.iter().filter(|m| m.enabled);
    mods.filter_map(|m| {
        let item = library.find(&m.key, m.file_id)?;
        Some(PlayedMod {
            key: m.key.clone(),
            file_id: m.file_id,
            name: item.name.clone(),
        })
    })
    .collect()
}

fn describe_done(copy: &StoredCopy) -> String {
    use chrono::{Local, TimeZone};
    let time = Local.timestamp_opt(copy.made_at, 0).earliest();
    let time = time.map_or(String::new(), |time| {
        let is_today = time.date_naive() == Local::now().date_naive();
        let format = if is_today { "%H:%M" } else { "%-d %B, %H:%M" };
        format!(" from {}", time.format(format))
    });
    format!("Done. Slot {} holds the save{time} again.", copy.slot)
}

#[cfg(test)]
#[path = "save_watch_tests.rs"]
mod tests;
