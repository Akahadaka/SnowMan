//! Goes back to a copy of a save, in a way that leaves the slot completely old or completely new.
//!
//! `restore` means putting back the game's own files after a session everywhere else, so nothing here is
//! called that. Whoever calls this makes sure that the game is closed.

use crate::deploy::{clear_read_only, write_atomic};
use crate::error::{Context, Result};
use crate::model::SaveReason;
use crate::save_folder::{self, is_map_file, read_slot, save_of_map, slot_of, Files};
use crate::save_store::{hashes, Draft, Hashes, SaveStore};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const JOURNAL: &str = "going-back.json";
const DAMAGED: &str = "going-back.damaged.json";
const REMOVED: &str = "removed.json";
/// Beside the save folder, so on the same drive, but not where Steam looks for saves.
const STAGE: &str = ".snowman-going-back";
/// How long to try again when a file is locked.
const PATIENCE: Duration = Duration::from_millis(if cfg!(test) { 60 } else { 2000 });
const ATTEMPTS: usize = 3;

/// What is being done, for as long as `going-back.json` exists.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    pub folder: String,
    pub saves: PathBuf,
    pub slot: u8,
    /// The copy to go back to.
    pub target: String,
    /// The copy of what the slot held.
    pub before: String,
    /// The hashes of both, in case their lists cannot be read afterwards.
    pub from: Hashes,
    pub to: Hashes,
}

/// Why SnowMan did not go back.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The slot is as it was.
    Unchanged(String),
    /// Something else wrote to the slot meanwhile, so it was left alone.
    Mixed(String),
    /// The slot is half done, and [`recover`] has to be tried again.
    Unfinished(String),
}

impl Failure {
    pub fn message(&self) -> &str {
        match self {
            Self::Unchanged(m) | Self::Mixed(m) | Self::Unfinished(m) => m,
        }
    }
}

/// Moments at which tests stop SnowMan or let something else write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The slot has been copied.
    Copied,
    /// The new files lie ready.
    Staged,
    /// The journal is written.
    Begun,
    /// One more file is in place or gone.
    Changed,
    /// All are in place.
    Filled,
    /// Only the journal is left.
    Remembered,
}

/// Returns whether to go on. SnowMan always does; tests can end it here as if the PC had stopped.
pub type Probe<'a> = &'a mut dyn FnMut(Step) -> bool;

const STOPPED: &str = "stopped by a test";

fn stopped() -> Failure {
    Failure::Unfinished(STOPPED.into())
}

/// What a slot is about to get, and what is known about the copy that is made of it first.
pub struct Request<'a> {
    pub saves: &'a Path,
    pub target: &'a str,
    /// For the copy of the slot as it is.
    pub made_at: i64,
    /// Whether the game is certainly closed. Asked again right before anything is changed.
    pub is_closed: &'a dyn Fn() -> bool,
}

/// Puts a copy in the place of what its slot holds.
pub fn go_back(
    store: &mut SaveStore,
    root: &Path,
    request: &Request,
    probe: Probe,
) -> std::result::Result<(), Failure> {
    let Request { saves, target, .. } = *request;
    let unchanged = |error: String| Failure::Unchanged(error);
    let files = store.read(target).map_err(unchanged)?;
    let copy = store.get(target).ok_or("This copy no longer exists.");
    let copy = copy.map_err(|e| unchanged(e.into()))?.clone();
    let stage = stage_of(saves);
    let _tidy = Stage(&stage);
    let mut last_error = String::new();
    for _ in 0..ATTEMPTS {
        let current = read_slot(saves, copy.slot).map_err(unchanged)?;
        let from = hashes(&current);
        let draft = Draft {
            folder: copy.folder.clone(),
            slot: copy.slot,
            made_at: request.made_at,
            reason: SaveReason::BeforeGoingBack,
            info: save_folder::read_info(copy.slot, &current).unwrap_or_default(),
            is_after_gap: false,
            mods: None,
        };
        let before = keep(store, draft, &current).map_err(unchanged)?;
        if !probe(Step::Copied) {
            return Err(stopped());
        }
        prepare(&stage, saves, &from, &files, &copy.files).map_err(unchanged)?;
        if !probe(Step::Staged) {
            return Err(stopped());
        }
        // What the game saved in the meantime must not be lost.
        if hashes(&read_slot(saves, copy.slot).map_err(unchanged)?) != from {
            last_error = "The save changes all the time.".into();
            continue;
        }
        if !(request.is_closed)() {
            return Err(unchanged("The game was started again.".into()));
        }
        store
            .mark_left(&before, request.made_at)
            .map_err(unchanged)?;
        let journal = Journal {
            folder: copy.folder.clone(),
            saves: saves.into(),
            slot: copy.slot,
            target: target.into(),
            before,
            from,
            to: copy.files.clone(),
        };
        write_json(root, JOURNAL, &journal).map_err(unchanged)?;
        if !probe(Step::Begun) {
            return Err(stopped());
        }
        return swap(store, root, &journal, &stage, probe);
    }
    Err(unchanged(format!("{last_error} Nothing was changed.")))
}

/// Makes sure that the contents of a slot are stored and can be read. Returns the copy's id.
fn keep(store: &mut SaveStore, draft: Draft, files: &Files) -> Result<String> {
    let same = store.find_same(&draft.folder, draft.slot, &hashes(files));
    if let Some(id) = same.map(|c| c.id.clone()) {
        if store.read(&id).is_ok() {
            store.set_now(&draft.folder, draft.slot, &id)?;
            return Ok(id);
        }
    }
    let id = store.add_verified(draft, files)?;
    if store.read(&id)? != *files {
        return Err("The save could not be copied first.".into());
    }
    Ok(id)
}

/// From the journal on: either everything becomes new, or everything old again.
fn swap(
    store: &mut SaveStore,
    root: &Path,
    journal: &Journal,
    stage: &Path,
    probe: Probe,
) -> std::result::Result<(), Failure> {
    let result = fill(journal, &journal.to, stage, probe);
    if let Err(Halt::Stopped) = result {
        return Err(stopped());
    }
    if !probe(Step::Filled) {
        return Err(stopped());
    }
    let problem = match result {
        Err(Halt::Failed(error)) => error,
        _ => match state_of(journal).map_err(Failure::Unfinished)? {
            State::New => {
                if !finish(store, root, journal, probe).map_err(Failure::Unfinished)? {
                    return Err(stopped());
                }
                return Ok(());
            }
            _ => "Something put back files of the save.".into(),
        },
    };
    match recover(store, root) {
        // The files could be moved after all.
        Ok(Some(Recovered::New)) => Ok(()),
        Ok(_) => Err(Failure::Unchanged(format!(
            "{problem} The save is as it was before."
        ))),
        Err(Failure::Unfinished(error)) => Err(Failure::Unfinished(format!("{problem} {error}"))),
        Err(failure) => Err(failure),
    }
}

/// How [`recover`] left the slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Recovered {
    /// As before going back.
    Old,
    /// Everything had been done already.
    New,
}

pub fn has_journal(root: &Path) -> bool {
    root.join(JOURNAL).exists()
}

/// The save that is being replaced, if one is. An error if nobody can tell.
pub fn journal(root: &Path) -> Result<Option<Journal>> {
    let path = root.join(JOURNAL);
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&path).context(|| "Cannot read going-back.json")?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .context(|| "going-back.json is damaged")
}

/// Renames a record that was read but makes no sense, as it would be in the way for good. Returns whether
/// there was one. A slot may then hold parts of two saves, and nobody knows which. One that cannot be read
/// at the moment is an error, and is left alone.
pub fn set_aside_damaged_journal(root: &Path) -> Result<bool> {
    let path = root.join(JOURNAL);
    if !path.exists() {
        return Ok(false);
    }
    let bytes = fs::read(&path).context(|| "Cannot read going-back.json")?;
    if serde_json::from_slice::<Journal>(&bytes).is_ok() {
        return Ok(false);
    }
    patiently(|| fs::rename(&path, root.join(DAMAGED)))
        .context(|| "The damaged going-back.json cannot be renamed")?;
    Ok(true)
}

/// Brings an interrupted change to an end. Does nothing if there is none.
pub fn recover(
    store: &mut SaveStore,
    root: &Path,
) -> std::result::Result<Option<Recovered>, Failure> {
    recover_with(store, root, &mut |_| true)
}

fn recover_with(
    store: &mut SaveStore,
    root: &Path,
    probe: Probe,
) -> std::result::Result<Option<Recovered>, Failure> {
    let unfinished = Failure::Unfinished;
    let Some(journal) = journal(root).map_err(unfinished)? else {
        return Ok(None);
    };
    let stage = stage_of(&journal.saves);
    let _tidy = Stage(&stage);
    match state_of(&journal).map_err(unfinished)? {
        State::New => {
            finish(store, root, &journal, &mut |_| true).map_err(unfinished)?;
            return Ok(Some(Recovered::New));
        }
        State::Foreign => return Err(leave_mixed(store, root, &journal)),
        State::Known => {}
    }
    let mut files = Files::new();
    for (name, hash) in &journal.from {
        files.insert(name.clone(), store.load(hash).map_err(unfinished)?);
    }
    let current = current_hashes(&journal).map_err(unfinished)?;
    prepare(&stage, &journal.saves, &current, &files, &journal.from).map_err(unfinished)?;
    if !probe(Step::Staged) {
        return Err(stopped());
    }
    // Something may have been written meanwhile. The next try sees what that is, and copies it.
    if current_hashes(&journal).map_err(unfinished)? != current {
        return Err(unfinished("Something is writing to the save.".into()));
    }
    match fill(&journal, &journal.from, &stage, &mut |_| true) {
        Ok(()) => {}
        Err(Halt::Failed(error)) => return Err(unfinished(error)),
        Err(Halt::Stopped) => return Err(stopped()),
    }
    if current_hashes(&journal).map_err(unfinished)? != lower(&journal.from) {
        return Err(match state_of(&journal).map_err(unfinished)? {
            State::Foreign => leave_mixed(store, root, &journal),
            _ => unfinished("The save could not be put back yet.".into()),
        });
    }
    if store.get(&journal.before).is_some() {
        let _ = store.set_now(&journal.folder, journal.slot, &journal.before);
    }
    flush(&journal.saves).map_err(unfinished)?;
    remove_journal(root).map_err(unfinished)?;
    Ok(Some(Recovered::Old))
}

/// Something else has written to the slot, probably the game. Its files win.
fn leave_mixed(store: &mut SaveStore, root: &Path, journal: &Journal) -> Failure {
    let is_done = keep_mixed(store, journal).and_then(|()| remove_journal(root));
    match is_done {
        Ok(()) => Failure::Mixed(format!(
            "Something else wrote to slot {} while SnowMan was going back, so it may hold parts of two saves. Close the game and go back once more.",
            journal.slot
        )),
        Err(error) => Failure::Unfinished(error),
    }
}

/// Stores what the slot holds now, half done as it is.
fn keep_mixed(store: &mut SaveStore, journal: &Journal) -> Result<()> {
    let files = read_slot(&journal.saves, journal.slot)?;
    let draft = Draft {
        folder: journal.folder.clone(),
        slot: journal.slot,
        made_at: chrono::Utc::now().timestamp(),
        reason: SaveReason::Mixed,
        info: save_folder::read_info(journal.slot, &files).unwrap_or_default(),
        is_after_gap: false,
        mods: None,
    };
    keep(store, draft, &files).map(drop)
}

/// A change that the player no longer waits for.
#[derive(Debug)]
pub struct GivenUp {
    pub journal: Journal,
    /// Why the slot was not copied, for the log. A lost folder or a full drive must not keep the player
    /// from giving up.
    pub problem: Option<String>,
}

/// Ends a change that [`recover`] cannot finish, and leaves the slot as it is. Returns `None` if there is
/// none. Whoever calls this makes sure that the game is closed.
pub fn give_up(store: &mut SaveStore, root: &Path) -> Result<Option<GivenUp>> {
    let Some(journal) = journal(root)? else {
        return Ok(None);
    };
    let stage = stage_of(&journal.saves);
    let _tidy = Stage(&stage);
    let problem = keep_mixed(store, &journal).err();
    remove_journal(root)?;
    Ok(Some(GivenUp { journal, problem }))
}

/// What the files of a slot are, seen from a journal.
enum State {
    New,
    /// Every file is one of the old or of the new ones, or is missing.
    Known,
    Foreign,
}

fn lower(hashes: &Hashes) -> Hashes {
    let entry = |(name, hash): (&String, &String)| (name.to_lowercase(), hash.clone());
    hashes.iter().map(entry).collect()
}

/// By lower-case name, as Windows makes no difference.
fn current_hashes(journal: &Journal) -> Result<Hashes> {
    Ok(lower(&hashes(&read_slot(&journal.saves, journal.slot)?)))
}

fn state_of(journal: &Journal) -> Result<State> {
    let now = current_hashes(journal)?;
    let (from, to) = (lower(&journal.from), lower(&journal.to));
    if now == to {
        return Ok(State::New);
    }
    let is_known =
        |(name, hash): (&String, &String)| [&from, &to].iter().any(|h| h.get(name) == Some(hash));
    Ok(if now.iter().all(is_known) {
        State::Known
    } else {
        State::Foreign
    })
}

/// Deletes the folder with the prepared files, however going back ends.
struct Stage<'a>(&'a Path);

impl Drop for Stage<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0);
    }
}

fn stage_of(saves: &Path) -> PathBuf {
    saves.parent().unwrap_or(saves).join(STAGE)
}

/// Waits until the files that were moved and removed are on the disk. The save folder can be on another
/// drive than the journal, so a power cut could otherwise undo them after the journal is gone.
fn flush(saves: &Path) -> Result<()> {
    let stage = stage_of(saves);
    // Writing a new file through also writes what the drive noted before it.
    fs::create_dir_all(&stage)
        .and_then(|()| fs::File::create(stage.join("flush")))
        .and_then(|file| file.sync_all())
        .context(|| "The files of the save cannot be written to the disk")
}

/// Lays the files that differ ready, and makes sure that every file can be replaced.
fn prepare(
    stage: &Path,
    saves: &Path,
    current: &Hashes,
    files: &Files,
    wanted: &Hashes,
) -> Result<()> {
    let now = lower(current);
    let _ = fs::remove_dir_all(stage);
    fs::create_dir_all(stage).context(|| "Cannot prepare the files of the save")?;
    for (name, bytes) in files {
        if now.get(&name.to_lowercase()) != wanted.get(name) {
            fs::write(stage.join(name), bytes)
                .and_then(|()| {
                    let file = fs::OpenOptions::new().write(true).open(stage.join(name))?;
                    file.sync_all()
                })
                .context(|| "Cannot prepare the files of the save")?;
        }
    }
    let wanted = lower(wanted);
    for (name, hash) in current {
        if wanted.get(&name.to_lowercase()) != Some(hash) {
            patiently(|| check_free(&saves.join(name)))
                .context(|| format!("{name} is in use by another program"))?;
        }
    }
    Ok(())
}

/// Fails if another program has a file open, as it could then not be replaced.
fn check_free(path: &Path) -> std::io::Result<()> {
    clear_read_only(path);
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    match options.open(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Virus scanners and Steam hold files for a moment.
fn patiently(mut act: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let started = Instant::now();
    loop {
        match act() {
            Err(_) if started.elapsed() < PATIENCE => {
                std::thread::sleep(PATIENCE / 20);
            }
            result => return result,
        }
    }
}

enum Halt {
    Failed(String),
    Stopped,
}

/// Moves the prepared files into the slot, and removes those that are not wanted.
fn fill(
    journal: &Journal,
    wanted: &Hashes,
    stage: &Path,
    probe: Probe,
) -> std::result::Result<(), Halt> {
    let saves = &journal.saves;
    for name in wanted.keys() {
        let staged = stage.join(name);
        // Those that are right already were not prepared.
        if !staged.is_file() {
            continue;
        }
        patiently(|| {
            clear_read_only(&saves.join(name));
            fs::rename(&staged, saves.join(name))
        })
        .context(|| format!("{name} cannot be replaced"))
        .map_err(Halt::Failed)?;
        if !probe(Step::Changed) {
            return Err(Halt::Stopped);
        }
    }
    let wanted = lower(wanted);
    // Only files that were there before: anything else is not ours to remove.
    let known: BTreeSet<&String> = journal.from.keys().chain(journal.to.keys()).collect();
    for name in known {
        if wanted.contains_key(&name.to_lowercase()) || !saves.join(name).exists() {
            continue;
        }
        patiently(|| {
            clear_read_only(&saves.join(name));
            fs::remove_file(saves.join(name))
        })
        .context(|| format!("{name} cannot be removed"))
        .map_err(Halt::Failed)?;
        if !probe(Step::Changed) {
            return Err(Halt::Stopped);
        }
    }
    Ok(())
}

/// Does what is left once all files are in place. Returns false if a test stopped it.
fn finish(store: &mut SaveStore, root: &Path, journal: &Journal, probe: Probe) -> Result<bool> {
    let mut all = read_removed(root);
    let removed = all.entry(journal.folder.clone()).or_default();
    for (name, hash) in journal.from.iter().filter(|(name, _)| is_map_file(name)) {
        let hash = hash.clone();
        removed.insert(name.to_lowercase(), RemovedFile { hash, save: None });
    }
    for name in journal.to.keys() {
        removed.remove(&name.to_lowercase());
    }
    for (_, file) in removed
        .iter_mut()
        .filter(|(name, _)| slot_of(name) == Some(journal.slot))
    {
        file.save = Some(save_hash(&journal.to));
    }
    write_removed(root, &all)?;
    if store.get(&journal.target).is_some() {
        store.set_now(&journal.folder, journal.slot, &journal.target)?;
    }
    if !probe(Step::Remembered) {
        return Ok(false);
    }
    flush(&journal.saves)?;
    remove_journal(root)?;
    Ok(true)
}

fn remove_journal(root: &Path) -> Result<()> {
    patiently(|| fs::remove_file(root.join(JOURNAL)))
        .context(|| "SnowMan's record of going back cannot be removed")
}

fn write_json(root: &Path, name: &str, value: &impl Serialize) -> Result<()> {
    fs::create_dir_all(root).context(|| "Cannot create the folder for saves")?;
    let bytes = serde_json::to_vec_pretty(value).context(|| "Cannot save the record")?;
    let path = root.join(name);
    write_atomic(&path, &bytes)?;
    // The name too: the save folder can be on another drive, which is written next.
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .and_then(|file| file.sync_all())
        .context(|| "Cannot save the record")
}

/// Stands for the hash of a `CompleteSave` that is not there.
const NO_SAVE: &str = "none";

/// The hash of the `CompleteSave` among the files of a slot.
fn save_hash(files: &Hashes) -> String {
    let save = files.iter().find(|(name, _)| !is_map_file(name));
    save.map_or(NO_SAVE.into(), |(_, hash)| hash.clone())
}

/// A map file that was removed by going back.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(from = "RemovedEntry")]
struct RemovedFile {
    hash: String,
    /// Hash of the `CompleteSave` that lacks this file. Beside any other one it is no leftover. `None` if
    /// that was not noted.
    save: Option<String>,
}

/// As it is written in `removed.json`.
#[derive(Deserialize)]
#[serde(untagged)]
enum RemovedEntry {
    /// Before the saves were noted.
    Hash(String),
    File {
        hash: String,
        save: Option<String>,
    },
}

impl From<RemovedEntry> for RemovedFile {
    fn from(entry: RemovedEntry) -> Self {
        let (hash, save) = match entry {
            RemovedEntry::Hash(hash) => (hash, None),
            RemovedEntry::File { hash, save } => (hash, save),
        };
        Self { hash, save }
    }
}

type RemovedFiles = BTreeMap<String, RemovedFile>;

/// The removed files by save folder. Steam downloads them again at the next start of the game.
type Removed = BTreeMap<String, RemovedFiles>;

fn read_removed(root: &Path) -> Removed {
    let bytes = fs::read(root.join(REMOVED)).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn write_removed(root: &Path, all: &Removed) -> Result<()> {
    let all: Removed = all
        .iter()
        .filter(|(_, files)| !files.is_empty())
        .map(|(folder, files)| (folder.clone(), files.clone()))
        .collect();
    if all.is_empty() && !root.join(REMOVED).exists() {
        return Ok(());
    }
    write_json(root, REMOVED, &all)
}

/// Slots that hold another save than the one that is known to lack the removed files. The player has chosen
/// the files of the cloud, unpacked a zip, or played without SnowMan. The maps can belong to that save.
fn slots_with_another_save(removed: &RemovedFiles, saves: &Path) -> Result<BTreeSet<u8>> {
    let mut current: BTreeMap<String, String> = BTreeMap::new();
    let mut slots = BTreeSet::new();
    for (map, file) in removed {
        let (Some(save), Some(slot), Some(name)) = (&file.save, slot_of(map), save_of_map(map))
        else {
            continue;
        };
        if !current.contains_key(&name) {
            let hash = match fs::read(saves.join(&name)) {
                Ok(bytes) => save_folder::hash(&bytes),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => NO_SAVE.into(),
                Err(error) => return Err(format!("{name} cannot be read: {error}")),
            };
            current.insert(name.clone(), hash);
        }
        if current[&name] != *save {
            slots.insert(slot);
        }
    }
    Ok(slots)
}

/// Notes that the game has saved a slot again without the removed files. Steam can bring them back at
/// every start, and they do not belong to this save either.
pub fn note_played_on(
    root: &Path,
    folder: &str,
    saves: &Path,
    slot: u8,
    files: &Hashes,
) -> Result<()> {
    let mut all = read_removed(root);
    let Some(removed) = all.get_mut(folder) else {
        return Ok(());
    };
    let save = save_hash(files);
    let mut has_changed = false;
    for (name, file) in removed.iter_mut() {
        let is_missing = slot_of(name) == Some(slot) && !saves.join(name).exists();
        if is_missing && file.save.as_ref() != Some(&save) {
            file.save = Some(save.clone());
            has_changed = true;
        }
    }
    if has_changed {
        write_removed(root, &all)?;
    }
    Ok(())
}

/// The removed files of a folder that are there again with the same contents, although the save beside
/// them does not have them.
pub fn returned_files(root: &Path, folder: &str, saves: &Path) -> Hashes {
    let mut removed = read_removed(root).remove(folder).unwrap_or_default();
    removed.retain(|name, file| {
        fs::read(saves.join(name)).is_ok_and(|bytes| save_folder::hash(&bytes) == file.hash)
    });
    // If in doubt, nothing is left out of a copy.
    let Ok(others) = slots_with_another_save(&removed, saves) else {
        return Hashes::new();
    };
    let is_leftover = |name: &str| slot_of(name).is_none_or(|slot| !others.contains(&slot));
    removed
        .into_iter()
        .filter(|(name, _)| is_leftover(name))
        .map(|(name, file)| (name, file.hash))
        .collect()
}

/// Removes the files that Steam brought back. Those with other contents were written by the game, and are
/// never touched again, and neither are those of a slot that holds another save now. Returns the names of
/// the removed ones.
pub fn remove_returned_files(root: &Path, folder: &str, saves: &Path) -> Result<Vec<String>> {
    let mut all = read_removed(root);
    let Some(removed) = all.get_mut(folder) else {
        return Ok(Vec::new());
    };
    let before = removed.len();
    let others = slots_with_another_save(removed, saves)?;
    removed.retain(|name, _| slot_of(name).is_none_or(|slot| !others.contains(&slot)));
    let mut gone = Vec::new();
    let mut error = None;
    removed.retain(|name, file| {
        let path = saves.join(name);
        let Ok(bytes) = fs::read(&path) else {
            return true;
        };
        if save_folder::hash(&bytes) != file.hash {
            return false;
        }
        clear_read_only(&path);
        match fs::remove_file(&path) {
            Ok(()) => gone.push(name.clone()),
            Err(e) => error = Some(format!("{name} cannot be removed: {e}")),
        }
        true
    });
    if removed.len() != before {
        write_removed(root, &all)?;
    }
    error.map_or(Ok(gone), Err)
}

/// Accepts what is there now, because it is too late to remove anything: the game has read or written it.
/// Cheap enough to be called again and again while the game runs.
pub fn accept_returned_files(root: &Path, folder: &str, saves: &Path) -> Result<()> {
    let mut all = read_removed(root);
    let Some(removed) = all.get_mut(folder) else {
        return Ok(());
    };
    let before = removed.len();
    removed.retain(|name, _| !saves.join(name).exists());
    if removed.len() != before {
        write_removed(root, &all)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "save_manager_tests.rs"]
mod tests;
