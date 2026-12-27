//! An index of every file inside the game's paks. It is the reference that tells the analyser where a
//! loose mod file belongs.

use crate::error::{Context, Result};
use crate::pak::{normalise, Pak};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Tool data that the game never loads while playing.
const IGNORED_PAKS: [&str; 3] = ["editor.pak", "mod.pak", "shader.pak"];

#[derive(Clone, Debug)]
pub struct Located {
    /// Spelling used by the game, with forward slashes.
    pub name: String,
    pub paks: Vec<String>,
    pub size: u64,
}

#[derive(Default)]
pub struct GameIndex {
    files: HashMap<String, Located>,
    /// File name to normalised paths, for paks that are always loaded.
    by_name: HashMap<String, Vec<String>>,
    /// Normalised folder to its original spelling.
    folders: HashMap<String, String>,
    paks: Vec<String>,
    entry_counts: HashMap<String, usize>,
}

impl GameIndex {
    pub fn load(paks_folder: &Path) -> Result<Self> {
        let mut index = Self::default();
        let mut names: Vec<String> = std::fs::read_dir(paks_folder)
            .context(|| format!("Cannot read {}", paks_folder.display()))?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.to_lowercase().ends_with(".pak"))
            .collect();
        // Always-loaded paks first, so that their spelling and size win.
        names.sort_by_key(|n| (is_scoped(n), n.clone()));
        for name in names {
            let lower = name.to_lowercase();
            index.paks.push(lower.clone());
            if IGNORED_PAKS.contains(&lower.as_str()) {
                continue;
            }
            // One damaged map pak must not stop every mod from working.
            if let Ok(pak) = Pak::open(&paks_folder.join(&name)) {
                index.add_pak(
                    &lower,
                    pak.entries.iter().map(|e| (e.name.as_str(), e.size)),
                );
            }
        }
        if index.pak_size("initial.pak") == 0 {
            return Err("The game's initial.pak could not be read".into());
        }
        Ok(index)
    }

    /// Loads the index once per version of the game.
    pub fn cached(paks_folder: &Path) -> Result<Arc<Self>> {
        type Key = (std::path::PathBuf, u64, Option<SystemTime>);
        static CACHE: Mutex<Option<(Key, Arc<GameIndex>)>> = Mutex::new(None);
        let meta = std::fs::metadata(paks_folder.join("initial.pak"))
            .context(|| "The game's initial.pak is missing")?;
        let key = (paks_folder.to_path_buf(), meta.len(), meta.modified().ok());
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_key, index)) = cache.as_ref() {
            if *cached_key == key {
                return Ok(index.clone());
            }
        }
        let index = Arc::new(Self::load(paks_folder)?);
        *cache = Some((key, index.clone()));
        Ok(index)
    }

    pub fn add_pak<'a>(&mut self, pak: &str, entries: impl Iterator<Item = (&'a str, u64)>) {
        if !self.paks.iter().any(|p| p == pak) {
            self.paks.push(pak.to_string());
        }
        let mut count = 0;
        for (raw, size) in entries {
            count += 1;
            let name = raw.replace('\\', "/");
            let key = normalise(raw);
            if let Some(found) = self.files.get_mut(&key) {
                // Map paks repeat shared files; only the always-loaded copy matters then.
                let shared = found.paks.iter().any(|p| !is_scoped(p));
                if !(shared && is_scoped(pak)) {
                    found.paks.push(pak.to_string());
                }
                continue;
            }
            if let Some((folder, _)) = name.rsplit_once('/') {
                self.folders
                    .entry(folder.to_lowercase())
                    .or_insert_with(|| folder.to_string());
            }
            if !is_scoped(pak) {
                self.by_name
                    .entry(file_name(&key).to_string())
                    .or_default()
                    .push(key.clone());
            }
            self.files.insert(
                key,
                Located {
                    name,
                    paks: vec![pak.to_string()],
                    size,
                },
            );
        }
        self.entry_counts.insert(pak.to_string(), count);
    }

    pub fn find(&self, path: &str) -> Option<&Located> {
        self.files.get(&normalise(path))
    }

    /// Normalised paths of every always-loaded file with this name.
    pub fn named(&self, name: &str) -> &[String] {
        self.by_name
            .get(&name.to_lowercase())
            .map_or(&[], Vec::as_slice)
    }

    pub fn is_game_pak(&self, name: &str) -> bool {
        self.paks.iter().any(|p| p.eq_ignore_ascii_case(name))
    }

    /// Respells the folders of a new file the way the game spells them.
    pub fn respell(&self, path: &str) -> String {
        let mut folder = path;
        while let Some((parent, _)) = folder.rsplit_once('/') {
            if let Some(known) = self.folders.get(&parent.to_lowercase()) {
                return format!("{known}{}", &path[parent.len()..]);
            }
            folder = parent;
        }
        path.to_string()
    }

    pub fn pak_size(&self, pak: &str) -> usize {
        self.entry_counts.get(pak).copied().unwrap_or(0)
    }
}

/// Paks that are only loaded for one map or garage.
fn is_scoped(pak: &str) -> bool {
    let pak = pak.to_lowercase();
    pak.starts_with("level_") || pak.starts_with("ref_")
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
