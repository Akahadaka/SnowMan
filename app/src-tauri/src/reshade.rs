//! Tells the two builds of ReShade apart. Only the one "with full add-on support" loads add-ons; the
//! normal one skips them and says so in its log alone.

use crate::analyse::is_loader_dll;
use regex::bytes::Regex;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

/// In every ReShade that knows add-ons. The name alone is also in mods that only look for ReShade.
static RESHADE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?-u)Searching for add-ons").unwrap());
static LIMITED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?-u)only limited add-on functionality").unwrap());

type Answers = HashMap<PathBuf, (u64, SystemTime, Option<Build>)>;
/// The files are some megabytes long and are asked about often.
static ANSWERS: LazyLock<Mutex<Answers>> = LazyLock::new(Mutex::default);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    Normal,
    AddOn,
}

/// Which build a file is, or `None` if it is not ReShade.
pub fn build_of(file: &Path) -> Option<Build> {
    let info = fs::metadata(file).ok().filter(fs::Metadata::is_file)?;
    let (size, changed) = (info.len(), info.modified().ok()?);
    let answers = || ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((known_size, known_change, build)) = answers().get(file) {
        if (*known_size, *known_change) == (size, changed) {
            return *build;
        }
    }
    let bytes = fs::read(file).ok()?;
    let build = RESHADE.is_match(&bytes).then(|| {
        if LIMITED.is_match(&bytes) {
            Build::Normal
        } else {
            Build::AddOn
        }
    });
    answers().insert(file.to_path_buf(), (size, changed, build));
    build
}

/// Which build the game loads, given the files that lie beside it.
pub fn loaded_build<'a>(files: impl Iterator<Item = (&'a str, &'a Path)>) -> Option<Build> {
    let (mut by_windows, mut by_a_loader) = (None, None);
    for (name, path) in files {
        let found = if is_loader_dll(name) {
            &mut by_windows
        } else if is_library(name) {
            &mut by_a_loader
        } else {
            continue;
        };
        if *found != Some(Build::Normal) {
            *found = build_of(path).or(*found);
        }
    }
    by_windows.or(by_a_loader)
}

fn is_library(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dll") || e.eq_ignore_ascii_case("asi"))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;

    pub const NORMAL: &[u8] =
        b"MZ ReShade Searching for add-ons (*.addon has only limited add-on functionality.";
    pub const ADD_ON: &[u8] = b"MZ ReShade Searching for add-ons (*.addon Loading add-on from";
    /// As in `WalkMode.dll`.
    const MENTIONS_IT: &[u8] = b"MZ found ReShade overlay";

    #[test]
    fn tells_the_builds_apart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("dxgi.dll");
        assert_eq!(build_of(&file), None);
        for (bytes, build) in [
            (NORMAL, Some(Build::Normal)),
            (ADD_ON, Some(Build::AddOn)),
            (MENTIONS_IT, None),
        ] {
            // Another file under the same name, so the first answer must not be remembered.
            fs::write(&file, bytes).unwrap();
            assert_eq!(build_of(&file), build);
        }
    }

    #[test]
    fn judges_by_the_file_that_the_game_loads() {
        let dir = tempfile::tempdir().unwrap();
        let (normal, add_on) = (dir.path().join("n"), dir.path().join("a"));
        fs::write(&normal, NORMAL).unwrap();
        fs::write(&add_on, ADD_ON).unwrap();
        let loaded = |files: &[(&str, bool)]| {
            let path = |is_add_on: bool| if is_add_on { &*add_on } else { &*normal };
            loaded_build(files.iter().map(|(name, a)| (*name, path(*a))))
        };
        assert_eq!(loaded(&[]), None);
        assert_eq!(loaded(&[("dxgi.dll", true)]), Some(Build::AddOn));
        assert_eq!(loaded(&[("DXGI.dll", false)]), Some(Build::Normal));
        // An unused one must not hide the other.
        let unused = [("dxgi.dll", false), ("ReShade64.dll", true)];
        assert_eq!(loaded(&unused), Some(Build::Normal));
        let both = [("opengl32.dll", true), ("dxgi.dll", false)];
        assert_eq!(loaded(&both), Some(Build::Normal));
        // Started by another loader.
        assert_eq!(loaded(&[("ReShade64.asi", true)]), Some(Build::AddOn));
        assert_eq!(loaded(&[("readme.txt", true)]), None);
    }

    /// `RESHADE_DLLS=<folder> cargo test real_reshade -- --ignored`, with the libraries from
    /// reshade.me, those with add-on support named `*_Addon.dll`.
    #[test]
    #[ignore = "needs the real libraries"]
    fn real_reshade() {
        let folder = std::env::var("RESHADE_DLLS").unwrap();
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let is_add_on = path.to_string_lossy().contains("_Addon");
            let expected = if is_add_on {
                Build::AddOn
            } else {
                Build::Normal
            };
            assert_eq!(build_of(&path), Some(expected), "{}", path.display());
        }
    }
}
