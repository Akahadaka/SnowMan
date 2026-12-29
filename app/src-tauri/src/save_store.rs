//! Keeps the copies of saves. Each distinct file is stored once, compressed and named by its hash, and
//! each copy is a small list of names and hashes.
//!
//! Files are written before the list that needs them, and removed after it. A stop in between leaves at
//! most files that nobody needs, which [`SaveStore::collect`] finds.

use crate::deploy::write_atomic;
use crate::error::{Context, Result};
use crate::model::SaveReason;
use crate::save_folder::{hash, Files, SaveInfo};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Hash of every file of a slot, by name.
pub type Hashes = BTreeMap<String, String>;

/// All of the newest copies are kept, one to three hours of play.
const NEWEST: usize = 100;
/// Not even a full store gives these up.
const NEWEST_ALWAYS: usize = 20;
/// Days of play with a copy per [`STEP`] seconds.
const DETAILED_DAYS: usize = 7;
const STEP: i64 = 600;
/// Days of play after those with one copy each.
const DAILY_DAYS: usize = 60;
const MOD_CHANGES: usize = 10;

/// A mod in the version that a save was played with.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayedMod {
    pub key: String,
    pub file_id: i64,
    pub name: String,
}

/// One slot at one moment, as it is stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredCopy {
    /// Sorts by when the copy was made.
    pub id: String,
    /// The save folder, see [`crate::save_folder::folder_id`].
    pub folder: String,
    pub slot: u8,
    /// Unix seconds.
    pub made_at: i64,
    pub reason: SaveReason,
    /// Given by the player, which keeps the copy for good.
    #[serde(default)]
    pub name: String,
    pub files: Hashes,
    /// `None` if the slot was empty or could not be read.
    pub info: Option<SaveInfo>,
    /// What the slot held before this.
    pub previous: Option<String>,
    #[serde(default)]
    pub is_after_gap: bool,
    /// `None` if nobody knows. Empty without mods.
    pub mods: Option<Vec<PlayedMod>>,
    /// Unix seconds of when the player last went back from this to another copy.
    #[serde(default)]
    pub left_at: Option<i64>,
}

/// What there is to say about a copy that is about to be stored.
pub struct Draft {
    pub folder: String,
    pub slot: u8,
    pub made_at: i64,
    pub reason: SaveReason,
    pub info: Option<SaveInfo>,
    pub is_after_gap: bool,
    pub mods: Option<Vec<PlayedMod>>,
}

pub struct SaveStore {
    root: PathBuf,
    copies: BTreeMap<String, StoredCopy>,
    /// The copy that each slot was last seen to equal, by folder and slot.
    now: BTreeMap<String, String>,
    /// Some list could not be read, so nobody knows which files it needs.
    is_incomplete: bool,
    /// What each stored file takes, as far as it was needed yet.
    sizes: HashMap<String, u64>,
    /// Stored files that were read or written since SnowMan started, so that they are not read for every copy.
    checked: HashSet<String>,
}

fn stored_file(root: &Path, hash: &str) -> PathBuf {
    let group = hash.get(..2).unwrap_or("--");
    root.join("files").join(group).join(hash)
}

pub fn hashes(files: &Files) -> Hashes {
    files
        .iter()
        .map(|(name, bytes)| (name.clone(), hash(bytes)))
        .collect()
}

fn slot_key(folder: &str, slot: u8) -> String {
    format!("{folder}/{slot}")
}

/// The day on this PC's clock.
fn day_of(time: i64) -> i64 {
    use chrono::{Datelike, Local, TimeZone};
    let local = Local.timestamp_opt(time, 0).earliest();
    local.map_or(time / 86400, |t| t.num_days_from_ce().into())
}

impl SaveStore {
    /// Never fails: what cannot be read is left alone.
    pub fn open(root: &Path) -> Self {
        let mut store = Self {
            root: root.into(),
            copies: BTreeMap::new(),
            now: BTreeMap::new(),
            is_incomplete: false,
            sizes: HashMap::new(),
            checked: HashSet::new(),
        };
        if let Ok(bytes) = fs::read(root.join("now.json")) {
            store.now = serde_json::from_slice(&bytes).unwrap_or_default();
        }
        let entries = match fs::read_dir(root.join("copies")) {
            Ok(entries) => entries,
            Err(error) => {
                store.is_incomplete = error.kind() != std::io::ErrorKind::NotFound;
                return store;
            }
        };
        for entry in entries {
            let Ok(path) = entry.map(|e| e.path()) else {
                store.is_incomplete = true;
                continue;
            };
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let copy = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<StoredCopy>(&bytes).ok());
            match copy {
                Some(copy) => drop(store.copies.insert(copy.id.clone(), copy)),
                None => store.is_incomplete = true,
            }
        }
        store
    }

    /// Oldest first.
    pub fn copies(&self) -> impl DoubleEndedIterator<Item = &StoredCopy> {
        self.copies.values()
    }

    pub fn get(&self, id: &str) -> Option<&StoredCopy> {
        self.copies.get(id)
    }

    /// The copy that a slot was last seen to equal.
    pub fn now(&self, folder: &str, slot: u8) -> Option<&str> {
        let id = self.now.get(&slot_key(folder, slot))?;
        self.copies.contains_key(id).then_some(id)
    }

    pub fn set_now(&mut self, folder: &str, slot: u8, id: &str) -> Result<()> {
        let old = self.now.insert(slot_key(folder, slot), id.into());
        if old.as_deref() == Some(id) {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&self.now).context(|| "Cannot save the list of slots")?;
        write_safely(&self.root.join("now.json"), &bytes)
    }

    /// A copy of the same slot with the same contents: the one that the slot equals, or else the newest.
    pub fn find_same(&self, folder: &str, slot: u8, files: &Hashes) -> Option<&StoredCopy> {
        let is_same = |c: &&StoredCopy| c.folder == folder && c.slot == slot && c.files == *files;
        let now = self.now(folder, slot).and_then(|id| self.get(id));
        now.filter(is_same)
            .or_else(|| self.copies().rev().find(is_same))
    }

    fn file(&self, hash: &str) -> PathBuf {
        stored_file(&self.root, hash)
    }

    /// Whether these contents are stored already, so that they need no checking.
    pub fn has_file(&self, hash: &str) -> bool {
        self.file(hash).is_file()
    }

    fn list(&self, id: &str) -> PathBuf {
        self.root.join("copies").join(format!("{id}.json"))
    }

    fn save_list(&self, copy: &StoredCopy) -> Result<()> {
        let bytes = serde_json::to_vec(copy).context(|| "Cannot save the list of a copy")?;
        write_safely(&self.list(&copy.id), &bytes)
    }

    /// Stores a copy, which the slot then equals. Returns its id.
    pub fn add(&mut self, draft: Draft, files: &Files) -> Result<String> {
        self.store(draft, files, false)
    }

    /// The same, but does not trust any file that is there already.
    pub fn add_verified(&mut self, draft: Draft, files: &Files) -> Result<String> {
        self.store(draft, files, true)
    }

    fn store(&mut self, draft: Draft, files: &Files, must_verify: bool) -> Result<String> {
        fs::create_dir_all(self.root.join("copies"))
            .context(|| "Cannot create the folder for saves")?;
        let hashes = hashes(files);
        for (name, bytes) in files {
            let hash = &hashes[name];
            let path = self.file(hash);
            // One damaged file would spoil every copy that shares it, and the right contents are here.
            let is_there = if must_verify || !self.checked.contains(hash) {
                self.load(hash).is_ok()
            } else {
                path.is_file()
            };
            if !is_there {
                let folder = path.parent().unwrap_or(&self.root);
                fs::create_dir_all(folder).context(|| "Cannot create the folder for saves")?;
                write_safely(&path, &pack(bytes)?)?;
            }
            self.checked.insert(hash.clone());
        }
        let copy = StoredCopy {
            id: self.new_id(),
            previous: self.now(&draft.folder, draft.slot).map(String::from),
            folder: draft.folder,
            slot: draft.slot,
            made_at: draft.made_at,
            reason: draft.reason,
            name: String::new(),
            files: hashes,
            info: draft.info,
            is_after_gap: draft.is_after_gap,
            mods: draft.mods,
            left_at: None,
        };
        self.save_list(&copy)?;
        let (id, folder, slot) = (copy.id.clone(), copy.folder.clone(), copy.slot);
        self.copies.insert(id.clone(), copy);
        self.set_now(&folder, slot, &id)?;
        Ok(id)
    }

    /// Later than every other, also when the PC's clock was set back.
    fn new_id(&self) -> String {
        let time = chrono::Utc::now().timestamp_millis();
        let last = self.copies.keys().next_back();
        let last: i64 = last.and_then(|id| id.parse().ok()).unwrap_or(0);
        format!("{:014}", time.max(last + 1))
    }

    /// Reads a stored file and makes sure that it is what it was.
    pub fn load(&self, wanted: &str) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let packed = fs::read(self.file(wanted)).context(|| "A stored file cannot be read")?;
        let is_read = ZlibDecoder::new(&packed[..]).read_to_end(&mut bytes);
        if is_read.is_err() || hash(&bytes) != wanted {
            return Err("A stored file is damaged".into());
        }
        Ok(bytes)
    }

    /// Reads and checks all files of a copy.
    pub fn read(&self, id: &str) -> Result<Files> {
        let copy = self.get(id).ok_or(GONE)?;
        copy.files
            .iter()
            .map(|(name, hash)| {
                let bytes = self.load(hash);
                let bytes = bytes.map_err(|e| format!("This copy cannot be used. {e}: {name}"))?;
                Ok((name.clone(), bytes))
            })
            .collect()
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        let mut copy = self.get(id).ok_or(GONE)?.clone();
        copy.name = name.trim().chars().take(100).collect();
        self.save_list(&copy)?;
        self.copies.insert(copy.id.clone(), copy);
        Ok(())
    }

    /// Notes that the player goes back from this copy to another one.
    pub fn mark_left(&mut self, id: &str, at: i64) -> Result<()> {
        let mut copy = self.get(id).ok_or(GONE)?.clone();
        copy.left_at = Some(at);
        self.save_list(&copy)?;
        self.copies.insert(copy.id.clone(), copy);
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> Result<()> {
        let files = self.forget(id)?;
        self.delete_unused(files);
        Ok(())
    }

    /// Removes the list of a copy. Returns the files that it needed.
    fn forget(&mut self, id: &str) -> Result<Vec<String>> {
        let copy = self.get(id).ok_or(GONE)?.clone();
        let followers: Vec<StoredCopy> = self
            .copies()
            .filter(|c| c.previous.as_deref() == Some(id))
            .cloned()
            .collect();
        for mut follower in followers {
            follower.previous.clone_from(&copy.previous);
            self.save_list(&follower)?;
            self.copies.insert(follower.id.clone(), follower);
        }
        fs::remove_file(self.list(id)).context(|| "The copy cannot be deleted")?;
        self.copies.remove(id);
        Ok(copy.files.into_values().collect())
    }

    /// The stored files that any copy needs.
    fn needed(&self) -> HashSet<&str> {
        let lists = self.copies().map(|c| c.files.values());
        lists.flatten().map(String::as_str).collect()
    }

    /// Deletes those of some stored files that no copy needs any more.
    fn delete_unused(&mut self, mut files: Vec<String>) {
        if self.is_incomplete {
            return;
        }
        let needed = self.needed();
        files.retain(|hash| !needed.contains(&**hash));
        for hash in files {
            let _ = fs::remove_file(self.file(&hash));
            self.sizes.remove(&hash);
            self.checked.remove(&hash);
        }
    }

    /// Looks for stored files that no copy needs, and deletes them.
    pub fn collect(&self) {
        if self.is_incomplete {
            return;
        }
        let needed = self.needed();
        for path in crate::archive::walk(&self.root.join("files")).unwrap_or_default() {
            let name = path.file_name().map(|n| n.to_string_lossy());
            if name.is_some_and(|name| !needed.contains(&*name)) {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// Deletes copies that are no longer worth their space. `limit` is in bytes. Those `in_use` stay.
    pub fn tidy(&mut self, limit: u64, in_use: &[String]) {
        if self.is_incomplete {
            return;
        }
        let ranked = self.rank(in_use);
        let mut surplus: Vec<String> = Vec::new();
        let mut spare: Vec<(Worth, String)> = Vec::new();
        for (id, worth) in ranked {
            match worth {
                None => surplus.push(id),
                Some(Worth::Always) => {}
                Some(worth) => spare.push((worth, id)),
            }
        }
        // The least useful first, and the oldest of those.
        spare.sort();
        let mut users: HashMap<&str, usize> = HashMap::new();
        let mut total = 0;
        for hash in self.copies.values().flat_map(|c| c.files.values()) {
            *users.entry(hash).or_default() += 1;
            if users[&**hash] == 1 {
                // Asking the disk for thousands of sizes each time would take too long.
                let size = self.sizes.get(hash).copied().unwrap_or_else(|| {
                    let meta = stored_file(&self.root, hash).metadata();
                    meta.map_or(0, |m| m.len())
                });
                self.sizes.insert(hash.clone(), size);
                total += size;
            }
        }
        let sizes = &self.sizes;
        let mut give_up = |id: &str| {
            let mut freed = 0;
            for hash in self.copies[id].files.values() {
                let left = users.entry(hash).or_default();
                *left = left.saturating_sub(1);
                if *left == 0 {
                    freed += sizes[hash];
                }
            }
            freed
        };
        for id in &surplus {
            total = total.saturating_sub(give_up(id));
        }
        for (_, id) in spare {
            if total <= limit {
                break;
            }
            total = total.saturating_sub(give_up(&id));
            surplus.push(id);
        }
        let mut files = Vec::new();
        for id in surplus {
            // One that cannot be removed is tried again the next time.
            files.extend(self.forget(&id).unwrap_or_default());
        }
        if !files.is_empty() {
            self.delete_unused(files);
        }
    }

    /// Says for every copy what it is worth, or `None` if it can go.
    fn rank(&self, in_use: &[String]) -> Vec<(String, Option<Worth>)> {
        let mut careers: HashMap<_, Vec<&StoredCopy>> = HashMap::new();
        for copy in self.copies().rev() {
            let career = copy.info.as_ref().map(|i| i.save_id);
            let key = (&copy.folder, copy.slot, career);
            careers.entry(key).or_default().push(copy);
        }
        let now: HashSet<&String> = self.now.values().collect();
        let mut ranked = Vec::new();
        // Newest first in each.
        for copies in careers.into_values() {
            let mut always: HashSet<&str> = before_mod_changes(&copies);
            for reason in [SaveReason::BeforeGoingBack, SaveReason::Mixed] {
                always.extend(copies.iter().find(|c| c.reason == reason).map(|c| &*c.id));
            }
            // What the slot held before going back had mostly been copied already, for another reason.
            let left = copies.iter().filter(|c| c.left_at.is_some());
            always.extend(left.max_by_key(|c| c.left_at).map(|c| &*c.id));
            let mut day = None;
            let mut day_number = 0;
            let mut step = None;
            for (at, copy) in copies.iter().enumerate() {
                let own_day = day_of(copy.made_at);
                let is_last_of_day = day != Some(own_day);
                if is_last_of_day {
                    day_number += usize::from(day.is_some());
                    day = Some(own_day);
                }
                let own_step = copy.made_at.div_euclid(STEP);
                let is_last_of_step = is_last_of_day || step != Some(own_step);
                step = Some(own_step);
                let is_protected = !copy.name.is_empty()
                    || always.contains(&*copy.id)
                    || now.contains(&copy.id)
                    || in_use.contains(&copy.id);
                let worth = if at < NEWEST_ALWAYS || is_protected {
                    Some(Worth::Always)
                } else if at < NEWEST {
                    Some(Worth::Recent)
                } else if is_last_of_day && day_number < DETAILED_DAYS + DAILY_DAYS {
                    Some(Worth::Daily)
                } else if is_last_of_step && day_number < DETAILED_DAYS {
                    Some(Worth::Detail)
                } else {
                    None
                };
                ranked.push((copy.id.clone(), worth));
            }
        }
        ranked
    }
}

const GONE: &str = "This copy no longer exists.";

/// What a copy is worth when space runs out, the least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Worth {
    /// One of several in a day.
    Detail,
    Daily,
    Recent,
    Always,
}

/// The last copy before each of the latest changes of mods. `copies` has the newest first.
fn before_mod_changes<'a>(copies: &[&'a StoredCopy]) -> HashSet<&'a str> {
    let known: Vec<_> = copies.iter().filter(|c| c.mods.is_some()).collect();
    known
        .windows(2)
        .filter(|pair| pair[0].mods != pair[1].mods)
        .take(MOD_CHANGES)
        .map(|pair| &*pair[1].id)
        .collect()
}

/// Waiting for the disk hundreds of times would take tests minutes.
fn write_safely(path: &Path, bytes: &[u8]) -> Result<()> {
    if cfg!(test) {
        return fs::write(path, bytes).context(|| "Cannot write");
    }
    write_atomic(path, bytes)
}

fn pack(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder
        .write_all(bytes)
        .and_then(|()| encoder.finish())
        .context(|| "Cannot compress a save")
}

#[cfg(test)]
#[path = "save_store_tests.rs"]
mod tests;
