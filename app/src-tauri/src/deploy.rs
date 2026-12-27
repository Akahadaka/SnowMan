//! Puts a profile's mods into the game and takes them out again.
//!
//! Every change is written to a journal before it is made. Whatever interrupts a session (a crash, a
//! power cut), the next start can still put the game back exactly as it was.

use crate::analyse::{PlanFile, Target};
use crate::error::{Context, Result};
use crate::game::GameFolders;
use crate::merge::{merge_strings, merge_versions, same_content};
use crate::model::{DeployPreview, FileConflict};
use crate::pak::{normalise, patch, Content, Pak, PakEntry, PakSnapshot, Replacement};
use crate::profile_config::{self, SavedKeys};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const JOURNAL: &str = "journal.json";
/// Pak copies of our own, on the same drive as the game's mod folder, so that they can be linked.
const STASH: &str = ".snowman";

pub struct DeployMod {
    pub key: String,
    pub name: String,
    /// Folder the files' `source` paths are relative to.
    pub root: PathBuf,
    /// In the order they apply.
    pub files: Vec<PlanFile>,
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

/// All versions of one pak entry, in load order.
struct Edit {
    entry: String,
    writers: Vec<(usize, Source)>,
}

struct ModioFolder {
    key: String,
    id: i64,
    json: Vec<u8>,
    files: Vec<(String, PathBuf)>,
}

pub struct Prepared {
    paks: BTreeMap<String, Vec<Replacement>>,
    game_files: BTreeMap<String, PathBuf>,
    modio: Vec<ModioFolder>,
    pub preview: DeployPreview,
}

/// Reads all mods, settles conflicts and lists what has to change. Changes nothing.
pub fn prepare(mods: &[DeployMod], paks_folder: &Path, smart_merge: bool) -> Result<Prepared> {
    let mut edits: BTreeMap<String, BTreeMap<String, Edit>> = BTreeMap::new();
    let mut game_files: BTreeMap<String, (usize, PathBuf)> = BTreeMap::new();
    let mut modio = Vec::new();
    let mut preview = DeployPreview::default();

    let mut add = |pak: &str, entry: &str, at: usize, source: Source| {
        let edit = edits
            .entry(pak.to_lowercase())
            .or_default()
            .entry(normalise(entry))
            .or_insert_with(|| Edit {
                entry: entry.to_string(),
                writers: Vec::new(),
            });
        // An option replaces the same file of its own mod's base.
        edit.writers.retain(|(writer, _)| *writer != at);
        edit.writers.push((at, source));
    };

    for (at, item) in mods.iter().enumerate() {
        let mut paks = Vec::new();
        for file in &item.files {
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
                        add(pak, entry, at, Source::File(source.clone()));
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
                                Source::Entry(theirs.clone(), i),
                            );
                        }
                    }
                }
                Target::Modio { file } => paks.push((file.clone(), source)),
                Target::Game { path } => {
                    if let Some((other, _)) = game_files.insert(path.clone(), (at, source)) {
                        if other != at {
                            preview.conflicts.push(FileConflict {
                                target: path.clone(),
                                mods: vec![mods[other].name.clone(), item.name.clone()],
                                merged: false,
                            });
                        }
                    }
                }
            }
        }
        if !paks.is_empty() {
            preview
                .paks
                .extend(paks.iter().map(|(name, _)| format!("{}/{name}", item.name)));
            modio.push(ModioFolder {
                key: item.key.clone(),
                id: item.modio_id,
                json: item.modio_json.clone(),
                files: paks,
            });
        }
    }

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
            if settled.writers.len() > 1 && !edit.entry.ends_with(".str") {
                preview.conflicts.push(FileConflict {
                    target: format!("{pak_name}/{}", edit.entry),
                    mods: settled
                        .writers
                        .iter()
                        .map(|&m| mods[m].name.clone())
                        .collect(),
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
        game_files: game_files.into_iter().map(|(p, (_, s))| (p, s)).collect(),
        modio,
        preview,
    })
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
    let mut writers: Vec<(usize, &Source)> = edit.writers.iter().map(|(m, s)| (*m, s)).collect();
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
    },
    /// A mod folder that is entirely ours; removed with its contents.
    ModFolder {
        path: PathBuf,
    },
    Profile {
        path: PathBuf,
        saved: SavedKeys,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    ops: Vec<Op>,
}

pub struct Places<'a> {
    /// SnowMan's own data folder.
    pub data: &'a Path,
    pub game: &'a GameFolders,
    pub mods_path: &'a str,
    pub profile_config_path: &'a str,
}

pub fn has_journal(data: &Path) -> bool {
    data.join(JOURNAL).is_file()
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
    write_atomic(&data.join(JOURNAL), &bytes)
}

/// Applies the prepared changes. On failure everything already changed is put back.
pub fn apply(prepared: Prepared, places: &Places) -> Result<()> {
    if has_journal(places.data) {
        return Err("The previous session has not been restored yet.".into());
    }
    let result = apply_steps(prepared, places);
    if let Err(error) = &result {
        if let Err(restore_error) = restore(places.data) {
            return Err(format!("{error} Restoring also failed: {restore_error}"));
        }
    }
    result
}

fn apply_steps(prepared: Prepared, places: &Places) -> Result<()> {
    let mut ops = Vec::new();

    for pak in prepared.paks.keys() {
        let path = places.game.paks.join(pak);
        if pak == "initial.pak" {
            keep_original(&path, places.data)?;
        }
        ops.push(Op::Pak {
            snapshot: PakSnapshot::take(&path)?,
        });
    }

    let backups = places.data.join("backups").join("session");
    let mut writes: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (relative, source) in &prepared.game_files {
        let path = places.game.bin.join(relative);
        list_new_folders(&path, &places.game.bin, &mut ops);
        let backup = if path.exists() {
            fs::create_dir_all(&backups).context(|| "Cannot create the backup folder")?;
            let backup = backups.join(format!("{:04}", writes.len()));
            fs::copy(&path, &backup).context(|| format!("Cannot back up {}", path.display()))?;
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
    if !prepared.game_files.is_empty() {
        let log = places.game.bin.join("ReShade.log");
        if !log.exists() {
            ops.push(Op::File {
                path: log,
                backup: None,
                source: None,
            });
        }
    }

    let mut links: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut new_profile = None;
    if !prepared.modio.is_empty() {
        let installed = modio_folder(places.mods_path)?;
        let config = Path::new(places.profile_config_path);
        if places.profile_config_path.is_empty() || !config.is_file() {
            return Err("The game's profile file was not found, so mod paks cannot be switched on. Start the game once, then check the path in Settings.".into());
        }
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
                let stashed = stash(places.mods_path, &item.key, name, source)?;
                links.push((stashed, folder.join(name)));
            }
            ops.push(Op::ModFolder {
                path: folder.clone(),
            });
            let json = places
                .data
                .join("mods")
                .join(&item.key)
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
    }

    // Nothing has been changed up to here, and nothing may be before the journal is on disk.
    write_journal(places.data, &Journal { ops })?;

    for (pak, replacements) in &prepared.paks {
        patch(&places.game.paks.join(pak), replacements)?;
    }
    for (source, dest) in &links {
        link_or_copy(source, dest)?;
    }
    for (source, dest) in &writes {
        create_parent(dest)?;
        fs::copy(source, dest).context(|| format!("Cannot write {}", dest.display()))?;
    }
    if let Some((path, bytes)) = new_profile {
        write_atomic(&path, &bytes)?;
    }
    Ok(())
}

/// Puts everything back. Returns notes for the user; an error leaves the rest for another attempt.
pub fn restore(data: &Path) -> Result<Vec<String>> {
    let path = data.join(JOURNAL);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let bytes = fs::read(&path).context(|| "Cannot read the journal")?;
    let mut journal: Journal =
        serde_json::from_slice(&bytes).context(|| "The restore journal is damaged")?;
    let mut notes = Vec::new();
    let mut failures = Vec::new();
    let mut remaining = Vec::new();
    while let Some(op) = journal.ops.pop() {
        match undo(&op, &mut notes) {
            Ok(()) => {}
            Err(e) => {
                failures.push(e);
                remaining.push(op);
            }
        }
    }
    if failures.is_empty() {
        fs::remove_file(&path).context(|| "Cannot remove the journal")?;
        let _ = fs::remove_dir_all(data.join("backups").join("session"));
        return Ok(notes);
    }
    remaining.reverse();
    write_journal(data, &Journal { ops: remaining })?;
    Err(failures.join(" "))
}

fn undo(op: &Op, notes: &mut Vec<String>) -> Result<()> {
    match op {
        Op::Pak { snapshot } => {
            if !snapshot.restore()? {
                notes.push(format!(
                    "{} was changed by a game update, so it was left as it is.",
                    file_label(&snapshot.path)
                ));
            }
        }
        Op::File {
            path,
            backup,
            source,
        } => {
            // Settings changed in the game (ReShade) belong to the mod; keep them for next time.
            if let Some(source) = source {
                let is_ini = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("ini"));
                if is_ini && path.is_file() && source.is_file() {
                    let _ = fs::copy(path, source);
                }
            }
            if let Some(backup) = backup {
                fs::copy(backup, path).context(|| format!("Cannot restore {}", path.display()))?;
            } else {
                missing_is_fine(fs::remove_file(path))
                    .context(|| format!("Cannot remove {}", path.display()))?;
            }
        }
        // Fails when something else has been put there, which must stay.
        Op::Folder { path } => drop(fs::remove_dir(path)),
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

/// Records the folders that have to be created for `path`, outermost first.
fn list_new_folders(path: &Path, stop: &Path, ops: &mut Vec<Op>) {
    let mut new: Vec<PathBuf> = path
        .ancestors()
        .skip(1)
        .take_while(|p| *p != stop && !p.exists())
        .map(Path::to_path_buf)
        .collect();
    new.reverse();
    for folder in new {
        let known = ops
            .iter()
            .any(|op| matches!(op, Op::Folder { path } if *path == folder));
        if !known {
            ops.push(Op::Folder { path: folder });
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
    fs::copy(path, &temp)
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

fn stash(mods_path: &str, key: &str, name: &str, source: &Path) -> Result<PathBuf> {
    let dest = Path::new(mods_path).join(STASH).join(key).join(name);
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

/// Removes the prepared copies of a mod's paks.
pub fn clear_stash(mods_path: &str, key: &str) {
    if !mods_path.is_empty() && !key.is_empty() {
        let _ = fs::remove_dir_all(Path::new(mods_path).join(STASH).join(key));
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
fn fingerprint(folder: &Path) -> std::collections::HashMap<PathBuf, u32> {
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
