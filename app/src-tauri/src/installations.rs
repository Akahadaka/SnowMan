//! The copies of the game that SnowMan knows, and the one of them that it works on.
//!
//! The list in `state.json` is the truth. `Library::settings` holds the values of the active one beside
//! those that all share, so that callers and an older SnowMan need not know about the list.

use crate::error::Result;
use crate::game;
use crate::library::Library;
use crate::model::{DetectedGame, LaunchMode, Settings, StoreId};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// One installation as it is saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedInstallation {
    pub id: String,
    pub store: StoreId,
    pub install_path: String,
    pub profile_config_path: String,
    pub launch_mode: LaunchMode,
    /// The profile that was active when the player switched away from this installation.
    pub last_profile_id: String,
    pub is_detected: bool,
}

impl SavedInstallation {
    fn is_at(&self, install_path: &str) -> bool {
        game::is_same_folder(&self.install_path, install_path)
    }

    /// Also if one of the folders is inside the other.
    fn is_game_at(&self, install_path: &str) -> bool {
        game::is_same_game(&self.install_path, install_path)
    }

    /// Where SnowMan found a game by itself is a fact, for as long as the game is there.
    fn can_be_moved(&self) -> bool {
        !self.is_detected || game::folders(&self.install_path).is_err()
    }

    /// The game writes this file when it runs for the first time.
    pub fn has_profile_file(&self) -> bool {
        Path::new(&self.profile_config_path).is_file()
    }
}

pub fn store_name(store: StoreId) -> &'static str {
    match store {
        StoreId::Steam => "Steam",
        StoreId::Epic => "Epic",
        StoreId::Other => "Other",
    }
}

/// Whether another installation in the list has the same store.
pub fn is_store_shared(list: &[SavedInstallation], store: StoreId, install_path: &str) -> bool {
    let mut others = list.iter().filter(|i| !i.is_at(install_path));
    others.any(|i| i.store == store)
}

/// The short name for lists: "Steam", "Epic" or "Other", with the folder if another installation has
/// the same store. “Other” beside another game would read as the opposite of what it is.
pub fn name_of(list: &[SavedInstallation], store: StoreId, install_path: &str) -> String {
    let name = store_name(store);
    let is_among_others = list.iter().any(|i| !i.is_at(install_path));
    if is_store_shared(list, store, install_path) || (store == StoreId::Other && is_among_others) {
        format!("{name} ({install_path})")
    } else {
        name.into()
    }
}

/// What every sentence calls an installation, here and in the UI.
pub fn phrase_of(list: &[SavedInstallation], store: StoreId, install_path: &str) -> String {
    let name = store_name(store);
    if store == StoreId::Other {
        format!("the game in {install_path}")
    } else if is_store_shared(list, store, install_path) {
        format!("the {name} game in {install_path}")
    } else {
        format!("the {name} game")
    }
}

/// Whether a running program certainly belongs to an installation. A path that is cut off, or does not
/// exist for another reason, belongs to none.
pub fn is_inside(program: &Path, install_path: &str) -> bool {
    let (Ok(program), Ok(folder)) = (
        std::fs::canonicalize(program),
        std::fs::canonicalize(install_path),
    ) else {
        return false;
    };
    program.is_file() && program.starts_with(folder)
}

/// The settings file of a game, where mods are switched on. Empty while there is none.
pub fn find_profile_file(
    store: StoreId,
    install_path: &str,
    found: &[DetectedGame],
    documents: &Path,
) -> String {
    let is_here = |g: &&DetectedGame| game::is_same_folder(&g.install_path, install_path);
    // A copy that was not found itself still uses the files of its store.
    let known = found
        .iter()
        .find(is_here)
        .or_else(|| found.iter().find(|g| g.store == store))
        .map(|g| g.profile_config_path.clone())
        .filter(|path| !path.is_empty());
    known.unwrap_or_else(|| match store {
        StoreId::Epic => game::text(game::epic_profile_config(documents)),
        _ => String::new(),
    })
}

/// Whether a settings file cannot be that of a store, going by what each calls it.
fn is_foreign(profile_file: &str, store: StoreId) -> bool {
    let own = match store {
        StoreId::Steam => "cfg",
        StoreId::Epic => "dat",
        StoreId::Other => return false,
    };
    Path::new(profile_file)
        .extension()
        .is_some_and(|e| !e.eq_ignore_ascii_case(own))
}

impl Library {
    pub fn active_game(&self) -> Option<&SavedInstallation> {
        self.installation(&self.active_installation)
    }

    pub fn installation(&self, id: &str) -> Option<&SavedInstallation> {
        self.installations
            .iter()
            .find(|i| !id.is_empty() && i.id == id)
    }

    /// Follows from the folder, so that one that comes back is known again.
    fn new_installation_id(&self, install_path: &str) -> String {
        let folder = install_path.replace('/', "\\").to_lowercase();
        (0_u32..)
            .map(|n| match n {
                0 => folder.clone(),
                _ => format!("{folder}|{n}"),
            })
            .map(|text| format!("g{:08x}", crc32fast::hash(text.as_bytes())))
            .find(|id| self.installation(id).is_none())
            .expect("there are more numbers than installations")
    }

    /// Makes a list from the one installation that an older SnowMan knew, and repairs a damaged one.
    pub(crate) fn settle_installations(&mut self) {
        if self.installations.is_empty() && !self.settings.install_path.is_empty() {
            let id = self.new_installation_id(&self.settings.install_path);
            self.installations.push(SavedInstallation {
                id: id.clone(),
                store: self.settings.store,
                install_path: self.settings.install_path.clone(),
                profile_config_path: self.settings.profile_config_path.clone(),
                launch_mode: self.settings.launch_mode,
                last_profile_id: self.active_profile_id.clone(),
                is_detected: false,
            });
            self.active_installation = id;
        }
        for item in std::mem::take(&mut self.installations) {
            let is_taken = item.id.is_empty() || self.installation(&item.id).is_some();
            let id = if is_taken {
                self.new_installation_id(&item.install_path)
            } else {
                item.id.clone()
            };
            self.installations.push(SavedInstallation { id, ..item });
        }
        if self.active_game().is_none() {
            self.active_installation.clear();
        }
        self.refresh_settings();
    }

    /// Copies the active installation into the settings. Has to follow every change of the list.
    pub fn refresh_settings(&mut self) {
        let active = self.active_game().cloned().unwrap_or_default();
        self.settings.store = active.store;
        self.settings.install_path = active.install_path;
        self.settings.profile_config_path = active.profile_config_path;
        self.settings.launch_mode = active.launch_mode;
    }

    /// Brings the list up to date with the games that are on this computer. While a session is open or
    /// has to be restored, `may_change` is false, and new ones are only added.
    pub fn merge_found(&mut self, found: &[DetectedGame], may_change: bool) {
        for game in found {
            let at = self
                .installations
                .iter()
                .position(|i| i.is_game_at(&game.install_path));
            match at {
                Some(at) if may_change => correct(&mut self.installations[at], game),
                Some(_) => {}
                None => drop(self.list_installation(game, true)),
            }
        }
        if may_change {
            for item in &mut self.installations {
                item.is_detected = found.iter().any(|g| item.is_game_at(&g.install_path));
            }
        }
        if let Some(game) = found.first() {
            if self.settings.mods_path.is_empty() {
                self.settings.mods_path.clone_from(&game.mods_path);
            }
        }
        self.activate_the_only_one();
        self.refresh_settings();
    }

    fn list_installation(&mut self, game: &DetectedGame, is_detected: bool) -> String {
        let id = self.new_installation_id(&game.install_path);
        self.installations.push(SavedInstallation {
            id: id.clone(),
            store: game.store,
            install_path: game.install_path.clone(),
            profile_config_path: game.profile_config_path.clone(),
            // A copy that no store can start is started directly all the same.
            launch_mode: LaunchMode::Store,
            last_profile_id: String::new(),
            is_detected,
        });
        id
    }

    /// With one there is nothing to ask. With several the player decides.
    fn activate_the_only_one(&mut self) {
        if let ([only], true) = (&self.installations[..], self.active_installation.is_empty()) {
            let id = only.id.clone();
            self.activate(id);
        }
    }

    /// Goes to another installation, and to the profile that was last used with it.
    fn activate(&mut self, id: String) {
        if id == self.active_installation {
            return;
        }
        let profile = self.active().id.clone();
        for item in &mut self.installations {
            if item.id == self.active_installation {
                item.last_profile_id.clone_from(&profile);
            }
        }
        let last = self.installation(&id).map(|i| i.last_profile_id.clone());
        if let Some(last) = last.filter(|p| self.profile(p).is_some()) {
            self.active_profile_id = last;
        }
        self.active_installation = id;
        self.refresh_settings();
    }

    pub fn select_installation(&mut self, id: &str) -> Result<()> {
        let item = self
            .installation(id)
            .ok_or("That installation is no longer in the list.")?;
        game::folders(&item.install_path)?;
        self.activate(id.into());
        Ok(())
    }

    /// Adds a folder that the player chose, and goes to it. One that is listed already is not added.
    pub fn add_installation(&mut self, game: &DetectedGame, is_detected: bool) -> Result<()> {
        game::folders(&game.install_path)?;
        let mut list = self.installations.iter();
        let listed = list.find(|i| i.is_game_at(&game.install_path));
        let id = match listed.map(|i| i.id.clone()) {
            Some(id) => id,
            None => self.list_installation(game, is_detected),
        };
        if self.settings.mods_path.is_empty() {
            self.settings.mods_path.clone_from(&game.mods_path);
        }
        self.activate(id);
        Ok(())
    }

    pub fn remove_installation(&mut self, id: &str) -> Result<()> {
        let item = self
            .installation(id)
            .ok_or("That installation is no longer in the list.")?;
        // It would only come back at the next start.
        if !item.can_be_moved() {
            return Err("SnowMan found this game by itself, so it stays in the list for as long as it is installed.".into());
        }
        self.installations.retain(|i| i.id != id);
        if self.active_installation == id {
            self.active_installation.clear();
            self.activate_the_only_one();
        }
        self.refresh_settings();
        Ok(())
    }

    /// Follows a game that the player has moved, which keeps everything else that is known about it.
    pub fn change_folder(&mut self, id: &str, install_path: &str) -> Result<()> {
        let item = self
            .installation(id)
            .ok_or("That installation is no longer in the list.")?;
        if !item.can_be_moved() {
            return Err("SnowMan found this game by itself, so its folder is known.".into());
        }
        game::folders(install_path)?;
        let is_taken = |i: &SavedInstallation| i.id != id && i.is_game_at(install_path);
        if self.installations.iter().any(is_taken) {
            return Err("That folder is already in the list.".into());
        }
        for item in self.installations.iter_mut().filter(|i| i.id == id) {
            item.install_path = install_path.into();
            item.is_detected = false;
        }
        self.refresh_settings();
        Ok(())
    }

    /// Changes the active installation and what all of them share. The store and folder of one that
    /// SnowMan found itself are facts, not settings.
    pub fn change_settings(&mut self, mut new: Settings) -> Result<()> {
        let active = self.active_installation.clone();
        let is_moved =
            |i: &SavedInstallation| i.can_be_moved() && i.install_path != new.install_path;
        if self.active_game().is_some_and(is_moved) {
            self.change_folder(&active, &new.install_path)?;
        }
        for item in self.installations.iter_mut().filter(|i| i.id == active) {
            if !item.is_detected {
                if item.store != new.store && is_foreign(&new.profile_config_path, new.store) {
                    // It is that of the other game, which must not be changed.
                    new.profile_config_path.clear();
                }
                item.store = new.store;
            }
            item.profile_config_path
                .clone_from(&new.profile_config_path);
            item.launch_mode = new.launch_mode;
        }
        self.settings = new;
        self.refresh_settings();
        Ok(())
    }

    pub fn set_profile_file(&mut self, id: &str, path: &str) {
        for item in self.installations.iter_mut().filter(|i| i.id == id) {
            item.profile_config_path = path.into();
        }
    }
}

/// Fits an installation to what was found in its folder.
fn correct(item: &mut SavedInstallation, found: &DetectedGame) {
    let had_other_store = item.store != found.store;
    item.store = found.store;
    if !item.is_at(&found.install_path) {
        // The player chose the language folder inside the one that the store knows and starts.
        item.install_path.clone_from(&found.install_path);
    }
    // With the wrong store, the file can be that of the other game, which must not be changed.
    let is_wrong = had_other_store && is_foreign(&item.profile_config_path, item.store);
    if is_wrong || (!item.has_profile_file() && !found.profile_config_path.is_empty()) {
        item.profile_config_path
            .clone_from(&found.profile_config_path);
    }
}
