//! Finds SnowRunner on this computer and knows the layout of its folders.

use crate::error::Result;
use crate::model::{DetectedGame, GameUpdate, Settings, StoreId};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const STEAM_APP_ID: &str = "1465360";
pub const PROCESS_NAME: &str = "SnowRunner.exe";

/// The Steam build keeps its data at the top; older and Epic builds use a language folder.
const LAYOUTS: [&str; 2] = ["", "en_us"];

pub struct GameFolders {
    pub paks: PathBuf,
    /// Folder of `SnowRunner.exe`.
    pub bin: PathBuf,
}

impl GameFolders {
    pub fn exe(&self) -> PathBuf {
        self.bin.join(PROCESS_NAME)
    }
}

/// Checks a folder on disk, not by its name.
pub fn folders(install_path: &str) -> Result<GameFolders> {
    if install_path.trim().is_empty() {
        return Err("Choose the folder SnowRunner is installed in.".into());
    }
    let install = Path::new(install_path);
    if !install.is_dir() {
        return Err(format!("The folder {install_path} does not exist."));
    }
    let find = |tail: &str, file: &str| {
        LAYOUTS
            .iter()
            // Collecting the parts gives every separator the same direction.
            .map(|l| install.join(l).join(tail).components().collect::<PathBuf>())
            .find(|p| p.join(file).is_file())
    };
    let paks = find("preload/paks/client", "initial.pak").ok_or_else(|| {
        format!(
            "{install_path} does not contain the SnowRunner game files (initial.pak is missing)."
        )
    })?;
    let bin = find("Sources/Bin", PROCESS_NAME)
        .ok_or_else(|| format!("{install_path} does not contain {PROCESS_NAME}."))?;
    Ok(GameFolders { paks, bin })
}

/// Library folders listed in Steam's `libraryfolders.vdf`.
fn parse_library_folders(vdf: &str) -> Vec<PathBuf> {
    let path = Regex::new(r#"(?m)^\s*"path"\s+"([^"]+)""#).expect("valid pattern");
    path.captures_iter(vdf)
        .map(|c| PathBuf::from(c[1].replace("\\\\", "\\")))
        .collect()
}

fn newest(files: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    files.filter(|f| f.is_file()).max_by_key(|f| {
        f.metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    })
}

fn subfolders(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
}

/// The most recently used Steam account's settings file.
fn steam_profile_config(steam: &Path) -> Option<PathBuf> {
    newest(subfolders(&steam.join("userdata")).map(|user| {
        user.join(STEAM_APP_ID)
            .join("remote")
            .join("user_profile.cfg")
    }))
}

fn epic_profile_config(documents: &Path) -> Option<PathBuf> {
    newest(
        subfolders(&my_games(documents).join("base/storage")).map(|s| s.join("user_profile.dat")),
    )
}

/// The one folder the game loads mod paks from, whichever store it came from.
fn game_mods_path(documents: &Path) -> PathBuf {
    my_games(documents).join("base/Mods")
}

/// Where the game writes its own logs.
pub fn logs_path(documents: &Path) -> PathBuf {
    my_games(documents).join("base").join("logs")
}

/// The game never looks in any other folder, so mods packed as `.pak` would silently do nothing.
pub fn mods_path_problem(mods_path: &str, documents: &Path) -> String {
    let own = game_mods_path(documents);
    // Whether the chosen folder has a `.modio` says nothing: SnowMan makes one during a session.
    let resolve = |folder: &Path| fs::canonicalize(folder).unwrap_or_else(|_| folder.into());
    let is_own = resolve(Path::new(mods_path)) == resolve(&own);
    if mods_path.is_empty() || is_own || !own.join(".modio").is_dir() {
        return String::new();
    }
    format!(
        "SnowRunner does not use this folder, so mods packed as .pak files would not load. Its own folder is {}.",
        text(Some(own))
    )
}

fn my_games(documents: &Path) -> PathBuf {
    documents.join("My Games").join("SnowRunner")
}

pub struct EpicApp {
    pub install_path: PathBuf,
    pub launch_url: String,
}

fn parse_epic_manifest(text: &str) -> Option<EpicApp> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let field = |name: &str| json[name].as_str().map(str::to_string);
    if !field("DisplayName")?
        .to_lowercase()
        .starts_with("snowrunner")
    {
        return None;
    }
    let (namespace, item, app) = (
        field("CatalogNamespace")?,
        field("CatalogItemId")?,
        field("AppName")?,
    );
    let plain = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric());
    if ![&namespace, &item, &app].iter().all(|s| plain(s)) {
        return None;
    }
    Some(EpicApp {
        install_path: PathBuf::from(field("InstallLocation")?),
        launch_url: format!(
            "com.epicgames.launcher://apps/{namespace}%3A{item}%3A{app}?action=launch&silent=true"
        ),
    })
}

pub fn epic_apps() -> Vec<EpicApp> {
    let data = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
    let manifests = Path::new(&data).join("Epic/EpicGamesLauncher/Data/Manifests");
    subfolders(&manifests)
        .filter(|p| p.extension().is_some_and(|e| e == "item"))
        .filter_map(|p| parse_epic_manifest(&fs::read_to_string(p).ok()?))
        .collect()
}

#[cfg(windows)]
fn steam_folder() -> Option<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let read = |root, key: &str, value: &str| -> Option<PathBuf> {
        let text: String = RegKey::predef(root)
            .open_subkey(key)
            .ok()?
            .get_value(value)
            .ok()?;
        Some(PathBuf::from(text)).filter(|p| p.is_dir())
    };
    read(HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamPath").or_else(|| {
        read(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Valve\\Steam",
            "InstallPath",
        )
    })
}

#[cfg(not(windows))]
fn steam_folder() -> Option<PathBuf> {
    None
}

fn text(path: Option<PathBuf>) -> String {
    // The registry mixes both kinds of slash.
    path.map_or(String::new(), |p| p.to_string_lossy().replace('/', "\\"))
}

pub fn detect(documents: &Path) -> Vec<DetectedGame> {
    let mut found = Vec::new();
    let mods_path = text(Some(game_mods_path(documents)));
    if let Some(steam) = steam_folder() {
        let vdf =
            fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        let mut libraries = parse_library_folders(&vdf);
        libraries.push(steam.clone());
        for library in libraries {
            let install = library.join("steamapps/common/SnowRunner");
            let game = DetectedGame {
                store: StoreId::Steam,
                install_path: text(Some(install.clone())),
                mods_path: mods_path.clone(),
                profile_config_path: text(steam_profile_config(&steam)),
            };
            if folders(&game.install_path).is_ok() && !found.contains(&game) {
                found.push(game);
            }
        }
    }
    for app in epic_apps() {
        let install_path = text(Some(app.install_path));
        if folders(&install_path).is_ok() {
            found.push(DetectedGame {
                store: StoreId::Epic,
                install_path,
                mods_path: mods_path.clone(),
                profile_config_path: text(epic_profile_config(documents)),
            });
        }
    }
    found
}

/// The address that starts the game through its store, if there is one.
pub fn launch_url(settings: &Settings) -> Option<String> {
    match settings.store {
        StoreId::Steam => Some(format!("steam://rungameid/{STEAM_APP_ID}")),
        StoreId::Epic => {
            let install = Path::new(&settings.install_path);
            let mut apps = epic_apps();
            let at = apps
                .iter()
                .position(|a| a.install_path == install)
                .unwrap_or(0);
            (!apps.is_empty()).then(|| apps.swap_remove(at).launch_url)
        }
        StoreId::Other => None,
    }
}

/// Reads Steam's `StateFlags`. Steam saves them with every change of an update.
fn parse_steam_state(manifest: &str) -> GameUpdate {
    const REQUIRED: u32 = 1 << 1;
    const FILES_MISSING: u32 = 1 << 5;
    const FILES_CORRUPT: u32 = 1 << 7;
    const RUNNING: u32 = 1 << 8;
    const PAUSED: u32 = 1 << 9;
    const STARTED: u32 = 1 << 10;
    let pattern = Regex::new(r#""StateFlags"\s+"(\d+)""#).expect("valid pattern");
    let flags: u32 = pattern
        .captures(manifest)
        .and_then(|c| c[1].parse().ok())
        .unwrap_or(0);
    let has = |flag: u32| flags & flag != 0;
    if has(RUNNING) || (has(STARTED) && !has(PAUSED)) {
        GameUpdate::Running
    } else if has(REQUIRED | FILES_MISSING | FILES_CORRUPT | PAUSED) {
        GameUpdate::Waiting
    } else {
        GameUpdate::None
    }
}

/// What Steam is about to do to the game's files. Epic does not tell.
pub fn update_state(settings: &Settings) -> GameUpdate {
    if settings.store != StoreId::Steam {
        return GameUpdate::None;
    }
    // …/steamapps/common/SnowRunner
    Path::new(&settings.install_path)
        .ancestors()
        .nth(2)
        .map(|steamapps| steamapps.join(format!("appmanifest_{STEAM_APP_ID}.acf")))
        .and_then(|path| fs::read_to_string(path).ok())
        .map_or(GameUpdate::None, |manifest| parse_steam_state(&manifest))
}

pub fn is_running() -> bool {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    system
        .processes()
        .values()
        .any(|p| p.name().eq_ignore_ascii_case(PROCESS_NAME))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn accepts_both_folder_layouts_and_nothing_else() {
        for layout in LAYOUTS {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join(layout);
            fs::create_dir_all(root.join("preload/paks/client")).unwrap();
            fs::create_dir_all(root.join("Sources/Bin")).unwrap();
            let path = dir.path().to_str().unwrap();
            assert!(folders(path).err().unwrap().contains("initial.pak"));
            fs::write(root.join("preload/paks/client/initial.pak"), "").unwrap();
            assert!(folders(path).err().unwrap().contains(PROCESS_NAME));
            fs::write(root.join("Sources/Bin/SnowRunner.exe"), "").unwrap();
            assert_eq!(
                folders(path).unwrap().exe(),
                root.join("Sources/Bin/SnowRunner.exe")
            );
        }
        assert!(folders("").is_err());
        assert!(folders("Z:\\nowhere\\snowrunner").is_err());
    }

    #[test]
    fn reads_every_steam_library() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(
            parse_library_folders(vdf),
            [
                PathBuf::from("C:\\Program Files (x86)\\Steam"),
                PathBuf::from("D:\\SteamLibrary")
            ]
        );
    }

    #[test]
    fn knows_when_steam_updates_the_game() {
        let state = |flags: u32| {
            parse_steam_state(&format!(
                "\"AppState\"\n{{\n\t\"StateFlags\"\t\t\"{flags}\"\n}}"
            ))
        };
        // Seen in real manifests: installed, waiting, waiting and paused, half done and paused.
        assert_eq!(state(4), GameUpdate::None);
        assert_eq!(state(6), GameUpdate::Waiting);
        assert_eq!(state(518), GameUpdate::Waiting);
        assert_eq!(state(1542), GameUpdate::Waiting);
        assert_eq!(state(1026), GameUpdate::Running);
        assert_eq!(state(1030), GameUpdate::Running);
        // The game is running, which is no update.
        assert_eq!(state(68), GameUpdate::None);
        assert_eq!(parse_steam_state(""), GameUpdate::None);
    }

    #[test]
    fn points_out_a_mods_folder_that_the_game_does_not_use() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("elsewhere");
        let problem = |path: &Path| mods_path_problem(&path.to_string_lossy(), dir.path());
        assert_eq!(problem(&other), "", "the game has not made its own yet");
        let own = game_mods_path(dir.path());
        fs::create_dir_all(own.join(".modio")).unwrap();
        assert!(problem(&other).contains("base\\Mods"));
        fs::create_dir_all(other.join(".modio").join("mods")).unwrap();
        assert!(!problem(&other).is_empty(), "SnowMan itself makes this");
        assert_eq!(problem(&own), "");
        let spelled_differently = PathBuf::from(own.to_string_lossy().to_uppercase());
        assert_eq!(problem(&spelled_differently), "");
    }

    #[test]
    fn reads_an_epic_manifest() {
        let text = r#"{"DisplayName":"SnowRunner","InstallLocation":"E:\\Epic\\SnowRunner","CatalogNamespace":"abc1","CatalogItemId":"def2","AppName":"Ghi3"}"#;
        let app = parse_epic_manifest(text).unwrap();
        assert_eq!(app.install_path, PathBuf::from("E:\\Epic\\SnowRunner"));
        assert!(app.launch_url.contains("apps/abc1%3Adef2%3AGhi3?"));
        assert!(parse_epic_manifest(&text.replace("abc1", "a&b")).is_none());
        assert!(parse_epic_manifest(&text.replace("SnowRunner\"", "Fortnite\"")).is_none());
    }
}
