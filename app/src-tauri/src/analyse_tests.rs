use super::*;

fn game() -> GameIndex {
    let mut index = GameIndex::default();
    let trucks: Vec<String> = (0..20)
        .map(|i| format!("[media]\\classes\\trucks\\truck_{i}.xml"))
        .collect();
    let mut initial: Vec<(&str, u64)> = vec![
        ("pak.load_list", 100),
        ("initial.cache_block", 1_000_000),
        ("[media]\\_templates\\trucks.xml", 10_000),
        ("[media]\\classes\\engines\\e_us.xml", 100),
        ("[media]\\classes\\winches\\w_us.xml", 100),
        ("[media]\\classes\\wheels\\wheels_a.xml", 100),
        ("[media]\\_dlc\\dlc_1\\classes\\trucks\\moved.xml", 100),
        ("[media]\\_dlc\\dlc_1\\classes\\engines\\e_dlc.xml", 100),
        ("[strings]\\strings_english.str", 100),
    ];
    initial.extend(trucks.iter().map(|t| (t.as_str(), 100)));
    index.add_pak("initial.pak", initial.into_iter());
    index.add_pak("shared.pak", [("[meshes]\\bush_01", 100)].into_iter());
    index.add_pak(
        "shared_textures.pak",
        [("[textures]\\pct\\mud__d.pct", 100)].into_iter(),
    );
    index
}

fn analyse_files(files: &[SourceFile]) -> InstallPlan {
    analyse(
        &Archive {
            title: "A mod",
            files,
            readme: "",
            list_pak: &|_| None,
        },
        &game(),
    )
}

fn plan(paths: &[&str]) -> InstallPlan {
    let files: Vec<SourceFile> = paths
        .iter()
        .map(|p| SourceFile {
            path: (*p).to_string(),
            size: if p.ends_with("cache_block") {
                1_000_000
            } else {
                8000
            },
        })
        .collect();
    analyse_files(&files)
}

fn entries(component: &Component) -> Vec<String> {
    component
        .files
        .iter()
        .map(|f| match &f.target {
            Target::Pak { paks, entry } => format!("{}:{entry}", paks.join("+")),
            Target::WholePak { pak } => format!("whole:{pak}"),
            Target::Modio { file } => format!("modio:{file}"),
            Target::Game { path } => format!("game:{path}"),
        })
        .collect()
}

#[test]
fn installs_a_bracketed_folder_at_any_depth() {
    let p = plan(&[
        "My Mod v2/[Media]/classes/engines/E_US.xml",
        "My Mod v2/readme.txt",
    ]);
    assert_eq!(p.strategy, Strategy::PakOverlay);
    assert_eq!(
        entries(&p.components[0]),
        ["initial.pak:[media]/classes/engines/e_us.xml"]
    );
}

#[test]
fn adds_new_files_only_below_a_bracketed_folder() {
    let p = plan(&[
        "[media]/classes/engines/e_us.xml",
        "[media]/classes/engines/e_new.xml",
    ]);
    assert_eq!(p.components[0].file_count, 2);
}

#[test]
fn finds_the_place_of_a_partial_folder_and_corrects_its_name() {
    for path in [
        "classes/engines/e_us.xml",
        "engine/e_us.xml",
        "x/media/classes/engines/e_us.xml",
    ] {
        let p = plan(&[path]);
        assert_eq!(p.strategy, Strategy::PakOverlay, "{path}");
        assert_eq!(
            entries(&p.components[0]),
            ["initial.pak:[media]/classes/engines/e_us.xml"],
            "{path}"
        );
    }
}

#[test]
fn finds_a_bare_file_by_name() {
    let p = plan(&["mud__d.pct"]);
    assert_eq!(
        entries(&p.components[0]),
        ["shared_textures.pak:[textures]/pct/mud__d.pct"]
    );
}

#[test]
fn follows_files_the_game_moved_into_a_dlc_folder() {
    let p = plan(&["[media]/classes/trucks/moved.xml"]);
    assert_eq!(
        entries(&p.components[0]),
        ["initial.pak:[media]/_dlc/dlc_1/classes/trucks/moved.xml"]
    );
}

#[test]
fn treats_folders_with_the_same_files_as_alternatives() {
    let p = plan(&[
        "Mild/[media]/classes/engines/e_us.xml",
        "Standard/[media]/classes/engines/e_us.xml",
        "Wild/[media]/classes/engines/e_us.xml",
    ]);
    assert_eq!(p.components.len(), 3);
    for c in &p.components {
        assert_eq!(c.kind, ComponentKind::Variant);
        assert_eq!(c.group, p.components[0].group);
        assert_eq!(
            c.default_on,
            c.label == "Standard › media" || c.label == "Standard"
        );
    }
}

#[test]
fn offers_small_extras_next_to_a_large_base() {
    let trucks: Vec<String> = (0..20)
        .map(|i| format!("[media]/classes/trucks/truck_{i}.xml"))
        .collect();
    let mut paths: Vec<&str> = trucks.iter().map(String::as_str).collect();
    paths.push("Options/A - Hard mode/[media]/classes/trucks/truck_1.xml");
    let p = plan(&paths);
    assert_eq!(p.components.len(), 2);
    assert_eq!(p.components[0].kind, ComponentKind::Base);
    assert_eq!(p.components[1].kind, ComponentKind::Addon);
    assert!(!p.components[1].default_on);
}

#[test]
fn turns_on_a_part_that_the_mod_needs() {
    let trucks: Vec<String> = (0..20)
        .map(|i| format!("[media]/classes/trucks/truck_{i}.xml"))
        .collect();
    let mut paths: Vec<&str> = trucks.iter().map(String::as_str).collect();
    // Real Life Mod does this. Its readme mentions options, so nothing is merged into the base.
    paths.push("0. MUST-HAVE/[media]/classes/trucks/truck_1.xml");
    paths.push("A. MUD/[media]/classes/trucks/truck_2.xml");
    let defaults = |paths: &[&str]| -> Vec<bool> {
        plan(paths)
            .components
            .iter()
            .map(|c| c.default_on)
            .collect()
    };
    assert_eq!(defaults(&paths), [true, true, false]);

    // Also when an option has the same files. They are not versions of one thing.
    paths.push("B. SNOW/[media]/classes/trucks/truck_1.xml");
    assert_eq!(defaults(&paths), [true, true, false, false]);
}

#[test]
fn does_not_mistake_optional_parts_for_needed_ones() {
    for name in ["0. MUST-HAVE", "Mandatory fix", "Обязательно"] {
        assert!(is_needed(name), "{name}");
    }
    for name in [
        "Необязательно",
        "Не обязательно",
        "Non-mandatory",
        "Not a must have",
        "Mud",
    ] {
        assert!(!is_needed(name), "{name}");
    }
}

#[test]
fn ignores_copies_of_the_original_files() {
    let p = plan(&[
        "mod/[media]/classes/engines/e_us.xml",
        "Backup/[media]/classes/engines/e_us.xml",
    ]);
    assert_eq!(p.components.len(), 1);
    assert!(p.components[0].files[0].source.starts_with("mod/"));
}

#[test]
fn never_installs_generated_or_outdated_data() {
    let file = |path: &str, size| SourceFile {
        path: path.into(),
        size,
    };
    let p = analyse_files(&[
        file("[media]/classes/engines/e_us.xml", 100),
        file("[media]/_templates/trucks.xml", 2000),
        file("initial.cache_block", 300_000),
        file("initial.link_block", 300),
    ]);
    let all: Vec<String> = p.components.iter().flat_map(entries).collect();
    assert_eq!(all, ["initial.pak:[media]/classes/engines/e_us.xml"]);
    assert!(p.warnings.iter().any(|w| w.contains("older game version")));
}

#[test]
fn picks_the_pc_build_of_a_mod_pak() {
    let p = plan(&["pc.pak", "xbox_one.pak", "ps5.pak", "modio.json"]);
    assert_eq!(p.strategy, Strategy::ModioPak);
    assert_eq!(entries(&p.components[0]), ["modio:pc.pak"]);
}

#[test]
fn recognises_a_complete_game_pak() {
    let p = plan(&["put in paks/initial.pak"]);
    assert_eq!(p.strategy, Strategy::WholePak);
    assert_eq!(entries(&p.components[0]), ["whole:initial.pak"]);
    assert!(p.opt_in);
    assert!(!p.warnings.is_empty());
}

#[test]
fn puts_reshade_beside_the_game() {
    let p = plan(&[
        "SR/dxgi.dll",
        "SR/ReShade.ini",
        "SR/reshade-shaders/Shaders/a.fx",
        "SR/readme.txt",
    ]);
    assert_eq!(p.strategy, Strategy::GameDir);
    assert_eq!(
        entries(&p.components[0]),
        [
            "game:dxgi.dll",
            "game:ReShade.ini",
            "game:reshade-shaders/Shaders/a.fx"
        ]
    );
    assert!(p.opt_in, "a DLL is code");
    assert!(!plan(&["My ReShade preset.ini"]).opt_in);
}

/// The real contents of Walk Mode (mod.io 6620898). The mod only starts if both parts are there.
const WALK_MODE: [&str; 8] = [
    "Credits.txt",
    "Readme_EN.txt",
    "Readme_RU.txt",
    "mods/WalkMode.banner.png",
    "mods/WalkMode.dll",
    "mods/WalkMode.modinfo.json",
    "mods/WalkMode/WalkMode.ini",
    "Without_Spotter/dinput8.dll",
];

#[test]
fn a_loader_in_a_folder_of_its_own_comes_with_the_mod() {
    let wrapped = WALK_MODE.map(|p| format!("Walk Mode 1.1/{p}"));
    for paths in [WALK_MODE, wrapped.each_ref().map(String::as_str)] {
        let p = plan(&paths);
        assert_eq!(p.strategy, Strategy::GameDir);
        assert!(p.opt_in);
        let [base, loader] = p.components.as_slice() else {
            panic!("{:?}", p.components);
        };
        assert_eq!(base.kind, ComponentKind::Base);
        assert_eq!(
            entries(base),
            [
                "game:mods/WalkMode.banner.png",
                "game:mods/WalkMode.dll",
                "game:mods/WalkMode.modinfo.json",
                "game:mods/WalkMode/WalkMode.ini",
            ]
        );
        // Another loader can do its work, so it can be switched off.
        assert_eq!(loader.kind, ComponentKind::Addon);
        assert!(loader.default_on);
        assert_eq!(loader.label, "Mod loader (Without Spotter)");
        assert!(!loader.notes.is_empty());
        assert_eq!(entries(loader), ["game:dinput8.dll"]);
    }
}

#[test]
fn an_asi_plugin_gets_the_loader_from_the_folder_beside_it() {
    for (paths, plugin) in [
        (["Map.asi", "ASI Loader/dinput8.dll"], "game:Map.asi"),
        (["Map/Map.asi", "ASI Loader/dinput8.dll"], "game:Map.asi"),
        (["Map.asi", "ASI Loader/winhttp.dll"], "game:Map.asi"),
        (
            ["scripts/Map.asi", "ASI Loader/dinput8.dll"],
            "game:scripts/Map.asi",
        ),
    ] {
        let p = plan(&paths);
        assert_eq!(entries(&p.components[0]), [plugin], "{paths:?}");
        let loader = paths[1].replace("ASI Loader/", "game:");
        assert_eq!(entries(&p.components[1]), [loader]);
        assert!(p.components[1].default_on);
    }
}

#[test]
fn one_of_several_loaders_is_used() {
    let p = plan(&["mods/A.dll", "Epic/version.dll", "Steam/dinput8.dll"]);
    assert_eq!(entries(&p.components[0]), ["game:mods/A.dll"]);
    let loaders = &p.components[1..];
    assert_eq!(loaders.len(), 2);
    assert!(loaders.iter().all(|c| c.kind == ComponentKind::Variant));
    assert_eq!(loaders.iter().filter(|c| c.default_on).count(), 1);
    // One of them is always used, so there is nothing to switch off.
    assert!(loaders.iter().all(|c| !c.notes.contains("switch")));
}

#[test]
fn an_old_version_beside_the_mod_only_lends_its_loader() {
    for mod_file in ["Map.asi", "mods/Map.dll"] {
        let old = format!("Old version/{}", mod_file.to_lowercase());
        let p = plan(&[mod_file, "Old version/dinput8.dll", &old]);
        assert_eq!(entries(&p.components[0]), [format!("game:{mod_file}")]);
        assert_eq!(entries(&p.components[1]), ["game:dinput8.dll"]);
    }
}

#[test]
fn complete_versions_side_by_side_stay_alternatives() {
    let p = plan(&[
        "Steam/dinput8.dll",
        "Steam/mods/A.dll",
        "Epic/version.dll",
        "Epic/mods/A.dll",
    ]);
    assert_eq!(p.components.len(), 2);
    for c in &p.components {
        assert_eq!(c.kind, ComponentKind::Variant);
        assert_eq!(c.file_count, 2);
    }
}

#[test]
fn says_which_program_code_is_left_out() {
    let p = plan(&[
        "With loader/dinput8.dll",
        "With loader/mods/A.dll",
        "With Spotter/mods/A.dll",
    ]);
    assert_eq!(p.components.len(), 1);
    assert_eq!(p.components[0].file_count, 2);
    assert!(
        p.warnings
            .iter()
            .any(|w| w.contains("With Spotter/mods/A.dll")),
        "{:?}",
        p.warnings
    );
    assert!(!plan(&WALK_MODE)
        .warnings
        .iter()
        .any(|w| w.contains("left out")));
}

#[test]
fn any_dll_beside_the_game_counts_as_program_code() {
    for dll in ["steam_api64.dll", "xinput1_4.dll", "fx.addon64"] {
        let p = plan(&["reshade-shaders/Shaders/a.fx", dll, "run.lnk"]);
        assert_eq!(p.strategy, Strategy::GameDir);
        assert!(p.opt_in, "{dll}");
        assert!(p.warnings[0].contains("program code"));
        assert_eq!(p.components[0].file_count, 2, "the shortcut is left out");
    }
}

fn warns(plan: &InstallPlan, text: &str) -> bool {
    plan.warnings.iter().any(|w| w.contains(text))
}

#[test]
fn installs_the_reshade_add_ons_that_are_on_nexus() {
    // The real contents, without a readme that could mention ReShade.
    let luma = [
        "Licenses/Luma.md",
        "Luma-SnowRunner.addon",
        "Luma/Global/Luma_Copy_PS.hlsl",
        "Luma/d3dcompiler_47.dll",
    ];
    let fix = ["SnowRunnerBandingFix.addon64", "SnowRunnerBandingFix.ini"];
    let hud = [
        "SnowRunnerUltrawideHUD.addon64",
        "SnowRunnerUltrawideHUD.ini",
    ];
    let wrapped = ["HUD 1.0/Hud.addon64", "HUD 1.0/Hud.ini"];
    let cases: [(&[&str], &[&str]); 4] = [
        (&luma, &luma[1..]),
        (&fix, &fix),
        (&hud, &hud),
        (&wrapped, &["Hud.addon64", "Hud.ini"]),
    ];
    for (paths, targets) in cases {
        let p = plan(paths);
        assert_eq!(p.strategy, Strategy::GameDir, "{paths:?}");
        assert_eq!(p.components.len(), 1);
        let expected: Vec<String> = targets.iter().map(|t| format!("game:{t}")).collect();
        assert_eq!(entries(&p.components[0]), expected);
        assert!(p.opt_in);
        assert!(warns(&p, "full add-on support"));
        assert!(!warns(&p, "preset"));
        assert!(!warns(&p, "left out"), "{:?}", p.warnings);
    }
}

#[test]
fn add_ons_in_several_folders_are_versions() {
    let p = plan(&[
        "Normal/a.addon64",
        "Normal/a.ini",
        "Ultra/a.addon64",
        "Ultra/a.ini",
    ]);
    let kinds: Vec<ComponentKind> = p.components.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ComponentKind::Variant, ComponentKind::Variant]);
    assert_eq!(entries(&p.components[1]), ["game:a.addon64", "game:a.ini"]);
}

#[test]
fn refuses_add_ons_for_32_bit_programs() {
    for paths in [&["a.addon32"][..], &["a.addon32", "ReShade.ini"]] {
        let p = plan(paths);
        assert_eq!(p.strategy, Strategy::Unsupported);
        assert!(warns(&p, "32-bit"));
    }
    let p = plan(&["a.addon32", "a.addon64"]);
    assert_eq!(entries(&p.components[0]), ["game:a.addon64"]);
    assert!(!warns(&p, "left out"));
}

#[test]
fn says_which_files_beside_an_add_on_were_left_out() {
    let p = plan(&["Addons/x.addon64", "ReShade preset.ini"]);
    assert_eq!(entries(&p.components[0]), ["game:x.addon64"]);
    assert!(warns(&p, "ReShade preset.ini"));
}

#[test]
fn says_when_reshade_will_not_find_an_add_on() {
    const NOT_FOUND: &str = "ReShade will not find";
    // Shaders and presets keep the place that they had before there was a rule for add-ons.
    let p = plan(&[
        "Pack/reshade-shaders/Shaders/a.fx",
        "Pack/preset.ini",
        "Pack/Addons/x.addon64",
    ]);
    assert_eq!(
        entries(&p.components[0]),
        [
            "game:reshade-shaders/Shaders/a.fx",
            "game:preset.ini",
            "game:Addons/x.addon64"
        ]
    );
    assert!(warns(&p, NOT_FOUND));
    // Beside something else that decides where the files go.
    let p = plan(&["ReShade/dxgi.dll", "Addon/x.addon64"]);
    assert!(warns(&p, "x.addon64"));
    let p = plan(&["truck.pak", "x.addon64"]);
    assert_eq!(p.strategy, Strategy::ModioPak);
    assert!(warns(&p, "x.addon64"));
    assert!(!warns(&plan(&["dxgi.dll", "x.addon64"]), NOT_FOUND));
}

#[test]
fn finds_shaders_below_a_folder_in_any_script() {
    let p = plan(&["İyi Ayar/reshade-shaders/a.fx", "İyi Ayar/p.ini"]);
    assert_eq!(
        entries(&p.components[0]),
        ["game:reshade-shaders/a.fx", "game:p.ini"]
    );
}

#[test]
fn installs_a_mod_pak_together_with_edits_to_the_game() {
    let p = plan(&["truck.pak", "extra/[media]/classes/engines/e_us.xml"]);
    assert_eq!(p.strategy, Strategy::ModioPak);
    assert_eq!(p.components.len(), 2);
    assert_eq!(entries(&p.components[0]), ["modio:truck.pak"]);
    assert_eq!(p.components[1].kind, ComponentKind::Addon);
    assert!(p.components[1].default_on);

    // New files only: probably the pak's own contents.
    let p = plan(&["truck.pak", "src/[media]/classes/trucks/mine.xml"]);
    assert_eq!(p.components.len(), 1);
    assert!(p.warnings[0].contains("left out"));

    let p = plan(&["xbox.pak", "[media]/classes/engines/e_us.xml"]);
    assert_eq!(p.strategy, Strategy::PakOverlay);
    let p = plan(&["xbox.pak", "readme.txt"]);
    assert_eq!(p.strategy, Strategy::Unsupported);
}

#[test]
fn different_game_paks_belong_together() {
    let p = plan(&["Main/initial.pak", "Meshes/shared.pak"]);
    assert_eq!(p.components.len(), 1);
    assert_eq!(p.components[0].file_count, 2);

    let p = plan(&["Main/initial.pak", "Optional meshes/shared.pak"]);
    assert_eq!(p.components.len(), 2);
    assert_eq!(p.components[1].kind, ComponentKind::Addon);
    assert!(!p.components[1].default_on);

    let p = plan(&["Extra fuel/initial.pak", "Extra looks/shared.pak"]);
    assert_eq!(p.components.len(), 1, "extras alone are the mod");
    assert_eq!(p.components[0].files.len(), 2);

    let p = plan(&["v1/initial.pak", "v2/initial.pak", "Optional/shared.pak"]);
    let extra = &p.components[0];
    assert_eq!(
        (extra.kind, extra.default_on),
        (ComponentKind::Addon, false)
    );
    assert_eq!(p.components.len(), 3);

    let p = plan(&["1/initial.pak", "2/initial.pak", "2/shared.pak"]);
    let kinds: Vec<_> = p.components.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ComponentKind::Variant, ComponentKind::Variant]);
}

#[test]
fn folders_named_after_a_pak_can_still_be_a_choice() {
    let file = |path: &str, size| SourceFile {
        path: path.into(),
        size,
    };
    let p = analyse_files(&[
        file("initial.pak x2 fuel/[media]/classes/engines/e_us.xml", 100),
        file("initial.pak x3 fuel/[media]/classes/engines/e_us.xml", 100),
    ]);
    assert_eq!(p.components.len(), 2);
    assert!(p
        .components
        .iter()
        .all(|c| c.kind == ComponentKind::Variant));

    // Different files: just sorted by pak.
    let p = analyse_files(&[
        file("initial.pak/[media]/classes/engines/e_us.xml", 100),
        file("shared.pak/[meshes]/bush_01", 100),
    ]);
    assert_eq!(p.components.len(), 1);
}

#[test]
fn explains_what_it_cannot_install() {
    for (paths, expected) in [
        (vec!["editor.exe", "data.dll"], "separate program"),
        (vec!["CompleteSave.dat"], "saved game"),
        (vec!["vehicles/x.jbeam"], "different game"),
        (vec!["readme.txt"], "nothing to install"),
        (
            vec!["classes/trucks/my_truck.xml", "meshes/my_truck.fbx"],
            "source files",
        ),
    ] {
        let p = plan(&paths);
        assert_eq!(p.strategy, Strategy::Unsupported, "{paths:?}");
        assert!(
            p.warnings[0].contains(expected),
            "{paths:?}: {}",
            p.warnings[0]
        );
    }
}

/// Measures the analyser against hand-labelled real mods. Needs the corpus and an installed game:
/// `SNOWMAN_CORPUS=<folder> SNOWRUNNER_PAKS=<folder> cargo test corpus_score -- --ignored --nocapture`
#[test]
#[ignore = "needs the labelled corpus and the game"]
fn corpus_score() {
    use serde_json::Value;
    let corpus = std::path::PathBuf::from(std::env::var("SNOWMAN_CORPUS").unwrap());
    let paks = std::env::var("SNOWRUNNER_PAKS").unwrap();
    let index = GameIndex::load(std::path::Path::new(&paks)).unwrap();
    let json = |p: std::path::PathBuf| -> Value {
        serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
    };
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut confusion: BTreeMap<(String, String), Vec<i64>> = BTreeMap::new();
    let (mut exact, mut near, mut overlays) = (0, 0, 0);
    let (mut options_equal, mut options_total) = (0, 0);

    let labels = (0..8).flat_map(|n| {
        let file = json(corpus.join(format!("digest/labels{n}.json")));
        file.as_array().unwrap().clone()
    });
    for label in labels {
        let id = label["id"].as_i64().unwrap();
        let expected = match label["strategy"].as_str().unwrap() {
            "unreadable" => continue,
            "external-tool" | "save-game" => "unsupported",
            other => other,
        };
        let doc = json(corpus.join(format!("corpus/{id}.json")));
        let files: Vec<SourceFile> = doc["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| SourceFile {
                path: text(&f[0]),
                size: f[1].as_u64().unwrap(),
            })
            .filter(|f| !f.path.ends_with('/'))
            .collect();
        let texts: Vec<String> = doc["texts"]
            .as_object()
            .unwrap()
            .values()
            .map(text)
            .collect();
        let title = text(&doc["name"]);
        let p = analyse(
            &Archive {
                title: &title,
                files: &files,
                readme: &texts.join("\n"),
                list_pak: &|_| None,
            },
            &index,
        );
        let got = match p.strategy {
            Strategy::PakOverlay => "pak-overlay",
            Strategy::ModioPak => "modio-pak",
            Strategy::WholePak => "whole-pak",
            Strategy::GameDir => "game-dir",
            Strategy::Unsupported => "unsupported",
        };
        confusion
            .entry((expected.into(), got.into()))
            .or_default()
            .push(id);
        if expected != "pak-overlay" || got != "pak-overlay" {
            continue;
        }

        overlays += 1;
        let defaults: Vec<String> = label["default"]
            .as_array()
            .unwrap()
            .iter()
            .map(text)
            .collect();
        let mut want = BTreeSet::new();
        for map in label["maps"].as_array().unwrap() {
            let (from, to) = (text(&map["from"]), text(&map["to"]));
            // Labels without options list no defaults: everything is installed.
            let on = defaults.is_empty()
                || defaults.iter().any(|d| {
                    from == *d
                        || from.starts_with(&format!("{d}/"))
                        || d.starts_with(&format!("{from}/"))
                });
            if !on {
                continue;
            }
            for f in files.iter().filter(|f| is_game_data(&extension(&f.path))) {
                let rest = if from == "." || from.is_empty() {
                    Some(format!("/{}", f.path))
                } else {
                    f.path
                        .strip_prefix(&from)
                        .filter(|r| r.is_empty() || r.starts_with('/'))
                        .map(str::to_string)
                };
                if let Some(rest) = rest {
                    want.insert(format!("{to}{rest}").trim_matches('/').to_lowercase());
                }
            }
        }
        let have: BTreeSet<String> = p
            .components
            .iter()
            .filter(|c| c.default_on)
            .flat_map(|c| &c.files)
            .filter_map(|f| match &f.target {
                Target::Pak { entry, .. } => Some(entry.to_lowercase()),
                _ => None,
            })
            .collect();
        let score =
            want.intersection(&have).count() as f32 / want.union(&have).count().max(1) as f32;
        if score > 0.999 {
            exact += 1;
        } else if score >= 0.9 {
            near += 1;
        } else {
            let parts: Vec<_> = p
                .components
                .iter()
                .take(6)
                .map(|c| (c.label.as_str(), c.kind, c.default_on, c.file_count))
                .collect();
            println!(
                "FILES {id} {title:?} {score:.2} want {} have {}\n   missing {:?}\n   extra {:?}\n   default {defaults:?}\n   got {parts:?}",
                want.len(),
                have.len(),
                want.difference(&have).take(2).collect::<Vec<_>>(),
                have.difference(&want).take(2).collect::<Vec<_>>(),
            );
        }
        let count = label["options"].as_array().unwrap().len();
        if count > 1 {
            options_total += 1;
            if count == p.components.len() {
                options_equal += 1;
            } else {
                println!("OPTIONS {id} want {count} have {}", p.components.len());
            }
        }
    }
    println!("overlays {overlays}: exact {exact}, near {near}; option counts equal {options_equal}/{options_total}");
    for ((want, got), ids) in confusion {
        let wrong = if want == got {
            String::new()
        } else {
            format!("{ids:?}")
        };
        println!("{want:12} -> {got:12} {:4} {wrong}", ids.len());
    }
}
