//! Knows the game's save folder: which file belongs to which slot, whether a save is whole, and what it is
//! about. Only reads.

use crate::error::{Context, Result};
use crate::game;
use crate::model::SaveDifficulty;
use crate::pak::Pak;
use flate2::read::ZlibDecoder;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

/// Contents of the files of one slot, by name.
pub type Files = BTreeMap<String, Vec<u8>>;
/// Size and date of the files of one slot. Cheap to ask for, and enough to see a change.
pub type Stamps = BTreeMap<String, (u64, Option<SystemTime>)>;
/// Name of a map by its code, both without `level_`.
pub type MapNames = HashMap<String, String>;

/// No real one comes near this.
const MAX_MAP_FILE: u64 = 1 << 28;

/// What a player recognises a save by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveInfo {
    /// Each new career gets another one.
    pub save_id: i64,
    /// Code of the map, such as `level_us_01_01`.
    pub level: String,
    pub rank: i64,
    pub money: i64,
    /// Metres, in all regions together.
    pub distance: i64,
    pub difficulty: SaveDifficulty,
    /// Unix seconds, if the save tells.
    pub saved_at: Option<i64>,
}

/// The slot that a file belongs to, counted from 1 as the game shows them. The files of the first have no
/// number. `None` for files of all slots, and for copies that somebody made by hand.
pub fn slot_of(name: &str) -> Option<u8> {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:CompleteSave(?<save>[1-9]?)|(?:(?<map>[1-9])_)?(?:[a-z]+_)+level_[^\s.]+)\.(?:cfg|dat)$",
        )
        .expect("valid pattern")
    });
    let found = PATTERN.captures(name)?;
    let number = found.name("save").or_else(|| found.name("map"));
    let number = number.map_or("", |n| n.as_str());
    Some(number.parse().unwrap_or(0) + 1)
}

pub fn is_map_file(name: &str) -> bool {
    slot_of(name).is_some() && !name.to_lowercase().starts_with("completesave")
}

/// What the game calls the save of a slot, without the ending.
fn save_name(slot: u8) -> String {
    match slot {
        1 => "CompleteSave".into(),
        n => format!("CompleteSave{}", n - 1),
    }
}

/// The name of the `CompleteSave` that a map file belongs to.
pub fn save_of_map(map_file: &str) -> Option<String> {
    let slot = slot_of(map_file)?;
    let (_, ending) = map_file.rsplit_once('.')?;
    Some(format!("{}.{ending}", save_name(slot)))
}

/// Names the account that a save folder belongs to, wherever its store is installed.
pub fn folder_id(saves: &Path) -> String {
    let path = game::text(Some(saves.into())).to_lowercase();
    let parts: Vec<&str> = path.trim_end_matches('\\').split('\\').collect();
    let is_plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric());
    match parts[..] {
        // Steam: …/userdata/<id>/1465360/remote
        [.., account, game::STEAM_APP_ID, "remote"] if is_plain(account) => {
            format!("steam-{account}")
        }
        // Epic: …/base/storage/<id>
        [.., "storage", account] if is_plain(account) => format!("epic-{account}"),
        _ => format!("other-{:08x}", crc32fast::hash(path.as_bytes())),
    }
}

/// The files of every slot that has any.
pub fn look(saves: &Path) -> Result<BTreeMap<u8, Stamps>> {
    let mut slots: BTreeMap<u8, Stamps> = BTreeMap::new();
    for entry in fs::read_dir(saves).context(|| "The save folder cannot be opened")? {
        let entry = entry.context(|| "The save folder cannot be read")?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(slot) = slot_of(&name) else {
            continue;
        };
        // Not `entry.metadata()`: Windows updates what the folder says about an open file only later.
        let Ok(meta) = fs::metadata(entry.path()) else {
            continue;
        };
        if meta.is_file() {
            let stamp = (meta.len(), meta.modified().ok());
            slots.entry(slot).or_default().insert(name, stamp);
        }
    }
    Ok(slots)
}

/// Reads the files of a slot. It is empty if there are none.
pub fn read_slot(saves: &Path, slot: u8) -> Result<Files> {
    let names = look(saves)?.remove(&slot).unwrap_or_default();
    names
        .into_keys()
        .map(|name| {
            let bytes = fs::read(saves.join(&name)).context(|| format!("{name} cannot be read"))?;
            Ok((name, bytes))
        })
        .collect()
}

pub fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// What the `CompleteSave` of a slot says. `None` if the slot is not in use.
pub fn read_info(slot: u8, files: &Files) -> Result<Option<SaveInfo>> {
    let Some((name, bytes)) = files.iter().find(|(name, _)| !is_map_file(name)) else {
        return Ok(None);
    };
    // The game ends the file with a zero.
    let end = bytes.iter().rposition(|b| *b != 0).map_or(0, |at| at + 1);
    let json: Value = serde_json::from_slice(&bytes[..end])
        .map_err(|_| format!("{name} is damaged or not completely written"))?;
    let save = json[&save_name(slot)]["SslValue"]
        .as_object()
        .ok_or_else(|| format!("{name} does not hold the save of slot {slot}"))?;
    let field = |name: &str| save.get(name).unwrap_or(&Value::Null);
    let player = field("persistentProfileData");
    if !player.is_object() {
        return Ok(None);
    }
    let distance = player["distance"].as_object();
    Ok(Some(SaveInfo {
        save_id: field("saveId").as_i64().unwrap_or(0),
        level: field("lastLoadedLevel").as_str().unwrap_or("").into(),
        rank: player["rank"].as_i64().unwrap_or(0),
        money: player["money"].as_i64().unwrap_or(0),
        distance: distance.map_or(0, |regions| {
            let metres = |v: &Value| v.as_f64().unwrap_or(0.0) as i64;
            regions.values().map(metres).sum()
        }),
        difficulty: match field("gameDifficultyMode").as_i64() {
            Some(2) => SaveDifficulty::NewGamePlus,
            Some(1) => SaveDifficulty::Hard,
            _ if field("isHardMode").as_bool() == Some(true) => SaveDifficulty::Hard,
            _ => SaveDifficulty::Normal,
        },
        saved_at: parse_save_time(field("saveTime"), standard_offset()),
    }))
}

/// The game takes the clock of the PC, without daylight saving, for UTC.
fn parse_save_time(value: &Value, offset: i64) -> Option<i64> {
    let hex = value["timestamp"].as_str()?.strip_prefix("0x")?;
    let time = i64::from_str_radix(hex, 16).ok()?;
    (time > 0).then_some(time / 1000 - offset)
}

/// Seconds that this PC's clock is ahead of UTC when there is no daylight saving.
fn standard_offset() -> i64 {
    use chrono::{Datelike, Local, Offset, TimeZone};
    let year = Local::now().year();
    [1, 7]
        .into_iter()
        .filter_map(|month| Local.with_ymd_and_hms(year, month, 1, 12, 0, 0).earliest())
        .map(|time| i64::from(time.offset().fix().local_minus_utc()))
        .min()
        .unwrap_or(0)
}

/// Whether a map file has all its contents. It starts with their length. Files of other kinds always pass.
pub fn check_map_file(name: &str, bytes: &[u8]) -> Result<()> {
    let kind = name.trim_start_matches(|c: char| c.is_ascii_digit() || c == '_');
    if !["fog_", "sts_"].iter().any(|k| kind.starts_with(k)) {
        return Ok(());
    }
    let is_whole = || {
        let (length, packed) = bytes.split_first_chunk::<4>()?;
        let length = u64::from(u32::from_le_bytes(*length));
        let mut unpacked = ZlibDecoder::new(packed).take(MAX_MAP_FILE);
        let size = std::io::copy(&mut unpacked, &mut std::io::sink()).ok()?;
        (size == length).then_some(())
    };
    is_whole().ok_or_else(|| format!("{name} is damaged or not completely written"))
}

/// Whether somebody has played with another account of the same store since.
pub fn is_another_account_newer(saves: &Path) -> bool {
    let own_id = folder_id(saves);
    let is_steam = own_id.starts_with("steam-");
    let accounts = saves.ancestors().nth(if is_steam { 3 } else { 1 });
    let Some(accounts) = accounts.filter(|_| !own_id.starts_with("other-")) else {
        return false;
    };
    let newest = |folder: &Path| {
        let slots = look(folder).ok()?;
        let files = slots.into_values().flatten();
        files.filter_map(|(_, (_, modified))| modified).max()
    };
    let own = newest(saves);
    let others = fs::read_dir(accounts).into_iter().flatten().flatten();
    others
        .map(|entry| -> PathBuf {
            if is_steam {
                entry.path().join(game::STEAM_APP_ID).join("remote")
            } else {
                entry.path()
            }
        })
        .filter(|folder| folder_id(folder) != own_id)
        .any(|folder| newest(&folder) > own)
}

/// The names of the game's maps, in English as everything in SnowMan.
pub fn read_map_names(paks: &Path) -> Result<MapNames> {
    let pak = Pak::open(&paks.join("initial.pak"))?;
    let at = pak.lookup().get("[strings]/strings_english.str").copied();
    let at = at.ok_or("The game's list of names is missing.")?;
    Ok(parse_map_names(&pak.read(&pak.entries[at])?))
}

fn parse_map_names(bytes: &[u8]) -> MapNames {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?im)^(?:level_)?([a-z]{2}_\d\d_\d\d(?:_new|_crop)?)_name\s+"(.*)"\s*$"#)
            .expect("valid pattern")
    });
    let units: Vec<u16> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    // The file starts with a mark that tells the order of the bytes.
    let text = String::from_utf16_lossy(&units);
    LINE.captures_iter(text.trim_start_matches('\u{feff}'))
        .map(|line| (line[1].to_lowercase(), line[2].replace("\\\"", "\"")))
        .collect()
}

/// What to call a map. One without a name, such as that of a mod, is called by its code.
pub fn map_name(names: &MapNames, level: &str) -> String {
    let level = level.to_lowercase();
    let code = level.strip_prefix("level_").unwrap_or(&level);
    // Maps that were made anew have the old name in some versions of the game.
    let plain = code.trim_end_matches("_new").trim_end_matches("_crop");
    let name = names.get(code).or_else(|| names.get(plain));
    name.cloned().unwrap_or_else(|| code.into())
}

#[cfg(test)]
#[path = "save_folder_tests.rs"]
pub mod tests;
