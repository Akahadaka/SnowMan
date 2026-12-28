//! What the user has: settings, profiles and installed mods, saved in `state.json`.

use crate::analyse::{ComponentKind, InstallPlan, Strategy};
use crate::error::{Context, Result};
use crate::model::{LibraryMod, Profile, ProfileMod, Settings};
use base64::Engine;
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::time::Duration;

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
                mods: Vec::new(),
            });
        }
        if library.profile(&library.active_profile_id).is_none() {
            library.active_profile_id = library.profiles[0].id.clone();
        }
        Ok(library)
    }

    pub fn save(&self, data: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self).context(|| "Cannot save your mods")?;
        crate::deploy::write_atomic(&data.join(FILE), &bytes)
    }

    pub fn find(&self, key: &str) -> Option<&LibraryMod> {
        self.mods.iter().find(|m| m.key == key)
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn is_in_profile(&self, id: &str, key: &str) -> bool {
        self.profile(id)
            .is_some_and(|p| p.mods.iter().any(|m| m.key == key))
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

    /// Adds a library mod to a profile, at the end of the load order.
    pub fn add_to_profile(&mut self, id: &str, key: &str) -> Result<()> {
        let item = self.find(key).ok_or("That mod is no longer installed.")?;
        let enabled = Self::starts_enabled(&item.plan);
        let profile = self.profile_mut(id)?;
        if profile.mods.iter().all(|m| m.key != key) {
            profile.mods.push(ProfileMod {
                key: key.into(),
                enabled,
                selected: None,
            });
        }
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
        self.profile(id)
            .is_some_and(|p| p.mods.iter().any(|m| m.key == key && m.enabled))
    }

    /// Puts a mod from a shared profile at the end of a profile, with the other player's choices.
    /// Returns whether it was left off although it was on for the other player: a mod that can do harm
    /// is only ever turned on by the user, and one that cannot be installed never is.
    pub fn add_shared(&mut self, id: &str, key: &str, shared: &SharedMod) -> Result<SharedOutcome> {
        self.add_to_profile(id, key)?;
        let item = self.find(key).ok_or("That mod is no longer installed.")?;
        let enabled = shared.enabled && Self::starts_enabled(&item.plan);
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
            enabled,
            selected,
        });
        Ok(SharedOutcome {
            is_left_off: shared.enabled && !enabled,
            options_differ,
        })
    }

    /// Adds or replaces a mod. Choices made for the old version are kept where they still exist.
    pub fn put_mod(&mut self, item: LibraryMod) {
        let old_plan = self.find(&item.key).map(|old| old.plan.clone());
        let was_opt_in = old_plan.as_ref().is_some_and(|old| old.opt_in);
        for profile in &mut self.profiles {
            for entry in profile.mods.iter_mut().filter(|m| m.key == item.key) {
                entry.selected = entry
                    .selected
                    .take()
                    .and_then(|ids| renew_selection(old_plan.as_ref(), &item.plan, &ids));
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
        let active = self.active().id.clone();
        self.add_to_profile(&active, key)?;
        for entry in self.active_mut().mods.iter_mut().filter(|m| m.key == key) {
            entry.enabled = enabled;
        }
        Ok(())
    }

    /// Mods that can do harm are only ever turned on one by one.
    pub fn set_all_enabled(&mut self, enabled: bool) {
        let safe: Vec<String> = self
            .mods
            .iter()
            .filter(|m| Self::starts_enabled(&m.plan))
            .map(|m| m.key.clone())
            .collect();
        for entry in &mut self.active_mut().mods {
            entry.enabled = enabled && (entry.enabled || safe.contains(&entry.key));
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
            name: profile.name.clone(),
            mods: profile
                .mods
                .iter()
                .filter_map(|entry| {
                    let item = self.find(&entry.key)?;
                    Some(SharedMod {
                        id: item.modio_id,
                        name: item.name.clone(),
                        file: item.file_id,
                        version: item.version.clone(),
                        enabled: entry.enabled,
                        selected: spell_out_selection(&item.plan, entry.selected.as_deref()),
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

/// Carries a selection over to a new version of a mod: what is new or renamed gets its default.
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
    pub mods: Vec<SharedMod>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SharedMod {
    /// 0 for a mod that is not from mod.io.
    pub id: i64,
    pub name: String,
    /// The exact file on mod.io, so that everyone plays the same version. 0 in codes from before.
    #[serde(default)]
    pub file: i64,
    #[serde(default)]
    pub version: String,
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
            enabled: true,
            selected: Some(vec!["y".into()]),
        };
        let added = l.add_shared(&new, "a", &shared).unwrap();
        assert!(!added.is_left_off && !added.options_differ);
        let added = l.add_shared(&new, "b", &shared).unwrap();
        assert!(added.is_left_off);
        let renamed = SharedMod {
            selected: Some(vec!["y".into(), "gone".into()]),
            ..shared.clone()
        };
        let added = l.add_shared(&new, "a", &renamed).unwrap();
        assert!(added.options_differ);
        l.move_before(&new, "a", "b").unwrap();
        assert_eq!(l.active().mods[0].selected, None, "not the active profile");
        let mods = &l.profile(&new).unwrap().mods;
        assert!(mods[0].enabled && !mods[1].enabled);
        assert_eq!(mods[0].selected, Some(vec!["y".to_string()]));
        l.move_before(&new, "b", "a").unwrap();
        assert_eq!(l.profile(&new).unwrap().mods[0].key, "b");
        l.delete_profile(&new).unwrap();
        assert!(l.add_shared(&new, "a", &shared).is_err());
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
        let l = library();
        let code = l.export_profile(&l.active_profile_id).unwrap();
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
}
