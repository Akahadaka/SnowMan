//! Finds SnowRunner on this computer and knows the layout of its folders.

use crate::error::Result;
use crate::model::{DetectedGame, GameUpdate, LaunchMode, Settings, StoreId};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const STEAM_APP_ID: &str = "1465360";
pub const PROCESS_NAME: &str = "SnowRunner.exe";

/// The Steam build keeps its data at the top; older and Epic builds use a language folder.
const LAYOUTS: [&str; 2] = ["", "en_us"];

type Detect = dyn Fn(&Path) -> Vec<DetectedGame> + Send + Sync;
type Running = dyn Fn() -> Vec<Option<PathBuf>> + Send + Sync;
type Age = dyn Fn(&Path) -> Option<Duration> + Send + Sync;
type FreeSpace = dyn Fn(&Path) -> Option<u64> + Send + Sync;

/// What SnowMan asks the computer. Tests answer for it.
pub struct Computer {
    /// The installed games, for the given documents folder.
    pub detect: Box<Detect>,
    /// Path of every SnowRunner that runs; `None` if Windows does not tell.
    pub running: Box<Running>,
    /// How long the game with this program has been running; `None` if Windows does not tell.
    pub age: Box<Age>,
    /// Bytes that SnowMan can still write to the drive of a folder; `None` if Windows does not tell.
    pub free_space: Box<FreeSpace>,
}

impl Default for Computer {
    fn default() -> Self {
        Self {
            detect: Box::new(detect),
            running: Box::new(running_games),
            age: Box::new(age_of_game),
            free_space: Box::new(free_space),
        }
    }
}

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

pub fn epic_profile_config(documents: &Path) -> Option<PathBuf> {
    newest(
        subfolders(&my_games(documents).join("base/storage")).map(|s| s.join("user_profile.dat")),
    )
}

/// The one folder the game loads mod paks from, whichever store it came from.
pub fn game_mods_path(documents: &Path) -> PathBuf {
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
    let is_own = resolve(Path::new(mods_path)) == resolve(&own);
    if mods_path.is_empty() || is_own || !own.join(".modio").is_dir() {
        return String::new();
    }
    format!(
        "SnowRunner does not use this folder, so mods packed as .pak files would not load. Its own folder is {}.",
        text(Some(own))
    )
}

/// The same path for a folder, however it is spelled. For one that does not exist, links are unknown.
pub fn resolve(folder: &Path) -> PathBuf {
    fs::canonicalize(folder).unwrap_or_else(|_| {
        let text = folder.to_string_lossy().replace('/', "\\").to_lowercase();
        text.trim_end_matches('\\').into()
    })
}

pub fn is_same_folder(one: &str, other: &str) -> bool {
    resolve(Path::new(one)) == resolve(Path::new(other))
}

/// Whether two folders hold the same copy of the game: `folders` accepts the one that a store knows as
/// well as the language folder inside it.
pub fn is_same_game(one: &str, other: &str) -> bool {
    let program = |path: &str| folders(path).ok().map(|f| resolve(&f.exe()));
    is_same_folder(one, other) || program(one).is_some_and(|p| Some(p) == program(other))
}

fn my_games(documents: &Path) -> PathBuf {
    documents.join("My Games").join("SnowRunner")
}

pub struct EpicApp {
    name: String,
    pub install_path: PathBuf,
    pub launch_url: String,
}

/// `None` for other programs, and for an id with anything but letters and digits: it goes into an
/// address that gets opened.
fn epic_app(name: &str, folder: String, [namespace, item, app]: [&str; 3]) -> Option<EpicApp> {
    let is_plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric());
    if !name.to_lowercase().starts_with("snowrunner")
        || ![namespace, item, app].into_iter().all(is_plain)
    {
        return None;
    }
    Some(EpicApp {
        name: name.into(),
        install_path: PathBuf::from(folder),
        launch_url: format!(
            "com.epicgames.launcher://apps/{namespace}%3A{item}%3A{app}?action=launch&silent=true"
        ),
    })
}

/// Reads an `.item` file of Epic's old launcher.
fn parse_epic_manifest(text: &str) -> Option<EpicApp> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let field = |name: &str| json[name].as_str();
    // An add-on is installed into the game's folder, but its address does not start the game.
    let main = field("MainGameAppName").unwrap_or_default();
    if !main.is_empty() && Some(main) != field("AppName") {
        return None;
    }
    epic_app(
        field("DisplayName")?,
        field("InstallLocation")?.to_string(),
        [
            field("CatalogNamespace")?,
            field("CatalogItemId")?,
            field("AppName")?,
        ],
    )
}

/// Reads the entry of an installed program. Only Epic's new launcher writes an `EpicAppId`.
fn parse_epic_entry(value: impl Fn(&str) -> Option<String>) -> Option<EpicApp> {
    let id = value("EpicAppId")?;
    let parts: Vec<&str> = id.split(':').collect();
    epic_app(
        &value("DisplayName")?,
        value("InstallLocation")?,
        parts.try_into().ok()?,
    )
}

/// The games that Epic's new launcher lists among the installed programs of Windows.
#[cfg(windows)]
fn epic_entries() -> Vec<EpicApp> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    const PROGRAMS: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .filter_map(|root| RegKey::predef(root).open_subkey(PROGRAMS).ok())
        .flat_map(|programs| {
            programs
                .enum_keys()
                .flatten()
                .filter_map(|name| {
                    let program = programs.open_subkey(name).ok()?;
                    parse_epic_entry(|value| program.get_value(value).ok())
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(not(windows))]
fn epic_entries() -> Vec<EpicApp> {
    Vec::new()
}

/// Keeps one app of each folder: the one with the shortest name, as add-ons add theirs to the
/// game's. Of two with the same name, the first.
fn unique_apps(apps: impl IntoIterator<Item = EpicApp>) -> Vec<EpicApp> {
    let mut apps: Vec<EpicApp> = apps.into_iter().collect();
    apps.sort_by_key(|app| app.name.len());
    let mut unique: Vec<EpicApp> = Vec::new();
    for app in apps {
        let folder = resolve(&app.install_path);
        if !unique.iter().any(|u| resolve(&u.install_path) == folder) {
            unique.push(app);
        }
    }
    unique
}

/// The games that Epic's new and old launcher know. A player can have used both.
pub fn epic_apps() -> Vec<EpicApp> {
    let data = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
    let manifests = Path::new(&data).join("Epic/EpicGamesLauncher/Data/Manifests");
    let from_old_launcher = subfolders(&manifests)
        .filter(|p| p.extension().is_some_and(|e| e == "item"))
        .filter_map(|p| parse_epic_manifest(&fs::read_to_string(p).ok()?));
    unique_apps(epic_entries().into_iter().chain(from_old_launcher))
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

pub fn text(path: Option<PathBuf>) -> String {
    // The registry mixes both kinds of slash.
    path.map_or(String::new(), |p| p.to_string_lossy().replace('/', "\\"))
}

pub fn detect(documents: &Path) -> Vec<DetectedGame> {
    let steam = steam_folder().map_or(Vec::new(), |steam| steam_games(&steam, documents));
    unique_games(steam.into_iter().chain(epic_games(epic_apps(), documents)))
}

/// Where the game would be in every library, and whether Steam manages it there. Without its manifest,
/// Steam does not know a copy and cannot start it.
fn steam_copies(steam: &Path) -> Vec<(PathBuf, bool)> {
    let vdf = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    let mut libraries = parse_library_folders(&vdf);
    libraries.push(steam.into());
    libraries
        .into_iter()
        .map(|library| {
            let steamapps = library.join("steamapps");
            let is_managed = steamapps.join(steam_manifest()).is_file();
            (steamapps.join("common/SnowRunner"), is_managed)
        })
        .collect()
}

/// The folders of the game that Steam can start.
fn managed_by_steam(steam: &Path) -> Vec<PathBuf> {
    let copies = steam_copies(steam).into_iter();
    copies
        .filter(|(_, is_managed)| *is_managed)
        .map(|(folder, _)| folder)
        .collect()
}

fn steam_manifest() -> String {
    format!("appmanifest_{STEAM_APP_ID}.acf")
}

fn steam_games(steam: &Path, documents: &Path) -> Vec<DetectedGame> {
    steam_copies(steam)
        .into_iter()
        .map(|(folder, is_managed)| DetectedGame {
            store: if is_managed {
                StoreId::Steam
            } else {
                StoreId::Other
            },
            install_path: text(Some(folder)),
            mods_path: text(Some(game_mods_path(documents))),
            profile_config_path: text(steam_profile_config(steam)),
        })
        .collect()
}

fn epic_games(apps: Vec<EpicApp>, documents: &Path) -> impl Iterator<Item = DetectedGame> {
    let mods_path = text(Some(game_mods_path(documents)));
    let profile = text(epic_profile_config(documents));
    apps.into_iter().map(move |app| DetectedGame {
        store: StoreId::Epic,
        install_path: text(Some(app.install_path)),
        mods_path: mods_path.clone(),
        profile_config_path: profile.clone(),
    })
}

/// Lists every folder once, and only those that hold the game. Copies that no store manages come last,
/// so that a store that does know the folder counts.
fn unique_games(games: impl Iterator<Item = DetectedGame>) -> Vec<DetectedGame> {
    let mut games: Vec<DetectedGame> = games
        .filter(|game| folders(&game.install_path).is_ok())
        .collect();
    games.sort_by_key(|game| game.store == StoreId::Other);
    let mut unique: Vec<DetectedGame> = Vec::new();
    for game in games {
        let is_known = |u: &DetectedGame| is_same_folder(&u.install_path, &game.install_path);
        if !unique.iter().any(is_known) {
            unique.push(game);
        }
    }
    unique
}

#[derive(Debug, PartialEq)]
pub enum Start {
    /// Through the store, which this address opens.
    Address(String),
    /// By running the game's own program.
    Program,
}

/// How the player's launch mode works out for this copy of the game. One that its store does not
/// manage is started directly in any case, as the store would start its own copy instead.
pub fn how_to_start(settings: &Settings) -> Start {
    let steam = || steam_folder().map_or(Vec::new(), |steam| managed_by_steam(&steam));
    how_to_start_among(settings, steam, epic_apps)
}

fn how_to_start_among(
    settings: &Settings,
    steam_folders: impl Fn() -> Vec<PathBuf>,
    apps: impl Fn() -> Vec<EpicApp>,
) -> Start {
    if settings.launch_mode == LaunchMode::Direct {
        return Start::Program;
    }
    launch_url_among(settings, steam_folders, apps).map_or(Start::Program, Start::Address)
}

/// The address that starts the game through its store, if there is one.
fn launch_url_among(
    settings: &Settings,
    steam_folders: impl Fn() -> Vec<PathBuf>,
    apps: impl Fn() -> Vec<EpicApp>,
) -> Option<String> {
    let install = resolve(Path::new(&settings.install_path));
    match settings.store {
        // For any other copy, Steam would start its own one.
        StoreId::Steam => steam_folders()
            .iter()
            .any(|folder| resolve(folder) == install)
            .then(|| format!("steam://rungameid/{STEAM_APP_ID}")),
        StoreId::Epic => apps()
            .into_iter()
            .find(|app| resolve(&app.install_path) == install)
            .map(|app| app.launch_url),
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
        .map(|steamapps| steamapps.join(steam_manifest()))
        .and_then(|path| fs::read_to_string(path).ok())
        .map_or(GameUpdate::None, |manifest| parse_steam_state(&manifest))
}

/// The path of every SnowRunner that runs, or `None` where it cannot be read.
pub fn running_games() -> Vec<Option<PathBuf>> {
    let ids = game_processes().into_iter();
    ids.map(|id| process(id).path).collect()
}

/// Of two processes with the same program the older one counts, as it has read its files first.
fn age_of_game(program: &Path) -> Option<Duration> {
    game_processes()
        .into_iter()
        .map(process)
        .filter(|process| process.path.as_deref() == Some(program))
        .filter_map(|process| process.started?.elapsed().ok())
        .max()
}

/// The ids of every SnowRunner that runs.
fn game_processes() -> Vec<u32> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    system
        .processes()
        .iter()
        .filter(|(_, process)| process.name().eq_ignore_ascii_case(PROCESS_NAME))
        .map(|(id, _)| id.as_u32())
        .collect()
}

/// What Windows tells about a process.
#[derive(Debug, Default, PartialEq)]
struct Process {
    path: Option<PathBuf>,
    started: Option<SystemTime>,
}

/// Asks for no more rights than Windows gives for a program that runs as administrator, which the
/// game does if Steam does. `sysinfo` asks for more and then has no path.
#[cfg(windows)]
fn process(id: u32) -> Process {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // The longest path that Windows knows.
    let mut buffer = vec![0u16; 32768];
    let mut length = buffer.len() as u32;
    let mut started = FILETIME::default();
    let [mut ended, mut kernel, mut user] = [FILETIME::default(); 3];
    // SAFETY: `length` is the size of `buffer`, the times outlive the call, and the handle is valid until
    // it is closed here.
    let (is_read, is_timed) = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return Process::default();
        }
        let is_read = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            buffer.as_mut_ptr(),
            &mut length,
        );
        let is_timed = GetProcessTimes(process, &mut started, &mut ended, &mut kernel, &mut user);
        CloseHandle(process);
        (is_read != 0, is_timed != 0)
    };
    let path = buffer.get(..length as usize).filter(|_| is_read);
    let path = path.map(|text| PathBuf::from(std::ffi::OsString::from_wide(text)));
    // Windows counts in steps of 100 nanoseconds from the year 1601.
    let steps = (u64::from(started.dwHighDateTime) << 32) | u64::from(started.dwLowDateTime);
    let since_1970 = Duration::from_secs((steps / 10_000_000).saturating_sub(11_644_473_600));
    Process {
        path: path.filter(|p| !p.as_os_str().is_empty()),
        started: is_timed.then(|| SystemTime::UNIX_EPOCH + since_1970),
    }
}

#[cfg(not(windows))]
fn process(_id: u32) -> Process {
    Process::default()
}

#[cfg(windows)]
fn free_space(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    let unused = std::ptr::null_mut();
    // SAFETY: the path ends in a zero, and `free` outlives the call. The other results are not wanted.
    let is_read = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, unused, unused) };
    (is_read != 0).then_some(free)
}

#[cfg(not(windows))]
fn free_space(_folder: &Path) -> Option<u64> {
    None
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
        let text = EPIC_MANIFEST;
        let app = parse_epic_manifest(text).unwrap();
        assert_eq!(app.install_path, PathBuf::from("E:\\Epic\\SnowRunner"));
        assert!(app.launch_url.contains("apps/abc1%3Adef2%3AGhi3?"));
        assert!(parse_epic_manifest(&text.replace("abc1", "a&b")).is_none());
        assert!(parse_epic_manifest(&text.replace("SnowRunner\"", "Fortnite\"")).is_none());
    }

    const EPIC_MANIFEST: &str = r#"{"DisplayName":"SnowRunner","InstallLocation":"E:\\Epic\\SnowRunner","CatalogNamespace":"abc1","CatalogItemId":"def2","AppName":"Ghi3"}"#;

    /// An entry as Epic's new launcher writes it, with one value changed.
    fn epic_entry(name: &str, value: Option<&str>) -> Option<EpicApp> {
        parse_epic_entry(|wanted| {
            let own = match wanted {
                "DisplayName" => Some("SnowRunner"),
                "InstallLocation" => Some("E:\\Epic\\SnowRunner"),
                "EpicAppId" => Some("abc1:def2:Ghi3"),
                _ => None,
            };
            if wanted == name { value } else { own }.map(str::to_string)
        })
    }

    #[test]
    fn reads_an_entry_of_epics_new_launcher() {
        let app = epic_entry("", None).unwrap();
        let old = parse_epic_manifest(EPIC_MANIFEST).unwrap();
        assert_eq!(app.install_path, PathBuf::from("E:\\Epic\\SnowRunner"));
        assert_eq!(app.launch_url, old.launch_url);
    }

    #[test]
    fn skips_other_programs_and_damaged_entries_of_epic() {
        assert!(epic_entry("DisplayName", Some("Fortnite")).is_none());
        for name in ["DisplayName", "InstallLocation", "EpicAppId"] {
            assert!(epic_entry(name, None).is_none(), "without {name}");
        }
        for id in [
            "",
            "::",
            "abc1:def2",
            "abc1:def2:",
            "abc1:def2:Ghi3:4",
            "abc1:def2:Ghi3?action=uninstall",
            "abc1:de f2:Ghi3",
            "abc1:../def2:Ghi3",
        ] {
            assert!(epic_entry("EpicAppId", Some(id)).is_none(), "{id}");
        }
        assert!(parse_epic_manifest(&EPIC_MANIFEST.replace("def2", "")).is_none());
    }

    #[test]
    fn lists_a_game_that_both_epic_launchers_know_once() {
        let dir = tempfile::tempdir().unwrap();
        let app = |folder: &str, launch_url: &str| {
            let install_path = dir.path().join(folder);
            fs::create_dir_all(&install_path).unwrap();
            EpicApp {
                name: "SnowRunner".into(),
                install_path,
                launch_url: launch_url.into(),
            }
        };
        let apps = unique_apps([
            app("SnowRunner", "new"),
            app("snowrunner/", "old"),
            app("Second", "second"),
        ]);
        let urls: Vec<_> = apps.iter().map(|a| a.launch_url.as_str()).collect();
        assert_eq!(urls, ["new", "second"]);
    }

    fn make_game(install: &Path) {
        for (folder, file) in [
            ("preload/paks/client", "initial.pak"),
            ("Sources/Bin", "SnowRunner.exe"),
        ] {
            fs::create_dir_all(install.join(folder)).unwrap();
            fs::write(install.join(folder).join(file), "").unwrap();
        }
    }

    #[test]
    fn a_steam_folder_that_steam_does_not_manage_is_another_copy() {
        let dir = tempfile::tempdir().unwrap();
        let (steam, second) = (dir.path().join("Steam"), dir.path().join("Library"));
        let game = "steamapps/common/SnowRunner";
        make_game(&steam.join(game));
        make_game(&second.join(game));
        fs::create_dir_all(steam.join("userdata/12/1465360/remote")).unwrap();
        let profile = steam.join("userdata/12/1465360/remote/user_profile.cfg");
        fs::write(profile, "").unwrap();
        // Steam's own folder is in this list too, spelled in another way.
        let paths = [&steam, &second].map(|p| p.to_string_lossy().to_uppercase());
        let vdf = format!(
            "\"path\" \"{}\"\n\"path\" \"{}\"\n",
            paths[0].replace('\\', "\\\\"),
            paths[1].replace('\\', "\\\\")
        );
        fs::write(steam.join("steamapps/libraryfolders.vdf"), vdf).unwrap();
        let manifest = second.join("steamapps/appmanifest_1465360.acf");
        fs::write(&manifest, "").unwrap();

        let found = unique_games(steam_games(&steam, dir.path()).into_iter());
        let stores: Vec<_> = found.iter().map(|g| g.store).collect();
        assert_eq!(stores, [StoreId::Steam, StoreId::Other]);
        let managed = second.join(game).to_string_lossy().into_owned();
        assert!(is_same_folder(&found[0].install_path, &managed));
        assert!(found
            .iter()
            .all(|g| g.profile_config_path.ends_with("user_profile.cfg")));
        let start = |store: StoreId, at: usize, launch_mode: LaunchMode| {
            let settings = Settings {
                store,
                install_path: found[at].install_path.clone(),
                launch_mode,
                ..Settings::default()
            };
            how_to_start_among(&settings, || managed_by_steam(&steam), Vec::new)
        };
        let (store, direct) = (LaunchMode::Store, LaunchMode::Direct);
        let address = Start::Address("steam://rungameid/1465360".into());
        assert_eq!(start(StoreId::Steam, 0, store), address);
        assert_eq!(start(StoreId::Steam, 0, direct), Start::Program);
        // Also if the player says that it is from Steam or Epic.
        for named in [StoreId::Other, StoreId::Steam, StoreId::Epic] {
            for mode in [store, direct] {
                assert_eq!(start(named, 1, mode), Start::Program, "{named:?}");
            }
        }
    }

    #[test]
    fn a_folder_that_two_stores_know_is_listed_once() {
        let dir = tempfile::tempdir().unwrap();
        let steam = dir.path().join("Steam");
        let install = steam.join("steamapps/common/SnowRunner");
        make_game(&install);
        let epic = |folder: &Path| {
            let app = EpicApp {
                name: "SnowRunner".into(),
                install_path: folder.into(),
                launch_url: String::new(),
            };
            epic_games(vec![app], dir.path())
        };
        let stores = || -> Vec<StoreId> {
            let steam = steam_games(&steam, dir.path()).into_iter();
            let games = unique_games(steam.chain(epic(&install)));
            games.into_iter().map(|g| g.store).collect()
        };
        // Copied from Steam and then taken over by Epic, which has it registered.
        assert_eq!(stores(), [StoreId::Epic]);
        fs::write(steam.join("steamapps/appmanifest_1465360.acf"), "").unwrap();
        assert_eq!(stores(), [StoreId::Steam]);
        assert_eq!(unique_games(epic(&dir.path().join("gone"))).len(), 0);
    }

    #[test]
    fn an_add_on_does_not_give_its_address_to_the_game() {
        let old = |name: &str, app: &str, main: &str| {
            let text = EPIC_MANIFEST
                .replace("\"SnowRunner\"", &format!("\"{name}\""))
                .replace("Ghi3", app)
                .replace('}', &format!(",\"MainGameAppName\":\"{main}\"}}"));
            parse_epic_manifest(&text)
        };
        assert!(old("SnowRunner Season Pass", "Pass", "Ghi3").is_none());
        assert!(old("SnowRunner", "Ghi3", "Ghi3").is_some());
        assert!(old("SnowRunner", "Ghi3", "").is_some());
        // Without that field, the plainest name is the game's.
        let apps = [
            old("SnowRunner - Season Pass", "Pass", "").unwrap(),
            old("SnowRunner", "Ghi3", "").unwrap(),
        ];
        let unique = unique_apps(apps);
        assert_eq!(unique.len(), 1);
        assert!(unique[0].launch_url.contains("Ghi3"));
    }

    #[test]
    fn epic_only_starts_the_game_of_that_folder() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Second")).unwrap();
        let app = |folder: &str, launch_url: &str| EpicApp {
            name: "SnowRunner".into(),
            install_path: dir.path().join(folder),
            launch_url: launch_url.into(),
        };
        let url = |folder: &str| {
            let settings = Settings {
                store: StoreId::Epic,
                install_path: dir.path().join(folder).to_string_lossy().into(),
                ..Settings::default()
            };
            launch_url_among(&settings, Vec::new, || {
                vec![app("First", "1"), app("Second", "2")]
            })
        };
        assert_eq!(url("SECOND\\").as_deref(), Some("2"));
        assert_eq!(url("first/").as_deref(), Some("1"), "not there, but known");
        assert_eq!(url("Third"), None);
    }

    #[test]
    fn steam_only_starts_the_game_that_it_manages() {
        let dir = tempfile::tempdir().unwrap();
        let common = dir.path().join("steamapps/common");
        let url = |folder: PathBuf| {
            let settings = Settings {
                store: StoreId::Steam,
                install_path: folder.to_string_lossy().into(),
                ..Settings::default()
            };
            launch_url_among(&settings, || managed_by_steam(dir.path()), Vec::new)
        };
        for name in ["SnowRunner", "SnowRunner - Copy"] {
            fs::create_dir_all(common.join(name)).unwrap();
        }
        assert_eq!(url(common.join("SnowRunner")), None, "no manifest");
        fs::write(dir.path().join("steamapps/appmanifest_1465360.acf"), "").unwrap();
        let managed = url(common.join("snowrunner/")).unwrap();
        assert!(managed.ends_with(STEAM_APP_ID));
        assert_eq!(url(common.join("SnowRunner - Copy")), None);
        let old = dir.path().join("Old/steamapps/common/SnowRunner");
        assert_eq!(url(old), None);
    }

    #[test]
    fn reads_the_path_and_the_age_of_a_program() {
        let own = process(std::process::id());
        let age = own.started.unwrap().elapsed().unwrap();
        assert!(age < Duration::from_secs(3600), "{age:?}");
        let own = own.path.unwrap();
        assert!(is_same_folder(
            &own.to_string_lossy(),
            &std::env::current_exe().unwrap().to_string_lossy()
        ));
        assert_eq!(process(0), Process::default());
        assert_eq!(age_of_game(&own), None, "no game");
    }

    #[test]
    fn asks_how_much_a_drive_still_holds() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(dir.path()).unwrap() > 0);
        assert_eq!(free_space(&dir.path().join("gone")), None);
    }
}
