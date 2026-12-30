//! Puts a profile's mods into the game and takes them out again.
//!
//! Every change is written to a journal before it is made. Whatever interrupts a session (a crash, a
//! power cut), the next start can still put the game back exactly as it was.

use crate::analyse::{is_loader_dll, PlanFile, Target};
use crate::error::{Context, Result};
use crate::game::{self, GameFolders};
use crate::merge::{merge_strings, merge_versions, same_content};
use crate::model::{DeployPreview, FileConflict, StoreId};
use crate::pak::{normalise, patch, Content, Pak, PakEntry, PakSnapshot, Replacement};
use crate::profile_config::{self, SavedKeys};
use crate::proxy_loaders::{self, Loader};
use crate::reshade;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

const JOURNAL: &str = "journal.json";
/// Pak copies of our own, on the same drive as the game's mod folder, so that they can be linked.
const STASH: &str = ".snowman";

pub struct DeployMod {
    /// The version's folder in SnowMan's data. The prepared copies of its paks go by the same name.
    pub folder: String,
    pub name: String,
    pub pinned: bool,
    /// Folder the files' `source` paths are relative to.
    pub root: PathBuf,
    /// In the order they apply, those of the mod's base first.
    pub files: Vec<PlanFile>,
    /// How many of the files belong to the base. The rest come from its options.
    pub base_files: usize,
    /// Folder number in the game's mod folder.
    pub modio_id: i64,
    pub modio_json: Vec<u8>,
}

#[derive(Clone)]
enum Source {
    File(PathBuf),
    Entry(Arc<Pak>, usize),
}

impl Source {
    fn read(&self) -> Result<Vec<u8>> {
        match self {
            Self::File(path) => {
                fs::read(path).context(|| format!("Cannot read mod file {}", path.display()))
            }
            Self::Entry(pak, at) => pak.read(&pak.entries[*at]),
        }
    }

    fn size(&self) -> u64 {
        match self {
            Self::File(path) => path.metadata().map_or(0, |m| m.len()),
            Self::Entry(pak, at) => pak.entries[*at].size,
        }
    }
}

struct Version {
    /// Position of the mod in the load order.
    writer: usize,
    is_base: bool,
    source: Source,
}

/// All versions of one pak entry, in load order.
struct Edit {
    entry: String,
    versions: Vec<Version>,
}

struct ModioFolder {
    folder: String,
    name: String,
    pinned: bool,
    id: i64,
    json: Vec<u8>,
    files: Vec<(String, PathBuf)>,
}

#[derive(Default)]
pub struct Prepared {
    paks: BTreeMap<String, Vec<Replacement>>,
    /// By lower-case path: the path as the mod spells it, and the file to put there.
    game_files: BTreeMap<String, (String, PathBuf)>,
    modio: Vec<ModioFolder>,
    pub preview: DeployPreview,
}

/// Whether a path from a plan stays inside the folder it is joined to.
fn stays_inside(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(':')
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// Files for the game's own folder by their name there in lower case, with the mod that brings each.
type GameFiles = BTreeMap<String, (usize, String, PathBuf)>;

/// Keeps a loader apart, whose name is only settled when all mods are known.
fn add_loader(loaders: &mut Vec<Loader>, writer: usize, name: String, source: PathBuf) {
    // An option replaces the loader of its own mod.
    loaders.retain(|l| l.writer != writer || !l.name.eq_ignore_ascii_case(&name));
    loaders.push(Loader {
        writer,
        name,
        source,
    });
}

/// Gives each loader its name and adds it to the other files.
fn settle_loaders(
    loaders: Vec<Loader>,
    mods: &[DeployMod],
    bin: &Path,
    game_files: &mut GameFiles,
) -> proxy_loaders::Settled {
    let libraries: Vec<PathBuf> = game_files
        .values()
        .map(|(_, _, source)| source.clone())
        .filter(|source| is_library(source))
        .collect();
    let taken = game_files.keys().cloned().collect();
    let mut settled = proxy_loaders::settle(loaders, mods, bin, &taken, &libraries);
    for loader in std::mem::take(&mut settled.loaders) {
        let place = (loader.writer, loader.name.clone(), loader.source);
        game_files.insert(loader.name.to_lowercase(), place);
    }
    settled
}

type Stamp = (PathBuf, Option<(u64, SystemTime)>);
/// All that the answer below depends on.
type Question = (PathBuf, Vec<Stamp>, Vec<(usize, String, PathBuf)>);
/// Settling reads whole programs, and the same is asked every few seconds.
static LAST_ANSWER: Mutex<Option<(Question, BTreeMap<String, PathBuf>)>> = Mutex::new(None);

/// The files directly beside the game's program during a session with these mods, by their names in
/// lower case: its own, and those of the mods over them.
pub fn files_beside_the_game(mods: &[DeployMod], bin: &Path) -> BTreeMap<String, PathBuf> {
    let mut loaders = Vec::new();
    let mut game_files = GameFiles::new();
    for (at, item) in mods.iter().enumerate() {
        for file in &item.files {
            if let Target::Game { path } = &file.target {
                let place = path.replace('\\', "/");
                let source = item.root.join(&file.source);
                if is_loader_dll(&place) {
                    add_loader(&mut loaders, at, place, source);
                } else {
                    game_files.insert(place.to_lowercase(), (at, place, source));
                }
            }
        }
    }
    let own: BTreeMap<String, PathBuf> = fs::read_dir(bin)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| (f.file_name().to_string_lossy().to_lowercase(), f.path()))
        .collect();

    let stamp = |path: &PathBuf| {
        let info = fs::metadata(path).ok();
        let stamp = info.and_then(|i| Some((i.len(), i.modified().ok()?)));
        (path.clone(), stamp)
    };
    let sources = game_files.values().map(|(_, _, source)| source);
    let libraries = own.values().chain(sources).filter(|p| is_library(p));
    let stamps = libraries.chain(loaders.iter().map(|l| &l.source));
    let places = loaders
        .iter()
        .map(|l| (l.writer, l.name.clone(), l.source.clone()))
        .chain(game_files.values().cloned());
    let question = (
        bin.to_path_buf(),
        stamps.map(stamp).collect(),
        places.collect(),
    );
    let last = || LAST_ANSWER.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, answer)) = last().as_ref().filter(|(known, _)| *known == question) {
        return answer.clone();
    }

    settle_loaders(loaders, mods, bin, &mut game_files);
    let mut files = own;
    files.extend(
        game_files
            .into_iter()
            .map(|(name, (.., path))| (name, path)),
    );
    files.retain(|name, _| !name.contains('/'));
    *last() = Some((question, files.clone()));
    files
}

/// Reads all mods, settles conflicts and lists what has to change. Changes nothing.
pub fn prepare(mods: &[DeployMod], game: &GameFolders, smart_merge: bool) -> Result<Prepared> {
    let paks_folder = &game.paks;
    let mut edits: BTreeMap<String, BTreeMap<String, Edit>> = BTreeMap::new();
    let mut game_files = GameFiles::new();
    let mut loaders: Vec<Loader> = Vec::new();
    let mut modio = Vec::new();
    let mut preview = DeployPreview::default();

    let mut add = |pak: &str, entry: &str, at: usize, is_base: bool, source: Source| {
        let edit = edits
            .entry(pak.to_lowercase())
            .or_default()
            .entry(normalise(entry))
            .or_insert_with(|| Edit {
                entry: entry.to_string(),
                versions: Vec::new(),
            });
        // An option replaces the same file of its own mod's base. Two options are merged like two mods.
        edit.versions.retain(|v| !(v.writer == at && v.is_base));
        edit.versions.push(Version {
            writer: at,
            is_base,
            source,
        });
    };

    for (at, item) in mods.iter().enumerate() {
        let mut paks = Vec::new();
        for (position, file) in item.files.iter().enumerate() {
            let is_base = position < item.base_files;
            let source = item.root.join(&file.source);
            if !source.is_file() {
                return Err(format!(
                    "{}: the file {} is missing. Reinstall this mod.",
                    item.name, file.source
                ));
            }
            match &file.target {
                Target::Pak { paks, entry } => {
                    for pak in paks {
                        add(pak, entry, at, is_base, Source::File(source.clone()));
                    }
                }
                Target::WholePak { pak } => {
                    let theirs = Pak::open(&source).context(|| item.name.clone())?;
                    let current = Pak::open(&paks_folder.join(pak))?;
                    let lookup = current.lookup();
                    let theirs = Arc::new(theirs);
                    for (i, entry) in theirs.entries.iter().enumerate() {
                        let name = normalise(&entry.name);
                        let generated = name.starts_with("[ssl_cache]")
                            || !name.contains('/')
                            || name.ends_with('/');
                        let same = lookup.get(&name).is_some_and(|&c| {
                            let c = &current.entries[c];
                            c.crc == entry.crc && c.size == entry.size
                        });
                        if !generated && !same {
                            add(
                                pak,
                                &entry.name.replace('\\', "/"),
                                at,
                                is_base,
                                Source::Entry(theirs.clone(), i),
                            );
                        }
                    }
                }
                Target::Modio { file } => paks.push((file.clone(), source)),
                Target::Game { path } => {
                    if !stays_inside(path) {
                        return Err(format!(
                            "{} tries to write outside the game's folder ({path}), so it was not used. Remove this mod.",
                            item.name
                        ));
                    }
                    // Windows does not tell upper and lower case apart.
                    let place = path.replace('\\', "/");
                    if is_loader_dll(&place) {
                        add_loader(&mut loaders, at, place, source);
                        continue;
                    }
                    let old = game_files.insert(place.to_lowercase(), (at, place, source));
                    if let Some((other, ..)) = old.filter(|(other, ..)| *other != at) {
                        preview.conflicts.push(FileConflict {
                            target: path.clone(),
                            mods: vec![mods[other].name.clone(), item.name.clone()],
                            merged: false,
                        });
                    }
                }
            }
        }
        if !paks.is_empty() {
            preview
                .paks
                .extend(paks.iter().map(|(name, _)| format!("{}/{name}", item.name)));
            modio.push(ModioFolder {
                folder: item.folder.clone(),
                name: item.name.clone(),
                pinned: item.pinned,
                id: item.modio_id,
                json: item.modio_json.clone(),
                files: paks,
            });
        }
    }

    let settled = settle_loaders(loaders, mods, &game.bin, &mut game_files);
    for (target, writers) in settled.conflicts {
        preview.conflicts.push(FileConflict {
            target,
            mods: writers.iter().map(|&m| mods[m].name.clone()).collect(),
            merged: false,
        });
    }
    preview.notes = settled.notes;
    preview.warnings.extend(settled.warnings);

    let mut paks = BTreeMap::new();
    for (pak_name, edits) in edits {
        let path = paks_folder.join(&pak_name);
        if !path.is_file() {
            preview.warnings.push(format!(
                "Skipped {} file(s) for {pak_name}, which this version of the game does not have.",
                edits.len()
            ));
            continue;
        }
        let pak = Pak::open(&path)?;
        let lookup = pak.lookup();
        let edits: Vec<(String, Edit)> = edits.into_iter().collect();
        let settled = in_parallel(&edits, |(key, edit)| {
            let vanilla = lookup.get(key).map(|&i| &pak.entries[i]);
            settle(key, edit, &pak, vanilla, smart_merge)
        });
        let mut replacements = Vec::new();
        for ((_, edit), settled) in edits.into_iter().zip(settled) {
            let Some(settled) = settled? else { continue };
            let mut names: Vec<String> = settled
                .writers
                .iter()
                .map(|&m| mods[m].name.clone())
                .collect();
            names.dedup();
            if names.len() == 1 && settled.writers.len() > 1 && !settled.merged {
                names.push(format!("{} (another option)", names[0]));
            }
            if names.len() > 1 && !edit.entry.ends_with(".str") {
                preview.conflicts.push(FileConflict {
                    target: format!("{pak_name}/{}", edit.entry),
                    mods: names,
                    merged: settled.merged,
                });
            }
            replacements.push(Replacement {
                name: edit.entry,
                content: settled.content,
            });
        }
        if !replacements.is_empty() {
            preview.files += replacements.len();
            preview.paks.push(pak_name.clone());
            paks.insert(pak_name, replacements);
        }
    }
    preview.files += game_files.len() + modio.iter().map(|m| m.files.len()).sum::<usize>();
    // Conflicts that need a decision come first.
    preview
        .conflicts
        .sort_by_key(|c| (c.merged, c.target.clone()));
    Ok(Prepared {
        paks,
        game_files: game_files
            .into_iter()
            .map(|(key, (_, path, source))| (key, (path, source)))
            .collect(),
        modio,
        preview,
    })
}

/// Mods whose paks are already in the game's folder in another version. The game's copy is used, and
/// the game keeps it up to date, so that a pinned mod does not get the version it is pinned to.
pub fn describe_game_copies(prepared: &Prepared, mods_path: &str, pinned: bool) -> Vec<String> {
    let Ok(installed) = modio_folder(mods_path) else {
        return Vec::new();
    };
    let size = |path: &Path| path.metadata().map(|m| m.len()).ok();
    let file_id = |record: &[u8]| {
        let record: serde_json::Value = serde_json::from_slice(record).ok()?;
        record["modfile"]["id"].as_i64().filter(|&id| id > 0)
    };
    let differs = |item: &&ModioFolder| {
        let folder = installed.join(item.id.to_string());
        let theirs = fs::read(folder.join("modio.json")).ok();
        let theirs = theirs.and_then(|record| file_id(&record));
        let ours = file_id(&item.json);
        folder.exists()
            && (theirs.is_some() && ours.is_some() && theirs != ours
                || item
                    .files
                    .iter()
                    .any(|(name, source)| size(&folder.join(name)) != size(source)))
    };
    prepared
        .modio
        .iter()
        .filter(|item| item.pinned == pinned)
        .filter(differs)
        .map(|item| {
            let advice = if pinned {
                "so the version you pinned cannot be used. Unsubscribe in the game's mod browser, or unpin the mod."
            } else {
                "which is the one that will be used. Update it there or unsubscribe in the game's mod browser."
            };
            format!(
                "{}: you are subscribed to this mod in the game, and the game has a different version of it, {advice}",
                item.name
            )
        })
        .collect()
}

struct Settled {
    content: Content,
    /// The mods whose version differs from the game's own.
    writers: Vec<usize>,
    merged: bool,
}

/// Decides the content of one entry. `None` means that no mod really changes it.
fn settle(
    key: &str,
    edit: &Edit,
    pak: &Pak,
    vanilla: Option<&PakEntry>,
    smart_merge: bool,
) -> Result<Option<Settled>> {
    let is_strings = key.ends_with(".str");
    let is_text = is_strings || key.ends_with(".xml");
    let mut writers: Vec<(usize, &Source)> = edit
        .versions
        .iter()
        .map(|v| (v.writer, &v.source))
        .collect();
    let mut original = None;

    // Many mods ship unchanged copies of files; those must not undo another mod's edits.
    if let Some(entry) = vanilla {
        let could_match = |source: &Source| {
            let size = source.size();
            size == entry.size || (is_text && size.abs_diff(entry.size) < entry.size / 10 + 64)
        };
        if writers.len() > 1 || is_strings || writers.iter().any(|(_, s)| could_match(s)) {
            let bytes = pak.read(entry)?;
            let mut kept = Vec::new();
            for (m, source) in writers {
                if !could_match(source) || !same_content(&bytes, &source.read()?) {
                    kept.push((m, source));
                }
            }
            writers = kept;
            original = Some(bytes);
        }
    }
    let Some((_, last)) = writers.last() else {
        return Ok(None);
    };

    let read_all = || -> Result<Vec<Vec<u8>>> { writers.iter().map(|(_, s)| s.read()).collect() };
    let mut merged = false;
    let mut content = None;
    match &original {
        Some(original) if is_strings => {
            content = Some(Content::Bytes(merge_strings(original, &read_all()?)));
        }
        Some(original) if smart_merge && writers.len() > 1 => {
            if let Some(result) = merge_versions(original, &read_all()?) {
                merged = result.clean;
                content = Some(Content::Bytes(result.bytes));
            }
        }
        _ => {}
    }
    let content = match (content, last) {
        (Some(content), _) => content,
        (None, Source::File(path)) => Content::File(path.clone()),
        (None, Source::Entry(..)) => Content::Bytes(last.read()?),
    };
    Ok(Some(Settled {
        content,
        writers: writers.iter().map(|(m, _)| *m).collect(),
        merged,
    }))
}

/// Maps a list on all processor cores, keeping its order.
fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let mut results: Vec<(usize, R)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(items.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(at) else {
                            return done;
                        };
                        done.push((at, work(item)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("merging does not panic"))
            .collect()
    });
    results.sort_by_key(|(at, _)| *at);
    results.into_iter().map(|(_, r)| r).collect()
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
enum Op {
    Pak {
        snapshot: PakSnapshot,
    },
    /// A file written to the game folder. Without a backup it did not exist before.
    File {
        path: PathBuf,
        backup: Option<PathBuf>,
        source: Option<PathBuf>,
    },
    /// A folder that did not exist before; removed when empty.
    Folder {
        path: PathBuf,
        /// Where the files go that mods have made in it and in its subfolders. Only the outermost of the
        /// new folders has this, and none in the journal of an older SnowMan.
        #[serde(default)]
        made: Option<PathBuf>,
    },
    /// A mod folder that is entirely ours; removed with its contents. All installations of the game
    /// share the folder it is in.
    ModFolder {
        path: PathBuf,
    },
    Profile {
        path: PathBuf,
        saved: SavedKeys,
    },
}

impl Op {
    fn is_in_mods_folder(&self) -> bool {
        matches!(self, Self::ModFolder { .. })
    }

    fn is_in_use(&self, in_use: &InUse) -> bool {
        match self {
            Self::ModFolder { .. } => in_use.mods_folder,
            Self::Profile { path, .. } => {
                let path = game::resolve(path);
                in_use.any_profile || in_use.profiles.iter().any(|p| game::resolve(p) == path)
            }
            _ => false,
        }
    }

    fn path(&self) -> &Path {
        match self {
            Self::Pak { snapshot } => &snapshot.path,
            Self::File { path, .. }
            | Self::Folder { path, .. }
            | Self::ModFolder { path }
            | Self::Profile { path, .. } => path,
        }
    }
}

/// The installation that a session belongs to. Not by its id, which means nothing without the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalGame {
    pub store: StoreId,
    pub install_path: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    ops: Vec<Op>,
    /// Missing in the journal of an older SnowMan.
    #[serde(default)]
    game: Option<JournalGame>,
    /// Every change was made, so the game may have written to the deployed files.
    #[serde(default)]
    is_complete: bool,
    /// What an earlier attempt at restoring has to tell the user.
    #[serde(default)]
    notes: Vec<String>,
}

pub struct Places<'a> {
    /// SnowMan's own data folder.
    pub data: &'a Path,
    pub game: &'a GameFolders,
    pub mods_path: &'a str,
    pub profile_config_path: &'a str,
    pub owner: JournalGame,
    /// What messages call the game.
    pub called: &'a str,
}

const RESHADE_LOGS: &str = "reshade-logs";

/// Whether the game loads a ReShade that the player has installed, so that its files are the player's.
fn keeps_players_reshade<T>(bin: &Path, game_files: &BTreeMap<String, T>) -> bool {
    fs::read_dir(bin).is_ok_and(|files| {
        files.flatten().any(|file| {
            let name = file.file_name().to_string_lossy().to_lowercase();
            is_loader_dll(&name)
                && !game_files.contains_key(&name)
                && reshade::build_of(&file.path()).is_some()
        })
    })
}

/// ReShade's log of the last session of an installation, which does not stay in its folder `bin`.
pub fn kept_reshade_log(data: &Path, bin: &Path) -> PathBuf {
    data.join(RESHADE_LOGS)
        .join(name_of_place(bin))
        .join("ReShade.log")
}

/// The names ReShade uses for one of its files. When a second program loads it, such as Epic's overlay, or
/// a second window opens, the first name is taken and it adds a number: `ReShade.log1`, `ReShade2.ini`.
fn names_reshade_takes(name: &str) -> Vec<String> {
    let mut names = vec![name.to_string()];
    match name {
        "ReShade.log" => names.extend((1..=10).map(|n| format!("ReShade.log{n}"))),
        "ReShade.ini" => names.extend((2..=9).map(|n| format!("ReShade{n}.ini"))),
        _ => {}
    }
    names
}

/// A name for an installation's folder `bin` that can be used in SnowMan's data.
fn name_of_place(bin: &Path) -> String {
    let place = game::resolve(bin).to_string_lossy().to_lowercase();
    format!("{:08x}", crc32fast::hash(place.as_bytes()))
}

/// Holds what mods have made in their folders below `bin`, such as settings, logs and compiled shaders,
/// from the end of a session to the start of the next one.
pub fn made_by_mods(data: &Path, bin: &Path) -> PathBuf {
    data.join("made-by-mods").join(name_of_place(bin))
}

/// All files below a folder, relative to it. Links are left out, as what they lead to is somewhere else.
fn files_below(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut rest = vec![PathBuf::new()];
    while let Some(below) = rest.pop() {
        let entries = match fs::read_dir(folder.join(&below)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let path = below.join(entry.file_name());
            let kind = entry.file_type()?;
            if kind.is_dir() {
                rest.push(path);
            } else if kind.is_file() {
                found.push(path);
            }
        }
    }
    Ok(found)
}

/// Removes a folder and its subfolders as far as they are empty.
fn remove_empty(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty(&entry.path());
        }
    }
    // Fails when something is left in it, which must stay.
    let _ = fs::remove_dir(folder);
}

/// Ends the name of a file that is not completely copied yet.
const TEMPORARY: &str = ".snowman-tmp";

/// Takes what mods have made out of a folder that SnowMan has added to the game.
fn take_out_made(folder: &Path, made: &Path, is_complete: bool) -> Result<()> {
    let files = files_below(folder).context(|| format!("Cannot read {}", folder.display()))?;
    // Mods do not make libraries. An update or the player put it there, perhaps with some of the others,
    // so the folder is no longer SnowMan's.
    if files.iter().any(|file| is_library(file)) {
        return Ok(());
    }
    for file in files {
        let (from, to) = (folder.join(&file), made.join(&file));
        if is_complete {
            move_safely(&from, &to).context(|| format!("Cannot move {}", from.display()))?;
        } else if to.is_file() {
            // The game has not run, so this is a copy, perhaps only half of it.
            missing_is_fine(fs::remove_file(&from))
                .context(|| format!("Cannot remove {}", from.display()))?;
        }
    }
    remove_empty(folder);
    Ok(())
}

/// Moves a file, also to another drive, and replaces the one that is there.
fn move_safely(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    // A file with that mark cannot be replaced.
    clear_read_only(to);
    fs::rename(from, to).or_else(|_| {
        replace_safely(from, to)?;
        // The new name must be on disk before the original goes: the drives are written separately.
        sync_file(to)?;
        fs::remove_file(from)
    })
}

pub fn has_journal(data: &Path) -> bool {
    data.join(JOURNAL).is_file()
}

fn read_journal(data: &Path) -> Result<Journal> {
    let bytes = fs::read(data.join(JOURNAL)).context(|| "Cannot read the journal")?;
    serde_json::from_slice(&bytes).context(|| "The restore journal is damaged")
}

/// The installation that has to be restored, if there is one and the journal names it.
pub fn journal_game(data: &Path) -> Option<JournalGame> {
    read_journal(data).ok()?.game
}

/// Whether the game itself is back to normal and only the shared Mods folder has to be tidied.
pub fn is_only_mods_folder_left(data: &Path) -> bool {
    read_journal(data).is_ok_and(|j| j.ops.iter().all(Op::is_in_mods_folder))
}

/// Writes a file so that it is either completely there or not at all.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = path.with_extension("tmp");
    File::create(&temp)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
        .and_then(|()| fs::rename(&temp, path))
        .context(|| format!("Cannot save {}", path.display()))
}

fn write_journal(data: &Path, journal: &Journal) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(journal).context(|| "Cannot write the journal")?;
    let path = data.join(JOURNAL);
    write_atomic(&path, &bytes)?;
    // The new name must be on disk too: the game can be on another drive, which is written next.
    sync_file(&path).context(|| "Cannot save the journal")
}

fn sync_file(path: &Path) -> std::io::Result<()> {
    fs::OpenOptions::new().write(true).open(path)?.sync_all()
}

/// Copying keeps the read-only mark, which would block updating or restoring the copy later.
#[allow(clippy::permissions_set_readonly_false)] // Harmless on Windows, the only platform.
pub fn clear_read_only(path: &Path) {
    if let Ok(meta) = path.metadata() {
        let mut permissions = meta.permissions();
        if permissions.readonly() {
            permissions.set_readonly(false);
            let _ = fs::set_permissions(path, permissions);
        }
    }
}

/// Copies a file and waits until it is really on the disk.
fn copy_safely(source: &Path, dest: &Path) -> std::io::Result<()> {
    fs::copy(source, dest)?;
    clear_read_only(dest);
    sync_file(dest)
}

/// Puts a copy in the place of a file in one step, so that no half-written file can be left there.
fn replace_safely(source: &Path, dest: &Path) -> std::io::Result<()> {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(TEMPORARY);
    let temp = dest.with_file_name(name);
    let result = copy_safely(source, &temp).and_then(|()| fs::rename(&temp, dest));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Finds out before anything is changed that a file cannot be.
fn check_writable(path: &Path) -> Result<()> {
    if path
        .metadata()
        .is_ok_and(|meta| meta.permissions().readonly())
    {
        return Err(format!(
            "{} is marked as read-only, so mods cannot be added. Clear “Read-only” in the file's properties.",
            path.display()
        ));
    }
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map(|_| ())
        .context(|| format!("{} cannot be changed", path.display()))
}

/// Applies the prepared changes. Returns whether that changed the game's profile file.
///
/// After a failure there can be a journal, and then the caller has to restore: only it knows which
/// games run.
pub fn apply(prepared: Prepared, places: &Places) -> Result<bool> {
    if has_journal(places.data) {
        return Err("The previous session has not been restored yet.".into());
    }
    let mut ops = Vec::new();

    for pak in prepared.paks.keys() {
        let path = places.game.paks.join(pak);
        check_writable(&path)?;
        if pak == "initial.pak" {
            keep_original(&path, places.data)?;
        }
        ops.push(Op::Pak {
            snapshot: PakSnapshot::take(&path)?,
        });
    }

    let made_here = made_by_mods(places.data, &places.game.bin);
    let backups = places.data.join("backups").join("session");
    let mut writes: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (relative, source) in prepared.game_files.values() {
        let path = places.game.bin.join(relative);
        list_new_folders(&path, &places.game.bin, &made_here, &mut ops);
        let backup = if path.exists() {
            check_writable(&path)?;
            fs::create_dir_all(&backups).context(|| "Cannot create the backup folder")?;
            let backup = backups.join(format!("{:04}", writes.len()));
            copy_safely(&path, &backup).context(|| format!("Cannot back up {}", path.display()))?;
            Some(backup)
        } else {
            None
        };
        ops.push(Op::File {
            path: path.clone(),
            backup,
            source: Some(source.clone()),
        });
        writes.push((source.clone(), path));
    }
    // ReShade makes these itself. The settings are kept for the next session, the log for the reader.
    if prepared.game_files.keys().any(|p| p.ends_with(".dll"))
        && !keeps_players_reshade(&places.game.bin, &prepared.game_files)
    {
        for name in ["ReShade.log", "ReShade.ini", "ReShadePreset.ini"] {
            for name in names_reshade_takes(name) {
                let path = places.game.bin.join(&name);
                if path.exists() || prepared.game_files.contains_key(&name.to_lowercase()) {
                    continue;
                }
                let kept = if name == "ReShade.log" {
                    Some(kept_reshade_log(places.data, &places.game.bin))
                } else if name.ends_with(".ini") {
                    let kept = places.data.join("reshade").join(&name);
                    if kept.is_file() {
                        writes.push((kept.clone(), path.clone()));
                    }
                    Some(kept)
                } else {
                    None
                };
                ops.push(Op::File {
                    path,
                    backup: None,
                    source: kept,
                });
            }
        }
    }

    let mut links: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut new_profile = None;
    if !prepared.modio.is_empty() {
        let installed = modio_folder(places.mods_path)?;
        let config = Path::new(places.profile_config_path);
        if places.profile_config_path.is_empty() || !config.is_file() {
            return Err(format!(
                "The profile file of {0} was not found, so mod paks cannot be switched on. Start {0} once without mods first. If that does not help, check the path in Settings.",
                places.called
            ));
        }
        check_writable(config)?;
        let before = fs::read(config).context(|| "Cannot read the game's profile")?;
        let ids: Vec<i64> = prepared.modio.iter().map(|m| m.id).collect();
        let (after, saved) =
            profile_config::enable_mods(&before, &ids, &installed_ids(&installed))?;
        for item in &prepared.modio {
            let folder = installed.join(item.id.to_string());
            // The game manages this one itself (a subscription); it only needs switching on.
            if folder.exists() {
                continue;
            }
            for (name, source) in &item.files {
                let stashed = stash(places.mods_path, &item.folder, name, source)?;
                links.push((stashed, folder.join(name)));
            }
            ops.push(Op::ModFolder {
                path: folder.clone(),
            });
            let json = places
                .data
                .join("mods")
                .join(&item.folder)
                .join("deployed-modio.json");
            if let Some(parent) = json.parent() {
                fs::create_dir_all(parent).context(|| "Cannot create the mod's data folder")?;
            }
            write_atomic(&json, &item.json)?;
            writes.push((json, folder.join("modio.json")));
        }
        ops.push(Op::Profile {
            path: config.to_path_buf(),
            saved,
        });
        new_profile = Some((config.to_path_buf(), after));
    } else if let Some((after, saved)) = switch_off_game_mods(places) {
        let path = PathBuf::from(places.profile_config_path);
        ops.push(Op::Profile {
            path: path.clone(),
            saved,
        });
        new_profile = Some((path, after));
    }
    if ops.is_empty() {
        return Ok(false);
    }

    let mut comes_back = Vec::new();
    for op in &ops {
        let Op::Folder {
            path,
            made: Some(made),
        } = op
        else {
            continue;
        };
        // Not worth more than playing: what cannot be read stays where it is.
        for file in files_below(made).unwrap_or_default() {
            if !file.to_string_lossy().ends_with(TEMPORARY) {
                comes_back.push((made.join(&file), path.join(&file)));
            }
        }
    }

    // Nothing has been changed up to here, and nothing may be before the journal is on disk.
    let mut journal = Journal {
        ops,
        game: Some(places.owner.clone()),
        is_complete: false,
        notes: Vec::new(),
    };
    write_journal(places.data, &journal)?;

    for (pak, replacements) in &prepared.paks {
        patch(&places.game.paks.join(pak), replacements)?;
    }
    for (source, dest) in &links {
        link_or_copy(source, dest)?;
    }
    for (source, dest) in &writes {
        create_parent(dest)?;
        fs::copy(source, dest).context(|| format!("Cannot write {}", dest.display()))?;
        clear_read_only(dest);
        // Once the deploy counts as complete, a library that differs is taken for somebody else's.
        if is_library(dest) {
            sync_file(dest).context(|| format!("Cannot write {}", dest.display()))?;
        }
    }
    comes_back.retain(|(source, dest)| {
        // A file of a mod, which is there by now, goes first. The other stays for the mod that made it.
        if dest.exists() {
            return false;
        }
        let is_copied = create_parent(dest).is_ok() && copy_safely(source, dest).is_ok();
        if !is_copied {
            // Half a file would later replace the complete one.
            let _ = fs::remove_file(dest);
        }
        is_copied
    });
    let mut is_profile_changed = false;
    if let Some((path, bytes)) = new_profile {
        is_profile_changed = fs::read(&path).is_ok_and(|before| before != bytes);
        write_atomic(&path, &bytes)?;
    }
    journal.is_complete = true;
    write_journal(places.data, &journal)?;
    // Only now, as the copies in the game are what counts from here on. What the mod deletes is not to
    // come back.
    for (source, _) in &comes_back {
        let _ = fs::remove_file(source);
    }
    remove_empty(&made_here);
    Ok(is_profile_changed)
}

/// Mods switched on in the game's own browser load whatever SnowMan does, unless they are turned off
/// for the session. Nothing depends on it, so a profile file that cannot be used is left alone.
fn switch_off_game_mods(places: &Places) -> Option<(Vec<u8>, SavedKeys)> {
    let config = Path::new(places.profile_config_path);
    let bytes = fs::read(config).ok()?;
    let change = profile_config::disable_mods(&bytes).ok()??;
    check_writable(config).is_ok().then_some(change)
}

/// Gives up on a session that cannot be restored. What can still be undone is. The journal and the
/// backups are kept under other names, where no later session touches them.
pub fn forget(data: &Path) -> Result<()> {
    let path = data.join(JOURNAL);
    let bytes = fs::read(&path).context(|| "Cannot read the journal")?;
    if let Ok(journal) = serde_json::from_slice::<Journal>(&bytes) {
        for op in journal.ops.iter().rev() {
            if !drive_is_missing(op.path()) {
                let _ = undo(op, journal.is_complete, &mut Vec::new());
            }
        }
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%3f");
    let backups = data.join("backups").join("session");
    let kept = data.join("backups").join(format!("forgotten-{stamp}"));
    missing_is_fine(fs::rename(&backups, &kept)).context(|| "Cannot set the backups aside")?;
    fs::rename(&path, data.join(format!("journal.forgotten-{stamp}.json"))).map_err(|error| {
        let _ = fs::rename(&kept, &backups);
        format!("Cannot set the journal aside: {error}")
    })
}

/// What another installation that runs has in common with the one of the session.
#[derive(Debug, Default)]
pub struct InUse {
    pub mods_folder: bool,
    /// The profile files of the others. Two copies from one store have the same one, and a game writes
    /// the list of mods that it read at its start back into it.
    pub profiles: Vec<PathBuf>,
    /// The profile file of one is not known, so it can be any.
    pub any_profile: bool,
}

#[derive(Debug, Default)]
pub struct Restored {
    /// For the user.
    pub notes: Vec<String>,
    /// What was in use has to be put back later.
    pub is_waiting: bool,
}

/// Puts everything back. The steps for what is in use stay in the journal. An error leaves the rest for
/// another attempt.
pub fn restore(data: &Path, in_use: &InUse) -> Result<Restored> {
    let path = data.join(JOURNAL);
    if !path.is_file() {
        return Ok(Restored::default());
    }
    let mut journal = read_journal(data)?;
    let is_kept = |op: &Op| op.is_in_use(in_use);
    // A missing drive looks the same as deleted files, but its files still hold the mods.
    let mut now = journal.ops.iter().filter(|op| !is_kept(op));
    if let Some(op) = now.find(|op| drive_is_missing(op.path())) {
        return Err(format!(
            "The drive of {} is not connected. Connect it, under the same letter, to restore the game files.",
            op.path().display()
        ));
    }
    let is_complete = journal.is_complete;
    let mut notes = std::mem::take(&mut journal.notes);
    let mut failures = Vec::new();
    let mut remaining = Vec::new();
    while let Some(op) = journal.ops.pop() {
        // What is left of a mod would be taken for something that it made.
        let is_early = matches!(&op, Op::Folder { path, .. }
            if remaining.iter().any(|left: &Op| left.path().ancestors().any(|p| is_same_name(p, path))));
        if is_kept(&op) || is_early {
            remaining.push(op);
            continue;
        }
        match undo(&op, is_complete, &mut notes) {
            Ok(()) => {}
            Err(e) => {
                failures.push(e);
                remaining.push(op);
            }
        }
    }
    if remaining.is_empty() {
        fs::remove_file(&path).context(|| "Cannot remove the journal")?;
        let _ = fs::remove_dir_all(data.join("backups").join("session"));
        return Ok(Restored {
            notes,
            is_waiting: false,
        });
    }
    remaining.reverse();
    write_journal(
        data,
        &Journal {
            ops: remaining,
            game: journal.game,
            is_complete,
            notes: notes.clone(),
        },
    )?;
    if failures.is_empty() {
        return Ok(Restored {
            notes,
            is_waiting: true,
        });
    }
    Err(failures.join(" "))
}

fn drive_is_missing(path: &Path) -> bool {
    path.ancestors()
        .last()
        .is_some_and(|root| root.has_root() && !root.exists())
}

/// Keeps what ReShade wrote during the session: settings for next time, and its log to read.
fn keep_written(path: &Path, backup: Option<&Path>, source: &Path) {
    let Ok(now) = fs::read(path) else { return };
    let same = |other: &Path| fs::read(other).is_ok_and(|bytes| bytes == now);
    // The same as the backup: an earlier attempt has already put the user's own file back.
    if !same(source) && !backup.is_some_and(same) {
        let _ = create_parent(source).and_then(|()| write_atomic(source, &now));
    }
}

fn is_library(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["dll", "asi", "exe"]
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// Whether a program library is no longer the one that was put there, for example because Steam updated
/// or repaired it. Other files say nothing: the game and ReShade write to them.
fn is_replaced(path: &Path, backup: Option<&Path>, source: &Path) -> Result<bool> {
    if !is_library(path) {
        return Ok(false);
    }
    let now = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    // Without the mod's file there is nothing to compare with.
    let Ok(ours) = fs::read(source) else {
        return Ok(false);
    };
    // The same as the backup: an earlier attempt has already put it back.
    Ok(now != ours && !backup.is_some_and(|b| fs::read(b).is_ok_and(|bytes| bytes == now)))
}

fn undo(op: &Op, is_complete: bool, notes: &mut Vec<String>) -> Result<()> {
    match op {
        Op::Pak { snapshot } => {
            if !snapshot.restore()? {
                notes.push(format!(
                    "{} was replaced by a game update, so it was left as it is.",
                    file_label(&snapshot.path)
                ));
            }
        }
        Op::File {
            path,
            backup,
            source,
        } => {
            let is_ini = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ini"));
            let is_kept_log = source
                .as_ref()
                .and_then(|s| s.parent()?.parent())
                .is_some_and(|folder| folder.ends_with(RESHADE_LOGS));
            if let Some(source) = source
                .as_ref()
                .filter(|_| (is_ini || is_kept_log) && is_complete)
            {
                keep_written(path, backup.as_deref(), source);
            }
            // A deploy that was cut off can have left half a file, which is ours all the same.
            if let Some(source) = source.as_ref().filter(|_| is_complete) {
                if is_replaced(path, backup.as_deref(), source)? {
                    notes.push(format!(
                        "{} was replaced during the session, probably by a game update, so it was left as it is.",
                        file_label(path)
                    ));
                    return Ok(());
                }
            }
            if let Some(backup) = backup {
                // The folder is gone only if the game was removed.
                if path.parent().is_some_and(Path::is_dir) {
                    replace_safely(backup, path)
                        .context(|| format!("Cannot restore {}", path.display()))?;
                }
            } else {
                missing_is_fine(fs::remove_file(path))
                    .context(|| format!("Cannot remove {}", path.display()))?;
            }
        }
        Op::Folder { path, made } => {
            if let Some(made) = made {
                take_out_made(path, made, is_complete)?;
            }
            // Fails when something else has been put there, which must stay.
            let _ = fs::remove_dir(path);
        }
        Op::ModFolder { path } => missing_is_fine(fs::remove_dir_all(path))
            .context(|| format!("Cannot remove {}", path.display()))?,
        Op::Profile { path, saved } => {
            if path.is_file() {
                let bytes = fs::read(path).context(|| "Cannot read the game's profile")?;
                match profile_config::restore(&bytes, saved) {
                    Ok(restored) if restored == bytes => {}
                    Ok(restored) => write_atomic(path, &restored)?,
                    Err(e) => notes.push(e),
                }
            }
        }
    }
    Ok(())
}

fn missing_is_fine(result: std::io::Result<()>) -> std::io::Result<()> {
    match result {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned())
}

fn create_parent(path: &Path) -> Result<()> {
    path.parent().map_or(Ok(()), |parent| {
        fs::create_dir_all(parent).context(|| format!("Cannot create {}", parent.display()))
    })
}

/// Windows does not tell upper and lower case apart.
fn is_same_name(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Records the folders that have to be created for `path`, outermost first. `made_here` is where the
/// files go that mods make in them.
fn list_new_folders(path: &Path, stop: &Path, made_here: &Path, ops: &mut Vec<Op>) {
    let mut new: Vec<PathBuf> = path
        .ancestors()
        .skip(1)
        .take_while(|p| *p != stop && !p.exists())
        .map(Path::to_path_buf)
        .collect();
    new.reverse();
    for (depth, folder) in new.into_iter().enumerate() {
        // Mods can spell it differently. A second step for it would come before those of the files in it.
        let known = ops
            .iter()
            .any(|op| matches!(op, Op::Folder { path, .. } if is_same_name(path, &folder)));
        if !known {
            let place = folder.strip_prefix(stop).ok().filter(|_| depth == 0);
            let made = place.map(|place| made_here.join(place));
            ops.push(Op::Folder { path: folder, made });
        }
    }
}

/// Keeps one untouched copy of `initial.pak` per game version, as a last resort.
fn keep_original(path: &Path, data: &Path) -> Result<()> {
    let folder = data.join("backups").join("paks");
    fs::create_dir_all(&folder).context(|| "Cannot create the backup folder")?;
    let meta = path.metadata().context(|| "Cannot read initial.pak")?;
    let stamp = meta
        .modified()
        .map(|t| {
            chrono::DateTime::<chrono::Local>::from(t)
                .format("%Y%m%d-%H%M%S")
                .to_string()
        })
        .unwrap_or_default();
    let copy = folder.join(format!("initial-{stamp}-{}.pak", meta.len()));
    if copy.exists() {
        return Ok(());
    }
    let temp = copy.with_extension("tmp");
    copy_safely(path, &temp)
        .and_then(|_| fs::rename(&temp, &copy))
        .context(|| "Cannot back up initial.pak")
}

pub fn modio_folder(mods_path: &str) -> Result<PathBuf> {
    if mods_path.is_empty() {
        return Err("The game's mod folder is not set. Check it in Settings.".into());
    }
    Ok(Path::new(mods_path).join(".modio").join("mods"))
}

/// Mods already in the game's own folder.
pub fn installed_ids(folder: &Path) -> Vec<i64> {
    let mut ids: Vec<i64> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok())
        .collect();
    ids.sort_unstable();
    ids
}

fn stash(mods_path: &str, folder: &str, name: &str, source: &Path) -> Result<PathBuf> {
    let dest = Path::new(mods_path).join(STASH).join(folder).join(name);
    let stamp = |p: &Path| {
        let meta = p.metadata().ok()?;
        Some((meta.len(), meta.modified().ok()?))
    };
    if stamp(&dest).is_none() || stamp(&dest) != stamp(source) {
        let _ = fs::remove_file(&dest);
        // Copying to a temporary name first means an interrupted copy is never mistaken for a pak.
        let temp = dest.with_extension("tmp");
        let _ = fs::remove_file(&temp);
        link_or_copy(source, &temp)?;
        fs::rename(&temp, &dest).context(|| format!("Cannot prepare {name}"))?;
    }
    Ok(dest)
}

/// Removes the prepared copies of a version's paks.
pub fn clear_stash(mods_path: &str, folder: &str) {
    if !mods_path.is_empty() && !folder.is_empty() {
        let _ = fs::remove_dir_all(Path::new(mods_path).join(STASH).join(folder));
    }
}

fn link_or_copy(source: &Path, dest: &Path) -> Result<()> {
    create_parent(dest)?;
    if fs::hard_link(source, dest).is_ok() {
        return Ok(());
    }
    // `copy` keeps the modified date on Windows, which `stash` relies on.
    fs::copy(source, dest)
        .map(|_| ())
        .context(|| format!("Cannot copy {}", source.display()))
}

/// Checksums of every file below a folder, to show that a restore was complete.
#[cfg(test)]
pub fn fingerprint(folder: &Path) -> std::collections::HashMap<PathBuf, u32> {
    crate::archive::walk(folder)
        .unwrap()
        .into_iter()
        .map(|f| {
            let sum = crc32fast::hash(&fs::read(&f).unwrap());
            (f, sum)
        })
        .collect()
}

#[cfg(test)]
#[path = "deploy_tests.rs"]
mod tests;
