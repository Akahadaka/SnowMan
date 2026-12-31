//! Finds the logs of SnowMan, of mods and of the game, and reads them. Changes nothing.

use crate::archive::decode_text;
use crate::deploy::{kept_reshade_log, made_by_mods};
use crate::error::{Context, Result};
use crate::game;
use crate::model::{LogFile, LogSource, LogText};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Enough for any session, and still quick to show.
const MAX_READ: u64 = 1 << 20;
/// How many folders below the game's program are searched.
const MAX_DEPTH: usize = 5;
/// Folders that belong to no single mod, even if only one of the installed mods uses them.
const SHARED_FOLDERS: [&str; 4] = ["", "mods", "plugins", "scripts"];

pub struct LogPlaces {
    /// SnowMan's own data folder.
    pub data: PathBuf,
    /// Folder of `SnowRunner.exe`, if the game was found.
    pub bin: Option<PathBuf>,
    pub documents: PathBuf,
}

/// What a mod puts into the folder of the game's program.
pub struct ModFiles {
    pub name: String,
    pub readme: String,
    /// Relative to that folder.
    pub files: Vec<String>,
}

pub fn list(places: &LogPlaces, mods: &[ModFiles]) -> Vec<LogFile> {
    let mut logs: Vec<LogFile> = ["snowman.log", "snowman.old.log"]
        .iter()
        .filter_map(|name| describe(&places.data.join(name), LogSource::Snowman, Vec::new()))
        .collect();

    if let Some(bin) = &places.bin {
        // After a session, a log is where the folder of its mod went.
        let made = made_by_mods(&places.data, bin);
        let found = [bin, &made].into_iter().flat_map(|folder| {
            let logs = find_logs(folder, MAX_DEPTH, is_log).into_iter();
            logs.map(move |path| (folder, path))
        });
        for (folder, path) in found {
            let place = normalise(&path.strip_prefix(folder).unwrap_or(&path).to_string_lossy());
            let owners = find_owners(&place, mods);
            // The game keeps a few logs of its own beside its program.
            let is_mods = !owners.is_empty() || place.contains('/') || place == "reshade.log";
            let source = if is_mods {
                LogSource::Mod
            } else {
                LogSource::Game
            };
            logs.extend(describe(&path, source, owners));
        }
    }
    let without_new_log = |bin: &&PathBuf| !bin.join("ReShade.log").is_file();
    if let Some(bin) = places.bin.as_ref().filter(without_new_log) {
        let owners = find_owners("reshade.log", mods);
        logs.extend(describe(
            &kept_reshade_log(&places.data, bin),
            LogSource::Mod,
            owners,
        ));
    }

    let is_text = |name: &str| has_extension(name, "log") || has_extension(name, "txt");
    logs.extend(
        find_logs(&game::logs_path(&places.documents), 1, is_text)
            .iter()
            .filter_map(|path| describe(path, LogSource::Game, Vec::new())),
    );
    logs
}

fn has_extension(name: &str, extension: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn is_log(name: &str) -> bool {
    let lower = name.to_lowercase();
    has_extension(name, "log")
        || (lower.ends_with("log.txt")
            && !["changelog.txt", "catalog.txt"]
                .iter()
                .any(|other| lower.ends_with(other)))
}

/// Leaves out what cannot be read, so that one odd folder does not hide all other logs.
fn find_logs(folder: &Path, depth: usize, is_wanted: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![(folder.to_path_buf(), 1)];
    while let Some((folder, level)) = open.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            // Says neither for a link, so links are not followed.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && level < depth {
                open.push((entry.path(), level + 1));
            } else if kind.is_file() && is_wanted(&entry.file_name().to_string_lossy()) {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    found
}

fn describe(path: &Path, source: LogSource, mods: Vec<String>) -> Option<LogFile> {
    // Not the metadata of the folder's entry: Windows updates that only when a file is closed.
    let meta = path.metadata().ok().filter(fs::Metadata::is_file)?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(LogFile {
        id: path.to_string_lossy().into_owned(),
        name: path.file_name()?.to_string_lossy().into_owned(),
        source,
        mods,
        size: meta.len(),
        modified: i64::try_from(modified.as_secs()).unwrap_or_default(),
    })
}

fn normalise(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

/// Splits a path into its folder, which is empty at the top, and its name.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// The mods that a log belongs to, from the strongest sign to the weakest.
fn find_owners(log: &str, mods: &[ModFiles]) -> Vec<String> {
    let (folder, name) = split(log);
    let stem = |name: &str| name.split('.').next().unwrap_or_default().to_string();
    let names = |is_owner: &dyn Fn(&ModFiles) -> bool| -> Vec<String> {
        let mut names: Vec<String> = mods
            .iter()
            .filter(|m| is_owner(m))
            .map(|m| m.name.clone())
            .collect();
        // The same mod from mod.io and from a file.
        names.sort();
        names.dedup();
        names
    };
    let has_file = |m: &ModFiles, is_match: &dyn Fn(&str, &str) -> bool| {
        m.files.iter().any(|file| {
            let file = normalise(file);
            let (folder, name) = split(&file);
            is_match(folder, name)
        })
    };

    // CargoStrap.dll writes CargoStrap.log and CargoStrap.prev.log.
    let same_name = names(&|m| has_file(m, &|f, n| f == folder && stem(n) == stem(name)));
    if !same_name.is_empty() {
        return same_name;
    }
    if !SHARED_FOLDERS.contains(&folder) {
        let same_folder = names(&|m| has_file(m, &|f, _| f == folder));
        if same_folder.len() == 1 {
            return same_folder;
        }
    }
    names(&|m| mentions(&m.readme.to_lowercase(), name))
}

/// Whether a text holds a file name, and not only as the end of a longer one.
fn mentions(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
    })
}

/// Reads a log, or only its end if it is very long. The game may be writing to it.
pub fn read(path: &Path) -> Result<LogText> {
    let what = || format!("Cannot read {}", path.display());
    let mut file = File::open(path).context(what)?;
    let size = file.metadata().context(what)?.len();
    let is_truncated = size > MAX_READ;
    let mut bytes = Vec::new();
    if is_truncated {
        let mut mark = [0; 2];
        file.read_exact(&mut mark).context(what)?;
        if is_wide(&mark) {
            bytes.extend(mark);
        }
        // An even position, so that the two bytes of a wide character stay together.
        let start = (size - MAX_READ).next_multiple_of(2);
        file.seek(SeekFrom::Start(start)).context(what)?;
    }
    file.take(MAX_READ).read_to_end(&mut bytes).context(what)?;

    let is_wide = is_wide(&bytes);
    if !is_wide {
        // Half a character would make the rest look like an older encoding.
        if is_truncated {
            let first_line = bytes
                .iter()
                .position(|&b| b == b'\n')
                .map_or(0, |at| at + 1);
            bytes.drain(..first_line);
        }
        if let Err(error) = std::str::from_utf8(&bytes) {
            if error.error_len().is_none() {
                bytes.truncate(error.valid_up_to());
            }
        }
    }
    let mut text = decode_text(&bytes);
    if is_truncated && is_wide {
        if let Some((_, rest)) = text.split_once('\n') {
            text = rest.to_string();
        }
    }
    Ok(LogText { text, is_truncated })
}

/// Whether a text starts with the mark of UTF-16.
fn is_wide(bytes: &[u8]) -> bool {
    matches!(bytes, [0xff, 0xfe, ..] | [0xfe, 0xff, ..])
}

#[cfg(test)]
#[path = "logs_tests.rs"]
mod tests;
