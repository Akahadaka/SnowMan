use super::*;

struct World {
    dir: tempfile::TempDir,
    places: LogPlaces,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let places = LogPlaces {
        data: dir.path().join("data"),
        bin: Some(dir.path().join("game/Sources/Bin")),
        documents: dir.path().join("docs"),
    };
    World { dir, places }
}

impl World {
    fn put(&self, path: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn bin(&self, path: &str) {
        self.put(&format!("game/Sources/Bin/{path}"), "text");
    }

    fn list(&self, mods: &[ModFiles]) -> Vec<LogFile> {
        list(&self.places, mods)
    }

    /// The mods that a log in the folder of the game's program is attributed to.
    fn owners(&self, name: &str, mods: &[ModFiles]) -> Vec<String> {
        let found = self.list(mods).into_iter().find(|l| l.name == name);
        found.unwrap_or_else(|| panic!("{name} is listed")).mods
    }
}

fn mod_with(name: &str, readme: &str, files: &[&str]) -> ModFiles {
    ModFiles {
        name: name.into(),
        readme: readme.into(),
        files: files.iter().map(|f| (*f).to_string()).collect(),
    }
}

fn walk_mode() -> ModFiles {
    mod_with(
        "Walk Mode",
        "Log: Sources\\Bin\\mods\\WalkMode\\WalkMode.log. The loader writes mods\\CodemaxkLoader.log.",
        &["dinput8.dll", "mods/WalkMode.dll", "mods/WalkMode/sounds.bin"],
    )
}

fn cargo_strap() -> ModFiles {
    mod_with(
        "CargoStrap",
        "Logs: Sources\\Bin\\mod_loader.log and Sources\\Bin\\mods\\CargoStrap.log",
        &["version.dll", "mods\\CargoStrap.dll"],
    )
}

#[test]
fn finds_the_logs_of_every_source() {
    let w = world();
    w.put("data/snowman.log", "a");
    w.put("data/snowman.old.log", "b");
    w.put("data/state.json", "{}");
    w.bin("SnowRunner.exe");
    w.bin("HFFBSDK.log");
    w.bin("CompileShaders_README.txt");
    w.bin("mods/WalkMode/WalkMode.LOG");
    w.bin("mods/Other/debug_log.txt");
    w.bin("mods/Other/Changelog.txt");
    w.put("docs/My Games/SnowRunner/base/logs/BackendLog.txt", "");
    let mut found: Vec<(LogSource, String, u64)> = w
        .list(&[])
        .into_iter()
        .map(|l| (l.source, l.name, l.size))
        .collect();
    found.sort_by_key(|(_, name, _)| name.to_lowercase());
    let expected = [
        (LogSource::Game, "BackendLog.txt", 0),
        (LogSource::Mod, "debug_log.txt", 4),
        (LogSource::Game, "HFFBSDK.log", 4),
        (LogSource::Snowman, "snowman.log", 1),
        (LogSource::Snowman, "snowman.old.log", 1),
        (LogSource::Mod, "WalkMode.LOG", 4),
    ]
    .map(|(source, name, size)| (source, name.to_string(), size));
    assert_eq!(found, expected);
}

#[test]
fn copes_with_folders_that_do_not_exist() {
    let mut w = world();
    assert!(w.list(&[]).is_empty());
    w.places.bin = None;
    assert!(w.list(&[]).is_empty());
}

#[test]
fn knows_whose_log_it_is() {
    let w = world();
    let mods = [walk_mode(), cargo_strap()];
    for file in [
        "mods/WalkMode/WalkMode.log",
        "mods/WalkMode/session.log",
        "mods/CargoStrap.prev.log",
        "mods/CodemaxkLoader.log",
        "mods/loader.log",
        "mod_loader.log",
        "HFFBSDK.log",
    ] {
        w.bin(file);
    }
    assert_eq!(w.owners("WalkMode.log", &mods), ["Walk Mode"]);
    assert_eq!(w.owners("session.log", &mods), ["Walk Mode"], "its folder");
    assert_eq!(w.owners("CargoStrap.prev.log", &mods), ["CargoStrap"]);
    assert_eq!(w.owners("CodemaxkLoader.log", &mods), ["Walk Mode"]);
    assert_eq!(w.owners("mod_loader.log", &mods), ["CargoStrap"]);
    // Only part of a name that a readme mentions, in a folder that mods share.
    assert!(w.owners("loader.log", &mods).is_empty());
    assert!(w.owners("loader.log", &mods[..1]).is_empty());
    assert!(w.owners("HFFBSDK.log", &mods).is_empty());

    let logs = w.list(&mods);
    let source = |name: &str| logs.iter().find(|l| l.name == name).unwrap().source;
    assert_eq!(source("mod_loader.log"), LogSource::Mod);
    assert_eq!(source("HFFBSDK.log"), LogSource::Game);
}

#[test]
fn lists_the_kept_reshade_log_until_there_is_a_new_one() {
    let w = world();
    w.bin("SnowRunner.exe");
    let bin = w.places.bin.as_ref().unwrap();
    let kept = kept_reshade_log(&w.places.data, bin);
    fs::create_dir_all(kept.parent().unwrap()).unwrap();
    fs::write(&kept, "kept").unwrap();
    let other = kept_reshade_log(&w.places.data, &w.dir.path().join("other/Sources/Bin"));
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(other, "of another installation").unwrap();
    let find = || -> Vec<LogFile> {
        let logs = w.list(&[]).into_iter();
        logs.filter(|l| l.name == "ReShade.log").collect()
    };
    assert_eq!(find().len(), 1);
    assert_eq!(PathBuf::from(&find()[0].id), kept);
    assert_eq!(find()[0].source, LogSource::Mod);
    // Left over from somewhere else, so it does not stand for the last session.
    w.bin("backup/ReShade.log");
    let ids: Vec<PathBuf> = find().into_iter().map(|l| l.id.into()).collect();
    assert!(ids.contains(&kept));
    fs::remove_dir_all(w.dir.path().join("game/Sources/Bin/backup")).unwrap();
    w.bin("ReShade.log");
    assert_eq!(find().len(), 1);
    assert_ne!(PathBuf::from(&find()[0].id), kept);
    assert_eq!(find()[0].source, LogSource::Mod);
}

#[test]
fn finds_a_log_that_left_the_game_with_the_folder_of_its_mod() {
    let w = world();
    w.bin("SnowRunner.exe");
    let bin = w.places.bin.as_ref().unwrap();
    let kept = made_by_mods(&w.places.data, bin).join("mods/WalkMode/WalkMode.log");
    let of_another_game = made_by_mods(&w.places.data, &w.dir.path().join("other/Bin"));
    for path in [kept.clone(), of_another_game.join("mods/a.log")] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "text").unwrap();
    }
    let logs = w.list(&[walk_mode()]);
    assert_eq!(logs.len(), 1);
    assert_eq!(Path::new(&logs[0].id), kept);
    assert_eq!(logs[0].mods, ["Walk Mode"]);
    assert_eq!(logs[0].source, LogSource::Mod);
}

#[test]
fn reads_logs_in_any_encoding() {
    let w = world();
    let read = |bytes: &[u8]| read(&w.put("a.log", bytes)).unwrap().text;
    assert_eq!(read(b"plain"), "plain");
    assert_eq!(read(b"\xff\xfeh\0i\0"), "hi");
    assert_eq!(read(b"\xcf\xf0\xe8\xe2\xe5\xf2"), "Привет");
    // The mod was in the middle of writing a character.
    assert_eq!(read("Привет".as_bytes().split_last().unwrap().1), "Приве");
    assert!(super::read(&w.dir.path().join("none.log")).is_err());
}

#[test]
fn reads_only_the_end_of_a_large_log() {
    let w = world();
    let line = "Привет, SnowRunner\n";
    let count = usize::try_from(MAX_READ).unwrap() / line.len() + 100;
    let long = line.repeat(count) + "the end";
    let wide: Vec<u8> = std::iter::once(0xfeff)
        .chain(long.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    for bytes in [long.as_bytes(), &wide] {
        let log = read(&w.put("a.log", bytes)).unwrap();
        assert!(log.is_truncated);
        assert!(log.text.starts_with("Привет, "), "starts with a whole line");
        assert!(log.text.ends_with("\nthe end"));
        assert!(log.text.len() < long.len());
    }
    assert!(!read(&w.put("a.log", "short")).unwrap().is_truncated);
}
