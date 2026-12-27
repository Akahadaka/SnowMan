use super::*;
use crate::pak::tests::write_pak;
use std::collections::HashMap;

struct World {
    dir: tempfile::TempDir,
    game: GameFolders,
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
            key: key.into(),
            name: key.to_uppercase(),
            root,
            files: plan,
            modio_id: 77,
            modio_json: b"{\"id\":77}".to_vec(),
        }
    }

    fn apply(&self, mods: &[DeployMod]) -> Result<DeployPreview> {
        let prepared = prepare(mods, &self.game.paks, true)?;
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

    // The library is complete, so a second session works as well.
    world.apply(&one_of_each(&world)).unwrap();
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
    let prepared = prepare(&mods, &world.game.paks, true).unwrap();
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
    };
    assert!(apply(prepared, &places).is_err());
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
    let item = world.mod_with(
        "one",
        &[
            ("base/b.xml", b"<Base/>", initial(B)),
            ("option/b.xml", b"<Option/>", initial(B)),
        ],
    );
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
