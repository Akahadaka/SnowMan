//! Keeps earlier copies of profiles, one file each. A copy is only the list: versions, order and options.

use crate::deploy::write_atomic;
use crate::error::{Context, Result};
use crate::library::{Library, SharedMod};
use crate::model::{CopyReason, Profile, ProfileCopy, Received};
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Between two copies that are made by themselves.
const PAUSE: i64 = 3600;
/// Of each profile, these stay whatever their age.
const NEWEST: usize = 10;
/// Before that, the last one of each day.
const DAYS: i64 = 60;
const GONE: &str = "This copy no longer exists.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CopiedMod {
    pub key: String,
    pub shared: SharedMod,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredProfile {
    pub name: String,
    /// Unix seconds.
    pub made_at: i64,
    pub reason: CopyReason,
    pub share_id: String,
    pub received: Option<Received>,
    #[serde(default)]
    pub received_before: Vec<Received>,
    #[serde(default)]
    pub sent: Vec<Received>,
    pub mods: Vec<CopiedMod>,
}

pub struct ProfileCopies {
    folder: PathBuf,
}

/// The name of a copy's file, without the extension: when it was made, and the profile it is of.
struct Name {
    micros: i64,
    profile: String,
}

impl Name {
    fn new(micros: i64, profile: &str) -> Self {
        let profile = profile.chars().filter(char::is_ascii_alphanumeric);
        Self {
            micros,
            profile: profile.collect(),
        }
    }

    /// Only takes what `text` makes, so that no name can lead out of the folder.
    fn read(id: &str) -> Option<Self> {
        let (micros, profile) = id.split_once('-')?;
        let name = Self::new(micros.parse().ok()?, profile);
        (name.text() == id).then_some(name)
    }

    fn text(&self) -> String {
        format!("{:016}-{}", self.micros, self.profile)
    }

    fn seconds(&self) -> i64 {
        self.micros / 1_000_000
    }

    fn day(&self) -> Option<NaiveDate> {
        let at = DateTime::from_timestamp(self.seconds(), 0)?;
        Some(at.with_timezone(&Local).date_naive())
    }
}

impl ProfileCopies {
    pub fn open(data: &Path) -> Self {
        Self {
            folder: data.join("backups").join("profiles"),
        }
    }

    fn path(&self, name: &Name) -> PathBuf {
        self.folder.join(format!("{}.json", name.text()))
    }

    /// Newest first.
    fn names(&self) -> Vec<Name> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut names: Vec<Name> = files
            .filter_map(|file| {
                let file = file.file_name();
                Name::read(file.to_str()?.strip_suffix(".json")?)
            })
            .collect();
        names.sort_by_key(|name| std::cmp::Reverse(name.micros));
        names
    }

    fn load(&self, name: &Name) -> Option<StoredProfile> {
        serde_json::from_slice(&fs::read(self.path(name)).ok()?).ok()
    }

    pub fn list(&self) -> Vec<ProfileCopy> {
        let describe = |name: Name| {
            let copy = self.load(&name)?;
            Some(ProfileCopy {
                id: name.text(),
                name: copy.name,
                made_at: copy.made_at,
                reason: copy.reason,
                mod_count: copy.mods.len(),
            })
        };
        self.names().into_iter().filter_map(describe).collect()
    }

    pub fn read(&self, id: &str) -> Result<StoredProfile> {
        let name = Name::read(id).ok_or(GONE)?;
        self.load(&name).ok_or_else(|| GONE.into())
    }

    /// Everything that was ever shared of the profile that a copy is of, also after that copy was made.
    pub fn sent(&self, id: &str, library: &Library) -> Vec<Received> {
        let Some(name) = Name::read(id) else {
            return Vec::new();
        };
        let is_it = |p: &&Profile| Name::new(0, &p.id).profile == name.profile;
        if let Some(profile) = library.profiles.iter().find(is_it) {
            return profile.sent.clone();
        }
        let newest = self.names().into_iter().find(|n| n.profile == name.profile);
        newest
            .and_then(|n| self.load(&n))
            .map_or(Vec::new(), |c| c.sent)
    }

    /// Copies a profile, unless it is empty.
    pub fn add(&self, library: &Library, id: &str, reason: CopyReason) -> Result<()> {
        match library.profile(id) {
            Some(profile) => self.add_at(library, profile, reason, Utc::now().timestamp_micros()),
            None => Err("That profile no longer exists.".into()),
        }
    }

    /// Copies the profiles that a change alters or removes, but each only once in a while.
    pub fn add_before(&self, old: &Library, new: &Library) -> Result<()> {
        self.add_before_at(old, new, Utc::now().timestamp_micros())
    }

    fn add_before_at(&self, old: &Library, new: &Library, micros: i64) -> Result<()> {
        let is_changed = |p: &&Profile| new.profile(&p.id).is_none_or(|n| n.mods != p.mods);
        let changed: Vec<&Profile> = old.profiles.iter().filter(is_changed).collect();
        if changed.is_empty() {
            return Ok(());
        }
        let names = self.names();
        for profile in changed {
            let own = Name::new(micros, &profile.id);
            // Filling a new profile is many small changes, none of which is worth a copy.
            let created = DateTime::parse_from_rfc3339(&profile.created_at);
            let created = created.ok().map(|at| at.timestamp());
            // Times in the future, from before the clock was put back, say nothing.
            let copied = names.iter().filter(|n| n.profile == own.profile);
            let mut times = copied.map(Name::seconds).chain(created);
            if times.any(|at| (0..PAUSE).contains(&(own.seconds() - at))) {
                continue;
            }
            self.add_at(old, profile, CopyReason::Change, micros)?;
        }
        Ok(())
    }

    fn add_at(
        &self,
        library: &Library,
        profile: &Profile,
        reason: CopyReason,
        micros: i64,
    ) -> Result<()> {
        if profile.mods.is_empty() {
            return Ok(());
        }
        let mut name = Name::new(micros, &profile.id);
        while self.path(&name).exists() {
            name.micros += 1;
        }
        let copy = StoredProfile {
            name: profile.name.clone(),
            made_at: name.seconds(),
            reason,
            share_id: profile.share_id().into(),
            received: profile.received.clone(),
            received_before: profile.received_before.clone(),
            sent: profile.sent.clone(),
            mods: library
                .describe_mods(profile)
                .map(|(key, shared)| CopiedMod { key, shared })
                .collect(),
        };
        let older = self
            .names()
            .into_iter()
            .find(|n| n.profile == name.profile && n.micros < name.micros);
        let same = older.filter(|older| {
            self.load(older)
                .is_some_and(|c| c.name == copy.name && c.mods == copy.mods)
        });
        fs::create_dir_all(&self.folder).context(|| "Cannot create the folder for copies")?;
        let bytes = serde_json::to_vec(&copy).context(|| "Cannot copy the profile")?;
        write_atomic(&self.path(&name), &bytes)?;
        if let Some(same) = same {
            let _ = fs::remove_file(self.path(&same));
        }
        self.tidy(&name);
        Ok(())
    }

    /// Deletes the copies of a profile that are no longer worth keeping.
    fn tidy(&self, newest: &Name) {
        let mut days = HashSet::new();
        let own = self.names().into_iter();
        let own = own.filter(|name| name.profile == newest.profile);
        for (at, name) in own.enumerate() {
            let is_last_of_day = days.insert(name.day());
            let age = newest.seconds() - name.seconds();
            if at >= NEWEST && (!is_last_of_day || age > DAYS * 86_400) {
                let _ = fs::remove_file(self.path(&name));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyse::Strategy;
    use crate::library::tests::item;
    use crate::library::Reach;

    const HOUR: i64 = 3_600_000_000;
    /// Midday on the clock of the computer, so that a few hours more are the same day.
    fn midday() -> i64 {
        let at = Local::now().date_naive().and_hms_opt(12, 0, 0).unwrap();
        at.and_local_timezone(Local).unwrap().timestamp_micros()
    }

    /// A profile with one mod, made long ago.
    fn library() -> Library {
        let mut l = Library::default();
        l.add_profile("Crew", Vec::new()).unwrap();
        l.profiles[0].created_at = "2020-01-01T00:00:00Z".into();
        let id = l.active_profile_id.clone();
        for key in ["a", "b"] {
            l.put_mod(item(key, 7, Strategy::PakOverlay, &[]));
        }
        l.place("a", 1, Reach::Only(&id, None)).unwrap();
        l
    }

    fn copies() -> (tempfile::TempDir, ProfileCopies) {
        let dir = tempfile::tempdir().unwrap();
        let copies = ProfileCopies::open(dir.path());
        (dir, copies)
    }

    #[test]
    fn a_change_is_preceded_by_a_copy_once_an_hour() {
        let (_dir, copies) = copies();
        let old = library();
        let mut new = old.clone();
        new.set_enabled("a", false).unwrap();
        let now = midday();
        copies.add_before_at(&old, &old, now).unwrap();
        assert!(copies.list().is_empty(), "nothing has changed");
        copies.add_before_at(&old, &new, now).unwrap();
        let list = copies.list();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].name.as_str(), list[0].mod_count), ("Crew", 1));
        assert_eq!(list[0].reason, CopyReason::Change);
        let stored = copies.read(&list[0].id).unwrap();
        assert!(stored.mods[0].shared.enabled, "as it was before");
        assert_eq!(stored.mods[0].key, "a");
        assert_eq!(stored.share_id, old.profiles[0].id);

        copies.add_before_at(&new, &old, now + HOUR / 2).unwrap();
        assert_eq!(copies.list().len(), 1);
        copies.add_before_at(&new, &old, now + HOUR).unwrap();
        assert_eq!(copies.list().len(), 2);
        // The clock was put back.
        copies.add_before_at(&old, &new, now - 2 * HOUR).unwrap();
        assert_eq!(copies.list().len(), 3);
        copies
            .add_before_at(&new, &old, now - 2 * HOUR + 60_000_000)
            .unwrap();
        assert_eq!(copies.list().len(), 3, "the pause counts then too");
    }

    #[test]
    fn a_profile_that_is_being_filled_or_empty_is_not_copied() {
        let (_dir, copies) = copies();
        let mut old = library();
        old.profiles[0].created_at = Utc::now().to_rfc3339();
        let mut new = old.clone();
        new.set_enabled("a", false).unwrap();
        copies.add_before(&old, &new).unwrap();
        old.profiles[0].mods.clear();
        old.profiles[0].created_at = String::new();
        copies.add_before(&old, &new).unwrap();
        let id = old.active_profile_id.clone();
        copies.add(&old, &id, CopyReason::Delete).unwrap();
        assert!(copies.list().is_empty());
        assert!(copies.add(&old, "gone", CopyReason::Delete).is_err());
    }

    #[test]
    fn the_same_state_is_only_kept_once() {
        let (_dir, copies) = copies();
        let l = library();
        let add = |reason, at| copies.add_at(&l, &l.profiles[0], reason, at).unwrap();
        add(CopyReason::Change, midday());
        add(CopyReason::Delete, midday() + 5);
        let list = copies.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].reason, CopyReason::Delete);
        // At the very same moment.
        add(CopyReason::Update, midday() + 5);
        assert_eq!(copies.list()[0].reason, CopyReason::Update);
    }

    #[test]
    fn old_copies_are_thinned_out() {
        let (_dir, copies) = copies();
        let mut l = library();
        let start = midday();
        let mut add = |at: i64| {
            let is_on = l.profiles[0].mods[0].enabled;
            l.set_enabled("a", !is_on).unwrap();
            copies
                .add_at(&l, &l.profiles[0], CopyReason::Change, at)
                .unwrap();
        };
        // Two a day for 70 days, then 10 on the last.
        for day in 0..70 {
            add(start + day * 24 * HOUR);
            add(start + day * 24 * HOUR + HOUR);
        }
        let last = start + 70 * 24 * HOUR;
        for minute in 0..10 {
            add(last + minute * HOUR / 60);
        }
        let ages: Vec<i64> = copies
            .names()
            .iter()
            .map(|n| (last - n.micros).div_euclid(24 * HOUR))
            .collect();
        assert_eq!(ages.iter().filter(|age| **age <= 0).count(), 10 + 1);
        assert_eq!(ages.len(), 10 + 60);
        assert!(copies
            .names()
            .iter()
            .skip(10)
            .all(|n| (n.micros - start) % (24 * HOUR) == HOUR));
    }

    #[test]
    fn a_copy_is_only_read_from_its_folder() {
        let (dir, copies) = copies();
        fs::create_dir_all(&copies.folder).unwrap();
        fs::write(dir.path().join("backups/state.json"), "{}").unwrap();
        fs::write(copies.folder.join("notes.json"), "{}").unwrap();
        fs::write(copies.folder.join("0000000000000001-p1.json"), "{broken").unwrap();
        for id in [
            "../state",
            "1-../state",
            "notes",
            "",
            "-",
            "0000000000000001-p1",
        ] {
            assert_eq!(copies.read(id).unwrap_err(), GONE, "{id}");
        }
        assert!(copies.list().is_empty());
    }
}
