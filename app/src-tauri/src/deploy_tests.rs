use super::*;
use crate::pak::tests::write_pak;
use crate::reshade::tests::{ADD_ON, NORMAL};
use std::collections::HashMap;

struct World {
    dir: tempfile::TempDir,
    game: GameFolders,
}

/// Restores while no other game runs.
fn restore(data: &Path) -> Result<Vec<String>> {
    super::restore(data, &InUse::default()).map(|restored| restored.notes)
}

/// Another game runs, which has its own profile file.
fn other_runs() -> InUse {
    InUse {
        mods_folder: true,
        profiles: vec!["E:\\user_profile.dat".into()],
        ..InUse::default()
    }
}

fn owner() -> JournalGame {
    JournalGame {
        store: StoreId::Epic,
        install_path: "E:\\SnowRunner".into(),
    }
}

const TRUCK: &[u8] =
    b"<Truck>\r\n\t<Fuel x=\"1\"/>\r\n\t<Gap/>\r\n\t<Gap2/>\r\n\t<Gear y=\"1\"/>\r\n</Truck>\r\n";

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let game = GameFolders {
            paks: dir.path().join("game/paks"),
            bin: dir.path().join("game/bin"),
        };
        fs::create_dir_all(&game.paks).unwrap();
        fs::create_dir_all(&game.bin).unwrap();
        fs::create_dir_all(dir.path().join("data")).unwrap();
        fs::create_dir_all(dir.path().join("game/docs/.modio/mods/5")).unwrap();
        fs::write(dir.path().join("game/docs/.modio/mods/5/own.pak"), "own").unwrap();
        write_pak(
            &game.paks.join("initial.pak"),
            &[
                ("[media]\\classes\\trucks\\a.xml", TRUCK),
                ("[media]\\classes\\trucks\\b.xml", b"<B/>"),
                ("[strings]\\strings_english.str", b"A \"1\"\r\n"),
            ],
        );
        fs::write(game.bin.join("SnowRunner.exe"), "exe").unwrap();
        fs::write(game.bin.join("existing.ini"), "before").unwrap();
        fs::write(
            dir.path().join("game/user_profile.cfg"),
            b"{\"UserProfile\":{\"areModsPermitted\":1,\"saveSlot\":3}}\0",
        )
        .unwrap();
        Self { dir, game }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn mod_with(&self, key: &str, files: &[(&str, &[u8], Target)]) -> DeployMod {
        let root = self.path("data/mods").join(key).join("files");
        let mut plan = Vec::new();
        for (source, bytes, target) in files {
            let path = root.join(source);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
            plan.push(PlanFile {
                source: (*source).into(),
                target: target.clone(),
            });
        }
        DeployMod {
            folder: key.into(),
            name: key.to_uppercase(),
            pinned: false,
            root,
            base_files: plan.len(),
            files: plan,
            modio_id: 77,
            modio_json: b"{\"id\":77}".to_vec(),
        }
    }

    fn apply(&self, mods: &[DeployMod]) -> Result<DeployPreview> {
        let prepared = prepare(mods, &self.game, true)?;
        let preview = prepared.preview.clone();
        let docs = self.path("game/docs");
        let config = self.path("game/user_profile.cfg");
        apply(
            prepared,
            &Places {
                data: &self.path("data"),
                game: &self.game,
                mods_path: docs.to_str().unwrap(),
                profile_config_path: config.to_str().unwrap(),
                owner: owner(),
                called: "the game",
            },
        )?;
        Ok(preview)
    }

    /// Everything the game can see; our own prepared copies are kept on purpose.
    fn state(&self) -> HashMap<PathBuf, u32> {
        let mut state = fingerprint(&self.path("game"));
        state.retain(|p, _| !p.to_string_lossy().contains(STASH));
        state
    }

    fn entry(&self, name: &str) -> Option<String> {
        let pak = Pak::open(&self.game.paks.join("initial.pak")).unwrap();
        let at = *pak.lookup().get(name)?;
        Some(String::from_utf8(pak.read(&pak.entries[at]).unwrap()).unwrap())
    }
}

fn initial(entry: &str) -> Target {
    Target::Pak {
        paks: vec!["initial.pak".into()],
        entry: entry.into(),
    }
}

const A: &str = "[media]/classes/trucks/a.xml";
const B: &str = "[media]/classes/trucks/b.xml";

fn truck(from: &str, to: &str) -> Vec<u8> {
    String::from_utf8(TRUCK.to_vec())
        .unwrap()
        .replace(from, to)
        .into_bytes()
}

fn one_of_each(world: &World) -> Vec<DeployMod> {
    vec![
        world.mod_with(
            "overlay",
            &[
                ("a.xml", &truck("x=\"1\"", "x=\"2\""), initial(A)),
                (
                    "new.xml",
                    b"<New/>",
                    initial("[media]/classes/trucks/new.xml"),
                ),
            ],
        ),
        world.mod_with(
            "reshade",
            &[
                (
                    "dxgi.dll",
                    b"dll",
                    Target::Game {
                        path: "dxgi.dll".into(),
                    },
                ),
                (
                    "e.ini",
                    b"after",
                    Target::Game {
                        path: "existing.ini".into(),
                    },
                ),
                (
                    "s.fx",
                    b"fx",
                    Target::Game {
                        path: "shaders/deep/s.fx".into(),
                    },
                ),
            ],
        ),
        world.mod_with(
            "truck",
            &[(
                "pc.pak",
                b"pak",
                Target::Modio {
                    file: "pc.pak".into(),
                },
            )],
        ),
    ]
}

#[test]
fn a_session_leaves_no_trace() {
    let world = World::new();
    let before = world.state();
    world.apply(&one_of_each(&world)).unwrap();

    assert!(world.entry(A).unwrap().contains("x=\"2\""));
    assert_eq!(
        world.entry("[media]/classes/trucks/new.xml").unwrap(),
        "<New/>"
    );
    assert!(world.game.bin.join("shaders/deep/s.fx").is_file());
    assert_eq!(
        fs::read(world.game.bin.join("existing.ini")).unwrap(),
        b"after"
    );
    assert!(world.path("game/docs/.modio/mods/77/pc.pak").is_file());
    assert!(world.path("game/docs/.modio/mods/77/modio.json").is_file());
    let profile = fs::read_to_string(world.path("game/user_profile.cfg")).unwrap();
    assert!(profile.contains("{\"modId\":77,\"modState\":true},{\"modId\":5,\"modState\":false}"));

    // Things that appear while playing.
    fs::write(world.game.bin.join("ReShade.log"), "log").unwrap();
    assert_eq!(restore(&world.path("data")).unwrap(), Vec::<String>::new());
    assert_eq!(world.state(), before);
    assert!(!world.game.bin.join("shaders").exists());
    assert!(!has_journal(&world.path("data")));
    assert_eq!(
        fs::read_to_string(kept_reshade_log(&world.path("data"), &world.game.bin)).unwrap(),
        "log",
        "it can still be read after the session"
    );

    // The library is complete, so a second session works as well.
    world.apply(&one_of_each(&world)).unwrap();
    assert!(
        !world.game.bin.join("ReShade.log").exists(),
        "the kept log is not put into the game"
    );
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
}

#[test]
fn an_interrupted_deploy_is_undone_from_any_point() {
    let world = World::new();
    let before = world.state();
    world.apply(&one_of_each(&world)).unwrap();
    // As if the power had failed half-way: some changes were made, others were not.
    fs::remove_file(world.game.bin.join("dxgi.dll")).unwrap();
    fs::remove_dir_all(world.path("game/docs/.modio/mods/77")).unwrap();
    let mut pak = fs::OpenOptions::new()
        .append(true)
        .open(world.game.paks.join("initial.pak"))
        .unwrap();
    pak.write_all(b"torn").unwrap();
    drop(pak);
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
}

#[test]
fn a_failed_deploy_puts_everything_back() {
    let world = World::new();
    let before = world.state();
    let mods = one_of_each(&world);
    let prepared = prepare(&mods, &world.game, true).unwrap();
    // This file disappears between preparing and applying, after the paks have been patched.
    fs::remove_file(mods[1].root.join("s.fx")).unwrap();
    let docs = world.path("game/docs");
    let config = world.path("game/user_profile.cfg");
    let data = world.path("data");
    let places = Places {
        data: &data,
        game: &world.game,
        mods_path: docs.to_str().unwrap(),
        profile_config_path: config.to_str().unwrap(),
        owner: owner(),
        called: "the game",
    };
    assert!(apply(prepared, &places).is_err());
    restore(&data).unwrap();
    assert!(!has_journal(&data));
    assert_eq!(world.state(), before);
}

#[test]
fn a_locked_file_is_restored_on_the_next_attempt() {
    let world = World::new();
    let before = world.state();
    world.apply(&one_of_each(&world)).unwrap();
    let dll = world.game.bin.join("dxgi.dll");
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&dll)
            .unwrap();
        assert!(restore(&world.path("data")).is_err());
        assert!(has_journal(&world.path("data")));
        assert!(
            world.apply(&[]).is_err(),
            "no new session before the old one is undone"
        );
        drop(lock);
    }
    restore(&world.path("data")).unwrap();
    assert!(!dll.exists());
    assert_eq!(world.state(), before);
}

#[test]
fn a_game_update_during_a_session_is_kept() {
    let world = World::new();
    world.apply(&one_of_each(&world)[..1]).unwrap();
    let path = world.game.paks.join("initial.pak");
    write_pak(&path, &[("[media]\\classes\\trucks\\a.xml", b"<Newer/>")]);
    let updated = fs::read(&path).unwrap();
    let notes = restore(&world.path("data")).unwrap();
    assert!(notes[0].contains("game update"));
    assert_eq!(fs::read(&path).unwrap(), updated);
}

#[test]
fn merges_two_mods_that_edit_different_lines() {
    let world = World::new();
    let first = world.mod_with(
        "first",
        &[("a.xml", &truck("x=\"1\"", "x=\"2\""), initial(A))],
    );
    let second = world.mod_with(
        "second",
        &[("a.xml", &truck("y=\"1\"", "y=\"3\""), initial(A))],
    );
    let preview = world.apply(&[first, second]).unwrap();
    let text = world.entry(A).unwrap();
    assert!(text.contains("x=\"2\"") && text.contains("y=\"3\""));
    assert_eq!(preview.conflicts.len(), 1);
    assert!(preview.conflicts[0].merged);
    assert_eq!(preview.conflicts[0].mods, ["FIRST", "SECOND"]);
}

#[test]
fn an_unchanged_copy_does_not_undo_another_mod() {
    let world = World::new();
    let first = world.mod_with(
        "first",
        &[("a.xml", &truck("x=\"1\"", "x=\"2\""), initial(A))],
    );
    let second = world.mod_with(
        "second",
        &[
            ("a.xml", &truck("\r\n", "\n"), initial(A)),
            ("b.xml", b"<B mod=\"1\"/>", initial(B)),
        ],
    );
    let preview = world.apply(&[first, second]).unwrap();
    assert!(world.entry(A).unwrap().contains("x=\"2\""));
    assert_eq!(world.entry(B).unwrap(), "<B mod=\"1\"/>");
    assert!(preview.conflicts.is_empty());
}

#[test]
fn an_option_replaces_the_file_of_its_own_mod() {
    let world = World::new();
    let mut item = world.mod_with(
        "one",
        &[
            ("base/b.xml", b"<Base/>", initial(B)),
            ("option/b.xml", b"<Option/>", initial(B)),
        ],
    );
    item.base_files = 1;
    let preview = world.apply(&[item]).unwrap();
    assert_eq!(world.entry(B).unwrap(), "<Option/>");
    assert!(preview.conflicts.is_empty());
}

#[test]
fn a_complete_pak_only_contributes_its_differences() {
    let world = World::new();
    let item = world.mod_with(
        "whole",
        &[(
            "initial.pak",
            b"",
            Target::WholePak {
                pak: "initial.pak".into(),
            },
        )],
    );
    write_pak(
        &item.root.join("initial.pak"),
        &[
            ("[media]\\classes\\trucks\\a.xml", TRUCK),
            ("[media]\\classes\\trucks\\b.xml", b"<B edited=\"1\"/>"),
            ("pak.load_list", b"old"),
        ],
    );
    let preview = world.apply(&[item]).unwrap();
    assert_eq!(preview.files, 1);
    assert_eq!(world.entry(B).unwrap(), "<B edited=\"1\"/>");
    assert!(world.entry("pak.load_list").is_none());
    assert!(world.entry("[strings]/strings_english.str").is_some());
}

#[test]
fn language_files_are_merged_by_key() {
    let world = World::new();
    let item = world.mod_with(
        "text",
        &[(
            "s.str",
            b"NEW \"2\"\r\n",
            initial("[strings]/strings_english.str"),
        )],
    );
    world.apply(&[item]).unwrap();
    assert_eq!(
        world.entry("[strings]/strings_english.str").unwrap(),
        "A \"1\"\r\nNEW \"2\"\r\n"
    );
}

#[test]
fn a_mod_the_game_manages_itself_is_only_switched_on() {
    let world = World::new();
    let before = world.state();
    let mut item = world.mod_with(
        "own",
        &[(
            "own.pak",
            b"other",
            Target::Modio {
                file: "own.pak".into(),
            },
        )],
    );
    item.modio_id = 5;
    world.apply(&[item]).unwrap();
    assert_eq!(
        fs::read(world.path("game/docs/.modio/mods/5/own.pak")).unwrap(),
        b"own"
    );
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
}

#[test]
fn two_options_of_one_mod_are_merged() {
    let world = World::new();
    let mut item = world.mod_with(
        "one",
        &[
            ("1/a.xml", &truck("x=\"1\"", "x=\"2\""), initial(A)),
            ("2/a.xml", &truck("y=\"1\"", "y=\"3\""), initial(A)),
        ],
    );
    item.base_files = 0;
    let preview = world.apply(&[item]).unwrap();
    let text = world.entry(A).unwrap();
    assert!(text.contains("x=\"2\"") && text.contains("y=\"3\""));
    assert!(preview.conflicts.is_empty());
}

fn in_game_folder(path: &str) -> Target {
    Target::Game { path: path.into() }
}

#[test]
fn nothing_is_written_outside_the_game_folder() {
    let world = World::new();
    for path in ["../up.dll", "a/../../up.dll", "C:/up.dll", "/up.dll", ""] {
        let item = world.mod_with("evil", &[("x.dll", b"x", in_game_folder(path))]);
        assert!(world.apply(&[item]).is_err(), "{path}");
        assert!(!has_journal(&world.path("data")));
    }
}

#[test]
fn the_later_mod_wins_whatever_the_case_of_its_file_name() {
    let world = World::new();
    let before = world.state();
    let mods = [
        world.mod_with("first", &[("a", b"first", in_game_folder("preset.ini"))]),
        world.mod_with("last", &[("a", b"last", in_game_folder("Preset.ini"))]),
    ];
    let preview = world.apply(&mods).unwrap();
    assert_eq!(preview.conflicts.len(), 1);
    assert_eq!(
        fs::read(world.game.bin.join("preset.ini")).unwrap(),
        b"last"
    );
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
}

#[test]
fn a_read_only_pak_stops_the_deploy_before_anything_changes() {
    let world = World::new();
    let before = world.state();
    let pak = world.game.paks.join("initial.pak");
    let mut permissions = pak.metadata().unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&pak, permissions).unwrap();
    let error = world.apply(&one_of_each(&world)).unwrap_err();
    assert!(error.contains("read-only"), "{error}");
    assert!(!has_journal(&world.path("data")));
    clear_read_only(&pak);
    assert_eq!(world.state(), before);
}

#[test]
fn a_failed_deploy_leaves_the_mods_own_settings_alone() {
    let world = World::new();
    let mods = one_of_each(&world);
    let prepared = prepare(&mods, &world.game, true).unwrap();
    // Fails before the game folder's files are written.
    fs::remove_file(mods[0].root.join("new.xml")).unwrap();
    let docs = world.path("game/docs");
    let config = world.path("game/user_profile.cfg");
    let places = Places {
        data: &world.path("data"),
        game: &world.game,
        mods_path: docs.to_str().unwrap(),
        profile_config_path: config.to_str().unwrap(),
        owner: owner(),
        called: "the game",
    };
    assert!(apply(prepared, &places).is_err());
    restore(&world.path("data")).unwrap();
    assert_eq!(fs::read(mods[1].root.join("e.ini")).unwrap(), b"after");
}

#[test]
fn settings_made_in_the_game_survive_the_session() {
    let world = World::new();
    let before = world.state();
    let mods = one_of_each(&world);
    world.apply(&mods).unwrap();
    fs::write(world.game.bin.join("existing.ini"), "tuned").unwrap();
    fs::write(world.game.bin.join("ReShade.ini"), "made by ReShade").unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
    assert_eq!(fs::read(mods[1].root.join("e.ini")).unwrap(), b"tuned");

    world.apply(&mods).unwrap();
    assert_eq!(
        fs::read(world.game.bin.join("ReShade.ini")).unwrap(),
        b"made by ReShade"
    );
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
}

fn beside_the_game(path: &str) -> Target {
    Target::Game { path: path.into() }
}

/// Like Luma, which brings a library of its own.
fn add_on(world: &World) -> DeployMod {
    let files: [(&str, &[u8], Target); 3] = [
        ("Hud.addon64", b"code", beside_the_game("Hud.addon64")),
        ("Hud.ini", b"size=1", beside_the_game("Hud.ini")),
        ("Hud/help.dll", b"code", beside_the_game("Hud/help.dll")),
    ];
    world.mod_with("hud", &files)
}

#[test]
fn a_session_with_an_add_on_leaves_the_players_reshade_alone() {
    let world = World::new();
    let bin = &world.game.bin;
    fs::write(bin.join("DXGI.dll"), ADD_ON).unwrap();
    let before = world.state();
    let mods = [add_on(&world)];
    world.apply(&mods).unwrap();
    assert!(bin.join("Hud/help.dll").is_file());
    fs::write(bin.join("Hud.ini"), "size=2").unwrap();
    fs::write(bin.join("ReShade.ini"), "the player's").unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(
        fs::read(bin.join("ReShade.ini")).unwrap(),
        b"the player's",
        "it belongs to the ReShade that stays"
    );
    fs::remove_file(bin.join("ReShade.ini")).unwrap();
    assert_eq!(world.state(), before);
    assert_eq!(fs::read(mods[0].root.join("Hud.ini")).unwrap(), b"size=2");
}

#[test]
fn an_unused_reshade_does_not_count_as_the_players() {
    let world = World::new();
    let bin = &world.game.bin;
    fs::write(bin.join("ReShade64.dll"), NORMAL).unwrap();
    fs::write(bin.join("dxgi.dll"), NORMAL).unwrap();
    let before = world.state();
    let files = [("dxgi.dll", ADD_ON, beside_the_game("dxgi.dll"))];
    let mods = [add_on(&world), world.mod_with("shade", &files)];
    world.apply(&mods).unwrap();
    fs::write(bin.join("ReShade.ini"), "of the mod").unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
    world.apply(&mods).unwrap();
    assert_eq!(fs::read(bin.join("ReShade.ini")).unwrap(), b"of the mod");
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
}

#[test]
fn the_files_of_a_second_reshade_leave_the_game_as_well() {
    // Epic's overlay is a program of its own. ReShade loads there too, where the first names are taken.
    let world = World::new();
    let bin = &world.game.bin;
    fs::write(bin.join("ReShade.log3"), "the player's").unwrap();
    let before = world.state();
    let mods = one_of_each(&world);
    world.apply(&mods).unwrap();
    for name in ["ReShade.log1", "ReShade.log3", "ReShade.log10"] {
        fs::write(bin.join(name), "the player's").unwrap();
    }
    fs::write(bin.join("ReShade2.ini"), "of the overlay").unwrap();
    assert_eq!(restore(&world.path("data")).unwrap(), Vec::<String>::new());
    assert_eq!(world.state(), before);

    world.apply(&mods).unwrap();
    assert_eq!(
        fs::read(bin.join("ReShade2.ini")).unwrap(),
        b"of the overlay"
    );
    assert!(!bin.join("ReShade.log1").exists());
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
}

#[test]
fn an_unplugged_drive_keeps_the_journal() {
    let Some(free) = ('D'..='Z')
        .rev()
        .map(|letter| format!("{letter}:\\"))
        .find(|root| !Path::new(root).exists())
    else {
        return;
    };
    let world = World::new();
    world.apply(&one_of_each(&world)[..1]).unwrap();
    let journal = world.path("data").join(JOURNAL);
    let text = fs::read_to_string(&journal).unwrap();
    let real = serde_json::to_string(&world.game.paks.join("initial.pak")).unwrap();
    let gone = serde_json::to_string(&format!("{free}game\\initial.pak")).unwrap();
    assert!(text.contains(&real));
    fs::write(&journal, text.replace(&real, &gone)).unwrap();
    let error = restore(&world.path("data")).unwrap_err();
    assert!(error.contains("not connected"), "{error}");
    assert!(has_journal(&world.path("data")));
}

#[test]
fn says_when_the_games_own_copy_is_used() {
    let world = World::new();
    let target = Target::Modio {
        file: "own.pak".into(),
    };
    let mut item = world.mod_with("own", &[("own.pak", b"newer", target)]);
    item.modio_id = 5;
    let prepared = prepare(&[item], &world.game, true).unwrap();
    let docs = world.path("game/docs");
    let notes = describe_game_copies(&prepared, docs.to_str().unwrap(), false);
    assert!(notes[0].starts_with("OWN"));
    assert!(describe_game_copies(&prepared, docs.to_str().unwrap(), true).is_empty());
}

#[test]
fn mods_from_the_games_own_browser_are_off_during_a_session() {
    let world = World::new();
    let config = world.path("game/user_profile.cfg");
    let on = b"{\"UserProfile\":{\"modStateList\":[{\"modId\":5,\"modState\":true}]}}\0";
    fs::write(&config, on).unwrap();
    // With only an overlay, and without any mods.
    for mods in [&one_of_each(&world)[..1], &[]] {
        world.apply(mods).unwrap();
        assert!(fs::read_to_string(&config).unwrap().contains("false"));
        assert!(has_journal(&world.path("data")));
        restore(&world.path("data")).unwrap();
        assert_eq!(fs::read(&config).unwrap(), on);
    }
    fs::write(&config, "unreadable").unwrap();
    world.apply(&[]).unwrap();
    assert!(!has_journal(&world.path("data")), "nothing to undo");
}

#[test]
fn giving_up_still_undoes_what_it_can() {
    let world = World::new();
    let data = world.path("data");
    let own = world.path("game/Sources/Bin/dxgi.dll");
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::create_dir_all(data.join("backups/session")).unwrap();
    fs::write(&own, "mod").unwrap();
    fs::write(data.join("backups/session/0000"), "own").unwrap();
    let missing = ('E'..='Z')
        .map(|letter| PathBuf::from(format!("{letter}:\\")))
        .find(|root| !root.exists())
        .unwrap();
    let journal = Journal {
        ops: vec![
            Op::File {
                path: own.clone(),
                backup: Some(data.join("backups/session/0000")),
                source: None,
            },
            Op::Folder {
                path: missing.join("game"),
                made: None,
            },
        ],
        game: None,
        is_complete: true,
        notes: Vec::new(),
    };
    write_journal(&data, &journal).unwrap();
    assert!(restore(&data).is_err());
    assert_eq!(fs::read_to_string(&own).unwrap(), "mod");

    forget(&data).unwrap();
    assert!(!has_journal(&data));
    assert_eq!(fs::read_to_string(&own).unwrap(), "own");
    assert!(!data.join("backups/session").exists());
    let kept: Vec<_> = fs::read_dir(data.join("backups"))
        .unwrap()
        .map(|e| e.unwrap().path().join("0000"))
        .filter(|p| p.is_file())
        .collect();
    assert_eq!(kept.len(), 1);
}

/// Like Luma, which compiles its shaders into its own folder.
fn mod_with_a_folder(world: &World) -> [DeployMod; 1] {
    let to = |path: &str| Target::Game { path: path.into() };
    let files: [(&str, &[u8], Target); 3] = [
        ("a.fx", b"source", to("Shade/Global/a.fx")),
        ("s.ini", b"size=1", to("Shade/s.ini")),
        ("help.dll", b"code", to("Shade/help.dll")),
    ];
    [world.mod_with("shade", &files)]
}

#[test]
fn what_a_mod_makes_in_its_folder_comes_back_with_it() {
    let world = World::new();
    let before = world.state();
    let mods = mod_with_a_folder(&world);
    let made = world.game.bin.join("Shade");
    world.apply(&mods).unwrap();
    fs::write(made.join("Global/a.cso"), "one").unwrap();
    fs::create_dir_all(made.join("New/Deep")).unwrap();
    fs::write(made.join("New/Deep/b.txt"), "two").unwrap();
    fs::write(made.join("s.ini"), "size=2").unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
    assert!(!made.exists());

    // Another mod does not get them.
    world.apply(&one_of_each(&world)).unwrap();
    assert!(!made.exists());
    restore(&world.path("data")).unwrap();

    world.apply(&mods).unwrap();
    let read = |name: &str| fs::read_to_string(made.join(name)).unwrap();
    assert_eq!(read("Global/a.cso"), "one");
    assert_eq!(read("New/Deep/b.txt"), "two");
    assert_eq!(read("s.ini"), "size=2");
    // What the mod changes and deletes stays so.
    fs::write(made.join("Global/a.cso"), "three").unwrap();
    fs::remove_file(made.join("New/Deep/b.txt")).unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
    world.apply(&mods).unwrap();
    assert_eq!(read("Global/a.cso"), "three");
    assert!(!made.join("New/Deep/b.txt").exists());
}

#[test]
fn a_file_of_the_mod_goes_before_one_that_it_once_made() {
    let world = World::new();
    let before = world.state();
    let made = world.game.bin.join("Shade/Global/a.cso");
    world.apply(&mod_with_a_folder(&world)).unwrap();
    fs::write(&made, "compiled").unwrap();
    restore(&world.path("data")).unwrap();

    let to = Target::Game {
        path: "shade/global/A.cso".into(),
    };
    let update = [world.mod_with("update", &[("a.cso", b"shipped", to)])];
    world.apply(&update).unwrap();
    assert_eq!(fs::read(&made).unwrap(), b"shipped");
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);

    // It is still there for the mod that made it.
    world.apply(&mod_with_a_folder(&world)).unwrap();
    assert_eq!(fs::read(&made).unwrap(), b"compiled");
}

#[test]
fn a_start_that_was_cut_off_does_not_lose_what_a_mod_made() {
    let world = World::new();
    let before = world.state();
    let mods = mod_with_a_folder(&world);
    let made = world.game.bin.join("Shade/Global/a.cso");
    world.apply(&mods).unwrap();
    fs::write(&made, "compiled").unwrap();
    restore(&world.path("data")).unwrap();

    // The same mod's last file cannot be read, so the start fails half-way.
    let prepared = prepare(&mods, &world.game, true).unwrap();
    fs::remove_file(mods[0].root.join("s.ini")).unwrap();
    let (docs, config) = (world.path("game/docs"), world.path("game/user_profile.cfg"));
    let places = Places {
        data: &world.path("data"),
        game: &world.game,
        mods_path: docs.to_str().unwrap(),
        profile_config_path: config.to_str().unwrap(),
        owner: owner(),
        called: "the game",
    };
    assert!(apply(prepared, &places).is_err());
    // As if the power had failed while it was copied back.
    fs::create_dir_all(made.parent().unwrap()).unwrap();
    fs::write(&made, "com").unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);

    fs::write(mods[0].root.join("s.ini"), "size=1").unwrap();
    world.apply(&mods).unwrap();
    assert_eq!(fs::read(&made).unwrap(), b"compiled");
}

#[test]
fn nothing_is_taken_from_a_folder_with_somebody_elses_library() {
    let world = World::new();
    let mods = mod_with_a_folder(&world);
    let made = world.game.bin.join("Shade");
    world.apply(&mods).unwrap();
    fs::write(made.join("other.dll"), "of an update").unwrap();
    fs::write(made.join("other.json"), "its data").unwrap();
    for _ in 0..2 {
        restore(&world.path("data")).unwrap();
        assert_eq!(fs::read(made.join("other.dll")).unwrap(), b"of an update");
        assert_eq!(fs::read(made.join("other.json")).unwrap(), b"its data");
        assert!(!made.join("Global").exists());
        assert!(!made.join("help.dll").exists());
        world.apply(&mods).unwrap();
        assert_eq!(fs::read(made.join("other.json")).unwrap(), b"its data");
    }
}

#[test]
fn a_folder_that_two_mods_spell_differently_is_one_folder() {
    let world = World::new();
    let before = world.state();
    let to = Target::Game {
        path: "shade/z.fx".into(),
    };
    let [first] = mod_with_a_folder(&world);
    let mods = [first, world.mod_with("other", &[("z.fx", b"z", to)])];
    world.apply(&mods).unwrap();
    fs::write(world.game.bin.join("Shade/s.ini"), "size=2").unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
    assert_eq!(fs::read(mods[0].root.join("s.ini")).unwrap(), b"size=2");
    // The other mod does not get the files of the first one.
    world.apply(&mods[1..]).unwrap();
    let files = fs::read_dir(world.game.bin.join("Shade")).unwrap();
    assert_eq!(files.count(), 1);
}

#[test]
fn a_mods_own_file_that_is_still_open_is_not_taken_for_one_that_it_made() {
    use std::os::windows::fs::OpenOptionsExt;
    let world = World::new();
    let before = world.state();
    let mods = mod_with_a_folder(&world);
    let made = world.game.bin.join("Shade");
    world.apply(&mods).unwrap();
    fs::write(made.join("a.txt"), "made").unwrap();
    let mut options = fs::OpenOptions::new();
    let held = options
        .read(true)
        .share_mode(1)
        .open(made.join("Global/a.fx"));
    assert!(restore(&world.path("data")).is_err());
    drop(held);
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
    let kept = made_by_mods(&world.path("data"), &world.game.bin).join("Shade");
    let names: Vec<_> = files_below(&kept).unwrap();
    assert_eq!(names, [PathBuf::from("a.txt")]);
}

#[test]
fn a_power_cut_after_the_files_came_back_loses_none() {
    let world = World::new();
    let before = world.state();
    let mods = mod_with_a_folder(&world);
    let made = world.game.bin.join("Shade");
    world.apply(&mods).unwrap();
    fs::write(made.join("a.txt"), "made").unwrap();
    restore(&world.path("data")).unwrap();
    let kept = made_by_mods(&world.path("data"), &world.game.bin).join("Shade/a.txt");
    assert!(kept.is_file());

    // Before the start is complete.
    world.apply(&mods).unwrap();
    fs::create_dir_all(kept.parent().unwrap()).unwrap();
    fs::write(&kept, "made").unwrap();
    fs::write(made.join("a.txt"), "ma").unwrap();
    let journal = world.path("data").join(JOURNAL);
    let text = fs::read_to_string(&journal).unwrap();
    let torn = text.replace("\"isComplete\": true", "\"isComplete\": false");
    fs::write(&journal, torn).unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
    assert_eq!(fs::read(&kept).unwrap(), b"made");

    // After it, when the kept file is not deleted yet. Mods can mark their files as read-only.
    world.apply(&mods).unwrap();
    fs::create_dir_all(kept.parent().unwrap()).unwrap();
    fs::write(&kept, "made").unwrap();
    let mut permissions = kept.metadata().unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&kept, permissions).unwrap();
    fs::write(made.join("a.txt"), "changed").unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
    assert_eq!(fs::read(&kept).unwrap(), b"changed");
}

#[test]
fn a_folder_that_was_there_before_keeps_what_is_made_in_it() {
    let world = World::new();
    let made = world.game.bin.join("Shade");
    fs::create_dir_all(&made).unwrap();
    world.apply(&mod_with_a_folder(&world)).unwrap();
    fs::write(made.join("own.txt"), "own").unwrap();
    restore(&world.path("data")).unwrap();
    assert_eq!(fs::read(made.join("own.txt")).unwrap(), b"own");
}

#[test]
fn a_file_that_is_still_open_is_kept_at_the_next_attempt() {
    use std::os::windows::fs::OpenOptionsExt;
    let world = World::new();
    let before = world.state();
    let mods = mod_with_a_folder(&world);
    let made = world.game.bin.join("Shade");
    world.apply(&mods).unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(made.join(name), name).unwrap();
    }
    let mut options = fs::OpenOptions::new();
    let held = options.read(true).share_mode(1).open(made.join("b.txt"));
    let error = restore(&world.path("data")).unwrap_err();
    assert!(error.contains("b.txt"), "{error}");
    drop(held);
    restore(&world.path("data")).unwrap();
    assert_eq!(world.state(), before);
    world.apply(&mods).unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        assert_eq!(fs::read_to_string(made.join(name)).unwrap(), name);
    }
}

#[test]
fn a_library_that_an_update_replaced_is_kept() {
    let world = World::new();
    let (old, new) = (
        world.game.bin.join("old.dll"),
        world.game.bin.join("new.dll"),
    );
    let to = |path: &str| Target::Game { path: path.into() };
    let files: [(&str, &[u8], Target); 2] = [
        ("old.dll", b"mod", to("old.dll")),
        ("new.dll", b"mod", to("new.dll")),
    ];
    let mods = [world.mod_with("loader", &files)];
    fs::write(&old, "before").unwrap();

    // One replaces a file of the game, the other is new, and then the update brings both.
    world.apply(&mods).unwrap();
    fs::write(&old, "updated").unwrap();
    fs::write(&new, "updated").unwrap();
    let notes = restore(&world.path("data")).unwrap();
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(fs::read_to_string(&old).unwrap(), "updated");
    assert_eq!(fs::read_to_string(&new).unwrap(), "updated");
    fs::remove_file(&new).unwrap();

    // Without an update, and with a deploy that was cut off, everything is put back.
    for is_torn in [false, true] {
        fs::write(&old, "before").unwrap();
        world.apply(&mods).unwrap();
        if is_torn {
            fs::write(&old, "mo").unwrap();
            let journal = world.path("data").join(JOURNAL);
            let text = fs::read_to_string(&journal).unwrap();
            let torn = text.replace("\"isComplete\": true", "\"isComplete\": false");
            assert_ne!(text, torn);
            fs::write(&journal, torn).unwrap();
        }
        assert!(restore(&world.path("data")).unwrap().is_empty());
        assert_eq!(fs::read_to_string(&old).unwrap(), "before");
        assert!(!new.exists());
    }
}

#[test]
fn a_note_survives_a_second_attempt_at_restoring() {
    use std::os::windows::fs::OpenOptionsExt;
    let world = World::new();
    let to = |path: &str| Target::Game { path: path.into() };
    let files: [(&str, &[u8], Target); 2] = [
        ("a.dll", b"mod", to("a.dll")),
        ("b.dll", b"mod", to("b.dll")),
    ];
    let (a, b) = (world.game.bin.join("a.dll"), world.game.bin.join("b.dll"));
    fs::write(&a, "before").unwrap();
    fs::write(&b, "before").unwrap();
    world.apply(&[world.mod_with("loader", &files)]).unwrap();
    fs::write(&b, "updated").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&a)
        .unwrap();
    assert!(restore(&world.path("data")).is_err());
    let is_temp = |e: fs::DirEntry| e.file_name().to_string_lossy().contains("tmp");
    let mut entries = fs::read_dir(&world.game.bin).unwrap();
    assert!(
        !entries.any(|e| is_temp(e.unwrap())),
        "nothing extra is left"
    );
    drop(held);
    let notes = restore(&world.path("data")).unwrap();
    assert!(notes[0].contains("b.dll"), "{notes:?}");
    assert_eq!(fs::read_to_string(&a).unwrap(), "before");
    assert_eq!(fs::read_to_string(&b).unwrap(), "updated");
}

#[test]
fn the_shared_folder_waits_while_another_game_runs() {
    let world = World::new();
    let data = world.path("data");
    let before = world.state();
    world.apply(&one_of_each(&world)).unwrap();
    let is_shared = |path: &Path| path.starts_with(world.path("game/docs"));
    let shared = |state: HashMap<PathBuf, u32>| -> HashMap<PathBuf, u32> {
        state.into_iter().filter(|(p, _)| is_shared(p)).collect()
    };
    let own = |state: HashMap<PathBuf, u32>| -> HashMap<PathBuf, u32> {
        state.into_iter().filter(|(p, _)| !is_shared(p)).collect()
    };
    let during = world.state();
    assert_ne!(shared(during.clone()), shared(before.clone()));
    assert!(!is_only_mods_folder_left(&data));

    // Also a second time, as after a restart of SnowMan.
    for _ in 0..2 {
        assert!(super::restore(&data, &other_runs()).unwrap().is_waiting);
        assert_eq!(own(world.state()), own(before.clone()));
        assert_eq!(shared(world.state()), shared(during.clone()));
        assert!(has_journal(&data) && is_only_mods_folder_left(&data));
        assert_eq!(journal_game(&data), Some(owner()));
    }
    let restored = super::restore(&data, &InUse::default()).unwrap();
    assert!(!restored.is_waiting);
    assert_eq!(world.state(), before);
    assert!(!has_journal(&data));
}

#[test]
fn a_failure_is_not_mistaken_for_waiting() {
    use std::os::windows::fs::OpenOptionsExt;
    let world = World::new();
    let data = world.path("data");
    let before = world.state();
    world.apply(&one_of_each(&world)).unwrap();
    // The update replaced this one, which has to be told in the end.
    let pak = world.game.paks.join("initial.pak");
    write_pak(&pak, &[("[media]\\classes\\trucks\\a.xml", b"<Newer/>")]);
    let updated = fs::read(&pak).unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(world.game.bin.join("dxgi.dll"))
        .unwrap();
    assert!(super::restore(&data, &other_runs()).is_err());
    assert!(!is_only_mods_folder_left(&data));
    drop(held);
    let restored = super::restore(&data, &other_runs()).unwrap();
    assert!(restored.is_waiting && restored.notes[0].contains("game update"));
    let restored = super::restore(&data, &InUse::default()).unwrap();
    assert!(restored.notes[0].contains("game update"), "not forgotten");
    let mut after = world.state();
    assert_eq!(after.remove(&pak), Some(crc32fast::hash(&updated)));
    assert!(after.iter().all(|(path, sum)| before[path] == *sum));
}

#[test]
fn a_journal_without_a_game_is_from_an_older_snowman() {
    let world = World::new();
    let data = world.path("data");
    let before = world.state();
    world.apply(&one_of_each(&world)).unwrap();
    let path = data.join(JOURNAL);
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(json.as_object_mut().unwrap().remove("game").is_some());
    fs::write(&path, json.to_string()).unwrap();
    assert_eq!(journal_game(&data), None);
    restore(&data).unwrap();
    assert_eq!(world.state(), before);
}

#[test]
fn says_whether_the_profile_file_changed() {
    let world = World::new();
    let places_and = |mods: &[DeployMod]| {
        let docs = world.path("game/docs");
        let config = world.path("game/user_profile.cfg");
        let places = Places {
            data: &world.path("data"),
            game: &world.game,
            mods_path: docs.to_str().unwrap(),
            profile_config_path: config.to_str().unwrap(),
            owner: owner(),
            called: "the game",
        };
        let changed = apply(prepare(mods, &world.game, true).unwrap(), &places);
        restore(&world.path("data")).unwrap();
        changed.unwrap()
    };
    let mods = one_of_each(&world);
    assert!(!places_and(&mods[..1]));
    assert!(places_and(&mods));
}
