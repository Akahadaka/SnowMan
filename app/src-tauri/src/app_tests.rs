use super::*;
use crate::pak::tests::write_pak;
use crate::pak::Pak;
use crate::pe::tests::write_library;
use std::fs::File;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;

const TRUCK: &str = "[media]/classes/trucks/a.xml";

struct World {
    dir: tempfile::TempDir,
    app: App,
}

/// The app with a small pretend game. Nothing outside the temporary folder is touched.
fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let at = |p: &str| dir.path().join(p);
    fs::create_dir_all(at("game/preload/paks/client")).unwrap();
    fs::create_dir_all(at("game/Sources/Bin")).unwrap();
    fs::create_dir_all(at("docs/Mods/.modio/mods/5")).unwrap();
    fs::create_dir_all(at("saves")).unwrap();
    fs::create_dir_all(at("data")).unwrap();
    write_pak(
        &at("game/preload/paks/client/initial.pak"),
        &[
            ("[media]\\classes\\trucks\\a.xml", b"<Truck/>"),
            ("[media]\\classes\\trucks\\b.xml", b"<Truck/>"),
        ],
    );
    fs::write(at("game/Sources/Bin/SnowRunner.exe"), "").unwrap();
    fs::write(at("saves/user_profile.cfg"), "{\"UserProfile\":{}}\0").unwrap();
    fs::write(at("docs/Mods/.modio/mods/5/pc.pak"), "pak").unwrap();
    fs::write(
        at("docs/Mods/.modio/mods/5/modio.json"),
        r#"{"id":5,"name":"Game mod","modfile":{"id":1}}"#,
    )
    .unwrap();
    // Written before the first start, so that the real game is not looked for.
    let settings = Settings {
        install_path: at("game").to_string_lossy().into(),
        mods_path: at("docs/Mods").to_string_lossy().into(),
        profile_config_path: at("saves/user_profile.cfg").to_string_lossy().into(),
        ..Settings::default()
    };
    Library {
        settings,
        ..Library::load(&at("data")).unwrap()
    }
    .save(&at("data"))
    .unwrap();
    let app = App::new(
        at("data"),
        at("docs"),
        "SnowMan test".into(),
        Box::new(|_| {}),
    )
    .unwrap();
    World { dir, app }
}

impl World {
    fn archive(&self, name: &str, files: &[(&str, &str)]) -> String {
        let path = self.dir.path().join(name);
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        for (file, text) in files {
            zip.start_file(*file, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path.to_string_lossy().into()
    }

    fn folder(&self, key: &str) -> PathBuf {
        self.app.mod_folder(&self.app.active_version(key).unwrap())
    }

    /// Installs version `file` of mod.io's mod 7. It gives truck A an attribute with that number.
    fn install_version(&self, file: i64, reach: Reach) {
        let xml = format!("<Truck v=\"{file}\"/>");
        let zip = self.archive("v.zip", &[("[media]/classes/trucks/a.xml", &xml)]);
        let fill = |_: &Path, files: &Path| archive::import(Path::new(&zip), files);
        self.app.install(&origin(7, file), reach, fill).unwrap();
    }

    /// Makes `file` the newest version of mod 7 that mod.io is known to have.
    fn publish(&self, file: i64) {
        let entry = CatalogMod {
            modio_id: 7,
            name: "Seven".into(),
            file_id: file,
            version: format!("v{file}"),
            date_updated: 1_700_000_000,
            installable: true,
            download_url: "https://example.invalid/".into(),
            ..CatalogMod::default()
        };
        self.app.catalog.save(&[entry]).unwrap();
    }

    fn add_profile(&self, name: &str) -> String {
        let add = |l: &mut Library| l.add_profile(name, Vec::new()).map(|_| ());
        self.app.edit(add).unwrap().active_profile_id
    }

    fn select(&self, id: &str) {
        self.app.edit(|l| l.select_profile(id)).unwrap();
    }

    /// Version of mod 7 in a profile, and whether it is pinned.
    fn version_in(&self, id: &str) -> (i64, bool) {
        let state = self.app.state();
        let profile = state.profiles.iter().find(|p| p.id == id).unwrap();
        let entry = profile.mods.iter().find(|m| m.key == "modio-7").unwrap();
        (entry.file_id, entry.pinned)
    }

    /// The versions of mod 7 on disk.
    fn folders(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.app.data.join("mods"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn game_file(&self, entry: &str) -> String {
        let pak = Pak::open(&self.dir.path().join("game/preload/paks/client/initial.pak")).unwrap();
        let at = pak.lookup()[entry];
        String::from_utf8(pak.read(&pak.entries[at]).unwrap()).unwrap()
    }
}

fn origin(modio_id: i64, file_id: i64) -> Origin {
    Origin {
        key: modio_key(modio_id),
        name: "T".into(),
        summary: String::new(),
        author: String::new(),
        modio_id,
        file_id,
        version: format!("v{file_id}"),
        thumbnail_url: String::new(),
        profile_url: String::new(),
        tags: Vec::new(),
        record: None,
    }
}

#[test]
fn imports_deploys_and_restores() {
    let w = world();
    let zip = w.archive(
        "Better Truck.zip",
        &[
            ("Mild/[media]/classes/trucks/a.xml", "<Truck mild=\"1\"/>"),
            ("Wild/[media]/classes/trucks/a.xml", "<Truck wild=\"1\"/>"),
        ],
    );
    let state = w.app.import_local(&zip, true).unwrap();
    assert!(state.game_ready);
    let item = &state.library[0];
    assert_eq!(item.name, "Better Truck");
    assert_eq!(item.plan.components.len(), 2);
    assert!(
        item.plan.components.iter().all(|c| c.files.is_empty()),
        "file lists stay out of the UI"
    );
    let wild = item
        .plan
        .components
        .iter()
        .find(|c| c.id.contains("wild"))
        .unwrap()
        .id
        .clone();
    let key = item.key.clone();
    w.app
        .edit(|l| l.set_selection(&key, Some(&[wild])))
        .unwrap();

    assert_eq!(w.app.preview_deploy().unwrap().paks, ["initial.pak"]);
    w.app.begin_session(true).unwrap();
    assert_eq!(w.game_file(TRUCK), "<Truck wild=\"1\"/>");
    assert_eq!(w.app.session().phase, SessionPhase::Starting);

    // Nothing may change underneath a running game.
    assert!(w.app.remove_mod(&key, true).is_err());
    assert!(w.app.import_local(&zip, true).is_err());
    assert!(w.app.begin_session(true).is_err());
    assert!(w.app.preview_deploy().is_err());

    w.app.restore("done").unwrap();
    assert_eq!(w.game_file(TRUCK), "<Truck/>");
    assert_eq!(w.app.session().phase, SessionPhase::Idle);
    assert_eq!(
        archive::walk(&w.dir.path().join("data/backups/saves"))
            .unwrap()
            .len(),
        1
    );

    let folder = w.folder(&key);
    assert!(w.app.remove_mod(&key, true).unwrap().library.is_empty());
    assert!(!folder.exists());
}

#[test]
fn a_restart_after_a_crash_restores_the_game() {
    let w = world();
    let zip = w.archive(
        "T.zip",
        &[("[media]/classes/trucks/a.xml", "<Truck x=\"1\"/>")],
    );
    w.app.import_local(&zip, true).unwrap();
    w.app.begin_session(true).unwrap();

    let again = App::new(
        w.app.data.clone(),
        w.app.documents.clone(),
        "SnowMan test".into(),
        Box::new(|_| {}),
    )
    .unwrap();
    assert!(again.begin_session(true).is_err());
    assert!(!again.recover());
    assert_eq!(w.game_file(TRUCK), "<Truck/>");
    assert!(again.session().message.contains("interrupted"));
    assert_eq!(again.state().library.len(), 1);
}

#[test]
fn plans_are_renewed_when_the_game_is_updated() {
    let w = world();
    let zip = w.archive("T.zip", &[("b.xml", "<Truck x=\"1\"/>")]);
    w.app.import_local(&zip, true).unwrap();
    write_pak(
        &w.dir.path().join("game/preload/paks/client/initial.pak"),
        &[
            ("[media]\\_dlc\\dlc_1\\classes\\trucks\\b.xml", b"<Truck/>"),
            ("x", b"larger"),
        ],
    );
    w.app.begin_session(true).unwrap();
    assert_eq!(
        w.game_file("[media]/_dlc/dlc_1/classes/trucks/b.xml"),
        "<Truck x=\"1\"/>"
    );
    w.app.restore("").unwrap();
}

#[test]
fn a_failed_import_leaves_the_old_version() {
    let w = world();
    let zip = w.archive(
        "T.zip",
        &[("[media]/classes/trucks/a.xml", "<Truck x=\"1\"/>")],
    );
    let state = w.app.import_local(&zip, true).unwrap();
    fs::write(&zip, "damaged").unwrap();
    assert!(w.app.import_local(&zip, true).is_err());
    assert!(w.folder(&state.library[0].key).join("files").is_dir());
    assert_eq!(w.app.state().library.len(), 1);
    let hidden = fs::read_dir(w.app.data.join("mods"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
        .count();
    assert_eq!(hidden, 0);
}

#[test]
fn takes_over_mods_from_the_game() {
    let w = world();
    let result = w.app.import_game_mods().unwrap();
    assert_eq!(result.installed, ["Game mod"]);
    assert_eq!(w.app.state().library[0].plan.strategy, Strategy::ModioPak);
    assert!(w.app.import_game_mods().unwrap().installed.is_empty());

    w.app.begin_session(true).unwrap();
    let profile = fs::read_to_string(w.dir.path().join("saves/user_profile.cfg")).unwrap();
    assert!(profile.contains("{\"modId\":5,\"modState\":true}"));
    w.app.restore("").unwrap();
    // The game's own copy is still there.
    assert!(w
        .dir
        .path()
        .join("docs/Mods/.modio/mods/5/pc.pak")
        .is_file());
}

#[test]
fn local_mod_paks_get_a_number_and_a_record() {
    let w = world();
    let pak = w.dir.path().join("My truck.pak");
    write_pak(&pak, &[("classes\\trucks\\mine.xml", b"<Truck/>")]);
    w.app.import_local(&pak.to_string_lossy(), true).unwrap();
    w.app.begin_session(true).unwrap();
    let mods = w.dir.path().join("docs/Mods/.modio/mods");
    let id = *deploy::installed_ids(&mods).last().unwrap();
    assert!(id > LOCAL_ID_BASE);
    let record: Value =
        serde_json::from_slice(&fs::read(mods.join(format!("{id}/modio.json"))).unwrap()).unwrap();
    assert_eq!(record["id"], json!(id));
    assert_eq!(record["name"], json!("My truck"));
    w.app.restore("").unwrap();
    assert_eq!(deploy::installed_ids(&mods), [5]);
}

#[test]
fn a_shared_profile_reports_what_it_cannot_fetch() {
    let w = world();
    let zip = w.archive(
        "T.zip",
        &[("[media]/classes/trucks/a.xml", "<Truck x=\"1\"/>")],
    );
    w.app.import_local(&zip, true).unwrap();
    w.app.import_game_mods().unwrap();
    let id = w.app.state().active_profile_id;
    let code = w.app.export_profile(&id).unwrap();
    let preview = w.app.inspect_profile(&code).unwrap();
    let status: Vec<SharedModStatus> = preview.mods.iter().map(|m| m.status).collect();
    assert_eq!(preview.name, "Default");
    assert_eq!(
        status,
        [SharedModStatus::Unavailable, SharedModStatus::Installed]
    );
    let result = w.app.import_profile(&code, "Shared").unwrap();
    assert_eq!(result.installed, ["Game mod"]);
    assert!(result.notes.is_empty());
    assert_eq!(result.failed.len(), 1);
    let state = w.app.state();
    assert_eq!(state.profiles.len(), 2);
    assert_ne!(state.active_profile_id, id);
}

#[test]
fn folder_buttons_only_open_known_folders() {
    let w = world();
    assert!(w.app.folder("data", None).is_ok());
    assert!(w.app.folder("saveBackups", None).is_ok());
    assert!(w.app.folder("mod", Some("../..")).is_err());
    assert!(w.app.folder("C:\\", None).is_err());
}

#[test]
fn names_in_any_script_get_their_own_key() {
    assert_ne!(local_key("Мод"), local_key("Дом"));
    assert!(local_key("../..\\x")
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-'));
}

#[test]
fn a_second_file_of_the_same_name_does_not_replace_the_first() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    assert_eq!(w.app.find_local_mod(&zip), None);
    w.app.import_local(&zip, false).unwrap();
    assert_eq!(w.app.find_local_mod(&zip).as_deref(), Some("T"));
    w.app.import_local(&zip, false).unwrap();
    let state = w.app.import_local(&zip, true).unwrap();
    let names: Vec<&str> = state.library.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["T", "T (2)"]);

    // Many mods are called pc.pak; the folder says more.
    assert_eq!(
        local_name(Path::new("C:\\Truck A\\pc.pak")).unwrap(),
        "Truck A - pc"
    );
}

#[test]
fn an_update_does_not_change_which_profiles_have_the_mod() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    let state = w.app.import_local(&zip, true).unwrap();
    let key = state.library[0].key.clone();
    let first = state.active_profile_id;
    w.app
        .edit(|l| l.add_profile("Other", Vec::new()).map(|_| ()))
        .unwrap();
    let origin = Origin {
        key,
        modio_id: 0,
        ..origin(0, 2)
    };
    let fill = |_: &Path, files: &Path| archive::import(Path::new(&zip), files);
    w.app.install(&origin, Reach::Update(None), fill).unwrap();
    let mods_of = |id: &str| {
        let state = w.app.state();
        let profile = state.profiles.iter().find(|p| p.id == id).cloned();
        profile.unwrap().mods.len()
    };
    let other = w.app.state().active_profile_id;
    assert_eq!((mods_of(&first), mods_of(&other)), (1, 0));
    // An installation goes to the profile it was started for, not the one that is active now.
    w.app.edit(|l| l.select_profile(&first)).unwrap();
    w.app
        .install(&origin, Reach::Update(Some(&other)), fill)
        .unwrap();
    assert_eq!((mods_of(&first), mods_of(&other)), (1, 1));
    // That profile may be gone by then.
    w.app
        .install(&origin, Reach::Update(Some("gone")), fill)
        .unwrap();
}

#[test]
fn says_when_a_game_update_makes_a_mod_unusable_and_tries_again_later() {
    let w = world();
    let zip = w.archive("T.zip", &[("b.xml", "<Truck x=\"1\"/>")]);
    let state = w.app.import_local(&zip, true).unwrap();
    let key = state.library[0].key.clone();
    let pak = w.dir.path().join("game/preload/paks/client/initial.pak");
    let vanilla = fs::read(&pak).unwrap();
    write_pak(&pak, &[("[media]\\classes\\trucks\\a.xml", b"<Truck/>")]);
    let error = w.app.begin_session(true).unwrap_err();
    assert!(error.contains("Switched off") && error.contains('T'));
    assert_eq!(w.app.session().phase, SessionPhase::Idle);
    assert!(w.app.set_enabled(&key, true).is_err());

    fs::write(&pak, vanilla).unwrap();
    let state = w.app.set_enabled(&key, true).unwrap();
    assert!(state.profiles[0].mods[0].enabled);
}

#[test]
fn vanilla_is_without_the_games_own_mods_too() {
    let w = world();
    let config = w.dir.path().join("saves/user_profile.cfg");
    let on = "{\"UserProfile\":{\"modStateList\":[{\"modId\":5,\"modState\":true}]}}\0";
    fs::write(&config, on).unwrap();
    w.app.begin_session(false).unwrap();
    assert!(!fs::read_to_string(&config).unwrap().contains("true"));
    assert!(w.app.has_open_session(), "the window has to stay open");
    w.app.restore("").unwrap();
    assert_eq!(fs::read_to_string(&config).unwrap(), on);
    assert!(!w.app.has_open_session());
}

#[test]
fn an_interrupted_session_can_be_given_up() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    w.app.import_local(&zip, true).unwrap();
    w.app.begin_session(true).unwrap();
    assert!(w.app.forget_session().is_err(), "not while it is open");
    w.app.set_session(SessionPhase::Idle, false, "");
    assert!(w.app.state().needs_restore);
    assert!(!w.app.forget_session().unwrap().needs_restore);
    let is_kept = |e: fs::DirEntry| {
        e.file_name()
            .to_string_lossy()
            .starts_with("journal.forgotten-")
    };
    assert!(fs::read_dir(&w.app.data)
        .unwrap()
        .any(|e| is_kept(e.unwrap())));
}

#[test]
fn a_shared_mod_in_another_version_is_a_download() {
    let w = world();
    w.app.import_game_mods().unwrap();
    let id = w.app.state().active_profile_id;
    w.app.set_pinned("modio-5", true).unwrap();
    let code = w.app.export_profile(&id).unwrap();
    let preview = w.app.inspect_profile(&code).unwrap();
    assert_eq!(preview.mods[0].status, SharedModStatus::Installed);
    assert!(preview.mods[0].pinned);
    w.app
        .edit(|l| {
            l.mods[0].file_id = 9;
            Ok(())
        })
        .unwrap();
    let preview = w.app.inspect_profile(&code).unwrap();
    assert_eq!(preview.mods[0].status, SharedModStatus::Download);
}

#[test]
fn a_profile_file_can_be_saved_and_opened() {
    let w = world();
    let id = w.app.state().active_profile_id;
    let path = w.dir.path().join("Co-op.snowman");
    w.app
        .save_profile_file(&id, &path.to_string_lossy())
        .unwrap();
    let code = w.app.export_profile(&id).unwrap();
    assert_eq!(App::read_profile_file(&path).unwrap(), code);

    assert_eq!(w.app.take_opened_profile().unwrap(), None);
    w.app.open_profile_file(["--flag".into(), path].into_iter());
    assert_eq!(w.app.take_opened_profile().unwrap(), Some(code));
    assert_eq!(w.app.take_opened_profile().unwrap(), None, "only once");

    let other = w.dir.path().join("other.snowman");
    fs::write(&other, "something else").unwrap();
    assert!(App::read_profile_file(&other).is_err());
}

#[test]
fn takes_the_mods_out_when_steam_updates_the_game() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    w.app.import_local(&zip, true).unwrap();
    // The way Steam lays out its library.
    let steamapps = w.dir.path().join("steamapps");
    let install = steamapps.join("common/SnowRunner");
    fs::create_dir_all(steamapps.join("common")).unwrap();
    fs::rename(w.dir.path().join("game"), &install).unwrap();
    w.app
        .edit(|l| {
            l.settings.install_path = install.to_string_lossy().into();
            Ok(())
        })
        .unwrap();
    let set_steam_state = |flags: u32| {
        let manifest = format!("\"AppState\" {{ \"StateFlags\" \"{flags}\" }}");
        fs::write(steamapps.join("appmanifest_1465360.acf"), manifest).unwrap();
    };
    let pak = install.join("preload/paks/client/initial.pak");
    let vanilla = fs::read(&pak).unwrap();

    set_steam_state(6);
    assert_eq!(w.app.state().game_update, GameUpdate::Waiting);
    assert!(w.app.begin_session(true).unwrap_err().contains("waiting"));
    assert_eq!(fs::read(&pak).unwrap(), vanilla);
    w.app.begin_session(false).unwrap();
    w.app.set_session(SessionPhase::Idle, false, "");

    set_steam_state(4);
    w.app.begin_session(true).unwrap();
    assert_ne!(fs::read(&pak).unwrap(), vanilla);
    set_steam_state(1030);
    // Steam can hold a file at first. The session then goes on until the mods are out.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&pak)
        .unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            assert_ne!(w.app.session().phase, SessionPhase::Idle);
            drop(held);
        });
        w.app.follow_game(true, false);
    });
    assert_eq!(fs::read(&pak).unwrap(), vanilla);
    assert_eq!(w.app.session().phase, SessionPhase::Idle);
    assert_eq!(w.app.session().message, GAME_IS_UPDATED);

    assert!(w.app.begin_session(true).unwrap_err().contains("update"));
    assert!(!w.app.state().needs_restore);
    set_steam_state(4);
    w.app.begin_session(true).unwrap();
    w.app.restore("").unwrap();
}

#[test]
fn old_plans_are_renewed_without_a_session() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    w.app.import_local(&zip, true).unwrap();
    let key = w.app.state().library[0].key.clone();
    let file = w.folder(&key).join("plan.json");
    let make_old = || {
        let mut plan: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        plan["game"] = "an older one".into();
        fs::write(&file, plan.to_string()).unwrap();
    };
    let is_old = || fs::read_to_string(&file).unwrap().contains("an older one");

    make_old();
    w.app.renew_old_plans();
    assert!(!is_old());

    // A choice between options that are about to change is not saved.
    make_old();
    assert!(w.app.set_selection(&key, Some(&[])).is_err());
    assert!(!is_old());
    w.app.set_selection(&key, Some(&[])).unwrap();
}

#[test]
fn a_mod_installed_without_its_main_part_is_repaired_and_stays_on() {
    let w = world();
    let zip = w.archive(
        "Walk.zip",
        &[
            ("mods/Walk.dll", "walk"),
            ("mods/Walk/Walk.ini", "[walk]"),
            ("Without_Spotter/dinput8.dll", "loader"),
        ],
    );
    w.app.import_local(&zip, true).unwrap();
    let key = w.app.state().library[0].key.clone();
    w.app.set_enabled(&key, true).unwrap();

    // SnowMan 0.x with plan format 2 only knew about the loader.
    let file = w.folder(&key).join("plan.json");
    let mut saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let version = saved["game"].as_str().unwrap();
    let (rest, _) = version.rsplit_once('-').unwrap();
    saved["game"] = format!("{rest}-2").into();
    let plan = &mut saved["plan"];
    plan["components"][0]["files"] = json!([
        {"source": "Without_Spotter/dinput8.dll", "target": {"type": "game", "path": "dinput8.dll"}}
    ]);
    plan["components"].as_array_mut().unwrap().truncate(1);
    let old: InstallPlan = serde_json::from_value(plan.clone()).unwrap();
    fs::write(&file, saved.to_string()).unwrap();
    let file_id = w.app.state().library[0].file_id;
    w.app
        .edit(|l| {
            l.renew_plan(&key, file_id, old.summary());
            Ok(())
        })
        .unwrap();

    w.app.renew_old_plans();
    w.app.begin_session(true).unwrap();
    let bin = w.dir.path().join("game/Sources/Bin");
    for (path, content) in [
        ("mods/Walk.dll", "walk"),
        ("mods/Walk/Walk.ini", "[walk]"),
        ("dinput8.dll", "loader"),
    ] {
        assert_eq!(fs::read_to_string(bin.join(path)).unwrap(), content);
    }
    w.app.restore("").unwrap();
    assert!(!bin.join("mods").exists() && !bin.join("dinput8.dll").exists());
}

#[test]
fn two_mods_with_a_loader_of_the_same_name_both_start() {
    let w = world();
    let bin = w.dir.path().join("game/Sources/Bin");
    let functions = ["DirectInput8Create", "VerQueryValueW"];
    let game = write_library(
        &[],
        &[
            ("DINPUT8.dll", &functions[..1]),
            ("VERSION.dll", &functions[1..]),
        ],
        b"",
    );
    fs::write(bin.join("SnowRunner.exe"), game).unwrap();
    let make = |name: &str, mark: &str| {
        let loader = write_library(&[functions[0], functions[1], mark], &[], b"");
        let path = w.dir.path().join(name);
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        for (entry, bytes) in [
            ("dinput8.dll", loader.as_slice()),
            ("mods/part.dll", mark.as_bytes()),
            ("Readme.txt", b"Or rename it to version.dll"),
        ] {
            let entry = entry.replace("part", mark);
            zip.start_file(entry, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        w.app.import_local(&path.to_string_lossy(), true).unwrap();
        loader
    };
    let loaders = [make("One.zip", "First"), make("Two.zip", "Second")];
    for item in w.app.state().library {
        w.app.set_enabled(&item.key, true).unwrap();
    }

    let preview = w.app.preview_deploy().unwrap();
    assert!(preview.conflicts.is_empty(), "{:?}", preview.conflicts);
    assert_eq!(preview.notes.len(), 1);
    w.app.begin_session(true).unwrap();
    let mut found = ["dinput8.dll", "version.dll"].map(|n| fs::read(bin.join(n)).unwrap());
    found.sort();
    let mut expected = loaders;
    expected.sort();
    assert_eq!(found, expected);
    assert!(bin.join("mods/First.dll").is_file() && bin.join("mods/Second.dll").is_file());

    w.app.restore("").unwrap();
    let left: Vec<_> = fs::read_dir(&bin).unwrap().flatten().collect();
    assert_eq!(left.len(), 1, "only the game is left");
}

#[test]
fn a_shared_file_is_found_without_a_key_or_catalogue() {
    let w = world();
    let wanted: SharedMod = serde_json::from_str(
        r#"{"id":77,"name":"Winch","file":1234,"version":"2.0","enabled":true}"#,
    )
    .unwrap();
    let (entry, record) = w.app.look_up_file(&wanted).unwrap();
    assert_eq!((entry.file_id, entry.version.as_str()), (1234, "2.0"));
    assert!(entry.download_url.ends_with("/mods/77/files/1234/download"));
    assert!(record.is_none());
}

#[test]
fn each_profile_plays_its_own_version() {
    let w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Update(Some(&first)));
    let second = w.add_profile("Co-op");
    w.app
        .edit(|l| l.add_to_profile(&second, "modio-7"))
        .unwrap();
    w.app.set_pinned("modio-7", true).unwrap();
    w.publish(2);
    w.select(&first);

    // Updated from the first profile. The pinned one keeps its files.
    w.install_version(2, Reach::Update(Some(&first)));
    assert_eq!(w.version_in(&first), (2, false));
    assert_eq!(w.version_in(&second), (1, true));
    assert_eq!(w.folders(), ["modio-7@1", "modio-7@2"]);
    for (profile, xml) in [(&first, "<Truck v=\"2\"/>"), (&second, "<Truck v=\"1\"/>")] {
        w.select(profile);
        w.app.begin_session(true).unwrap();
        assert_eq!(w.game_file(TRUCK), xml);
        w.app.restore("").unwrap();
    }

    // The second profile is active and pinned.
    assert!(w.app.install_modio(7).unwrap_err().contains("pinned"));
    // Version 3 is not here, so trying to get it would show up as a failure.
    w.publish(3);
    let result = w.app.update_all().unwrap();
    assert!(result.installed.is_empty() && result.failed.is_empty());
    assert_eq!(w.version_in(&second), (1, true));
    w.publish(2);
    // Unpinned, it follows. Version 2 is here already, so nothing is downloaded.
    w.app.set_pinned("modio-7", false).unwrap();
    assert_eq!(w.app.update_all().unwrap().installed, ["T"]);
    assert_eq!(w.version_in(&second), (2, false));
    assert_eq!(w.folders(), ["modio-7@2"]);
}

#[test]
fn choosing_a_version_pins_an_older_one() {
    let w = world();
    let first = w.app.state().active_profile_id;
    w.publish(3);
    w.install_version(3, Reach::Update(Some(&first)));
    let second = w.add_profile("Other");
    w.install_version(1, Reach::Only(&second, Some(true)));
    let third = w.add_profile("Third");
    w.app.edit(|l| l.add_to_profile(&third, "modio-7")).unwrap();
    assert_eq!(w.version_in(&third), (3, false));

    w.app.install_version(7, 1, "v1").unwrap();
    assert_eq!(w.version_in(&third), (1, true));
    assert_eq!(w.version_in(&first), (3, false));
    // The newest one ends the pin again: from here on the mod is kept up to date.
    w.app.install_version(7, 3, "v3").unwrap();
    assert_eq!(w.version_in(&third), (3, false));
    assert_eq!(w.version_in(&second), (1, true));

    // A version whose files are damaged is not used as it is.
    fs::remove_file(w.app.data.join("mods/modio-7@1/plan.json")).unwrap();
    let item = w.app.state().library.into_iter().find(|m| m.file_id == 1);
    assert!(!w.app.is_intact(&item.unwrap()));
}

#[test]
fn pinning_during_a_download_keeps_the_version() {
    let w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Update(Some(&first)));
    w.publish(2);
    let reach = w.app.reach_of_choice(&first, 7, 2);
    w.app.set_pinned("modio-7", true).unwrap();
    w.install_version(2, reach);
    assert_eq!(w.version_in(&first), (1, true));
    assert_eq!(w.folders(), ["modio-7@1"]);
}

#[test]
fn a_version_on_this_pc_needs_nothing_from_modio() {
    let w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Only(&first, None));
    let second = w.add_profile("Other");
    w.install_version(2, Reach::Only(&second, None));
    w.select(&first);
    // The author has withdrawn the file for this platform.
    w.publish(3);
    let mut entry = w.app.catalog.get(7).unwrap();
    entry.download_url.clear();
    w.app.catalog.save(&[entry]).unwrap();
    let result = w.app.update_all().unwrap();
    assert!(result.failed.is_empty(), "{:?}", result.failed[0].error);
    assert_eq!(w.version_in(&first), (2, false));
}

#[test]
fn the_picker_works_without_a_key() {
    let w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Only(&first, Some(true)));
    w.publish(4);
    let list = w.app.mod_versions(7);
    if modio::built_in_key().is_none() {
        assert!(list.problem.contains("API key"), "{}", list.problem);
    }
    let seen: Vec<_> = list
        .versions
        .iter()
        .map(|v| (v.file_id, v.version.as_str(), v.is_newest, v.is_installed))
        .collect();
    assert_eq!(seen, [(4, "v4", true, false), (1, "v1", false, true)]);
}

#[test]
fn an_import_leaves_other_profiles_alone() {
    let w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Only(&first, Some(true)));
    let pinned = w.app.export_profile(&first).unwrap();
    w.app.set_pinned("modio-7", false).unwrap();
    let loose = w.app.export_profile(&first).unwrap();
    let keeper = w.add_profile("Keeper");
    w.app
        .edit(|l| l.add_to_profile(&keeper, "modio-7"))
        .unwrap();
    w.app.set_pinned("modio-7", true).unwrap();
    w.install_version(2, Reach::Update(Some(&first)));

    for (code, is_pinned) in [(&pinned, true), (&loose, false)] {
        let result = w.app.import_profile(code, "Shared").unwrap();
        assert!(result.notes.is_empty() && result.failed.is_empty());
        let shared = w.app.state().active_profile_id;
        assert_eq!(w.version_in(&shared), (1, is_pinned));
    }
    assert_eq!(w.version_in(&first), (2, false));
}

#[test]
fn unused_versions_are_deleted_when_nothing_uses_their_files() {
    let w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Update(Some(&first)));
    let old = w.app.data.join("mods/modio-7@1/files/a file in use");
    let held = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .share_mode(0)
        .open(&old)
        .unwrap();
    w.install_version(2, Reach::Update(Some(&first)));
    assert_eq!(w.folders(), ["modio-7@1", "modio-7@2"], "locked");
    drop(held);

    // Not during a session: the game's folder can hold links to the files.
    w.app.begin_session(true).unwrap();
    w.app.clean_up();
    assert_eq!(w.folders().len(), 2);
    w.app.restore("").unwrap();
    w.app.clean_up();
    assert_eq!(w.folders(), ["modio-7@2"]);

    // Installed again while its old folder is still there: neither is lost.
    w.app
        .edit(|l| {
            l.discarded = vec![String::new(), "..".into(), "modio-7@2".into(), "x/y".into()];
            Ok(())
        })
        .unwrap();
    w.app.clean_up();
    assert_eq!(w.folders(), ["modio-7@2"]);
    assert!(lock(&w.app.library).discarded.is_empty());
    w.install_version(2, Reach::Update(Some(&first)));
    assert_eq!(w.folders(), ["modio-7@2-2"]);
    w.app.begin_session(true).unwrap();
    assert_eq!(w.game_file(TRUCK), "<Truck v=\"2\"/>");
    w.app.restore("").unwrap();
}

#[test]
fn removing_from_one_profile_leaves_the_others() {
    let w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Only(&first, Some(true)));
    let second = w.add_profile("Other");
    w.install_version(2, Reach::Update(Some(&second)));
    w.app.remove_mod("modio-7", false).unwrap();
    assert_eq!(w.version_in(&first), (1, true));
    assert_eq!(w.folders(), ["modio-7@1"]);
    w.select(&first);
    // The last profile that has it: the same as uninstalling.
    assert!(w
        .app
        .remove_mod("modio-7", false)
        .unwrap()
        .library
        .is_empty());
    assert!(w.folders().is_empty());
    assert!(w.app.remove_mod("modio-7", true).is_err());
}

#[test]
fn a_library_from_before_there_were_versions_can_be_played() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/b.xml", "<B/>")]);
    w.app.import_local(&zip, true).unwrap();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Update(Some(&first)));
    // The way the version before this one kept it.
    let mods = w.app.data.join("mods");
    fs::rename(mods.join("modio-7@1"), mods.join("modio-7")).unwrap();
    let state = w.app.data.join("state.json");
    let mut json: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("discarded");
    for item in json["mods"].as_array_mut().unwrap() {
        item.as_object_mut().unwrap().remove("folder");
    }
    for entry in json["profiles"][0]["mods"].as_array_mut().unwrap() {
        entry.as_object_mut().unwrap().remove("fileId");
        entry.as_object_mut().unwrap().remove("pinned");
    }
    fs::write(&state, json.to_string()).unwrap();

    let app = App::new(
        w.app.data.clone(),
        w.app.documents.clone(),
        "SnowMan test".into(),
        Box::new(|_| {}),
    )
    .unwrap();
    let w = World { dir: w.dir, app };
    assert_eq!(w.version_in(&first), (1, false));
    w.app.begin_session(true).unwrap();
    assert_eq!(w.game_file(TRUCK), "<Truck v=\"1\"/>");
    assert_eq!(w.game_file("[media]/classes/trucks/b.xml"), "<B/>");
    w.app.restore("").unwrap();
    // An update replaces the old folder too.
    w.install_version(2, Reach::Update(Some(&first)));
    assert!(!mods.join("modio-7").exists() && mods.join("modio-7@2").exists());
}

#[test]
fn a_pin_and_a_subscription_in_the_game_exclude_each_other() {
    let w = world();
    w.app.import_game_mods().unwrap();
    w.app.set_pinned("modio-5", true).unwrap();
    w.app.begin_session(true).unwrap();
    w.app.restore("").unwrap();
    // The game updates its own copy, which it would then use whatever SnowMan has.
    let game = w.dir.path().join("docs/Mods/.modio/mods/5/modio.json");
    fs::write(&game, r#"{"id":5,"name":"Game mod","modfile":{"id":2}}"#).unwrap();
    let error = w.app.begin_session(true).unwrap_err();
    assert!(
        error.contains("Game mod") && error.contains("nsubscribe"),
        "{error}"
    );
    assert_eq!(w.app.session().phase, SessionPhase::Idle);
    assert!(w.app.preview_deploy().unwrap().warnings[0].contains("Game mod"));
    w.app.set_pinned("modio-5", false).unwrap();
    w.app.begin_session(true).unwrap();
    w.app.restore("").unwrap();
}

#[test]
fn mods_are_analysed_again_when_the_game_changes() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    w.app.import_local(&zip, true).unwrap();
    let plan = w
        .app
        .mod_folder(&w.app.state().library[0])
        .join("plan.json");
    let pak = w.dir.path().join("game/preload/paks/client/initial.pak");
    let update_game = |seconds: u64| {
        let file = fs::OpenOptions::new().write(true).open(&pak).unwrap();
        let time = std::time::UNIX_EPOCH + Duration::from_secs(seconds);
        file.set_modified(time).unwrap();
    };
    let mut watch = GameWatch::default();
    w.app.watch_game_version(&mut watch);
    w.app.watch_game_version(&mut watch);
    let first = fs::read(&plan).unwrap();

    update_game(1_000_000_000);
    w.app.watch_game_version(&mut watch);
    assert_eq!(fs::read(&plan).unwrap(), first, "it may still be changing");
    w.app.watch_game_version(&mut watch);
    let second = fs::read(&plan).unwrap();
    assert_ne!(second, first);

    // Another pak can come last. While something still writes it, nothing is analysed.
    let other = pak.with_file_name("shared_late.pak");
    let writing = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&other)
        .unwrap();
    for _ in 0..3 {
        w.app.watch_game_version(&mut watch);
    }
    assert_eq!(fs::read(&plan).unwrap(), second, "a pak is being written");
    drop(writing);
    for _ in 0..3 {
        w.app.watch_game_version(&mut watch);
    }
    let last = fs::read(&plan).unwrap();
    assert_ne!(last, second);
    let second = last;

    // Our own changes are not an update.
    w.app.begin_session(true).unwrap();
    for _ in 0..3 {
        w.app.watch_game_version(&mut watch);
    }
    assert_eq!(fs::read(&plan).unwrap(), second);
    w.app.restore("").unwrap();
    for _ in 0..3 {
        w.app.watch_game_version(&mut watch);
    }
    assert_eq!(fs::read(&plan).unwrap(), second);
}

#[test]
fn reads_the_logs_in_the_list_and_nothing_else() {
    let w = world();
    let zip = w.archive(
        "Walk Mode.zip",
        &[
            ("mods/WalkMode.dll", "MZ"),
            ("mods/WalkMode/WalkMode.ini", "[keys]"),
            ("dinput8.dll", "MZ"),
        ],
    );
    let state = w.app.import_local(&zip, true).unwrap();
    assert_eq!(state.library[0].plan.strategy, Strategy::GameDir);
    let at = w.dir.path().join("game/Sources/Bin/mods/WalkMode");
    fs::create_dir_all(&at).unwrap();
    fs::write(at.join("WalkMode.log"), "unknown game version").unwrap();

    let logs = w.app.list_logs();
    let log = logs.iter().find(|l| l.name == "WalkMode.log").unwrap();
    assert_eq!(log.mods, ["Walk Mode"]);
    assert_eq!(
        w.app.read_log(&log.id).unwrap().text,
        "unknown game version"
    );
    let own = logs.iter().find(|l| l.name == "snowman.log").unwrap();
    assert!(w.app.read_log(&own.id).unwrap().text.contains("started"));

    let other = w.dir.path().join("data/state.json");
    assert!(other.is_file());
    assert!(w.app.read_log(&other.to_string_lossy()).is_err());
    let detour = at.join("..\\WalkMode\\WalkMode.log");
    assert!(w.app.read_log(&detour.to_string_lossy()).is_err());
}

#[test]
fn two_versions_of_a_mod_are_one_owner_of_a_log() {
    let w = world();
    let import = |name: &str, dll: &str| {
        let files = [
            ("dinput8.dll", "MZ"),
            (dll, "MZ"),
            ("mods/Shared/data.ini", "[a]"),
        ];
        let count = if name == "Walk Mode.zip" { 3 } else { 2 };
        let zip = w.archive(name, &files[..count]);
        w.app.import_local(&zip, true).unwrap()
    };
    let walk = import("Walk Mode.zip", "mods/WalkMode.dll").library[0].clone();
    import("Other.zip", "mods/Other.dll");
    // Another profile keeps an older version, from before the mod was renamed.
    let mut old = walk.clone();
    old.file_id = walk.file_id - 1;
    old.name = "Walking".into();
    old.folder = "walk-mode-old".into();
    let mods = w.dir.path().join("data/mods");
    fs::create_dir_all(mods.join(&old.folder)).unwrap();
    fs::copy(
        mods.join(&walk.folder).join("plan.json"),
        mods.join(&old.folder).join("plan.json"),
    )
    .unwrap();
    w.app
        .edit(|l| {
            l.mods.push(old);
            Ok(())
        })
        .unwrap();

    let at = w.dir.path().join("game/Sources/Bin/mods");
    fs::create_dir_all(at.join("Shared")).unwrap();
    fs::write(at.join("WalkMode.log"), "by name").unwrap();
    fs::write(at.join("Shared/session.log"), "by folder").unwrap();
    let logs = w.app.list_logs();
    for name in ["WalkMode.log", "session.log"] {
        let log = logs.iter().find(|l| l.name == name).unwrap();
        assert_eq!(log.mods, ["Walk Mode"], "{name}");
    }
}
