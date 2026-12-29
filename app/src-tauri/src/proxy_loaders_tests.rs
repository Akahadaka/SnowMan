use super::*;
use crate::analyse::PlanFile;
use crate::game_starter::tests::older;
use crate::pe::tests::write_library;

const DINPUT: &[&str] = &["DirectInput8Create"];
const VERSION: &[&str] = &["GetFileVersionInfoW", "VerQueryValueW"];
const WINMM: &[&str] = &["timeBeginPeriod"];
const POWRPROF: &[&str] = &["CallNtPowerInformation"];

struct World {
    dir: tempfile::TempDir,
    mods: Vec<DeployMod>,
    loaders: Vec<Loader>,
}

impl World {
    /// A game that needs the same libraries as the real one.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let game = write_library(
            &[],
            &[
                ("DINPUT8.dll", DINPUT),
                ("VERSION.dll", VERSION),
                ("WINMM.dll", WINMM),
                ("POWRPROF.dll", POWRPROF),
            ],
            b"",
        );
        fs::write(bin.join(PROCESS_NAME), game).unwrap();
        Self {
            dir,
            mods: Vec::new(),
            loaders: Vec::new(),
        }
    }

    fn bin(&self) -> PathBuf {
        self.dir.path().join("bin")
    }

    fn add(&mut self, mod_name: &str, loader: &str, bytes: &[u8], readme: &str) {
        let root = self.dir.path().join(mod_name);
        fs::create_dir_all(root.join("sub")).unwrap();
        let source = root.join("sub").join(loader);
        fs::write(&source, bytes).unwrap();
        fs::write(root.join("Readme.txt"), readme).unwrap();
        self.loaders.push(Loader {
            writer: self.mods.len(),
            name: loader.into(),
            source,
        });
        self.mods.push(DeployMod {
            folder: mod_name.into(),
            name: mod_name.into(),
            pinned: false,
            root,
            files: vec![PlanFile {
                source: format!("sub/{loader}"),
                target: Target::Game {
                    path: loader.into(),
                },
            }],
            base_files: 1,
            modio_id: 1,
            modio_json: Vec::new(),
        });
    }

    fn settle(&self) -> Settled {
        settle(
            self.loaders.clone(),
            &self.mods,
            &self.bin(),
            &HashSet::new(),
            &[],
        )
    }
}

/// `name of the mod: name of its loader`, sorted.
fn names(world: &World, settled: &Settled) -> Vec<String> {
    let mut list: Vec<String> = settled
        .loaders
        .iter()
        .map(|l| format!("{}: {}", world.mods[l.writer].name, l.name))
        .collect();
    list.sort();
    list
}

fn library(parts: &[&[&str]]) -> Vec<u8> {
    write_library(&parts.concat(), &[], b"")
}

/// As Walk Mode's: `dinput8`, `version` or `winmm`.
fn walk() -> Vec<u8> {
    library(&[DINPUT, VERSION, WINMM, &["GarageStatsLoader"]])
}

/// As CargoStrap's: `version`, `dinput8` or `powrprof`.
fn cargo() -> Vec<u8> {
    library(&[DINPUT, VERSION, POWRPROF, &["SnowRunnerModLoader"]])
}

/// Has the functions of every library, but may not have every name.
fn asi_loader(extra: &[&str]) -> Vec<u8> {
    asi_loader_with("DontLoadFromDllMain", extra)
}

fn asi_loader_with(setting: &str, extra: &[&str]) -> Vec<u8> {
    let setting: Vec<u8> = setting.encode_utf16().flat_map(u16::to_le_bytes).collect();
    write_library(
        &[DINPUT, VERSION, WINMM, POWRPROF, extra].concat(),
        &[],
        &setting,
    )
}

const WALK_README: &str =
    "Rename our dinput8.dll to version.dll. If there is one, name ours WINMM.dll.";
const CARGO_README: &str = "Put our file there as powrprof.dll.";

#[test]
fn loaders_with_different_names_are_left_alone() {
    let mut world = World::new();
    world.add("Cargo", "version.dll", &cargo(), CARGO_README);
    world.add("Walk", "dinput8.dll", &walk(), WALK_README);
    let settled = world.settle();
    assert_eq!(
        names(&world, &settled),
        ["Cargo: version.dll", "Walk: dinput8.dll"]
    );
    assert!(
        settled.notes.is_empty() && settled.conflicts.is_empty() && settled.warnings.is_empty()
    );
}

#[test]
fn the_loader_that_can_change_its_name_does() {
    // Whatever the load order is.
    for walk_first in [true, false] {
        let mut world = World::new();
        if walk_first {
            world.add("Walk", "dinput8.dll", &walk(), WALK_README);
        }
        world.add(
            "Map",
            "DINPUT8.dll",
            &asi_loader(&[]),
            "Never name it version.dll",
        );
        if !walk_first {
            world.add("Walk", "dinput8.dll", &walk(), WALK_README);
        }
        let settled = world.settle();
        assert_eq!(
            names(&world, &settled),
            ["Map: DINPUT8.dll", "Walk: version.dll"]
        );
        assert!(settled.conflicts.is_empty());
        assert_eq!(
            settled.notes,
            ["The loader of Walk is installed as version.dll, because Map needs the name dinput8.dll."]
        );
    }
}

#[test]
fn a_name_that_is_in_use_is_not_given_again() {
    let mut world = World::new();
    world.add("Map", "dinput8.dll", &asi_loader(&[]), "");
    world.add("Cargo", "version.dll", &cargo(), CARGO_README);
    world.add("Walk", "dinput8.dll", &walk(), WALK_README);
    let settled = world.settle();
    assert_eq!(
        names(&world, &settled),
        ["Cargo: version.dll", "Map: dinput8.dll", "Walk: winmm.dll"]
    );

    // In the game's folder, or by another file of a mod.
    fs::write(world.bin().join("winmm.dll"), "somebody else's").unwrap();
    let settled = world.settle();
    assert_eq!(settled.conflicts, [("dinput8.dll".into(), vec![0, 2])]);
    fs::remove_file(world.bin().join("winmm.dll")).unwrap();
    let taken = HashSet::from(["winmm.dll".to_string()]);
    let settled = settle(
        world.loaders.clone(),
        &world.mods,
        &world.bin(),
        &taken,
        &[],
    );
    assert_eq!(settled.conflicts.len(), 1);
}

#[test]
fn two_that_could_both_move_do_not_both_move() {
    let mut world = World::new();
    world.add("Cargo", "version.dll", &cargo(), CARGO_README);
    world.add("Walk", "version.dll", &walk(), WALK_README);
    let settled = world.settle();
    assert_eq!(
        names(&world, &settled),
        ["Cargo: version.dll", "Walk: winmm.dll"]
    );
    assert_eq!(settled.notes.len(), 1);
}

#[test]
fn a_loader_is_moved_only_if_everything_agrees() {
    let check = |bytes: &[u8], readme: &str, prepare: fn(&mut World)| {
        let mut world = World::new();
        world.add("Map", "dinput8.dll", &asi_loader(&[]), "");
        world.add("Other", "dinput8.dll", bytes, readme);
        prepare(&mut world);
        let settled = world.settle();
        // As for every other file, the last one wins.
        assert_eq!(names(&world, &settled), ["Other: dinput8.dll"]);
        assert_eq!(settled.conflicts, [("dinput8.dll".into(), vec![0, 1])]);
    };
    check(&walk(), "The author says nothing about other names", |_| {});
    check(&library(&[DINPUT, &["Mark"]]), WALK_README, |_| {});
    check(b"not a library", WALK_README, |_| {});
    check(&walk(), WALK_README, |w| {
        fs::write(w.bin().join(PROCESS_NAME), "unreadable").unwrap();
    });
    // Another library of the game needs a function that the loader does not have.
    check(&walk(), "version.dll", |w| {
        let more = write_library(&[], &[("version.dll", &["VerFindFileW"])], b"");
        fs::write(w.bin().join("Other.dll"), more).unwrap();
    });
    // Its settings go by its name.
    check(&walk(), WALK_README, |w| {
        w.mods[1].files.push(PlanFile {
            source: "dinput8.ini".into(),
            target: Target::Game {
                path: "Dinput8.ini".into(),
            },
        });
    });
}

#[test]
fn a_loader_of_the_player_keeps_its_name() {
    let mut world = World::new();
    fs::write(
        world.bin().join("dinput8.dll"),
        library(&[DINPUT, &["Spotter"]]),
    )
    .unwrap();
    world.add("Walk", "dinput8.dll", &walk(), WALK_README);
    let settled = world.settle();
    assert_eq!(names(&world, &settled), ["Walk: version.dll"]);
    assert!(settled.notes[0].contains("the game's folder already has another dinput8.dll"));

    // One that cannot move replaces it for the session, and says so.
    world.add("Map", "dinput8.dll", &asi_loader(&[]), "");
    let settled = world.settle();
    assert_eq!(
        names(&world, &settled),
        ["Map: dinput8.dll", "Walk: version.dll"]
    );
    assert!(settled.warnings[0].starts_with("Map replaces another dinput8.dll"));
    assert!(settled.conflicts.is_empty());

    // The player has the very same loader.
    fs::write(world.bin().join("dinput8.dll"), asi_loader(&[])).unwrap();
    assert!(world.settle().warnings.is_empty());
}

#[test]
fn one_of_the_same_loader_is_enough() {
    let mut world = World::new();
    world.add("A", "dinput8.dll", &walk(), WALK_README);
    world.add("B", "dinput8.dll", &walk(), WALK_README);
    let settled = world.settle();
    assert_eq!(settled.loaders.len(), 1);
    assert!(settled.notes.is_empty() && settled.conflicts.is_empty());

    // The newer version is used, wherever it is in the load order.
    let newer = library(&[DINPUT, VERSION, WINMM, &["GarageStatsLoader", "New"]]);
    for (first, second, winner) in [(walk(), newer.clone(), "B"), (newer, walk(), "A")] {
        let mut world = World::new();
        world.add("A", "dinput8.dll", &first, WALK_README);
        world.add("B", "dinput8.dll", &second, WALK_README);
        let settled = world.settle();
        assert_eq!(names(&world, &settled), [format!("{winner}: dinput8.dll")]);
        assert!(settled.notes[0].contains(&format!("from {winner}, is used for all")));
        assert!(settled.conflicts.is_empty());
    }

    // Without a way to tell which is newer, the player's order decides.
    let mut world = World::new();
    world.add("A", "dinput8.dll", &asi_loader(&["X"]), "");
    world.add("B", "dinput8.dll", &asi_loader(&["Y"]), "");
    let settled = world.settle();
    assert_eq!(names(&world, &settled), ["B: dinput8.dll"]);
    assert_eq!(settled.conflicts, [("dinput8.dll".into(), vec![0, 1])]);
}

#[test]
fn a_loader_that_only_passes_on_windows_functions_is_nobodys_older_version() {
    let mut world = World::new();
    world.add("Gearbox", "dinput8.dll", &library(&[DINPUT]), "");
    world.add("Walk", "dinput8.dll", &walk(), WALK_README);
    let settled = world.settle();
    assert_eq!(
        names(&world, &settled),
        ["Gearbox: dinput8.dll", "Walk: version.dll"]
    );
}

#[test]
fn the_asi_loader_is_never_moved() {
    let readme = "It can also be named version.dll or winmm.dll";
    // Versions before 10 spell the setting in lower case.
    for setting in ["DontLoadFromDllMain", "dontloadfromdllmain"] {
        let asi = asi_loader_with(setting, &[]);
        for asi_first in [true, false] {
            let mut world = World::new();
            if asi_first {
                world.add("Map", "dinput8.dll", &asi, readme);
            }
            world.add("Gearbox", "dinput8.dll", &library(&[DINPUT]), "");
            if !asi_first {
                world.add("Map", "dinput8.dll", &asi, readme);
            }
            let settled = world.settle();
            assert_eq!(settled.loaders.len(), 1);
            assert_eq!(settled.loaders[0].name, "dinput8.dll");
            assert_eq!(settled.conflicts.len(), 1);
        }
        let mut world = World::new();
        fs::write(
            world.bin().join("dinput8.dll"),
            library(&[DINPUT, &["Spotter"]]),
        )
        .unwrap();
        world.add("Map", "dinput8.dll", &asi, readme);
        let settled = world.settle();
        assert_eq!(names(&world, &settled), ["Map: dinput8.dll"]);
        assert_eq!(settled.warnings.len(), 1);
    }
}

#[test]
fn what_one_mod_says_about_a_shared_loader_counts_for_all() {
    let newer = library(&[DINPUT, VERSION, WINMM, &["GarageStatsLoader", "New"]]);
    for other in [walk(), newer] {
        for walk_first in [true, false] {
            let mut world = World::new();
            if walk_first {
                world.add("Walk", "dinput8.dll", &walk(), WALK_README);
            }
            world.add("Sibling", "dinput8.dll", &other, "Nothing about names");
            if !walk_first {
                world.add("Walk", "dinput8.dll", &walk(), WALK_README);
            }
            world.add("Map", "dinput8.dll", &asi_loader(&[]), "");
            let settled = world.settle();
            assert_eq!(settled.loaders.len(), 2);
            assert!(settled.loaders.iter().any(|l| l.name == "version.dll"));
            assert!(settled.conflicts.is_empty());

            // The settings of either mod go by the name.
            for at in [0, 1] {
                world.mods[at].files.push(PlanFile {
                    source: "dinput8.ini".into(),
                    target: Target::Game {
                        path: "dinput8.ini".into(),
                    },
                });
                let settled = world.settle();
                assert_eq!(names(&world, &settled), ["Map: dinput8.dll"]);
                // Everyone who loses is named, and nothing is said to be used that is not.
                assert_eq!(settled.conflicts, [("dinput8.dll".into(), vec![0, 1, 2])]);
                assert!(settled.notes.is_empty());
                world.mods[at].files.pop();
            }
        }
    }
}

#[test]
fn the_one_with_a_free_name_moves() {
    for walk_first in [true, false] {
        let mut world = World::new();
        fs::write(world.bin().join("winmm.dll"), "somebody else's").unwrap();
        if walk_first {
            world.add("Walk", "version.dll", &walk(), WALK_README);
        }
        world.add("Cargo", "version.dll", &cargo(), CARGO_README);
        if !walk_first {
            world.add("Walk", "version.dll", &walk(), WALK_README);
        }
        let settled = world.settle();
        assert_eq!(
            names(&world, &settled),
            ["Cargo: powrprof.dll", "Walk: version.dll"]
        );
        assert!(settled.conflicts.is_empty());
    }
}

#[test]
fn a_newer_loader_of_the_player_is_used() {
    let mut world = World::new();
    let newer = library(&[DINPUT, VERSION, WINMM, &["GarageStatsLoader", "New"]]);
    fs::write(world.bin().join("dinput8.dll"), newer).unwrap();
    world.add("Walk", "dinput8.dll", &walk(), WALK_README);
    let settled = world.settle();
    assert!(settled.loaders.is_empty() && settled.warnings.is_empty());
    assert!(settled.notes[0].contains("newer version"));

    // Another mod needs the name. The loader still runs, but from the mod's older copy.
    world.add("Map", "dinput8.dll", &asi_loader(&[]), "");
    let settled = world.settle();
    assert_eq!(
        names(&world, &settled),
        ["Map: dinput8.dll", "Walk: version.dll"]
    );
    assert!(settled.warnings[0].contains("older version"));
}

#[test]
fn nothing_moves_if_a_library_of_the_game_cannot_be_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut world = World::new();
    world.add("Map", "dinput8.dll", &asi_loader(&[]), "");
    world.add("Walk", "dinput8.dll", &walk(), WALK_README);
    let other = world.bin().join("Other.dll");
    fs::write(&other, "no program at all").unwrap();
    assert!(world.settle().conflicts.is_empty());
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&other)
        .unwrap();
    assert_eq!(world.settle().conflicts.len(), 1);
    drop(held);
}

#[test]
fn of_several_the_last_mod_wins_also_if_it_brings_a_copy() {
    let mut world = World::new();
    world.add("Map", "dinput8.dll", &asi_loader(&[]), "");
    world.add("Gearbox", "dinput8.dll", &library(&[DINPUT]), "");
    world.add("Other map", "dinput8.dll", &asi_loader(&[]), "");
    let settled = world.settle();
    assert_eq!(names(&world, &settled), ["Other map: dinput8.dll"]);
    assert_eq!(settled.conflicts, [("dinput8.dll".into(), vec![1, 0, 2])]);
}

#[test]
fn versions_that_a_newer_one_replaces_are_no_conflict() {
    let versions = [
        library(&[DINPUT, &["Mark"]]),
        write_library(&[DINPUT, &["Mark"]].concat(), &[], b"built again"),
        library(&[DINPUT, &["Mark", "New"]]),
    ];
    for order in [[0, 1, 2], [2, 0, 1], [0, 2, 1]] {
        let mut world = World::new();
        for at in order {
            world.add(&format!("V{at}"), "dinput8.dll", &versions[at], "");
        }
        let settled = world.settle();
        assert_eq!(names(&world, &settled), ["V2: dinput8.dll"]);
        assert!(settled.conflicts.is_empty(), "{order:?}");
        assert_eq!(settled.notes.len(), 1);
    }
}

#[test]
fn what_tools_add_to_a_library_does_not_make_two_the_same() {
    for tool in [
        "DotNetRuntimeDebugHeader",
        "_cgo_dummy_export",
        "DetourFinishHelperProcess",
    ] {
        let mut world = World::new();
        world.add("P", "dinput8.dll", &library(&[DINPUT, &[tool]]), "");
        world.add(
            "Q",
            "dinput8.dll",
            &library(&[DINPUT, VERSION, &[tool]]),
            "version.dll",
        );
        assert_eq!(world.settle().loaders.len(), 2);
    }
}

#[test]
fn as_many_as_possible_are_installed_in_every_load_order() {
    let mods = [
        ("A", library(&[DINPUT, VERSION, &["A"]]), "version.dll"),
        ("B", library(&[DINPUT, VERSION, &["B"]]), "version.dll"),
        ("C", library(&[DINPUT, WINMM, &["C"]]), "winmm.dll"),
    ];
    let mut results = HashSet::new();
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let mut world = World::new();
        for at in order {
            let (name, bytes, readme) = &mods[at];
            world.add(name, "dinput8.dll", bytes, readme);
        }
        let settled = world.settle();
        assert_eq!(settled.loaders.len(), 3, "{order:?}");
        assert!(settled.conflicts.is_empty());
        results.insert(names(&world, &settled));
    }
    assert_eq!(results.len(), 1, "the order makes no difference");
}

#[test]
fn the_name_of_the_players_newer_loader_is_left_to_it() {
    let newer = library(&[DINPUT, VERSION, WINMM, &["GarageStatsLoader", "New"]]);
    for walk_first in [true, false] {
        let mut world = World::new();
        fs::write(world.bin().join("dinput8.dll"), &newer).unwrap();
        if walk_first {
            world.add("Walk", "dinput8.dll", &walk(), WALK_README);
        }
        world.add("Cargo", "dinput8.dll", &cargo(), CARGO_README);
        if !walk_first {
            world.add("Walk", "dinput8.dll", &walk(), WALK_README);
        }
        let settled = world.settle();
        assert_eq!(names(&world, &settled), ["Cargo: powrprof.dll"]);
        assert!(settled.warnings.is_empty() && settled.conflicts.is_empty());
    }

    // It also wins with the mod that needs it, and the mod that loses is named.
    let mut world = World::new();
    fs::write(world.bin().join("dinput8.dll"), &newer).unwrap();
    world.add("Gearbox", "dinput8.dll", &library(&[DINPUT]), "");
    world.add("Walk", "dinput8.dll", &walk(), "");
    let settled = world.settle();
    assert!(settled.loaders.is_empty());
    assert_eq!(settled.conflicts, [("dinput8.dll".into(), vec![0, 1])]);
}

#[test]
fn a_loader_must_also_have_what_the_mods_need() {
    let mut world = World::new();
    world.add("Map", "dinput8.dll", &asi_loader(&[]), "");
    world.add("Walk", "dinput8.dll", &walk(), WALK_README);
    let part = world.dir.path().join("Part.dll");
    let needs = |function: &str| write_library(&[], &[("version.dll", &[function])], b"");
    let settle_with_part = |world: &World| {
        let loaders = world.loaders.clone();
        let parts = [part.clone()];
        settle(loaders, &world.mods, &world.bin(), &HashSet::new(), &parts)
    };
    fs::write(&part, needs("VerQueryValueW")).unwrap();
    assert_eq!(
        names(&world, &settle_with_part(&world))[1],
        "Walk: version.dll"
    );
    fs::write(&part, needs("VerFindFileW")).unwrap();
    assert_eq!(
        names(&world, &settle_with_part(&world))[1],
        "Walk: winmm.dll"
    );

    // The same goes for the loaders themselves.
    let other = write_library(DINPUT, &[("version.dll", &["VerFindFileW"])], b"");
    world.add("Gearbox", "xinput1_3.dll", &other, "");
    assert_eq!(names(&world, &world.settle())[2], "Walk: winmm.dll");
}

/// Checks the rules on the real files. Only reads them.
/// `SNOWRUNNER_BIN=<Sources\Bin> SNOWMAN_LOADERS=<folder with walk/, cargo/ and asi/> cargo test
/// real_loaders -- --ignored --nocapture`, where each folder holds a mod with its loader.
#[test]
#[ignore = "needs the game and the real loaders"]
fn real_loaders() {
    let folder = PathBuf::from(std::env::var("SNOWMAN_LOADERS").unwrap());
    let game = PathBuf::from(std::env::var("SNOWRUNNER_BIN").unwrap());
    let read = |path: &str| fs::read(folder.join(path)).unwrap();
    let text = |path: &str| decode_text(&read(path));
    let walk = read("walk/dinput8.dll");
    let cargo = read("cargo/version.dll");
    let mut world = World::new();
    for entry in fs::read_dir(&game).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.ends_with(".dll") || name.ends_with(".exe") {
            fs::copy(entry.path(), world.bin().join(entry.file_name())).unwrap();
        }
    }
    world.add("Walk", "dinput8.dll", &walk, &text("walk/Readme_EN.txt"));
    world.add("Cargo", "version.dll", &cargo, &text("cargo/Readme_EN.txt"));
    for asi in fs::read_dir(folder.join("asi")).unwrap().flatten() {
        let bytes = fs::read(asi.path()).unwrap();
        assert!(Program::read(&asi.path()).unwrap().is_asi_loader);
        world.add("Asi", "dinput8.dll", &bytes, "version.dll winmm.dll");
        let started = std::time::Instant::now();
        let settled = world.settle();
        println!(
            "{:?} {:?} {:?}",
            asi.file_name(),
            started.elapsed(),
            settled.notes
        );
        assert_eq!(
            names(&world, &settled),
            ["Asi: dinput8.dll", "Cargo: version.dll", "Walk: winmm.dll"]
        );
        world.mods.pop();
        world.loaders.pop();
    }
    fs::write(world.bin().join("version.dll"), "another").unwrap();
    let settled = world.settle();
    assert_eq!(
        names(&world, &settled),
        ["Cargo: powrprof.dll", "Walk: dinput8.dll"]
    );
}

#[test]
fn the_starter_of_snowman_counts_as_absent() {
    let mut world = World::new();
    fs::write(world.bin().join("version.dll"), older()).unwrap();
    // Another library in the folder gets the mod's file too.
    let write_other = |world: &World, function| {
        let other = write_library(&[], &[("version.dll", &[function])], b"");
        fs::write(world.bin().join("Other.dll"), other).unwrap();
    };
    write_other(&world, "VerQueryValueW");
    world.add("Map", "dinput8.dll", &asi_loader(&[]), "");
    world.add("Walk", "dinput8.dll", &walk(), WALK_README);
    let settled = world.settle();
    assert_eq!(
        names(&world, &settled),
        ["Map: dinput8.dll", "Walk: version.dll"]
    );
    assert_eq!(settled.notes.len(), 1);
    assert!(settled.warnings.is_empty() && settled.conflicts.is_empty());
    write_other(&world, "VerFindFileW");
    let settled = world.settle();
    assert_eq!(
        names(&world, &settled),
        ["Map: dinput8.dll", "Walk: winmm.dll"]
    );

    // A mod that brings the name itself.
    let mut world = World::new();
    fs::write(world.bin().join("version.dll"), older()).unwrap();
    world.add("Cargo", "version.dll", &cargo(), CARGO_README);
    let settled = world.settle();
    assert_eq!(names(&world, &settled), ["Cargo: version.dll"]);
    assert!(settled.notes.is_empty() && settled.warnings.is_empty());
}
