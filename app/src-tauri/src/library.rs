//! What the user has: settings, profiles and installed mods, saved in `state.json`.

use crate::analyse::{ComponentKind, InstallPlan, Strategy};
use crate::error::{Context, Result};
use crate::model::{LibraryMod, Profile, ProfileMod, Settings};
use base64::Engine;
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

const FILE: &str = "state.json";
const CODE_PREFIX: &str = "SNOWMAN1:";
const MAX_CODE: u64 = 4 << 20;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub active_profile_id: String,
    pub mods: Vec<LibraryMod>,
    pub email: String,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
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

impl Library {
    /// Loads the saved state. A damaged file is set aside rather than overwritten.
    pub fn load(data: &Path) -> Self {
        let path = data.join(FILE);
        let mut library = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                let _ = fs::rename(&path, data.join("state.damaged.json"));
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        if library.profiles.is_empty() {
            library.profiles.push(Profile {
                id: new_id(),
                name: "Default".into(),
                created_at: now(),
                mods: Vec::new(),
            });
        }
        if library.profile(&library.active_profile_id).is_none() {
            library.active_profile_id = library.profiles[0].id.clone();
        }
        library
    }

    pub fn save(&self, data: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self).context(|| "Cannot save your mods")?;
        crate::deploy::write_atomic(&data.join(FILE), &bytes)
    }

    pub fn find(&self, key: &str) -> Option<&LibraryMod> {
        self.mods.iter().find(|m| m.key == key)
    }

    fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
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

    pub fn add_profile(&mut self, name: &str, mods: Vec<ProfileMod>) -> Result<()> {
        let profile = Profile {
            id: new_id(),
            name: clean_name(name)?,
            created_at: now(),
            mods,
        };
        self.active_profile_id.clone_from(&profile.id);
        self.profiles.push(profile);
        Ok(())
    }

    pub fn duplicate_profile(&mut self, id: &str, name: &str) -> Result<()> {
        let mods = self.profile_mut(id)?.mods.clone();
        self.add_profile(name, mods)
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
        self.profile_mut(id)?;
        self.profiles.retain(|p| p.id != id);
        if self.active_profile_id == id {
            self.active_profile_id = self.profiles[0].id.clone();
        }
        Ok(())
    }

    /// Whether a mod is switched on when it is first added.
    fn starts_enabled(plan: &InstallPlan) -> bool {
        plan.strategy != Strategy::Unsupported && !plan.opt_in
    }

    /// Adds a library mod to the active profile, at the end of the load order.
    pub fn add_to_active(&mut self, key: &str) {
        let Some(item) = self.find(key) else { return };
        let enabled = Self::starts_enabled(&item.plan);
        let profile = self.active_mut();
        if profile.mods.iter().all(|m| m.key != key) {
            profile.mods.push(ProfileMod {
                key: key.into(),
                enabled,
                selected: None,
            });
        }
    }

    /// Adds or replaces a mod. Choices made for the old version are kept where they still exist.
    pub fn put_mod(&mut self, item: LibraryMod) {
        let was_opt_in = self.find(&item.key).is_some_and(|old| old.plan.opt_in);
        for profile in &mut self.profiles {
            for entry in profile.mods.iter_mut().filter(|m| m.key == item.key) {
                entry.selected = entry
                    .selected
                    .take()
                    .and_then(|ids| valid_selection(&item.plan, &ids));
                let newly_risky = item.plan.opt_in && !was_opt_in;
                if item.plan.strategy == Strategy::Unsupported || newly_risky {
                    entry.enabled = false;
                }
            }
        }
        match self.mods.iter_mut().find(|m| m.key == item.key) {
            Some(old) => *old = item,
            None => self.mods.push(item),
        }
    }

    pub fn remove_mod(&mut self, key: &str) {
        self.mods.retain(|m| m.key != key);
        for profile in &mut self.profiles {
            profile.mods.retain(|m| m.key != key);
        }
    }

    pub fn set_enabled(&mut self, key: &str, enabled: bool) -> Result<()> {
        let item = self.find(key).ok_or("That mod is no longer installed.")?;
        if enabled && item.plan.strategy == Strategy::Unsupported {
            return Err(format!("{} cannot be installed automatically.", item.name));
        }
        self.add_to_active(key);
        for entry in self.active_mut().mods.iter_mut().filter(|m| m.key == key) {
            entry.enabled = enabled;
        }
        Ok(())
    }

    pub fn set_all_enabled(&mut self, enabled: bool) {
        let usable: Vec<String> = self
            .mods
            .iter()
            .filter(|m| m.plan.strategy != Strategy::Unsupported)
            .map(|m| m.key.clone())
            .collect();
        for entry in &mut self.active_mut().mods {
            entry.enabled = enabled && usable.contains(&entry.key);
        }
    }

    pub fn set_selection(&mut self, key: &str, selected: Option<&[String]>) -> Result<()> {
        let item = self.find(key).ok_or("That mod is no longer installed.")?;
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

    pub fn export_profile(&self, id: &str) -> Result<String> {
        let profile = self.profile(id).ok_or("That profile no longer exists.")?;
        let shared = SharedProfile {
            mods: profile
                .mods
                .iter()
                .filter_map(|entry| {
                    let item = self.find(&entry.key)?;
                    Some(SharedMod {
                        id: item.modio_id,
                        name: item.name.clone(),
                        enabled: entry.enabled,
                        selected: entry.selected.clone(),
                    })
                })
                .collect(),
        };
        let json = serde_json::to_vec(&shared).context(|| "Cannot export the profile")?;
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
        let packed = encoder
            .write_all(&json)
            .and_then(|()| encoder.finish())
            .context(|| "Cannot export the profile")?;
        let code = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(packed);
        Ok(format!("{CODE_PREFIX}{code}"))
    }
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

#[derive(Debug, Serialize, Deserialize)]
pub struct SharedProfile {
    pub mods: Vec<SharedMod>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SharedMod {
    /// 0 for a mod that is not from mod.io.
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<Vec<String>>,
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
    serde_json::from_slice(&json).map_err(|_| bad.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyse::Component;

    fn item(key: &str, modio_id: i64, strategy: Strategy, options: &[(&str, &str)]) -> LibraryMod {
        LibraryMod {
            key: key.into(),
            name: key.to_uppercase(),
            summary: String::new(),
            author: String::new(),
            modio_id,
            file_id: 1,
            version: String::new(),
            thumbnail_url: String::new(),
            profile_url: String::new(),
            tags: Vec::new(),
            installed_at: String::new(),
            size_bytes: 0,
            update_available: false,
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
                        files: Vec::new(),
                    })
                    .collect(),
            },
        }
    }

    fn library() -> Library {
        let dir = tempfile::tempdir().unwrap();
        let mut l = Library::load(dir.path());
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
            l.add_to_active(key);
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
        assert!(l.set_enabled("b", true).is_ok());
        assert!(l.set_enabled("c", true).is_err());
        l.set_all_enabled(true);
        assert!(!l.active().mods[2].enabled);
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
        let l = library();
        let code = l.export_profile(&l.active_profile_id).unwrap();
        let shared = read_profile_code(&format!(" {code}\r\n")).unwrap();
        assert_eq!(shared.mods.len(), 3);
        assert_eq!((shared.mods[0].id, shared.mods[0].enabled), (1, true));
        assert!(read_profile_code("SNOWMAN1:!!!").is_err());
        assert!(read_profile_code("hello").is_err());
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), "{broken").unwrap();
        let l = Library::load(dir.path());
        assert_eq!(l.profiles.len(), 1);
        assert!(dir.path().join("state.damaged.json").exists());
        l.save(dir.path()).unwrap();
        assert_eq!(
            Library::load(dir.path()).active_profile_id,
            l.active_profile_id
        );
    }
}
