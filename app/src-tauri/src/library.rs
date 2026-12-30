//! What the user has: settings, profiles and installed mods, saved in `state.json`.

use crate::analyse::{ComponentKind, InstallPlan, Strategy};
use crate::error::{Context, Result};
use crate::installations::SavedInstallation;
use crate::model::{tidy_history, LibraryMod, Profile, ProfileMod, Received, Settings};
use crate::nexus_page;
use crate::profile_updates::describe_shared;
use base64::Engine;
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use serde::{Deserialize, Deserializer, Serialize};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::time::Duration;

const FILE: &str = "state.json";
const CODE_PREFIX: &str = "SNOWMAN1:";
const MAX_CODE: u64 = 4 << 20;
/// Mod folders need a number. These lie far above any that mod.io has given out.
pub const LOCAL_ID_BASE: i64 = 900_000_000;
const LOCAL_IDS: i64 = 99_999_999;
/// Codes come from strangers, and what they list is kept with the profile.
const MAX_SHARED_MODS: usize = 2000;
/// How many times of sharing a profile are remembered.
const MAX_SENT: usize = 100;
/// How many of these with their mods, and how many of those that were received.
const MAX_LISTS: usize = 10;
const NOT_INSTALLED: &str = "That mod is no longer installed.";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    /// What all installations share, and a copy of the active one's values.
    pub settings: Settings,
    pub installations: Vec<SavedInstallation>,
    /// Id of the one that SnowMan works on. Empty until the player has chosen one of several.
    pub active_installation: String,
    pub profiles: Vec<Profile>,
    pub active_profile_id: String,
    /// Every installed version of every mod.
    pub mods: Vec<LibraryMod>,
    /// Folders of versions that are no longer installed, until they have been deleted.
    pub discarded: Vec<String>,
    pub email: String,
}

/// Which profiles an installed version goes to.
#[derive(Clone, Copy, Debug)]
pub enum Reach<'a> {
    /// The newest version. Every profile that has the mod gets it, except where it is pinned, and
    /// this one gets it even if it does not have the mod yet.
    Update(Option<&'a str>),
    /// A particular version, for this profile alone. Also pins it, unpins it, or leaves that as it is.
    Only(&'a str, Option<bool>),
}

/// Where a version's files are kept, below `mods`.
pub fn version_folder(key: &str, file_id: i64) -> String {
    if file_id > 0 {
        format!("{key}@{file_id}")
    } else {
        key.into()
    }
}

/// All times look alike, so they can be compared as texts.
fn format_time(at: chrono::DateTime<chrono::Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn now() -> String {
    format_time(chrono::Utc::now())
}

fn new_id() -> String {
    // Unique for one user clicking buttons, which is all it has to be.
    format!("p{:x}", chrono::Utc::now().timestamp_micros())
}

fn clean_name(name: &str) -> Result<String> {
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    if name.is_empty() {
        return Err("Give the profile a name.".into());
    }
    Ok(name)
}

fn read_patiently(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut result = fs::read(path);
    for _ in 0..20 {
        match &result {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(250));
                result = fs::read(path);
            }
            _ => break,
        }
    }
    result
}

impl Library {
    /// Loads the saved state. A damaged file is set aside rather than overwritten, and one that cannot
    /// be read (a virus scanner may hold it) is an error: starting afresh would replace it.
    pub fn load(data: &Path) -> Result<Self> {
        let path = data.join(FILE);
        let mut library = match read_patiently(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                let _ = fs::rename(&path, data.join("state.damaged.json"));
                Self::default()
            }),
            Err(e) if e.kind() == ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
        };
        if library.profiles.is_empty() {
            library.profiles.push(Profile {
                id: new_id(),
                name: "Default".into(),
                created_at: now(),
                share_id: String::new(),
                changed_at: String::new(),
                received: None,
                sent: Vec::new(),
                received_before: Vec::new(),
                mods: Vec::new(),
            });
        }
        if library.profile(&library.active_profile_id).is_none() {
            library.active_profile_id = library.profiles[0].id.clone();
        }
        library.settle_versions(data);
        library.number_imported_mods();
        library.settle_installations();
        Ok(library)
    }

    /// Brings a library from before there were versions up to date. Its mods are in folders named
    /// after their keys, and its profiles do not say which version they use: the only one there is.
    fn settle_versions(&mut self, data: &Path) {
        for item in self.mods.iter_mut().filter(|m| m.folder.is_empty()) {
            // Such a folder is there if an older SnowMan saved the library of a newer one.
            let folder = version_folder(&item.key, item.file_id);
            item.folder = if data.join("mods").join(&folder).exists() {
                folder
            } else {
                item.key.clone()
            };
        }
        let mut profiles = std::mem::take(&mut self.profiles);
        for entry in profiles.iter_mut().flat_map(|p| &mut p.mods) {
            if self.find(&entry.key, entry.file_id).is_none() {
                if let Some(item) = self.newest(&entry.key) {
                    entry.file_id = item.file_id;
                }
            }
        }
        self.profiles = profiles;
    }

    /// Gives every mod that is not from mod.io a folder number that no other mod has. It is computed
    /// from the key, as it was when it was not stored, so that it is the same after a reinstallation.
    fn number_imported_mods(&mut self) {
        let numbered = self.mods.iter().filter(|m| m.local_id > 0);
        let mut taken: Vec<i64> = numbered.map(|m| m.local_id).collect();
        for item in &mut self.mods {
            if item.modio_id > 0 || item.local_id > 0 {
                continue;
            }
            let mut place = i64::from(crc32fast::hash(item.key.as_bytes())) % LOCAL_IDS;
            while taken.contains(&(LOCAL_ID_BASE + place)) {
                place = (place + 1) % LOCAL_IDS;
            }
            item.local_id = LOCAL_ID_BASE + place;
            taken.push(item.local_id);
        }
    }

    pub fn save(&self, data: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self).context(|| "Cannot save your mods")?;
        crate::deploy::write_atomic(&data.join(FILE), &bytes)
    }

    pub fn find(&self, key: &str, file_id: i64) -> Option<&LibraryMod> {
        self.mods
            .iter()
            .find(|m| m.key == key && m.file_id == file_id)
    }

    /// The newest installed version of a mod.
    pub fn newest(&self, key: &str) -> Option<&LibraryMod> {
        self.mods
            .iter()
            .filter(|m| m.key == key)
            .max_by_key(|m| m.file_id)
    }

    pub fn entry(&self, id: &str, key: &str) -> Option<&ProfileMod> {
        self.profile(id)?.mods.iter().find(|m| m.key == key)
    }

    /// The version that a profile uses.
    pub fn used_by(&self, id: &str, key: &str) -> Option<&LibraryMod> {
        self.find(key, self.entry(id, key)?.file_id)
    }

    /// The profiles that have a mod, with the version that each uses.
    pub fn users(&self, key: &str) -> Vec<(String, i64)> {
        self.profiles
            .iter()
            .filter_map(|p| Some((p.id.clone(), self.entry(&p.id, key)?.file_id)))
            .collect()
    }

    /// The profiles that have a mod switched on and have changed its version since `before`.
    pub fn moved(&self, key: &str, before: &[(String, i64)]) -> Vec<String> {
        before
            .iter()
            .filter(|(id, file_id)| {
                self.entry(id, key)
                    .is_some_and(|now| now.enabled && now.file_id != *file_id)
            })
            .map(|(id, _)| id.clone())
            .collect()
    }

    fn used_by_active(&self, key: &str) -> Result<&LibraryMod> {
        self.used_by(&self.active().id, key)
            .ok_or_else(|| NOT_INSTALLED.into())
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn is_in_profile(&self, id: &str, key: &str) -> bool {
        self.entry(id, key).is_some()
    }

    pub fn is_pinned(&self, id: &str, key: &str) -> bool {
        self.entry(id, key).is_some_and(|m| m.pinned)
    }

    fn profile_mut(&mut self, id: &str) -> Result<&mut Profile> {
        self.profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| "That profile no longer exists.".into())
    }

    pub fn active(&self) -> &Profile {
        self.profile(&self.active_profile_id)
            .unwrap_or(&self.profiles[0])
    }

    fn active_mut(&mut self) -> &mut Profile {
        let at = self
            .profiles
            .iter()
            .position(|p| p.id == self.active_profile_id)
            .unwrap_or(0);
        &mut self.profiles[at]
    }

    /// Adds a profile and makes it the active one. Returns its id.
    pub fn add_profile(&mut self, name: &str, mods: Vec<ProfileMod>) -> Result<String> {
        let profile = Profile {
            id: new_id(),
            name: clean_name(name)?,
            created_at: now(),
            share_id: String::new(),
            changed_at: String::new(),
            received: None,
            sent: Vec::new(),
            received_before: Vec::new(),
            mods,
        };
        self.active_profile_id.clone_from(&profile.id);
        self.profiles.push(profile);
        Ok(self.active_profile_id.clone())
    }

    pub fn duplicate_profile(&mut self, id: &str, name: &str) -> Result<()> {
        let mods = self.profile_mut(id)?.mods.clone();
        self.add_profile(name, mods).map(|_| ())
    }

    pub fn rename_profile(&mut self, id: &str, name: &str) -> Result<()> {
        self.profile_mut(id)?.name = clean_name(name)?;
        Ok(())
    }

    pub fn select_profile(&mut self, id: &str) -> Result<()> {
        self.active_profile_id = self.profile_mut(id)?.id.clone();
        Ok(())
    }

    pub fn delete_profile(&mut self, id: &str) -> Result<()> {
        if self.profiles.len() < 2 {
            return Err("You need at least one profile.".into());
        }
        let mods = std::mem::take(&mut self.profile_mut(id)?.mods);
        self.profiles.retain(|p| p.id != id);
        for entry in mods {
            self.prune(&entry.key);
        }
        if self.active_profile_id == id {
            self.active_profile_id = self.profiles[0].id.clone();
        }
        Ok(())
    }

    /// Adds a mod to a profile, at the end of the load order and in the newest version there is here.
    pub fn add_to_profile(&mut self, id: &str, key: &str) -> Result<()> {
        self.profile_mut(id)?;
        if self.is_in_profile(id, key) {
            return Ok(());
        }
        let newest = self.newest(key).ok_or(NOT_INSTALLED)?.file_id;
        self.place(key, newest, Reach::Only(id, None))
    }

    /// Points profiles to an installed version. Choices made for another one are kept where they
    /// still exist.
    pub fn place(&mut self, key: &str, file_id: i64, reach: Reach) -> Result<()> {
        let plan = self.find(key, file_id).ok_or(NOT_INSTALLED)?.plan.clone();
        for profile in &mut self.profiles {
            let (is_target, pin) = match reach {
                Reach::Update(id) => (id == Some(&*profile.id), None),
                Reach::Only(id, pin) => (id == profile.id, pin),
            };
            let Some(entry) = profile.mods.iter_mut().find(|m| m.key == key) else {
                if is_target {
                    profile.mods.push(ProfileMod {
                        key: key.into(),
                        file_id,
                        pinned: pin.unwrap_or(false),
                        enabled: starts_enabled(&plan),
                        selected: None,
                    });
                }
                continue;
            };
            let moves = match reach {
                Reach::Update(_) => !entry.pinned && (is_target || entry.file_id < file_id),
                Reach::Only(..) => is_target,
            };
            if moves && entry.file_id != file_id {
                let old = self
                    .mods
                    .iter()
                    .find(|m| m.key == key && m.file_id == entry.file_id);
                let before = entry.clone();
                carry_over(entry, old.map(|m| &m.plan), &plan);
                let past = profile.received.iter_mut();
                let past = past.chain(&mut profile.received_before);
                follow(past.chain(&mut profile.sent), &before, entry);
                entry.file_id = file_id;
            }
            if let Some(pin) = pin.filter(|_| is_target) {
                entry.pinned = pin;
            }
        }
        self.prune(key);
        Ok(())
    }

    /// Discards the versions of a mod that no profile uses. If none is used at all, the newest one
    /// stays: it may come from a file that the player no longer has.
    fn prune(&mut self, key: &str) {
        let used: Vec<i64> = self
            .profiles
            .iter()
            .flat_map(|p| &p.mods)
            .filter(|m| m.key == key)
            .map(|m| m.file_id)
            .collect();
        let newest = self.newest(key).map(|m| m.file_id);
        self.discard_mods(|item| {
            let is_needed = if used.is_empty() {
                newest == Some(item.file_id)
            } else {
                used.contains(&item.file_id)
            };
            item.key == key && !is_needed
        });
    }

    fn discard_mods(&mut self, is_surplus: impl Fn(&LibraryMod) -> bool) {
        let (gone, kept) = std::mem::take(&mut self.mods)
            .into_iter()
            .partition(is_surplus);
        self.mods = kept;
        for item in gone {
            self.discard(item.folder);
        }
    }

    /// Has a folder deleted, unless a version that is still installed is in it.
    fn discard(&mut self, folder: String) {
        if !self.uses_folder(&folder) && !self.discarded.contains(&folder) {
            self.discarded.push(folder);
        }
    }

    pub fn uses_folder(&self, folder: &str) -> bool {
        self.mods.iter().any(|m| m.folder == folder)
    }

    /// Keeps the active profile's version of a mod out of reach of updates, or ends that.
    pub fn set_pinned(&mut self, key: &str, pinned: bool) -> Result<()> {
        if self.used_by_active(key)?.modio_id <= 0 {
            return Err("Only mods from mod.io have versions to pin.".into());
        }
        for entry in self.active_mut().mods.iter_mut().filter(|m| m.key == key) {
            entry.pinned = pinned;
        }
        Ok(())
    }

    /// Sets or removes the page of an imported mod.
    pub fn set_page(&mut self, key: &str, page: &str) -> Result<()> {
        if self.newest(key).ok_or(NOT_INSTALLED)?.modio_id > 0 {
            return Err("Mods from mod.io have a page there already.".into());
        }
        for item in self.mods.iter_mut().filter(|m| m.key == key) {
            item.page = page.into();
        }
        Ok(())
    }

    pub fn remove_from_profile(&mut self, id: &str, key: &str) -> Result<()> {
        self.profile_mut(id)?.mods.retain(|m| m.key != key);
        self.prune(key);
        Ok(())
    }

    /// Moves a mod to directly before another one.
    pub fn move_before(&mut self, id: &str, key: &str, other: &str) -> Result<()> {
        let mods = &mut self.profile_mut(id)?.mods;
        if let Some(from) = mods.iter().position(|m| m.key == key) {
            let item = mods.remove(from);
            let to = mods.iter().position(|m| m.key == other);
            mods.insert(to.unwrap_or(from), item);
        }
        Ok(())
    }

    pub fn is_enabled(&self, id: &str, key: &str) -> bool {
        self.entry(id, key).is_some_and(|m| m.enabled)
    }

    /// Moves a mod from a shared profile to the end of a profile, with the other player's choices.
    /// Returns whether it was left off although it was on for the other player: a mod that can do harm
    /// is only ever turned on by the user, and one that cannot be installed never is. The user has done
    /// so if it is on in this profile already, or if the choices are the user's own (`is_trusted`).
    pub fn add_shared(
        &mut self,
        id: &str,
        key: &str,
        shared: &SharedMod,
        is_trusted: bool,
    ) -> Result<SharedOutcome> {
        let item = self.used_by(id, key).ok_or(NOT_INSTALLED)?;
        let file_id = item.file_id;
        let can_pin = item.modio_id > 0;
        let is_allowed = is_trusted || self.is_enabled(id, key) || starts_enabled(&item.plan);
        let enabled = shared.enabled && is_allowed && item.plan.strategy != Strategy::Unsupported;
        let selected = shared
            .selected
            .as_ref()
            .and_then(|ids| valid_selection(&item.plan, ids));
        let is_known = |id: &String| item.plan.components.iter().any(|c| c.id == *id);
        let options_differ = shared.selected.iter().flatten().any(|id| !is_known(id));
        let mods = &mut self.profile_mut(id)?.mods;
        mods.retain(|m| m.key != key);
        mods.push(ProfileMod {
            key: key.into(),
            file_id,
            // Another version than the shared one is nobody's choice, so it is not kept on purpose.
            pinned: shared.pinned && can_pin && file_id == shared.file,
            enabled,
            selected,
        });
        Ok(SharedOutcome {
            is_left_off: shared.enabled && !enabled,
            options_differ,
        })
    }

    /// Replaces an installed version's plan. Does nothing if that version has gone in the meantime.
    pub fn renew_plan(&mut self, key: &str, file_id: i64, plan: InstallPlan) {
        if let Some(item) = self.find(key, file_id).cloned() {
            self.put_mod(LibraryMod { plan, ..item });
        }
    }

    /// Adds an installed version, or replaces it if it is there already. `place` says who uses it.
    pub fn put_mod(&mut self, mut item: LibraryMod) {
        let same = |key: &str, file_id: i64| key == item.key && file_id == item.file_id;
        let Some(at) = self.mods.iter().position(|m| same(&m.key, m.file_id)) else {
            self.discarded.retain(|f| *f != item.folder);
            self.mods.push(item);
            self.number_imported_mods();
            return;
        };
        // The game knows the mod by this number, whatever its version.
        item.local_id = self.mods[at].local_id;
        for profile in &mut self.profiles {
            for entry in profile.mods.iter_mut() {
                if same(&entry.key, entry.file_id) {
                    let before = entry.clone();
                    carry_over(entry, Some(&self.mods[at].plan), &item.plan);
                    let past = profile.received.iter_mut();
                    let past = past.chain(&mut profile.received_before);
                    follow(past.chain(&mut profile.sent), &before, entry);
                }
            }
        }
        self.discarded.retain(|f| *f != item.folder);
        let old = std::mem::replace(&mut self.mods[at], item);
        self.discard(old.folder);
    }

    pub fn remove_mod(&mut self, key: &str) {
        self.discard_mods(|m| m.key == key);
        for profile in &mut self.profiles {
            profile.mods.retain(|m| m.key != key);
        }
    }

    pub fn set_enabled(&mut self, key: &str, enabled: bool) -> Result<()> {
        let active = self.active().id.clone();
        self.add_to_profile(&active, key)?;
        let item = self.used_by_active(key)?;
        if enabled && item.plan.strategy == Strategy::Unsupported {
            return Err(format!("{} cannot be installed automatically.", item.name));
        }
        for entry in self.active_mut().mods.iter_mut().filter(|m| m.key == key) {
            entry.enabled = enabled;
        }
        Ok(())
    }

    /// Mods that can do harm are only ever turned on one by one.
    pub fn set_all_enabled(&mut self, enabled: bool) {
        let safe: Vec<(String, i64)> = self
            .mods
            .iter()
            .filter(|m| starts_enabled(&m.plan))
            .map(|m| (m.key.clone(), m.file_id))
            .collect();
        for entry in &mut self.active_mut().mods {
            let is_safe = safe
                .iter()
                .any(|(key, file_id)| *key == entry.key && *file_id == entry.file_id);
            entry.enabled = enabled && (entry.enabled || is_safe);
        }
    }

    pub fn set_selection(&mut self, key: &str, selected: Option<&[String]>) -> Result<()> {
        let item = self.used_by_active(key)?;
        let selected = selected.and_then(|ids| valid_selection(&item.plan, ids));
        for entry in self.active_mut().mods.iter_mut().filter(|m| m.key == key) {
            entry.selected.clone_from(&selected);
        }
        Ok(())
    }

    pub fn move_mod(&mut self, key: &str, to: usize) -> Result<()> {
        let mods = &mut self.active_mut().mods;
        let from = mods
            .iter()
            .position(|m| m.key == key)
            .ok_or("That mod is not in this profile.")?;
        let item = mods.remove(from);
        mods.insert(to.min(mods.len()), item);
        Ok(())
    }

    /// Writes down when the mods of a profile were changed, seen from how the library was `before`.
    pub fn note_changes(&mut self, before: &Self) {
        for profile in &mut self.profiles {
            let old = before.profile(&profile.id);
            if old.is_some_and(|old| old.mods != profile.mods) {
                profile.changed_at = now();
            }
        }
    }

    /// Remembers what was shared from here.
    fn note_sent(&mut self, id: &str, sent: Received) -> Result<()> {
        let list = &mut self.profile_mut(id)?.sent;
        list.retain(|s| s.at != sent.at);
        list.push(sent);
        list.drain(..list.len().saturating_sub(MAX_SENT));
        let old = list.len().saturating_sub(MAX_LISTS);
        list[..old].iter_mut().for_each(|s| s.mods.clear());
        Ok(())
    }

    /// For a profile that was brought back: what had been shared from it, and received before.
    pub fn set_past(&mut self, id: &str, sent: Vec<Received>, before: Vec<Received>) -> Result<()> {
        let profile = self.profile_mut(id)?;
        profile.sent = sent;
        profile.received_before = before;
        Ok(())
    }

    /// Ends the import of a shared profile into one that is here: takes out what it no longer has, and
    /// remembers what was received. Returns the names of the mods that it took out.
    pub fn finish_import(
        &mut self,
        id: &str,
        share_id: &str,
        received: Option<Received>,
        gone: &[String],
    ) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for key in gone {
            names.extend(self.used_by(id, key).map(|m| m.name.clone()));
            self.remove_from_profile(id, key)?;
        }
        let profile = self.profile_mut(id)?;
        let mut received = received;
        if let (Some(old), Some(new)) = (profile.received.take(), &mut received) {
            // Whoever gets this profile next can still have what went into it before.
            new.history.extend(old.history.iter().cloned());
            new.history.push(old.at.clone());
            new.history = tidy_history(std::mem::take(&mut new.history));
            let before = &mut profile.received_before;
            before.retain(|list| list.at != old.at);
            before.push(old);
            before.drain(..before.len().saturating_sub(MAX_LISTS));
        }
        profile.received = received;
        if !share_id.is_empty() {
            profile.share_id = share_id.into();
        }
        Ok(names)
    }

    /// How the mods of a profile are described to other players, each with its key here.
    pub fn describe_mods<'a>(
        &'a self,
        profile: &'a Profile,
    ) -> impl Iterator<Item = (String, SharedMod)> + 'a {
        profile.mods.iter().filter_map(|entry| {
            let item = self.find(&entry.key, entry.file_id)?;
            let shared = SharedMod {
                id: item.modio_id,
                name: item.name.clone(),
                file: item.file_id,
                version: item.version.clone(),
                pinned: entry.pinned,
                enabled: entry.enabled,
                selected: spell_out_selection(&item.plan, entry.selected.as_deref()),
                page: item.page.clone(),
                sha256: item.sha256.clone(),
            };
            Some((entry.key.clone(), shared))
        })
    }

    pub fn export_profile(&mut self, id: &str) -> Result<String> {
        let profile = self.profile(id).ok_or("That profile no longer exists.")?;
        let list = describe_shared(self, profile);
        // Sharing the same again does not make it newer.
        let is_same = |sent: &&Received| {
            let (old, new) = (sent.mods.iter(), list.iter());
            old.map(|m| &m.shared).eq(new.map(|m| &m.shared))
                && profile.received.as_ref().is_none_or(|r| r.at <= sent.at)
        };
        let at = profile.sent.last().filter(is_same);
        let at = at.map_or_else(now, |sent| sent.at.clone());
        let mut history = profile.history();
        history.retain(|old| *old != at);
        let shared = SharedProfile {
            name: profile.name.clone(),
            share_id: profile.share_id().into(),
            shared_at: at.clone(),
            history,
            mods: list.iter().map(|m| m.shared.clone()).collect(),
        };
        let json = serde_json::to_vec(&shared).context(|| "Cannot export the profile")?;
        let code = write_profile_code(&json)?;
        let sent = Received {
            at,
            history: Vec::new(),
            mods: list,
        };
        self.note_sent(id, sent)?;
        Ok(code)
    }
}

/// Whether a mod is switched on when it is first added.
pub fn starts_enabled(plan: &InstallPlan) -> bool {
    plan.strategy != Strategy::Unsupported && !plan.opt_in
}

/// Whether the options of a shared mod lead to other parts than those that are on `now`.
pub fn has_other_options(
    plan: &InstallPlan,
    shared: Option<&[String]>,
    now: Option<&[String]>,
) -> bool {
    let shared = shared.and_then(|ids| valid_selection(plan, ids));
    spell_out_selection(plan, shared.as_deref()) != spell_out_selection(plan, now)
}

fn write_profile_code(json: &[u8]) -> Result<String> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    let packed = encoder
        .write_all(json)
        .and_then(|()| encoder.finish())
        .context(|| "Cannot export the profile")?;
    let code = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(packed);
    Ok(format!("{CODE_PREFIX}{code}"))
}

/// Keeps known ids and at most one choice per group. `None` means the mod's defaults.
fn valid_selection(plan: &InstallPlan, ids: &[String]) -> Option<Vec<String>> {
    let mut groups = Vec::new();
    let mut valid = Vec::new();
    for component in &plan.components {
        if component.kind == ComponentKind::Base || !ids.contains(&component.id) {
            continue;
        }
        if component.kind == ComponentKind::Variant {
            if groups.contains(&&component.group) {
                continue;
            }
            groups.push(&component.group);
        }
        valid.push(component.id.clone());
    }
    (ids.is_empty() || !valid.is_empty()).then_some(valid)
}

/// The parts that are on. Written out, because the defaults can differ on the other player's side.
fn spell_out_selection(plan: &InstallPlan, selected: Option<&[String]>) -> Option<Vec<String>> {
    let options = || {
        plan.components
            .iter()
            .filter(|c| c.kind != ComponentKind::Base)
    };
    options().next()?;
    let on: Vec<String> = options()
        .filter(|c| InstallPlan::is_on(c, selected))
        .map(|c| c.id.clone())
        .collect();
    valid_selection(plan, &on)
}

/// Fits an entry's choices to another version of its mod. One that can do harm, unlike the version
/// before, is switched off.
fn carry_over(entry: &mut ProfileMod, old: Option<&InstallPlan>, new: &InstallPlan) {
    entry.selected = entry
        .selected
        .take()
        .and_then(|ids| renew_selection(old, new, &ids));
    let newly_risky = new.opt_in && !old.is_some_and(|old| old.opt_in);
    if new.strategy == Strategy::Unsupported || newly_risky {
        entry.enabled = false;
    }
}

/// Fitting a mod to another version is not the player's doing, so what it is compared with later
/// changes too.
fn follow<'a>(
    past: impl Iterator<Item = &'a mut Received>,
    before: &ProfileMod,
    after: &ProfileMod,
) {
    let entries = past.flat_map(|r| &mut r.mods);
    for entry in entries.filter_map(|m| m.entry.as_mut()) {
        if entry.key != before.key {
            continue;
        }
        if entry.enabled == before.enabled {
            entry.enabled = after.enabled;
        }
        if entry.selected == before.selected {
            entry.selected.clone_from(&after.selected);
        }
    }
}

/// Carries a selection over to another version of a mod: what is new or renamed gets its default.
fn renew_selection(
    old: Option<&InstallPlan>,
    new: &InstallPlan,
    ids: &[String],
) -> Option<Vec<String>> {
    let Some(old) = old else {
        return valid_selection(new, ids);
    };
    let exists = |plan: &InstallPlan, id: &String| plan.components.iter().any(|c| c.id == *id);
    if !ids.is_empty() && !ids.iter().any(|id| exists(new, id)) {
        return None;
    }
    let mut kept: Vec<String> = Vec::new();
    for part in &new.components {
        let is_on = match part.kind {
            ComponentKind::Base => continue,
            ComponentKind::Addon if exists(old, &part.id) => ids.contains(&part.id),
            ComponentKind::Addon => part.default_on,
            ComponentKind::Variant => {
                let group = || new.components.iter().filter(|c| c.group == part.group);
                if group().any(|c| ids.contains(&c.id)) {
                    ids.contains(&part.id)
                } else {
                    // Nothing chosen on purpose, or the choice was renamed?
                    let unchanged = group().all(|c| exists(old, &c.id));
                    let lost = old.components.iter().any(|c| {
                        c.kind == ComponentKind::Variant
                            && ids.contains(&c.id)
                            && !exists(new, &c.id)
                    });
                    part.default_on && (!unchanged || lost)
                }
            }
        };
        if is_on {
            kept.push(part.id.clone());
        }
    }
    valid_selection(new, &kept)
}

/// Where a mod ended up different from how it was shared.
#[derive(Default)]
pub struct SharedOutcome {
    /// It can do harm, so it stays off until the player turns it on.
    pub is_left_off: bool,
    pub options_differ: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SharedProfile {
    #[serde(default)]
    pub name: String,
    /// Stays the same however often the profile is changed and shared. Empty in codes from before, as
    /// is the next one.
    #[serde(default, deserialize_with = "text_or_nothing")]
    pub share_id: String,
    #[serde(default, deserialize_with = "text_or_nothing")]
    pub shared_at: String,
    /// When the versions were shared that it was made from, so that everybody can find the last one that
    /// both players had. The newest first.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "texts_or_nothing"
    )]
    pub history: Vec<String>,
    pub mods: Vec<SharedMod>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedMod {
    /// 0 for a mod that is not from mod.io.
    pub id: i64,
    pub name: String,
    /// The exact file on mod.io, so that everyone plays the same version. 0 in codes from before.
    #[serde(default)]
    pub file: i64,
    #[serde(default)]
    pub version: String,
    /// The other player keeps this version on purpose. Absent in codes from before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<Vec<String>>,
    /// The page on Nexus Mods of a mod that is not from mod.io.
    #[serde(
        default,
        skip_serializing_if = "String::is_empty",
        deserialize_with = "text_or_nothing"
    )]
    pub page: String,
    /// The checksum of the file that the other player imported.
    #[serde(
        default,
        skip_serializing_if = "String::is_empty",
        deserialize_with = "text_or_nothing"
    )]
    pub sha256: String,
}

/// These fields only help. Whatever else a code has in them, the rest of it still counts.
fn text_or_nothing<'de, D: Deserializer<'de>>(from: D) -> std::result::Result<String, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(value.as_str().unwrap_or_default().into())
}

fn texts_or_nothing<'de, D: Deserializer<'de>>(
    from: D,
) -> std::result::Result<Vec<String>, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    let texts = value.as_array().into_iter().flatten();
    Ok(texts.filter_map(|t| t.as_str().map(String::from)).collect())
}

/// Always in the same form, so that times can be compared as text. Empty if it is none.
fn clean_time(at: &str) -> String {
    // In the future, it would make every later code look old.
    chrono::DateTime::parse_from_rfc3339(at)
        .map(|at| at.to_utc().min(chrono::Utc::now()))
        .map_or_else(|_| String::new(), format_time)
}

impl SharedProfile {
    /// Codes come from strangers.
    fn clean(&mut self) {
        let is_id = |c: char| c.is_ascii_alphanumeric() || c == '-';
        if self.share_id.len() > 64 || !self.share_id.chars().all(is_id) {
            self.share_id.clear();
        }
        self.shared_at = clean_time(&self.shared_at);
        self.history = tidy_history(self.history.iter().map(|at| clean_time(at)).collect());
        self.mods.iter_mut().for_each(SharedMod::clean);
        // A profile has a mod only once. The last one counts.
        let ids: Vec<i64> = self.mods.iter().map(|m| m.id).collect();
        let mut at = 0;
        self.mods.retain(|m| {
            at += 1;
            m.id <= 0 || !ids[at..].contains(&m.id)
        });
    }
}

impl SharedMod {
    /// Codes come from strangers: the page becomes a button, and a pin on an imported mod could not be
    /// removed.
    fn clean(&mut self) {
        let is_from_modio = self.id > 0;
        self.pinned &= is_from_modio;
        self.page = (!is_from_modio)
            .then(|| nexus_page::read(&self.page).ok())
            .flatten()
            .unwrap_or_default();
        let is_checksum =
            self.sha256.len() == 64 && self.sha256.chars().all(|c| c.is_ascii_hexdigit());
        if is_from_modio || !is_checksum {
            self.sha256.clear();
        }
        self.sha256.make_ascii_lowercase();
    }
}

pub fn read_profile_code(code: &str) -> Result<SharedProfile> {
    let code: String = code.split_whitespace().collect();
    let bad = "That is not a SnowMan profile code.";
    let packed = code.strip_prefix(CODE_PREFIX).ok_or(bad)?;
    let packed = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(packed)
        .map_err(|_| bad)?;
    let mut json = Vec::new();
    DeflateDecoder::new(packed.as_slice())
        .take(MAX_CODE)
        .read_to_end(&mut json)
        .map_err(|_| bad)?;
    let mut shared: SharedProfile = serde_json::from_slice(&json).map_err(|_| bad)?;
    if shared.mods.len() > MAX_SHARED_MODS {
        return Err("This profile lists too many mods.".into());
    }
    shared.clean();
    Ok(shared)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::analyse::Component;
    use crate::model::{DetectedGame, LaunchMode, ReceivedMod, StoreId};

    pub fn item(
        key: &str,
        modio_id: i64,
        strategy: Strategy,
        options: &[(&str, &str)],
    ) -> LibraryMod {
        LibraryMod {
            key: key.into(),
            name: key.to_uppercase(),
            summary: String::new(),
            author: String::new(),
            modio_id,
            file_id: 1,
            local_id: 0,
            folder: key.into(),
            version: String::new(),
            thumbnail_url: String::new(),
            profile_url: String::new(),
            tags: Vec::new(),
            installed_at: String::new(),
            size_bytes: 0,
            update_available: false,
            page: String::new(),
            sha256: String::new(),
            plan: InstallPlan {
                strategy,
                confidence: 1.0,
                warnings: Vec::new(),
                readme: String::new(),
                opt_in: strategy == Strategy::WholePak,
                components: options
                    .iter()
                    .map(|(id, group)| Component {
                        id: (*id).into(),
                        label: String::new(),
                        kind: if group.is_empty() {
                            ComponentKind::Addon
                        } else {
                            ComponentKind::Variant
                        },
                        group: (*group).into(),
                        strategy,
                        default_on: false,
                        file_count: 0,
                        targets: Vec::new(),
                        notes: String::new(),
                        files: Vec::new(),
                    })
                    .collect(),
            },
        }
    }

    fn library() -> Library {
        let dir = tempfile::tempdir().unwrap();
        let mut l = Library::load(dir.path()).unwrap();
        let profile = l.active_profile_id.clone();
        for (key, id, strategy) in [
            ("a", 1, Strategy::PakOverlay),
            ("b", 2, Strategy::WholePak),
            ("c", 0, Strategy::Unsupported),
        ] {
            l.put_mod(item(
                key,
                id,
                strategy,
                &[("x", "g"), ("y", "g"), ("z", "")],
            ));
            l.add_to_profile(&profile, key).unwrap();
        }
        l
    }

    fn keys(l: &Library) -> Vec<&str> {
        l.active().mods.iter().map(|m| m.key.as_str()).collect()
    }

    #[test]
    fn risky_and_unsupported_mods_start_switched_off() {
        let mut l = library();
        let on: Vec<bool> = l.active().mods.iter().map(|m| m.enabled).collect();
        assert_eq!(on, [true, false, false]);
        l.set_all_enabled(true);
        assert!(!l.active().mods[1].enabled, "only on purpose");
        assert!(l.set_enabled("b", true).is_ok());
        assert!(l.set_enabled("c", true).is_err());
        l.set_all_enabled(true);
        let on: Vec<bool> = l.active().mods.iter().map(|m| m.enabled).collect();
        assert_eq!(on, [true, true, false]);
    }

    #[test]
    fn a_shared_profile_cannot_turn_on_risky_mods() {
        let mut l = library();
        let old = l.active_profile_id.clone();
        let new = l.add_profile("Shared", Vec::new()).unwrap();
        // The user looks at another profile while the import goes on.
        l.select_profile(&old).unwrap();
        let shared = SharedMod {
            id: 1,
            name: String::new(),
            file: 1,
            version: String::new(),
            pinned: false,
            enabled: true,
            selected: Some(vec!["y".into()]),
            page: String::new(),
            sha256: String::new(),
        };
        l.add_to_profile(&new, "a").unwrap();
        l.add_to_profile(&new, "b").unwrap();
        let added = l.add_shared(&new, "a", &shared, false).unwrap();
        assert!(!added.is_left_off && !added.options_differ);
        let added = l.add_shared(&new, "b", &shared, false).unwrap();
        assert!(added.is_left_off);
        let renamed = SharedMod {
            selected: Some(vec!["y".into(), "gone".into()]),
            ..shared.clone()
        };
        let added = l.add_shared(&new, "a", &renamed, false).unwrap();
        assert!(added.options_differ);
        l.move_before(&new, "a", "b").unwrap();
        assert_eq!(l.active().mods[0].selected, None, "not the active profile");
        let mods = &l.profile(&new).unwrap().mods;
        assert!(mods[0].enabled && !mods[1].enabled);
        assert_eq!(mods[0].selected, Some(vec!["y".to_string()]));
        l.move_before(&new, "b", "a").unwrap();
        assert_eq!(l.profile(&new).unwrap().mods[0].key, "b");
        l.delete_profile(&new).unwrap();
        assert!(l.add_shared(&new, "a", &shared, false).is_err());
    }

    #[test]
    fn a_shared_profile_leaves_on_what_the_player_has_turned_on() {
        let mut l = library();
        let id = l.active_profile_id.clone();
        l.set_enabled("b", true).unwrap();
        let shared: Vec<_> = l.describe_mods(l.active()).collect();
        let (_, risky) = &shared[1];
        assert!(!l.add_shared(&id, "b", risky, false).unwrap().is_left_off);
        assert!(l.is_enabled(&id, "b"));
        l.set_enabled("b", false).unwrap();
        assert!(l.add_shared(&id, "b", risky, false).unwrap().is_left_off);
        assert!(!l.add_shared(&id, "b", risky, true).unwrap().is_left_off);
        // Not even the player's own copy can turn on what cannot be installed.
        let broken = SharedMod {
            enabled: true,
            ..shared[2].1.clone()
        };
        assert!(l.add_shared(&id, "c", &broken, true).unwrap().is_left_off);
    }

    #[test]
    fn a_shared_code_says_which_profile_it_is_and_when_it_was_shared() {
        let mut l = library();
        let id = l.active_profile_id.clone();
        let read =
            |l: &mut Library, id: &str| read_profile_code(&l.export_profile(id).unwrap()).unwrap();
        let shared = read(&mut l, &id);
        assert_eq!(shared.share_id, id);
        assert!(shared.shared_at.ends_with('Z') && shared.shared_at <= now());
        // Another player shares it back, and a duplicate is a profile of its own.
        l.finish_import(&id, "p123", None, &[]).unwrap();
        assert_eq!(read(&mut l, &id).share_id, "p123");
        l.duplicate_profile(&id, "Copy").unwrap();
        let copy = l.active_profile_id.clone();
        let shared = read(&mut l, &copy);
        assert_eq!(shared.share_id, copy);
        assert!(shared.history.is_empty());

        let clean = |share_id: serde_json::Value, shared_at: &str| {
            let json = serde_json::json!({
                "share_id": share_id, "shared_at": shared_at, "mods": []
            });
            let code = write_profile_code(json.to_string().as_bytes()).unwrap();
            let shared = read_profile_code(&code).unwrap();
            (shared.share_id, shared.shared_at)
        };
        let known = |id: &str, at: &str| (id.to_string(), at.to_string());
        assert_eq!(
            clean("a-B1".into(), "2026-12-01T10:00:00.5+01:00"),
            known("a-B1", "2026-12-01T09:00:00Z")
        );
        assert_eq!(clean("../x".into(), "yesterday"), known("", ""));
        assert_eq!(clean("a".repeat(65).into(), ""), known("", ""));
        assert_eq!(clean(7.into(), ""), known("", ""));
        let (_, future) = clean("a".into(), "2999-01-01T00:00:00Z");
        assert!(future <= now() && !future.is_empty());
    }

    #[test]
    fn a_shared_profile_has_each_mod_once() {
        let json = serde_json::json!({ "mods": [
            { "id": 7, "name": "first", "enabled": true },
            { "id": 0, "name": "own", "enabled": true },
            { "id": 7, "name": "last", "enabled": true },
            { "id": 0, "name": "own", "enabled": true },
        ]});
        let code = write_profile_code(json.to_string().as_bytes()).unwrap();
        let mods = read_profile_code(&code).unwrap().mods;
        let names: Vec<&str> = mods.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["own", "last", "own"]);
    }

    #[test]
    fn a_shared_code_says_what_it_was_made_from() {
        let mut l = library();
        let id = l.active_profile_id.clone();
        let at = |day: usize| format!("2026-01-{day:02}T00:00:00Z");
        let receive = |l: &mut Library, day: usize, history: Vec<String>| {
            let received = Received {
                at: at(day),
                history,
                ..Received::default()
            };
            l.finish_import(&id, "", Some(received), &[]).unwrap();
        };
        let export = |l: &mut Library| read_profile_code(&l.export_profile(&id).unwrap()).unwrap();
        receive(&mut l, 2, vec![at(1)]);
        receive(&mut l, 4, vec![at(3), at(1)]);
        let first = export(&mut l);
        assert_eq!(first.history, [at(4), at(3), at(2), at(1)]);
        // Sharing the same again does not make it newer.
        l.profile_mut(&id).unwrap().sent[0].at = at(5);
        let again = export(&mut l);
        assert_eq!((again.shared_at, again.history), (at(5), first.history));
        l.set_enabled("a", false).unwrap();
        let next = export(&mut l);
        assert!(next.shared_at > at(5));
        assert_eq!(next.history[0], at(5));
        assert_eq!(l.active().sent.len(), 2);

        for n in 0..30 {
            l.active_mut().sent.last_mut().unwrap().at = format!("2026-02-{:02}T00:00:00Z", n + 1);
            l.set_enabled("a", n % 2 == 0).unwrap();
            assert!(export(&mut l).history.len() <= 20);
        }
        let with_mods = l.active().sent.iter().filter(|s| !s.mods.is_empty());
        assert_eq!((with_mods.count(), l.active().sent.len()), (MAX_LISTS, 32));

        // Codes come from strangers.
        let json = serde_json::json!({ "mods": [], "history": [
            "2026-01-01T01:00:00+01:00", 5, "x", "2026-01-02T00:00:00Z", "2026-01-01T00:00:00Z"
        ]});
        let read = |json: serde_json::Value| {
            read_profile_code(&write_profile_code(json.to_string().as_bytes()).unwrap()).unwrap()
        };
        assert_eq!(read(json).history, [at(2), at(1)]);
        assert!(read(serde_json::json!({ "mods": [], "history": 5 }))
            .history
            .is_empty());
    }

    #[test]
    fn a_shared_profile_has_a_limit() {
        let one = serde_json::json!({ "id": 0, "name": "x", "enabled": true });
        let read = |count: usize| {
            let json = serde_json::json!({ "mods": vec![one.clone(); count] });
            read_profile_code(&write_profile_code(json.to_string().as_bytes()).unwrap())
        };
        assert!(read(MAX_SHARED_MODS).is_ok());
        assert!(read(MAX_SHARED_MODS + 1).is_err());
    }

    #[test]
    fn an_update_from_another_profile_is_no_change_of_the_player() {
        let (mut l, ids) = three_profiles();
        let id = &ids[1];
        let ids_of = |v: &[&str]| -> Vec<String> { v.iter().map(|s| (*s).to_string()).collect() };
        l.select_profile(id).unwrap();
        l.set_selection("a", Some(&ids_of(&["x"]))).unwrap();
        let received = |l: &Library| l.profile(id).unwrap().received.clone().unwrap().mods;
        let shared = l.describe_mods(l.active()).next().unwrap().1;
        let entry = l.entry(id, "a").cloned();
        let base = Received {
            mods: vec![ReceivedMod { shared, entry }],
            ..Received::default()
        };
        l.finish_import(id, "", Some(base), &[]).unwrap();
        // The next version has a new part, which is on.
        let mut next = version("a", 5);
        let mut part = next.plan.components[2].clone();
        (part.id, part.default_on) = ("new".into(), true);
        next.plan.components.push(part);
        l.put_mod(next);
        l.place("a", 5, Reach::Update(Some(&ids[0]))).unwrap();
        let now = l.entry(id, "a").unwrap().selected.clone();
        assert_eq!(now, Some(ids_of(&["x", "new"])));
        assert_eq!(received(&l)[0].entry.as_ref().unwrap().selected, now);
        // What the player has chosen differently stays a difference.
        l.set_selection("a", Some(&ids_of(&["y"]))).unwrap();
        l.put_mod(version("a", 6));
        l.place("a", 6, Reach::Update(None)).unwrap();
        assert_ne!(
            received(&l)[0].entry.as_ref().unwrap().selected,
            l.entry(id, "a").unwrap().selected
        );
    }

    #[test]
    fn a_library_from_before_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let old = r#"{"profiles":[{"id":"p1","name":"Old","createdAt":"","mods":[]}]}"#;
        fs::write(dir.path().join(FILE), old).unwrap();
        let mut l = Library::load(dir.path()).unwrap();
        assert_eq!(l.active().share_id(), "p1");
        let before = l.clone();
        l.note_changes(&before);
        assert_eq!(l.active().changed_at, "");
        l.put_mod(item("a", 1, Strategy::PakOverlay, &[]));
        l.add_to_profile("p1", "a").unwrap();
        l.note_changes(&before);
        assert!(!l.active().changed_at.is_empty());
    }

    #[test]
    fn an_update_keeps_choices_and_fills_in_what_is_new() {
        let ids = |v: &[&str]| -> Vec<String> { v.iter().map(|s| (*s).to_string()).collect() };
        let with_defaults = |options: &[(&str, &str)], on: &[&str]| {
            let mut item = item("a", 1, Strategy::PakOverlay, options);
            for c in &mut item.plan.components {
                c.default_on = on.contains(&c.id.as_str());
            }
            item
        };
        let mut l = library();
        // The chosen variant was renamed, the extra was kept, and there is a new part.
        l.set_selection("a", Some(&ids(&["y", "z"]))).unwrap();
        l.put_mod(with_defaults(
            &[("x2", "g"), ("y2", "g"), ("z", ""), ("new", "")],
            &["x2", "new"],
        ));
        assert_eq!(l.active().mods[0].selected, Some(ids(&["x2", "z", "new"])));
        // Nothing renamed: what was off stays off.
        l.set_selection("a", Some(&[])).unwrap();
        l.put_mod(with_defaults(
            &[("x2", "g"), ("y2", "g"), ("z", ""), ("new", "")],
            &["x2", "new"],
        ));
        assert_eq!(l.active().mods[0].selected, Some(vec![]));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_a_first_start() {
        let dir = tempfile::tempdir().unwrap();
        // A folder of that name: readable by nobody, but not missing.
        fs::create_dir(dir.path().join(FILE)).unwrap();
        assert!(Library::load(dir.path()).is_err());
    }

    #[test]
    fn reorders_within_the_profile() {
        let mut l = library();
        l.move_mod("a", 2).unwrap();
        assert_eq!(keys(&l), ["b", "c", "a"]);
        l.move_mod("a", 0).unwrap();
        l.move_mod("b", 99).unwrap();
        assert_eq!(keys(&l), ["a", "c", "b"]);
        assert!(l.move_mod("nope", 0).is_err());
    }

    #[test]
    fn only_one_choice_per_group_is_kept() {
        let mut l = library();
        let ids = |v: &[&str]| -> Vec<String> { v.iter().map(|s| (*s).to_string()).collect() };
        l.set_selection("a", Some(&ids(&["y", "x", "z", "gone"])))
            .unwrap();
        assert_eq!(l.active().mods[0].selected, Some(ids(&["x", "z"])));
        l.set_selection("a", Some(&[])).unwrap();
        assert_eq!(l.active().mods[0].selected, Some(vec![]));

        // An update renamed every option: back to the defaults.
        l.set_selection("a", Some(&ids(&["x"]))).unwrap();
        l.put_mod(item("a", 1, Strategy::PakOverlay, &[("new", "g")]));
        assert_eq!(l.active().mods[0].selected, None);
        assert!(l.active().mods[0].enabled);
    }

    #[test]
    fn profiles_are_independent() {
        let mut l = library();
        let first = l.active_profile_id.clone();
        l.duplicate_profile(&first, "  Copy ").unwrap();
        assert_eq!(l.active().name, "Copy");
        l.set_enabled("a", false).unwrap();
        l.select_profile(&first).unwrap();
        assert!(l.active().mods[0].enabled);
        l.delete_profile(&first).unwrap();
        assert_eq!(l.active().name, "Copy");
        let last = l.active_profile_id.clone();
        assert!(l.delete_profile(&last).is_err());
        assert!(l.rename_profile(&last, " \n ").is_err());
        l.remove_mod("a");
        assert_eq!(keys(&l), ["b", "c"]);
    }

    #[test]
    fn a_shared_code_survives_a_round_trip() {
        let mut l = library();
        let code = l.export_profile(&l.active_profile_id.clone()).unwrap();
        let shared = read_profile_code(&format!(" {code}\r\n")).unwrap();
        assert_eq!(shared.mods.len(), 3);
        assert_eq!((shared.mods[0].id, shared.mods[0].enabled), (1, true));
        assert_eq!((shared.name.as_str(), shared.mods[0].file), ("Default", 1));
        // Everything off is a choice too, not the same as the defaults.
        assert_eq!(shared.mods[0].selected, Some(vec![]));
        // A code from an older SnowMan.
        let old: SharedProfile =
            serde_json::from_str(r#"{"mods":[{"id":5,"name":"M","enabled":true}]}"#).unwrap();
        assert_eq!((old.name.as_str(), old.mods[0].file), ("", 0));
        assert!(read_profile_code("SNOWMAN1:!!!").is_err());
        assert!(read_profile_code("hello").is_err());
    }

    #[test]
    fn a_shared_code_carries_the_pages_and_checksums_of_imported_mods() {
        let page = "https://www.nexusmods.com/snowrunner/mods/53";
        let sha256 = "0123456789abcdef".repeat(4);
        let mut l = library();
        for item in &mut l.mods {
            item.page = page.into();
            item.sha256.clone_from(&sha256);
        }
        let read = |code: &str| -> Vec<(String, String)> {
            let mods = read_profile_code(code).unwrap().mods;
            mods.into_iter().map(|m| (m.page, m.sha256)).collect()
        };
        let known = (page.to_string(), sha256.clone());
        let none = (String::new(), String::new());
        let code = l.export_profile(&l.active_profile_id.clone()).unwrap();
        // "c" is the one that was imported.
        assert_eq!(read(&code), [none.clone(), none.clone(), known.clone()]);

        // Codes come from strangers.
        let json = serde_json::json!({ "mods": [
            { "id": 0, "name": "A", "enabled": true, "pinned": true,
                "page": "https://nexusmods.com/games/snowrunner/mods/053?tab=files",
                "sha256": sha256.to_uppercase() },
            { "id": -5, "name": "B", "enabled": true, "pinned": true,
                "page": "https://evil.com/snowrunner/mods/53", "sha256": "abc" },
            { "id": 0, "name": "C", "enabled": true, "page": 53, "sha256": { "a": [] } },
            { "id": 0, "name": "D", "enabled": true, "page": null, "sha256": "g".repeat(64) },
            { "id": 7, "name": "E", "enabled": true, "pinned": true, "page": page, "sha256": sha256 },
        ]});
        let code = write_profile_code(json.to_string().as_bytes()).unwrap();
        assert_eq!(
            read(&code),
            [known, none.clone(), none.clone(), none.clone(), none]
        );
        let mods = read_profile_code(&code).unwrap().mods;
        let pinned: Vec<bool> = mods.iter().map(|m| m.pinned).collect();
        assert_eq!(pinned, [false, false, false, false, true]);
    }

    #[test]
    fn an_imported_mod_is_never_pinned() {
        let mut l = library();
        let shared = SharedMod {
            id: 0,
            name: String::new(),
            file: 1,
            version: String::new(),
            pinned: true,
            enabled: true,
            selected: None,
            page: String::new(),
            sha256: String::new(),
        };
        let id = l.active_profile_id.clone();
        l.add_shared(&id, "c", &shared, false).unwrap();
        assert!(!l.is_pinned(&id, "c"));
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), "{broken").unwrap();
        let l = Library::load(dir.path()).unwrap();
        assert_eq!(l.profiles.len(), 1);
        assert!(dir.path().join("state.damaged.json").exists());
        l.save(dir.path()).unwrap();
        assert_eq!(
            Library::load(dir.path()).unwrap().active_profile_id,
            l.active_profile_id
        );
    }

    /// Three profiles that use version 1 of mod "a": the first, "Two" and "Three".
    fn three_profiles() -> (Library, [String; 3]) {
        let mut l = library();
        let first = l.active_profile_id.clone();
        l.duplicate_profile(&first, "Two").unwrap();
        let second = l.active_profile_id.clone();
        l.duplicate_profile(&first, "Three").unwrap();
        let third = l.active_profile_id.clone();
        l.select_profile(&first).unwrap();
        (l, [first, second, third])
    }

    fn version(key: &str, file_id: i64) -> LibraryMod {
        LibraryMod {
            file_id,
            local_id: 0,
            folder: version_folder(key, file_id),
            ..item(
                key,
                1,
                Strategy::PakOverlay,
                &[("x", "g"), ("y", "g"), ("z", "")],
            )
        }
    }

    fn files(l: &Library, profiles: &[String], key: &str) -> Vec<i64> {
        let file = |id: &String| l.entry(id, key).map_or(-1, |m| m.file_id);
        profiles.iter().map(file).collect()
    }

    fn versions(l: &Library, key: &str) -> Vec<i64> {
        let mods = l.mods.iter().filter(|m| m.key == key);
        mods.map(|m| m.file_id).collect()
    }

    #[test]
    fn an_update_reaches_every_profile_that_did_not_pin() {
        let (mut l, ids) = three_profiles();
        l.select_profile(&ids[1]).unwrap();
        l.set_pinned("a", true).unwrap();
        l.put_mod(version("a", 5));
        l.place("a", 5, Reach::Update(Some(&ids[0]))).unwrap();
        assert_eq!(files(&l, &ids, "a"), [5, 1, 5]);
        assert_eq!(versions(&l, "a"), [1, 5]);
        assert!(l.discarded.is_empty(), "the pinned version is still in use");

        // Unpinned again, it stays where it is until the next update.
        l.set_pinned("a", false).unwrap();
        assert_eq!(files(&l, &ids, "a"), [5, 1, 5]);
        l.place("a", 5, Reach::Update(None)).unwrap();
        assert_eq!(files(&l, &ids, "a"), [5, 5, 5]);
        assert_eq!(versions(&l, "a"), [5]);
        assert_eq!(l.discarded, ["a"]);
    }

    #[test]
    fn an_update_never_moves_a_pinned_mod_or_goes_back() {
        let (mut l, ids) = three_profiles();
        l.set_pinned("a", true).unwrap();
        l.put_mod(version("a", 9));
        l.place("a", 9, Reach::Only(&ids[2], None)).unwrap();
        l.put_mod(version("a", 5));
        // Pinned while the update was being downloaded.
        l.place("a", 5, Reach::Update(Some(&ids[0]))).unwrap();
        assert_eq!(files(&l, &ids, "a"), [1, 5, 9]);
    }

    #[test]
    fn only_profiles_that_moved_need_something_new() {
        let (mut l, ids) = three_profiles();
        l.select_profile(&ids[1]).unwrap();
        l.set_enabled("a", false).unwrap();
        l.select_profile(&ids[2]).unwrap();
        l.set_pinned("a", true).unwrap();
        let before = l.users("a");
        assert_eq!(before.len(), 3);
        // The same version again, as after a repair.
        let same = before[0].1;
        l.place("a", same, Reach::Only(&ids[0], None)).unwrap();
        assert!(l.moved("a", &before).is_empty());
        // The second has it switched off, and the third pinned it.
        l.put_mod(version("a", 5));
        l.place("a", 5, Reach::Update(None)).unwrap();
        assert_eq!(l.moved("a", &before), [ids[0].clone()]);
    }

    #[test]
    fn choosing_a_version_is_for_one_profile() {
        let (mut l, ids) = three_profiles();
        l.put_mod(version("a", 5));
        l.place("a", 5, Reach::Only(&ids[0], Some(true))).unwrap();
        assert_eq!(files(&l, &ids, "a"), [5, 1, 1]);
        assert!(l.is_pinned(&ids[0], "a") && !l.is_pinned(&ids[1], "a"));
        // Choosing again leaves the pin alone unless told otherwise.
        l.put_mod(version("a", 6));
        l.place("a", 6, Reach::Only(&ids[0], None)).unwrap();
        assert_eq!(files(&l, &ids, "a"), [6, 1, 1]);
        assert!(l.is_pinned(&ids[0], "a"));
        assert_eq!(versions(&l, "a"), [1, 6]);
        assert_eq!(l.discarded, ["a@5"]);
        // What is installed again is not deleted.
        l.put_mod(version("a", 5));
        assert!(l.discarded.is_empty());
    }

    #[test]
    fn options_follow_an_entry_to_an_older_version() {
        let ids = |v: &[&str]| -> Vec<String> { v.iter().map(|s| (*s).to_string()).collect() };
        let mut l = library();
        let active = l.active_profile_id.clone();
        l.set_selection("a", Some(&ids(&["y", "z"]))).unwrap();
        let mut old = version("a", 2);
        old.plan.components.retain(|c| c.id != "z");
        l.put_mod(old);
        l.place("a", 2, Reach::Only(&active, Some(true))).unwrap();
        assert_eq!(l.active().mods[0].selected, Some(ids(&["y"])));

        let mut risky = version("a", 3);
        risky.plan.opt_in = true;
        l.put_mod(risky);
        assert!(l.active().mods[0].enabled);
        l.place("a", 3, Reach::Only(&active, None)).unwrap();
        assert!(!l.active().mods[0].enabled);
    }

    #[test]
    fn versions_that_nobody_uses_are_discarded() {
        let (mut l, ids) = three_profiles();
        l.put_mod(version("a", 5));
        l.place("a", 5, Reach::Only(&ids[2], Some(true))).unwrap();
        l.delete_profile(&ids[2]).unwrap();
        assert_eq!(versions(&l, "a"), [1]);
        assert_eq!(l.discarded, ["a@5"]);

        // The last version of a mod stays, also when no profile has it: it may be a local file.
        l.remove_from_profile(&ids[0], "a").unwrap();
        assert_eq!(files(&l, &ids[..2], "a"), [-1, 1]);
        l.remove_from_profile(&ids[1], "a").unwrap();
        assert_eq!(versions(&l, "a"), [1]);
        // A profile that has gone in the meantime gets nothing.
        l.put_mod(version("a", 7));
        l.place("a", 7, Reach::Update(Some("gone"))).unwrap();
        assert_eq!(versions(&l, "a"), [7]);

        l.add_to_profile(&ids[1], "a").unwrap();
        l.put_mod(version("a", 8));
        l.place("a", 8, Reach::Only(&ids[0], None)).unwrap();
        l.remove_mod("a");
        assert_eq!(files(&l, &ids[..2], "a"), [-1, -1]);
        assert!(versions(&l, "a").is_empty());
        assert_eq!(l.discarded, ["a@5", "a", "a@7", "a@8"]);
    }

    #[test]
    fn a_copy_of_a_profile_has_the_same_versions_and_pins() {
        let mut l = library();
        let first = l.active_profile_id.clone();
        l.set_pinned("a", true).unwrap();
        l.duplicate_profile(&first, "Copy").unwrap();
        assert!(l.is_pinned(&l.active_profile_id, "a"));
        // "c" is a local mod, which has no other versions.
        assert!(l.set_pinned("c", true).is_err());
        assert!(l.set_pinned("nope", true).is_err());
    }

    #[test]
    fn a_shared_code_carries_versions_and_pins() {
        let mut l = library();
        let id = l.active_profile_id.clone();
        l.set_pinned("a", true).unwrap();
        l.put_mod(LibraryMod {
            modio_id: 2,
            ..version("b", 5)
        });
        l.place("b", 5, Reach::Update(Some(&id))).unwrap();
        let shared = read_profile_code(&l.export_profile(&id).unwrap()).unwrap();
        let sent: Vec<_> = shared.mods.iter().map(|m| (m.file, m.pinned)).collect();
        assert_eq!(sent[..2], [(1, true), (5, false)]);
        // An older SnowMan never wrote the field.
        let old = r#"{"id":5,"name":"M","file":3,"enabled":true}"#;
        assert!(!serde_json::from_str::<SharedMod>(old).unwrap().pinned);

        let new = l.add_profile("Shared", Vec::new()).unwrap();
        for (key, shared) in ["a", "b"].into_iter().zip(&shared.mods) {
            l.add_to_profile(&new, key).unwrap();
            l.add_shared(&new, key, shared, false).unwrap();
        }
        assert!(l.is_pinned(&new, "a") && !l.is_pinned(&new, "b"));
    }

    #[test]
    fn a_library_from_before_there_were_versions_is_understood() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = library();
        let active = old.active_profile_id.clone();
        old.set_selection("a", Some(&["y".to_string()])).unwrap();
        let mut json = serde_json::to_value(&old).unwrap();
        json.as_object_mut().unwrap().remove("discarded");
        for item in json["mods"].as_array_mut().unwrap() {
            item.as_object_mut().unwrap().remove("folder");
        }
        for entry in json["profiles"][0]["mods"].as_array_mut().unwrap() {
            entry.as_object_mut().unwrap().remove("fileId");
            entry.as_object_mut().unwrap().remove("pinned");
        }
        fs::write(dir.path().join(FILE), json.to_string()).unwrap();

        let l = Library::load(dir.path()).unwrap();
        assert_eq!(l.active().mods, old.active().mods);
        assert_eq!(l.used_by(&active, "a").unwrap().folder, "a");

        // An older SnowMan saved a library with two versions: each keeps its own folder.
        let mut newer = json.clone();
        let items = newer["mods"].as_array_mut().unwrap();
        let mut second = items.iter().find(|m| m["key"] == "a").unwrap().clone();
        second["fileId"] = 5.into();
        items.push(second);
        let mods = dir.path().join("mods");
        fs::create_dir_all(mods.join("a")).unwrap();
        fs::create_dir_all(mods.join(version_folder("a", 5))).unwrap();
        fs::write(dir.path().join(FILE), newer.to_string()).unwrap();
        let both = Library::load(dir.path()).unwrap();
        let folders = both.mods.iter().filter(|m| m.key == "a");
        let folders: Vec<_> = folders.map(|m| m.folder.clone()).collect();
        assert_eq!(folders, ["a".to_string(), version_folder("a", 5)]);
        fs::write(dir.path().join(FILE), json.to_string()).unwrap();

        l.save(dir.path()).unwrap();
        let again = Library::load(dir.path()).unwrap();
        assert_eq!(again.active().mods, old.active().mods);
        assert!(!dir.path().join("state.damaged.json").exists());
    }

    fn make_game(folder: &Path) -> String {
        for (sub, file) in [
            ("preload/paks/client", "initial.pak"),
            ("Sources/Bin", "SnowRunner.exe"),
        ] {
            fs::create_dir_all(folder.join(sub)).unwrap();
            fs::write(folder.join(sub).join(file), "").unwrap();
        }
        folder.to_string_lossy().into()
    }

    fn found(store: StoreId, install_path: &str, profile: &str) -> DetectedGame {
        DetectedGame {
            store,
            install_path: install_path.into(),
            mods_path: "D:\\Mods".into(),
            profile_config_path: profile.into(),
        }
    }

    #[test]
    fn the_one_installation_of_an_older_snowman_becomes_a_list() {
        let dir = tempfile::tempdir().unwrap();
        let mut json = serde_json::to_value(library()).unwrap();
        let fields = json.as_object_mut().unwrap();
        fields.remove("installations");
        fields.remove("activeInstallation");
        json["settings"]["installPath"] = "D:\\Game".into();
        json["settings"]["store"] = "epic".into();
        json["settings"]["profileConfigPath"] = "D:\\p.dat".into();
        json["settings"]["launchMode"] = "direct".into();
        json["settings"]["modsPath"] = "D:\\Mods".into();
        json["settings"]["smartMerge"] = false.into();
        fs::write(dir.path().join(FILE), json.to_string()).unwrap();

        let l = Library::load(dir.path()).unwrap();
        let [only] = &l.installations[..] else {
            panic!("{:?}", l.installations);
        };
        assert_eq!(l.active_installation, only.id);
        assert!(!only.id.is_empty());
        assert_eq!(
            (only.store, only.launch_mode),
            (StoreId::Epic, LaunchMode::Direct)
        );
        assert_eq!(
            (&*only.install_path, &*only.profile_config_path),
            ("D:\\Game", "D:\\p.dat")
        );
        assert_eq!(only.last_profile_id, l.active_profile_id);
        assert_eq!(
            serde_json::to_value(&l.settings).unwrap(),
            json["settings"],
            "an older SnowMan can still read them"
        );
        assert_eq!((l.mods.len(), l.active().mods.len()), (3, 3));

        // Again from the old file, and from the new one.
        let again = Library::load(dir.path()).unwrap();
        assert_eq!(again.installations, l.installations);
        l.save(dir.path()).unwrap();
        let saved = fs::read(dir.path().join(FILE)).unwrap();
        Library::load(dir.path()).unwrap().save(dir.path()).unwrap();
        assert_eq!(fs::read(dir.path().join(FILE)).unwrap(), saved);

        // Without a game there is nothing to list.
        json["settings"]["installPath"] = "".into();
        fs::write(dir.path().join(FILE), json.to_string()).unwrap();
        let empty = Library::load(dir.path()).unwrap();
        assert!(empty.installations.is_empty() && empty.active_installation.is_empty());
    }

    #[test]
    fn what_is_found_corrects_a_wrong_store() {
        let dir = tempfile::tempdir().unwrap();
        let game = make_game(&dir.path().join("Game"));
        let file = |name: &str| {
            fs::write(dir.path().join(name), "").unwrap();
            dir.path().join(name).to_string_lossy().into_owned()
        };
        let (cfg, dat) = (file("a.cfg"), file("b.dat"));
        let old = |store: StoreId, profile: &str| {
            let mut l = library();
            l.settings.install_path = game.to_uppercase();
            l.settings.store = store;
            l.settings.profile_config_path = profile.into();
            l.settings.mods_path = "D:\\Own".into();
            l.settle_installations();
            l.merge_found(&[found(StoreId::Steam, &game, &cfg)], true);
            assert_eq!(l.installations.len(), 1, "the same folder");
            assert!(l.installations[0].is_detected);
            assert_eq!(l.settings.store, StoreId::Steam);
            assert_eq!(l.settings.mods_path, "D:\\Own");
            l.settings.profile_config_path
        };
        // Choosing Epic in the settings had put Epic's file beside Steam's folder.
        assert_eq!(old(StoreId::Epic, &dat), cfg);
        assert_eq!(old(StoreId::Steam, ""), cfg);
        assert_eq!(old(StoreId::Steam, "D:\\gone.cfg"), cfg);
        // Another account, chosen by the player.
        let own = file("own.cfg");
        assert_eq!(old(StoreId::Steam, &own), own);
        assert_eq!(old(StoreId::Epic, &own), own);
    }

    #[test]
    fn the_list_follows_what_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        let games = ["Steam", "Epic"].map(|n| make_game(&dir.path().join(n)));
        let steam = found(StoreId::Steam, &games[0], "");
        let epic = found(StoreId::Epic, &games[1], "");
        let both = [steam.clone(), epic.clone()];
        let mut l = library();
        l.merge_found(&both[..1], true);
        assert_eq!(l.settings.install_path, games[0], "the only one is used");
        assert_eq!(l.settings.mods_path, "D:\\Mods");
        let ids =
            |l: &Library| -> Vec<String> { l.installations.iter().map(|i| i.id.clone()).collect() };
        let first = ids(&l);

        // Installed later, first seen during a session.
        l.merge_found(&both[1..], false);
        assert!(l.installations.iter().all(|i| i.is_detected));
        l.merge_found(&both, true);
        assert_eq!(l.installations.len(), 2);
        assert_eq!(ids(&l)[0], first[0]);
        assert_eq!(
            l.active_installation, first[0],
            "the player has not switched"
        );
        let epic_id = ids(&l)[1].clone();
        assert_ne!(epic_id, first[0]);
        assert!(l.remove_installation(&epic_id).is_err(), "it is there");

        // Uninstalled.
        fs::remove_dir_all(&games[1]).unwrap();
        l.merge_found(&both[..1], true);
        let is_detected: Vec<bool> = l.installations.iter().map(|i| i.is_detected).collect();
        assert_eq!(is_detected, [true, false]);
        assert!(l.select_installation(&epic_id).is_err());
        l.remove_installation(&epic_id).unwrap();
        assert_eq!(ids(&l), first);

        // The same one again is known by the same id.
        make_game(&dir.path().join("Epic"));
        l.merge_found(&both, true);
        assert_eq!(ids(&l)[1], epic_id);
        let mut new = library();
        new.merge_found(&both, true);
        assert_eq!(new.active_installation, "", "the player decides");
        assert_eq!(new.settings.install_path, "");
    }

    #[test]
    fn a_folder_inside_the_found_one_is_the_same_game() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("SnowRunner");
        let inner = make_game(&root.join("en_us"));
        let epic = found(StoreId::Epic, &root.to_string_lossy(), "");
        let mut l = library();
        l.settings.install_path.clone_from(&inner);
        l.settings.store = StoreId::Epic;
        l.settle_installations();
        let id = l.active_installation.clone();
        l.merge_found(std::slice::from_ref(&epic), false);
        assert_eq!(l.installations.len(), 1);
        assert_eq!(l.settings.install_path, inner, "not during a session");
        l.merge_found(std::slice::from_ref(&epic), true);
        assert_eq!(l.installations.len(), 1);
        assert!(l.installations[0].is_detected);
        assert_eq!(l.active_installation, id);
        // The one that the store starts.
        assert_eq!(l.settings.install_path, epic.install_path);
        l.add_installation(&found(StoreId::Other, &inner, ""), false)
            .unwrap();
        assert_eq!(l.installations.len(), 1);
    }

    #[test]
    fn each_installation_remembers_its_profile() {
        let dir = tempfile::tempdir().unwrap();
        let games = ["Steam", "Epic"].map(|n| make_game(&dir.path().join(n)));
        let mut l = library();
        let first = l.active_profile_id.clone();
        l.merge_found(&[found(StoreId::Steam, &games[0], "")], true);
        l.merge_found(&[found(StoreId::Epic, &games[1], "")], false);
        let [steam, epic] = [0, 1].map(|at| l.installations[at].id.clone());

        l.select_installation(&epic).unwrap();
        assert_eq!(l.active_profile_id, first, "the first time it stays");
        assert_eq!(l.settings.install_path, games[1]);
        let second = l.add_profile("Epic", Vec::new()).unwrap();
        l.select_installation(&epic).unwrap();
        assert_eq!(l.active_profile_id, second, "nothing to switch");
        l.select_installation(&steam).unwrap();
        assert_eq!(l.active_profile_id, first);
        l.select_installation(&epic).unwrap();
        assert_eq!(l.active_profile_id, second);
        l.select_installation(&steam).unwrap();
        l.delete_profile(&second).unwrap();
        l.select_installation(&epic).unwrap();
        assert_eq!(l.active_profile_id, first, "that profile is gone");
        assert!(l.select_installation("gone").is_err());
        assert!(l.select_installation("").is_err());
    }

    #[test]
    fn the_settings_change_the_active_installation_only() {
        let dir = tempfile::tempdir().unwrap();
        let games = ["Steam", "Own", "Third"].map(|n| make_game(&dir.path().join(n)));
        let mut l = library();
        // Before anything is chosen, only what all share.
        let new = Settings {
            install_path: games[2].clone(),
            mods_path: "D:\\M".into(),
            smart_merge: false,
            ..Settings::default()
        };
        l.change_settings(new.clone()).unwrap();
        assert!(l.installations.is_empty() && !l.settings.smart_merge);
        assert_eq!(
            (&*l.settings.install_path, &*l.settings.mods_path),
            ("", "D:\\M")
        );

        l.merge_found(&[found(StoreId::Steam, &games[0], "")], true);
        let changed = Settings {
            store: StoreId::Other,
            profile_config_path: "D:\\p.cfg".into(),
            launch_mode: LaunchMode::Direct,
            ..new
        };
        l.change_settings(changed.clone()).unwrap();
        assert_eq!(l.settings.store, StoreId::Steam);
        assert_eq!(l.settings.install_path, games[0]);
        assert_eq!(l.settings.profile_config_path, "D:\\p.cfg");
        assert_eq!(l.installations[0].launch_mode, LaunchMode::Direct);

        l.add_installation(&found(StoreId::Epic, &games[1], ""), false)
            .unwrap();
        l.change_settings(changed.clone()).unwrap();
        assert_eq!(l.installations[1].store, StoreId::Other);
        assert_eq!(l.settings.install_path, games[2]);
        assert_eq!(l.installations[0].install_path, games[0]);
        let taken = Settings {
            install_path: games[0].to_uppercase(),
            ..changed
        };
        assert!(l.clone().change_settings(taken).is_err());

        // A listed folder is only made active, and the active one can be removed if it was not found.
        l.add_installation(&found(StoreId::Epic, &games[0], ""), false)
            .unwrap();
        assert_eq!(
            (l.installations.len(), l.settings.store),
            (2, StoreId::Steam)
        );
        let own = l.installations[1].id.clone();
        l.select_installation(&own).unwrap();
        l.remove_installation(&own).unwrap();
        assert_eq!(l.settings.install_path, games[0], "the last one is used");
        assert!(l
            .add_installation(&found(StoreId::Epic, "D:\\nothing", ""), false)
            .is_err());
    }

    #[test]
    fn installations_of_one_store_are_told_apart_by_their_folder() {
        let mut l = library();
        let name = |l: &Library, at: usize| {
            let item = &l.installations[at];
            let list = &l.installations;
            let names = crate::installations::name_of(list, item.store, &item.install_path);
            let phrase = crate::installations::phrase_of(list, item.store, &item.install_path);
            (names, phrase)
        };
        l.merge_found(&[found(StoreId::Steam, "D:\\A", "")], true);
        assert_eq!(name(&l, 0), ("Steam".into(), "the Steam game".into()));
        l.merge_found(&[found(StoreId::Epic, "D:\\B", "")], false);
        assert_eq!(name(&l, 1), ("Epic".into(), "the Epic game".into()));
        l.merge_found(&[found(StoreId::Epic, "D:\\C", "")], false);
        assert_eq!(name(&l, 0).0, "Steam");
        let expected = ("Epic (D:\\B)".into(), "the Epic game in D:\\B".into());
        assert_eq!(name(&l, 1), expected);
        l.merge_found(&[found(StoreId::Other, "D:\\D", "")], false);
        let expected = ("Other (D:\\D)".into(), "the game in D:\\D".into());
        assert_eq!(name(&l, 3), expected);
        l.installations.drain(..3);
        assert_eq!(name(&l, 0), ("Other".into(), "the game in D:\\D".into()));
    }

    #[test]
    fn a_damaged_list_is_repaired() {
        let mut l = library();
        let games = ["A", "B", "C"].map(|n| found(StoreId::Steam, &format!("D:\\{n}"), ""));
        l.merge_found(&games, true);
        l.installations[1].id = l.installations[0].id.clone();
        l.installations[2].id.clear();
        l.active_installation = "gone".into();
        l.settle_installations();
        let mut ids: Vec<_> = l.installations.iter().map(|i| &i.id).collect();
        assert!(ids.iter().all(|id| !id.is_empty()));
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 3);
        assert_eq!(l.active_installation, "");
    }
}
