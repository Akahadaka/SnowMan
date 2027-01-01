use super::*;
use crate::game_starter::tests::{foreign, older};
use crate::library::LOCAL_ID_BASE;
use crate::model::{FileByHand, ProfileMod, ReshadeProblemKind, SharedModStatus, UpdateWay};
use crate::pak::tests::write_pak;
use crate::pak::Pak;
use crate::pe::tests::write_library;
use crate::published_catalog::tests::{go_offline, pack, serve as published};
use crate::reshade::tests::{ADD_ON, NORMAL};
use std::fs::File;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::Arc;

#[path = "app_usage_tests.rs"]
pub mod usage;

const TRUCK: &str = "[media]/classes/trucks/a.xml";

/// What the pretend computer answers.
#[derive(Default)]
pub struct Pretend {
    found: Vec<DetectedGame>,
    pub running: Vec<Option<PathBuf>>,
    /// Given once instead of `running`.
    once: Option<Option<PathBuf>>,
    /// How often that was asked since it changed.
    asked: usize,
    /// How long the games have been running.
    pub age: Option<Duration>,
    /// Bytes left on the drive.
    pub free_space: Option<u64>,
}

fn computer(pretend: &Arc<Mutex<Pretend>>) -> Computer {
    let (found, running) = (Arc::clone(pretend), Arc::clone(pretend));
    let (space, age) = (Arc::clone(pretend), Arc::clone(pretend));
    Computer {
        detect: Box::new(move |_| lock(&found).found.clone()),
        running: Box::new(move || {
            let mut pretend = lock(&running);
            pretend.asked += 1;
            match pretend.once.take() {
                Some(program) => vec![program],
                None => pretend.running.clone(),
            }
        }),
        age: Box::new(move |_| lock(&age).age),
        free_space: Box::new(move |_| lock(&space).free_space),
    }
}

pub struct World {
    pub dir: tempfile::TempDir,
    pub app: App,
    pub pretend: Arc<Mutex<Pretend>>,
}

/// The app with a small pretend game. Nothing outside the temporary folder is touched.
pub fn world() -> World {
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
    let pretend = Arc::default();
    let app = start(&at("data"), &at("docs"), &pretend);
    World { dir, app, pretend }
}

fn start(data: &Path, documents: &Path, pretend: &Arc<Mutex<Pretend>>) -> App {
    App::new(
        data.into(),
        documents.into(),
        "SnowMan test".into(),
        computer(pretend),
        Telemetry::new(data, None),
        CrashReports::new(data, None),
        Box::new(|_| {}),
    )
    .unwrap()
}

impl App {
    /// Imports a file in the place of the mod with its name, if there is one.
    pub fn import_again(&self, path: &str) -> Result<AppState> {
        let name = local_name(Path::new(path))?;
        let find = |l: &Library| {
            l.mods
                .iter()
                .find(|m| m.name == name)
                .map(|m| m.key.clone())
        };
        let old = find(&lock(&self.library));
        self.import_local(path, old.as_deref(), "")
    }
}

impl World {
    /// SnowMan started again on the same data, as after a crash.
    pub fn restart(&self) -> App {
        start(&self.app.data, &self.app.documents, &self.pretend)
    }

    pub fn archive(&self, name: &str, files: &[(&str, &str)]) -> String {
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
        page: String::new(),
        sha256: String::new(),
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
    let state = w.app.import_again(&zip).unwrap();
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
    assert!(w.app.import_again(&zip).is_err());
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
    w.app.import_again(&zip).unwrap();
    w.app.begin_session(true).unwrap();

    let again = w.restart();
    assert!(again.begin_session(true).is_err());
    assert!(again.recover().is_none());
    assert_eq!(w.game_file(TRUCK), "<Truck/>");
    assert!(again.session().message.contains("interrupted"));
    assert_eq!(again.state().library.len(), 1);
}

#[test]
fn plans_are_renewed_when_the_game_is_updated() {
    let w = world();
    let zip = w.archive("T.zip", &[("b.xml", "<Truck x=\"1\"/>")]);
    w.app.import_again(&zip).unwrap();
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
    let state = w.app.import_again(&zip).unwrap();
    fs::write(&zip, "damaged").unwrap();
    assert!(w.app.import_again(&zip).is_err());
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
    w.app.import_again(&pak.to_string_lossy()).unwrap();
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

/// Two mods whose keys give the same folder number.
const TWINS: [&str; 2] = ["truck 196", "truck 2488"];

impl World {
    fn import_pak(&self, name: &str, text: &str) {
        let pak = self.dir.path().join(format!("{name}.pak"));
        write_pak(&pak, &[("classes\\trucks\\mine.xml", text.as_bytes())]);
        self.app.import_again(&pak.to_string_lossy()).unwrap();
    }

    fn local_ids(&self) -> Vec<i64> {
        lock(&self.app.library)
            .mods
            .iter()
            .map(|m| m.local_id)
            .collect()
    }
}

#[test]
fn imported_paks_never_share_a_folder() {
    let w = world();
    for name in TWINS {
        w.import_pak(name, name);
    }
    let stored = |app: &App| -> Vec<Vec<u8>> {
        let library = lock(&app.library).clone();
        let files = library.mods.iter().zip(TWINS);
        files
            .map(|(m, name)| fs::read(app.mod_folder(m).join(format!("files/{name}.pak"))).unwrap())
            .collect()
    };
    let before = stored(&w.app);
    let ids = w.local_ids();
    assert_eq!(ids, [949_798_131, 949_798_132]);

    w.app.begin_session(true).unwrap();
    let mods = w.dir.path().join("docs/Mods/.modio/mods");
    assert_eq!(deploy::installed_ids(&mods), [5, ids[0], ids[1]]);
    w.app.restore("").unwrap();
    assert_eq!(deploy::installed_ids(&mods), [5]);
    assert_eq!(stored(&w.app), before);
}

#[test]
fn folder_numbers_stay_as_they_are() {
    let w = world();
    for name in TWINS {
        w.import_pak(name, name);
    }
    let ids = w.local_ids();
    let after =
        |app: &App| -> Vec<i64> { lock(&app.library).mods.iter().map(|m| m.local_id).collect() };
    // A new version, and a change of the plan.
    w.import_pak(TWINS[1], "newer");
    assert_eq!(w.local_ids(), ids);
    w.app.remove_mod(&local_key(TWINS[0]), true).unwrap();
    assert_eq!(w.local_ids(), ids[1..]);
    assert_eq!(after(&w.restart()), ids[1..]);

    // An older SnowMan does not know the field, and computes the number.
    let file = w.app.data.join("state.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    state["mods"][0].as_object_mut().unwrap().remove("localId");
    fs::write(&file, state.to_string()).unwrap();
    assert_eq!(after(&w.restart()), [949_798_131]);
}

#[test]
fn a_shared_profile_reports_what_it_cannot_fetch() {
    let w = world();
    let zip = w.archive(
        "T.zip",
        &[("[media]/classes/trucks/a.xml", "<Truck x=\"1\"/>")],
    );
    w.app.import_again(&zip).unwrap();
    w.app.import_game_mods().unwrap();
    let id = w.app.state().active_profile_id;
    let code = w.app.export_profile(&id).unwrap();
    w.app.remove_mod(&local_key("T"), true).unwrap();
    let preview = w.app.inspect_profile(&code).unwrap();
    let status: Vec<SharedModStatus> = preview.mods.iter().map(|m| m.status).collect();
    assert_eq!(preview.name, "Default");
    assert_eq!(
        status,
        [SharedModStatus::ByHand, SharedModStatus::Installed]
    );
    let result = w.app.import_profile(&code, "Shared").unwrap();
    assert_eq!(result.installed, ["Game mod"]);
    assert!(result.notes.is_empty() && result.failed.is_empty());
    let missing = FileByHand {
        name: "T".into(),
        has_checksum: true,
        ..FileByHand::default()
    };
    assert_eq!(result.to_fetch, [missing]);
    let state = w.app.state();
    assert_eq!(state.profiles.len(), 2);
    assert_ne!(state.active_profile_id, id);
}

const PAGE: &str = "https://www.nexusmods.com/snowrunner/mods/53";
const OTHER_PAGE: &str = "https://www.nexusmods.com/snowrunner/mods/80";
const MILD_AND_WILD: [(&str, &str); 2] = [
    ("Mild/[media]/classes/trucks/a.xml", "<Truck mild=\"1\"/>"),
    ("Wild/[media]/classes/trucks/a.xml", "<Truck wild=\"1\"/>"),
];

impl World {
    /// Imports a file as a new mod. Returns its key.
    fn import_new(&self, path: &str, page: &str) -> String {
        let state = self.app.import_local(path, None, page).unwrap();
        state.library.last().unwrap().key.clone()
    }

    fn library_mod(&self, key: &str) -> LibraryMod {
        lock(&self.app.library).newest(key).unwrap().clone()
    }
}

#[test]
fn a_new_version_under_another_name_takes_the_place_of_the_old_one() {
    let w = world();
    let old = w.archive("Truck 1.0.zip", &MILD_AND_WILD);
    let other = w.archive("Other.zip", &[(TRUCK, "<Truck/>")]);
    let key = w.import_new(&old, PAGE);
    w.import_new(&other, "");
    let plan = w.library_mod(&key).plan;
    let wild = plan.components.iter().find(|c| c.id.contains("wild"));
    let wild = vec![wild.unwrap().id.clone()];
    w.app.set_selection(&key, Some(&wild)).unwrap();
    let first = w.app.state().active_profile_id;
    let copy = |l: &mut Library| l.duplicate_profile(&first, "Copy");
    w.app.edit(copy).unwrap();
    w.app.set_enabled(&key, false).unwrap();
    let before = w.app.state();
    let (folder, was) = (w.folder(&key), w.library_mod(&key));

    let new = w.archive("Truck 2.0.zip", &MILD_AND_WILD);
    assert!(w.app.inspect_import(&new, "").unwrap().same_name.is_empty());
    w.app.import_local(&new, Some(&key), "").unwrap();
    let now = w.library_mod(&key);
    assert_eq!(now.name, "Truck 2.0");
    assert_eq!((&now.page, now.local_id), (&was.page, was.local_id));
    assert_ne!(now.sha256, "");
    assert!(!folder.exists());
    let after = w.app.state();
    assert_eq!(after.library.len(), 2);
    let entries = |state: &AppState| serde_json::to_value(&state.profiles).unwrap();
    assert_eq!(
        entries(&after),
        entries(&before),
        "order, switch and options"
    );
    let found = w.app.inspect_import(&new, "").unwrap();
    assert_eq!(found.same_name, [key.as_str()]);
    assert!(w.app.inspect_import(&old, "").unwrap().same_name.is_empty());

    // Another page, and a name that another mod has.
    let folder = w.dir.path().join("newer");
    fs::create_dir(&folder).unwrap();
    let taken = w.archive("newer/Other.zip", &MILD_AND_WILD);
    w.app.import_local(&taken, Some(&key), OTHER_PAGE).unwrap();
    let now = w.library_mod(&key);
    assert_eq!(
        (now.name.as_str(), now.page.as_str()),
        ("Other (2)", OTHER_PAGE)
    );

    // What cannot be installed does not replace what can.
    let bad = w.archive("Bad.zip", &[("readme.txt", "hello")]);
    let error = w.app.import_local(&bad, Some(&key), "").unwrap_err();
    assert!(error.contains("Other (2)"), "{error}");
    assert_eq!(w.library_mod(&key).name, "Other (2)");
    assert!(w.folder(&key).join("files").is_dir());
}

#[test]
fn a_new_mod_never_takes_the_place_of_another_one() {
    let w = world();
    w.app.import_game_mods().unwrap();
    let old = w.archive("Truck.zip", &[(TRUCK, "<Truck v=\"1\"/>")]);
    let new = w.archive("Truck 2.zip", &[(TRUCK, "<Truck v=\"2\"/>")]);
    let key = w.import_new(&old, "");
    w.app.import_local(&new, Some(&key), "").unwrap();
    let was = w.library_mod(&key);
    let again = w.import_new(&old, "");
    assert_ne!(again, key);
    assert_eq!(w.library_mod(&again).name, "Truck (2)");
    let now = w.library_mod(&key);
    assert_eq!((now.name, now.folder), (was.name, was.folder));

    assert!(w.app.import_local(&new, Some("modio-5"), "").is_err());
    assert!(w.app.import_local(&new, Some("gone"), "").is_err());
    assert_eq!(w.app.state().library.len(), 3);
}

#[test]
fn a_page_is_checked_stored_and_removed() {
    let w = world();
    w.app.import_game_mods().unwrap();
    let zip = w.archive("Truck.zip", &[(TRUCK, "<Truck/>")]);
    assert!(w.app.import_local(&zip, None, "https://evil.com/").is_err());
    let key = w.import_new(&zip, "https://nexusmods.com/snowrunner/mods/053?tab=files");
    assert_eq!(w.library_mod(&key).page, PAGE);

    let look = |page: &str| w.app.inspect_import(&zip, page).unwrap();
    assert_eq!(look(PAGE).same_page, [key.as_str()]);
    assert!(look(OTHER_PAGE).same_page.is_empty() && look(OTHER_PAGE).page_error.is_empty());
    assert!(look("  ").same_page.is_empty() && look("  ").page_error.is_empty());
    assert!(!look("nexus").page_error.is_empty());

    assert!(w.app.set_page(&key, "nexus").is_err());
    w.app.set_page(&key, OTHER_PAGE).unwrap();
    assert_eq!(w.library_mod(&key).page, OTHER_PAGE);
    w.app.set_page(&key, " ").unwrap();
    assert_eq!(w.library_mod(&key).page, "");
    assert!(w.app.set_page("modio-5", PAGE).is_err());
}

#[test]
fn a_page_that_is_changed_during_an_import_stays() {
    let w = world();
    let zip = w.archive("Truck.zip", &[(TRUCK, "<Truck/>")]);
    let key = w.import_new(&zip, PAGE);
    let origin = Origin {
        key: key.clone(),
        modio_id: 0,
        ..origin(0, 0)
    };
    let fill = |_: &Path, files: &Path| {
        w.app.set_page(&key, OTHER_PAGE)?;
        archive::import(Path::new(&zip), files)
    };
    w.app.install(&origin, Reach::Update(None), fill).unwrap();
    assert_eq!(w.library_mod(&key).page, OTHER_PAGE);
}

#[test]
fn the_game_does_not_get_to_see_a_page() {
    let w = world();
    w.import_pak("mine", "x");
    let key = local_key("mine");
    w.app.set_page(&key, PAGE).unwrap();
    assert_eq!(w.library_mod(&key).page, PAGE);
    w.app.begin_session(true).unwrap();
    let id = w.local_ids()[0];
    let folder = w.dir.path().join(format!("docs/Mods/.modio/mods/{id}"));
    let record = fs::read_to_string(folder.join("modio.json")).unwrap();
    assert!(!record.contains("nexus"));
    w.app.restore("").unwrap();
}

#[test]
fn a_new_version_of_an_add_on_keeps_its_settings() {
    let w = world();
    let hud = |name: &str, ini: &str| w.archive(name, &[("Hud.addon64", name), ("Hud.ini", ini)]);
    let key = w.import_new(&hud("Hud 1.zip", "size=1"), "");
    let read = |key: &str| fs::read_to_string(w.folder(key).join("files/Hud.ini")).unwrap();
    fs::write(w.folder(&key).join("files/Hud.ini"), "size=7").unwrap();
    w.app
        .import_local(&hud("Hud 2.zip", "size=1"), Some(&key), "")
        .unwrap();
    assert_eq!(read(&key), "size=7");
    let code = fs::read_to_string(w.folder(&key).join("files/Hud.addon64")).unwrap();
    assert_eq!(code, "Hud 2.zip");

    // Of several parts with that file, only the one that is the same.
    let parts = |name: &str, folders: [&str; 2]| {
        let files = folders.map(|f| [(format!("{f}/x.addon64"), f), (format!("{f}/x.ini"), f)]);
        let files: Vec<(&str, &str)> = files.iter().flatten().map(|(p, t)| (&**p, *t)).collect();
        w.archive(name, &files)
    };
    let key = w.import_new(&parts("Parts 1.zip", ["Small", "Large"]), "");
    let ini = |folder: &str| w.folder(&key).join(format!("files/{folder}/x.ini"));
    fs::write(ini("Small"), "tuned").unwrap();
    let new = parts("Parts 2.zip", ["Small", "Huge"]);
    w.app.import_local(&new, Some(&key), "").unwrap();
    assert_eq!(fs::read_to_string(ini("Small")).unwrap(), "tuned");
    assert_eq!(fs::read_to_string(ini("Huge")).unwrap(), "Huge");

    // The preset is the mod itself.
    let preset = |name: &str, text: &str| w.archive(name, &[("ReShade.ini", text)]);
    let key = w.import_new(&preset("Look 1.zip", "old"), "");
    w.app
        .import_local(&preset("Look 2.zip", "new"), Some(&key), "")
        .unwrap();
    let text = fs::read_to_string(w.folder(&key).join("files/ReShade.ini")).unwrap();
    assert_eq!(text, "new");
}

#[test]
fn a_friend_is_told_which_files_to_fetch() {
    let (host, friend) = (world(), world());
    let hud = |w: &World, version: &str| w.archive("Hud.zip", &[("Hud.addon64", version)]);
    let truck = |w: &World| w.archive("Truck.zip", &MILD_AND_WILD);
    let files = [hud(&host, "1"), truck(&host)];
    let keys = [
        host.import_new(&files[0], PAGE),
        host.import_new(&files[1], ""),
    ];
    let folder = host.dir.path().join("Folder");
    fs::create_dir_all(folder.join("[media]/classes/trucks")).unwrap();
    fs::write(folder.join("[media]/classes/trucks/b.xml"), "<Truck/>").unwrap();
    let folder = host.import_new(&folder.to_string_lossy(), OTHER_PAGE);
    assert_eq!(host.library_mod(&folder).sha256, "");
    host.app.set_enabled(&keys[0], true).unwrap();
    let plan = host.library_mod(&keys[1]).plan;
    let options = plan.components.iter().filter(|c| c.id.contains("wild"));
    let wild: Vec<String> = options.map(|c| c.id.clone()).collect();
    host.app.set_selection(&keys[1], Some(&wild)).unwrap();
    host.app.edit(|l| l.move_mod(&keys[1], 0)).unwrap();
    let code = host
        .app
        .export_profile(&host.app.state().active_profile_id)
        .unwrap();

    let look = |app: &App| -> Vec<(SharedModStatus, String, bool)> {
        let mods = app.inspect_profile(&code).unwrap().mods;
        mods.into_iter()
            .map(|m| (m.status, m.page, m.has_checksum))
            .collect()
    };
    let by_hand = |page: &str, has| (SharedModStatus::ByHand, page.to_string(), has);
    assert_eq!(
        look(&friend.app),
        [
            by_hand("", true),
            by_hand(PAGE, true),
            by_hand(OTHER_PAGE, false)
        ]
    );
    let result = friend.app.import_profile(&code, "Too early").unwrap();
    let missing: Vec<&str> = result.to_fetch.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(missing, ["Truck", "Hud", "Folder"]);
    assert!(result.installed.is_empty() && result.failed.is_empty());

    // The same file, and another one from the same page.
    friend.import_new(&truck(&friend), "");
    let own = friend.import_new(&hud(&friend, "2"), PAGE);
    let status: Vec<_> = look(&friend.app).into_iter().map(|m| m.0).collect();
    assert_eq!(
        status,
        [
            SharedModStatus::Installed,
            SharedModStatus::SamePage,
            SharedModStatus::ByHand
        ]
    );
    let result = friend.app.import_profile(&code, "Shared").unwrap();
    assert_eq!(result.installed, ["Truck"]);
    assert_eq!(result.left_off, ["Hud"], "program code stays off");
    assert_eq!(result.to_fetch.len(), 1);
    let to_compare = FileByHand {
        name: "Hud".into(),
        page: PAGE.into(),
        has_checksum: true,
        here: vec!["Hud".into()],
    };
    assert_eq!(result.to_compare, [to_compare]);
    let state = friend.app.state();
    let mods = &state.profiles.last().unwrap().mods;
    let keys: Vec<&str> = mods.iter().map(|m| m.key.as_str()).collect();
    assert_eq!(keys, [local_key("Truck").as_str(), own.as_str()]);
    assert_eq!(mods[0].selected.as_deref(), Some(&*wild));

    // Two of one page are here, and nothing says which one is meant.
    friend.import_new(&hud(&friend, "3"), PAGE);
    let result = friend.app.import_profile(&code, "Unclear").unwrap();
    let hud = result.to_fetch.iter().find(|f| f.name == "Hud").unwrap();
    assert_eq!(hud.here, ["Hud", "Hud (2)"]);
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
fn the_name_of_a_download_from_nexus_loses_its_technical_end() {
    for (file, name) in [
        // As downloaded on 2026-12-29.
        (
            "SnowRunnerRadio V1.4.1 85 1.4.1 2026-12-11T17-03Z LA4yIQRdb.zip",
            "SnowRunnerRadio V1.4.1",
        ),
        (
            "Boots 2 Go 91 0.45-beta 2026-12-27T22-40Z aB3_x-9Qz (1).7z",
            "Boots 2 Go 0.45-beta",
        ),
        (
            "Radio 85 the best one 2026-12-11T17-03Z LA4yIQRdb.zip",
            "Radio 85 the best one",
        ),
        ("Truck 85 1.4.1.zip", "Truck 85 1.4.1"),
        ("Map 2026-12-11.zip", "Map 2026-12-11"),
    ] {
        assert_eq!(local_name(Path::new(file)).unwrap(), name, "{file}");
    }
}

#[test]
fn a_second_file_of_the_same_name_does_not_replace_the_first() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    let same_name = || w.app.inspect_import(&zip, "").unwrap().same_name;
    assert!(same_name().is_empty());
    w.app.import_local(&zip, None, "").unwrap();
    assert_eq!(same_name(), [local_key("T")]);
    w.app.import_local(&zip, None, "").unwrap();
    let state = w.app.import_again(&zip).unwrap();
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
    let state = w.app.import_again(&zip).unwrap();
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
    let state = w.app.import_again(&zip).unwrap();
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
    assert!(w.app.is_playing(), "SnowMan has to stay open");
    w.app.restore("").unwrap();
    assert_eq!(fs::read_to_string(&config).unwrap(), on);
    assert!(!w.app.is_playing());
}

#[test]
fn an_interrupted_session_can_be_given_up() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    w.app.import_again(&zip).unwrap();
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
    w.app.import_again(&zip).unwrap();
    // The way Steam lays out its library.
    let steamapps = w.dir.path().join("steamapps");
    let install = steamapps.join("common/SnowRunner");
    fs::create_dir_all(steamapps.join("common")).unwrap();
    fs::rename(w.dir.path().join("game"), &install).unwrap();
    w.app
        .edit(|l| {
            l.installations[0].install_path = install.to_string_lossy().into();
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
    let game = w.app.begin_session(true).unwrap();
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
        w.app.follow_game(&game, true, false);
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
    w.app.import_again(&zip).unwrap();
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
    w.app.import_again(&zip).unwrap();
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

/// Why add-ons would do nothing, and in which mods.
fn reshade_problem(app: &App) -> Option<(ReshadeProblemKind, Vec<String>)> {
    app.state().reshade_problem.map(|p| (p.kind, p.mods))
}

#[test]
fn says_which_reshade_an_add_on_misses() {
    use ReshadeProblemKind::{Missing, NormalBuild};
    let w = world();
    let bin = w.dir.path().join("game/Sources/Bin");
    let hud = [("Hud.addon64", "code"), ("Hud.ini", "size=1")];
    let zip = w.archive("Hud.zip", &hud);
    let key = w.app.import_again(&zip).unwrap().library[0].key.clone();
    assert_eq!(reshade_problem(&w.app), None, "it starts switched off");
    let state = w.app.set_enabled(&key, true).unwrap();
    assert_eq!(state.reshade_problem.unwrap().kind, Missing);
    let problem = |kind| Some((kind, vec!["Hud".to_string()]));

    // The player installs ReShade while SnowMan runs.
    fs::write(bin.join("dxgi.dll"), NORMAL).unwrap();
    assert_eq!(reshade_problem(&w.app), problem(NormalBuild));
    fs::write(bin.join("ReShade64.dll"), ADD_ON).unwrap();
    assert_eq!(reshade_problem(&w.app), problem(NormalBuild));
    fs::write(bin.join("dxgi.dll"), ADD_ON).unwrap();
    assert_eq!(reshade_problem(&w.app), None);
    fs::remove_file(bin.join("dxgi.dll")).unwrap();
    fs::remove_file(bin.join("ReShade64.dll")).unwrap();

    // One that comes with a mod counts while that mod is on, and replaces the one in the folder.
    let text = |bytes: &'static [u8]| std::str::from_utf8(bytes).unwrap();
    let import = |name: &str, bytes| {
        let zip = w.archive(name, &[("dxgi.dll", text(bytes))]);
        let state = w.app.import_again(&zip).unwrap();
        state.library.last().unwrap().key.clone()
    };
    let shade = import("Shade.zip", ADD_ON);
    assert_eq!(reshade_problem(&w.app), problem(Missing));
    w.app.set_enabled(&shade, true).unwrap();
    assert_eq!(reshade_problem(&w.app), None);
    fs::write(bin.join("DXGI.dll"), NORMAL).unwrap();
    assert_eq!(reshade_problem(&w.app), None);
    w.app.set_enabled(&shade, false).unwrap();
    assert_eq!(reshade_problem(&w.app), problem(NormalBuild));

    // The start is not refused.
    w.app.begin_session(true).unwrap();
    assert!(bin.join("Hud.addon64").is_file());
    w.app.restore("").unwrap();
    assert!(!bin.join("Hud.addon64").exists() && bin.join("dxgi.dll").exists());
}

#[test]
fn the_reshade_that_counts_is_the_one_that_a_session_would_load() {
    let w = world();
    let bin = w.dir.path().join("game/Sources/Bin");
    let hud = w.archive("Hud.zip", &[("Hud.addon64", "code")]);
    let key = w.import_new(&hud, "");
    w.app.set_enabled(&key, true).unwrap();
    // A newer one offers more. It is kept over the older one of a mod.
    let library = |functions: &[&str], text: &[u8]| write_library(functions, &[], text);
    let path = w.dir.path().join("Shade.zip");
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    zip.start_file("dxgi.dll", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&library(&["CreateDXGIFactory", "ReShadeVersion"], ADD_ON))
        .unwrap();
    zip.finish().unwrap();
    let shade = w.import_new(&path.to_string_lossy(), "");
    w.app.set_enabled(&shade, true).unwrap();
    assert_eq!(reshade_problem(&w.app), None);
    let newer = library(
        &["CreateDXGIFactory", "CreateDXGIFactory2", "ReShadeVersion"],
        NORMAL,
    );
    fs::write(bin.join("dxgi.dll"), &newer).unwrap();
    let problem = reshade_problem(&w.app).unwrap();
    assert_eq!(problem.0, ReshadeProblemKind::NormalBuild);
    w.app.begin_session(true).unwrap();
    assert_eq!(fs::read(bin.join("dxgi.dll")).unwrap(), newer);
    w.app.restore("").unwrap();
}

#[test]
fn tells_the_ui_when_reshade_appears() {
    let w = world();
    let zip = w.archive("Hud.zip", &[("Hud.addon64", "code")]);
    let key = w.app.import_again(&zip).unwrap().library[0].key.clone();
    w.app.set_enabled(&key, true).unwrap();
    let before = w.app.what_to_watch();
    assert_eq!(w.app.what_to_watch(), before);
    let dll = w.dir.path().join("game/Sources/Bin/dxgi.dll");
    fs::write(dll, ADD_ON).unwrap();
    assert_ne!(w.app.what_to_watch(), before);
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
        w.app.import_again(&path.to_string_lossy()).unwrap();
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
fn the_picker_works_offline() {
    let w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Only(&first, Some(true)));
    w.publish(4);
    let list = w.app.mod_versions(7);
    assert!(
        list.problem.contains("cannot be reached"),
        "{}",
        list.problem
    );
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
    w.app.import_again(&zip).unwrap();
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

    let app = w.restart();
    let w = World { app, ..w };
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
    w.app.import_again(&zip).unwrap();
    let plan = w
        .app
        .mod_folder(&w.app.state().library[0])
        .join("plan.json");
    let pak = w.dir.path().join("game/preload/paks/client/initial.pak");
    let update_game = || {
        let files: [(&str, &[u8]); 2] = [
            ("[media]\\classes\\trucks\\a.xml", b"<Truck/>"),
            ("[media]\\classes\\trucks\\new.xml", b"<Truck/>"),
        ];
        write_pak(&pak, &files);
    };
    let mut watch = GameWatch::default();
    w.app.watch_game_version(&mut watch);
    w.app.watch_game_version(&mut watch);
    let first = fs::read(&plan).unwrap();

    update_game();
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

// ----- two installations

pub const EPIC_PROFILE: &str = "docs/My Games/SnowRunner/base/storage/abc123/user_profile.dat";

/// Steam's game, which is active, and Epic's beside it. Both have the same content, and one mod in the
/// paks as well as one in the shared folder is on.
pub fn two_games() -> World {
    let mut w = world();
    let at = |p: &str| w.dir.path().join(p);
    for file in [
        "preload/paks/client/initial.pak",
        "Sources/Bin/SnowRunner.exe",
    ] {
        let to = at("epic/en_us").join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(at("game").join(file), to).unwrap();
    }
    let pak = at("epic/en_us/preload/paks/client/initial.pak");
    let file = fs::OpenOptions::new().write(true).open(pak).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
        .unwrap();
    fs::create_dir_all(at(EPIC_PROFILE).parent().unwrap()).unwrap();
    fs::write(at(EPIC_PROFILE), "{\"UserProfile\":{\"epic\":1}}\0").unwrap();

    let steam = w.detected(StoreId::Steam, "game", "saves/user_profile.cfg");
    let epic = w.detected(StoreId::Epic, "epic", EPIC_PROFILE);
    lock(&w.pretend).found = vec![steam, epic];
    w.app = w.restart();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    w.app.import_again(&zip).unwrap();
    let pak = w.dir.path().join("Shared.pak");
    write_pak(&pak, &[("classes\\trucks\\mine.xml", b"<Truck/>")]);
    w.app.import_again(&pak.to_string_lossy()).unwrap();
    w
}

/// Checksums of both games with their profile files, and of the shared folder.
type Prints = [std::collections::HashMap<PathBuf, u32>; 3];

impl World {
    fn detected(&self, store: StoreId, folder: &str, profile: &str) -> DetectedGame {
        let path = |p: &str| game::text(Some(self.dir.path().join(p)));
        DetectedGame {
            store,
            install_path: path(folder),
            mods_path: path("docs/Mods"),
            profile_config_path: path(profile),
        }
    }

    fn id_of(&self, store: StoreId) -> String {
        let list = self.app.state().installations;
        list.into_iter().find(|i| i.store == store).unwrap().id
    }

    pub fn switch_to(&self, store: StoreId) -> AppState {
        self.app.select_installation(&self.id_of(store)).unwrap()
    }

    /// Starts and closes games, and waits until the thread that follows them has seen it.
    fn run(&self, games: &[&str]) {
        self.set_running(games);
        let started = Instant::now();
        while lock(&self.pretend).asked < 8 && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn set_running(&self, games: &[&str]) {
        let programs = games.iter().map(|game| match *game {
            "steam" => Some(self.dir.path().join("game/Sources/Bin/SnowRunner.exe")),
            "epic" => Some(
                self.dir
                    .path()
                    .join("epic/en_us/Sources/Bin/SnowRunner.exe"),
            ),
            "refused" => None,
            other => Some(PathBuf::from(other)),
        });
        let running = programs.collect();
        let mut pretend = lock(&self.pretend);
        pretend.running = running;
        pretend.asked = 0;
    }

    fn prints(&self) -> Prints {
        let of = |folders: [&str; 2]| {
            let mut all = std::collections::HashMap::new();
            for folder in folders {
                all.extend(deploy::fingerprint(&self.dir.path().join(folder)));
            }
            // Copies that SnowMan keeps for the next session.
            all.retain(|p, _| !p.to_string_lossy().contains(".snowman"));
            all
        };
        [
            of(["game", "saves"]),
            of(["epic", "docs/My Games"]),
            of(["docs/Mods", "docs/Mods"]),
        ]
    }
}

fn own_log(app: &App) -> String {
    fs::read_to_string(app.data.join("snowman.log")).unwrap_or_default()
}

/// Ends the session if the test fails, or its other threads would go on for ever.
struct EndOnPanic<'a>(&'a App);

impl Drop for EndOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.set_session(SessionPhase::Idle, false, "");
        }
    }
}

fn wait_for(app: &App, phase: SessionPhase) {
    let started = Instant::now();
    while app.session().phase != phase {
        let now = app.session();
        assert!(started.elapsed() < Duration::from_secs(20), "{now:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn both_games_are_listed_with_their_names() {
    let w = two_games();
    let state = w.app.state();
    let names: Vec<_> = state.installations.iter().map(|i| &*i.name).collect();
    assert_eq!(names, ["Steam", "Epic"]);
    assert!(state
        .installations
        .iter()
        .all(|i| i.is_found && i.is_detected));
    // The one that an older SnowMan used stays active.
    assert_eq!(state.active_installation_id, state.installations[0].id);
    assert_eq!(state.session.game, "Steam");
    let json = serde_json::to_value(&state).unwrap();
    assert_eq!(json["installations"][1]["store"], "epic");
    assert_eq!(json["installations"][1]["isFound"], true);
    assert_eq!(json["activeInstallationId"], json["installations"][0]["id"]);
    let waiting = serde_json::to_value(SessionPhase::Waiting).unwrap();
    assert_eq!(waiting, "waiting");

    // Uninstalled while SnowMan runs, and then looked for again.
    fs::rename(w.dir.path().join("epic"), w.dir.path().join("moved")).unwrap();
    let epic = &w.app.state().installations[1];
    assert!(!epic.is_found && epic.is_detected);
    lock(&w.pretend).found.pop();
    let state = w.app.detect_games().unwrap();
    assert!(!state.installations[1].is_detected);
    let state = w.app.remove_installation(&state.installations[1].id);
    assert_eq!(state.unwrap().installations.len(), 1);
}

#[test]
fn the_player_chooses_between_several_at_the_first_start() {
    let w = world();
    let fresh = |found: Vec<DetectedGame>| {
        lock(&w.pretend).found = found;
        let data = tempfile::tempdir().unwrap();
        let app = start(data.path(), &w.app.documents, &w.pretend);
        (data, app)
    };
    let steam = w.detected(StoreId::Steam, "game", "saves/user_profile.cfg");
    let epic = DetectedGame {
        store: StoreId::Epic,
        ..w.detected(StoreId::Epic, "epic", "")
    };
    fs::create_dir_all(w.dir.path().join("epic")).unwrap();
    for file in [
        "preload/paks/client/initial.pak",
        "Sources/Bin/SnowRunner.exe",
    ] {
        let to = w.dir.path().join("epic").join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(w.dir.path().join("game").join(file), to).unwrap();
    }

    let (_data, one) = fresh(vec![steam.clone()]);
    assert_eq!(one.settings().install_path, steam.install_path);
    assert!(one.state().game_ready);

    let (data, several) = fresh(vec![steam, epic.clone()]);
    let state = several.state();
    assert_eq!(state.active_installation_id, "");
    assert!(!state.game_ready && state.session.game.is_empty());
    assert_eq!(state.settings.mods_path, epic.mods_path);
    assert!(several.begin_session(true).is_err());
    // Global settings can be changed before the choice.
    let mut settings = several.settings();
    settings.backup_saves = false;
    settings.install_path.clone_from(&epic.install_path);
    let state = several.update_settings(settings).unwrap();
    assert!(!state.settings.backup_saves && state.settings.install_path.is_empty());
    let again = start(data.path(), &w.app.documents, &w.pretend);
    assert_eq!(again.state().active_installation_id, "", "still not chosen");
    let id = state.installations[1].id.clone();
    let state = again.select_installation(&id).unwrap();
    assert!(state.game_ready);
    assert_eq!(state.settings.install_path, epic.install_path);
    let again = start(data.path(), &w.app.documents, &w.pretend);
    assert_eq!(again.state().active_installation_id, id);
}

#[test]
fn a_profile_file_that_the_game_made_later_is_found() {
    let w = two_games();
    let file = w.dir.path().join(EPIC_PROFILE);
    let content = fs::read(&file).unwrap();
    let known = std::mem::take(&mut lock(&w.pretend).found[1].profile_config_path);
    fs::remove_file(&file).unwrap();
    w.app
        .edit(|l| {
            l.installations[1].profile_config_path.clear();
            Ok(())
        })
        .unwrap();
    let state = w.switch_to(StoreId::Epic);
    assert_eq!(state.settings.profile_config_path, "");
    let error = w.app.begin_session(true).unwrap_err();
    assert!(error.contains("Start the Epic game once"), "{error}");
    assert_eq!(w.app.session().phase, SessionPhase::Idle);

    // The start of a session looks again, and so does a switch, and a start of SnowMan.
    fs::write(&file, &content).unwrap();
    w.app.begin_session(true).unwrap();
    assert_eq!(w.app.settings().profile_config_path, known);
    w.app.restore("").unwrap();
    assert_eq!(fs::read(&file).unwrap(), content);
    let forget = |l: &mut Library| {
        l.installations[1].profile_config_path = "D:\\gone\\user_profile.dat".into();
        Ok(())
    };
    w.app.edit(forget).unwrap();
    w.switch_to(StoreId::Steam);
    let state = w.switch_to(StoreId::Epic);
    assert_eq!(state.settings.profile_config_path, known);
    w.app.edit(forget).unwrap();
    lock(&w.pretend).found[1]
        .profile_config_path
        .clone_from(&known);
    let settings = w.restart().settings();
    assert_eq!(settings.profile_config_path, known);
}

#[test]
fn a_folder_can_be_added_and_removed() {
    let w = two_games();
    let own = w.dir.path().join("own");
    let own_text = own.to_string_lossy().replace('\\', "/");
    assert!(w.app.add_installation(&own_text, StoreId::Epic).is_err());
    fs::rename(w.dir.path().join("game"), &own).unwrap();
    let state = w.app.add_installation(&own_text, StoreId::Epic).unwrap();
    let added = &state.installations[2];
    assert_eq!(state.active_installation_id, added.id);
    assert!(!added.is_detected && state.game_ready);
    assert!(added.name.starts_with("Epic (") && added.name.contains("\\own"));
    // The file of its store, which is the one the game uses wherever it is.
    assert!(state.settings.profile_config_path.contains("abc123"));

    let epic = w.id_of(StoreId::Epic);
    assert!(w.app.remove_installation(&epic).is_err());
    let id = added.id.clone();
    let state = w.app.remove_installation(&id).unwrap();
    assert_eq!(state.active_installation_id, "", "two are left");
    // One that is listed is only made active.
    let folder = w.dir.path().join("EPIC");
    let state = w
        .app
        .add_installation(&folder.to_string_lossy(), StoreId::Other)
        .unwrap();
    assert_eq!(state.installations.len(), 2);
    assert_eq!(state.active_installation_id, epic);
    assert_eq!(state.settings.store, StoreId::Epic);
}

#[test]
fn switching_changes_no_file_of_a_game() {
    let w = two_games();
    let before = w.prints();
    let first = w.app.state().active_profile_id;
    w.switch_to(StoreId::Epic);
    let second = w.add_profile("Epic");
    let state = w.switch_to(StoreId::Steam);
    assert_eq!(state.active_profile_id, first);
    assert_eq!(state.session.game, "Steam");
    assert_eq!(w.switch_to(StoreId::Epic).active_profile_id, second);
    assert_eq!(w.prints(), before);
}

#[test]
fn switching_is_refused_while_files_are_changed() {
    let w = two_games();
    let epic = w.id_of(StoreId::Epic);
    let folder = w.dir.path().join("epic").to_string_lossy().into_owned();
    let refuses = |app: &App| {
        assert!(app.select_installation(&epic).is_err());
        assert!(app.add_installation(&folder, StoreId::Epic).is_err());
        assert!(app.remove_installation(&epic).is_err());
        assert!(app.update_settings(app.settings()).is_err());
        assert!(app.begin_session(true).is_err());
        assert_ne!(app.state().active_installation_id, epic);
    };
    w.app.begin_session(true).unwrap();
    refuses(&w.app);
    // Not restored yet. A game that has gone meanwhile stays as it is known.
    lock(&w.pretend).found.clear();
    let again = w.restart();
    assert!(again.state().needs_restore);
    refuses(&again);
    assert!(again.state().installations.iter().all(|i| i.is_detected));
    again.recover();
    again.select_installation(&epic).unwrap();
}

#[test]
fn a_switch_at_the_moment_of_start_mixes_nothing() {
    let w = two_games();
    let before = w.prints();
    for _ in 0..6 {
        w.switch_to(StoreId::Steam);
        let epic = w.id_of(StoreId::Epic);
        let game = std::thread::scope(|scope| {
            let switch = scope.spawn(|| w.app.select_installation(&epic).is_ok());
            let game = w.app.begin_session(true).unwrap();
            let has_switched = switch.join().unwrap();
            assert_eq!(game.settings.store == StoreId::Epic, has_switched);
            game
        });
        let now = w.prints();
        let is_epic = game.settings.store == StoreId::Epic;
        assert_eq!(
            (now[0] == before[0], now[1] == before[1]),
            (is_epic, !is_epic)
        );
        assert_eq!(w.app.settings().install_path, game.settings.install_path);
        w.app.restore("").unwrap();
        assert_eq!(w.prints(), before);
    }
}

#[test]
fn the_other_game_does_not_end_the_wait_for_the_own_one() {
    let w = two_games();
    let before = w.prints();
    let game = w.app.begin_session(true).unwrap();
    let during = w.prints();
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.follow_game(&game, true, false));
        w.run(&["epic"]);
        let session = w.app.session();
        assert_eq!(session.phase, SessionPhase::Starting);
        assert_eq!(
            session.message,
            "The Epic game was started, not the Steam game. The mods are in the Steam game."
        );
        w.run(&[]);
        assert_eq!(w.app.session().phase, SessionPhase::Starting);
        assert_eq!(w.prints(), during);
        let told = "The Epic game was started, not";
        w.run(&["epic"]);
        assert_eq!(own_log(&w.app).matches(told).count(), 1);

        w.run(&["epic", "steam"]);
        assert_eq!(w.app.session().phase, SessionPhase::Running);
        assert_eq!(w.app.session().message, "The Epic game is running too.");
        w.run(&["steam"]);
        assert_eq!(w.app.session().message, "");
        w.set_running(&[]);
        wait_for(&w.app, SessionPhase::Idle);
    });
    assert_eq!(w.prints(), before);
    assert!(!w.app.state().needs_restore);
}

#[test]
fn the_own_game_is_restored_while_the_other_one_runs() {
    let w = two_games();
    let before = w.prints();
    let game = w.app.begin_session(true).unwrap();
    let during = w.prints();
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.follow_game(&game, true, false));
        w.run(&["steam"]);
        w.run(&["steam", "epic"]);
        w.run(&["epic"]);
        wait_for(&w.app, SessionPhase::Waiting);
        assert_eq!(
            w.app.session().message,
            "The Steam game is back to normal. SnowMan tidies the Mods folder when the Epic game is closed."
        );
        assert_eq!(w.prints()[..2], before[..2]);
        assert_eq!(w.prints()[2], during[2]);
        assert!(w.app.is_playing(), "SnowMan has to stay open");
        assert_eq!(w.app.state().session.game, "Steam");
        assert!(!w.app.state().needs_restore);
        assert!(w.app.begin_session(false).is_err());
        assert!(w.app.select_installation(&w.id_of(StoreId::Epic)).is_err());
        assert!(w.app.forget_session().is_err());

        // The own game may be played again without mods meanwhile, but it uses the folder too.
        w.run(&["epic", "steam"]);
        w.run(&["steam"]);
        assert_eq!(w.app.session().phase, SessionPhase::Waiting);
        assert!(w
            .app
            .session()
            .message
            .ends_with("the Steam game is closed."));
        assert_eq!(w.prints()[2], during[2]);
        w.set_running(&[]);
        wait_for(&w.app, SessionPhase::Idle);
    });
    assert_eq!(w.prints(), before);
    w.switch_to(StoreId::Epic);
}

#[test]
fn closing_the_other_game_first_ends_like_any_session() {
    let w = two_games();
    w.switch_to(StoreId::Epic);
    let before = w.prints();
    let game = w.app.begin_session(true).unwrap();
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.follow_game(&game, true, false));
        w.run(&["epic", "steam"]);
        w.run(&["epic"]);
        assert_eq!(w.app.session().phase, SessionPhase::Running);
        assert_eq!(w.prints()[0], before[0]);
        w.set_running(&[]);
        wait_for(&w.app, SessionPhase::Idle);
    });
    assert_eq!(w.prints(), before);
    let message = w.app.session().message;
    assert!(
        message.starts_with("The Epic game has closed."),
        "{message}"
    );
}

/// Ends the threads of a SnowMan without doing any of their work.
fn kill(app: &App) {
    app.set_session(SessionPhase::Idle, false, "");
}

#[test]
fn snowman_killed_while_both_run_still_puts_both_back() {
    let w = two_games();
    let before = w.prints();
    w.app.begin_session(true).unwrap();
    let during = w.prints();
    w.set_running(&["steam", "epic"]);
    kill(&w.app);
    let second = w.restart();
    let game = second.recover().expect("the own game still runs");
    assert_eq!(second.session().phase, SessionPhase::Running);
    assert_eq!(second.state().session.game, "Steam");
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&second);
        scope.spawn(|| second.follow_game(&game, true, true));
        w.run(&["epic"]);
        wait_for(&second, SessionPhase::Waiting);
        assert_eq!(w.prints()[..2], before[..2]);
        kill(&second);
    });
    // Killed again while it waits. The own game is even played once more.
    for running in [&["epic"][..], &["epic", "steam"], &["steam"]] {
        w.set_running(running);
        let next = w.restart();
        std::thread::scope(|scope| {
            let _end = EndOnPanic(&next);
            scope.spawn(|| assert!(next.recover().is_none()));
            wait_for(&next, SessionPhase::Waiting);
            assert_eq!(w.prints()[..2], before[..2]);
            assert_eq!(w.prints()[2], during[2]);
            kill(&next);
        });
    }
    w.set_running(&[]);
    let last = w.restart();
    assert!(last.recover().is_none());
    assert_eq!(last.session().phase, SessionPhase::Idle);
    assert!(last.session().message.contains("interrupted"));
    assert_eq!(w.prints(), before);
}

#[test]
fn restore_now_leaves_the_shared_folder_to_the_other_game() {
    let w = two_games();
    let before = w.prints();
    let game = w.app.begin_session(true).unwrap();
    let during = w.prints();
    w.set_running(&["steam"]);
    let error = w.app.restore("").unwrap_err();
    assert_eq!(error, "The Steam game is still running. Close it first.");
    assert_eq!(w.prints(), during);
    w.set_running(&["epic"]);
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        let follower = scope.spawn(|| w.app.follow_game(&game, true, false));
        let state = w.app.restore("").unwrap();
        assert_eq!(state.session.phase, SessionPhase::Waiting);
        assert_eq!(w.prints()[..2], before[..2]);
        assert_eq!(w.prints()[2], during[2]);
        // Asking again, and more than one thread that wants to wait.
        let state = w.app.restore("").unwrap();
        assert_eq!(state.session.phase, SessionPhase::Waiting);
        let waiters: Vec<_> = (0..3)
            .map(|_| scope.spawn(|| w.app.finish_waiting()))
            .collect();
        w.run(&["epic"]);
        assert_eq!(w.app.session().phase, SessionPhase::Waiting);
        w.run(&[]);
        for thread in waiters.into_iter().chain([follower]) {
            thread.join().unwrap();
        }
    });
    assert_eq!(w.app.session().phase, SessionPhase::Idle);
    assert_eq!(w.prints(), before);
    let tidied = "Everything is back to normal.";
    assert_eq!(own_log(&w.app).matches(tidied).count(), 1);
}

#[test]
fn a_thread_of_an_earlier_session_leaves_the_next_one_alone() {
    let w = two_games();
    let old = w.app.begin_session(true).unwrap();
    w.app.restore("").unwrap();
    w.app.begin_session(true).unwrap();
    let during = w.prints();
    // It would find a session in the same phase.
    w.app.follow_game(&old, true, false);
    w.app.follow_game(&old, true, true);
    assert_eq!(w.app.session().phase, SessionPhase::Starting);
    assert_eq!(w.prints(), during);
    w.app.restore("").unwrap();
}

#[test]
fn an_update_takes_the_mods_out_although_the_other_game_runs() {
    let w = two_games();
    let steamapps = w.dir.path().join("steamapps");
    let install = steamapps.join("common/SnowRunner");
    fs::create_dir_all(steamapps.join("common")).unwrap();
    fs::rename(w.dir.path().join("game"), &install).unwrap();
    let path = install.to_string_lossy().into_owned();
    w.app
        .edit(|l| {
            l.installations[0].install_path = path;
            Ok(())
        })
        .unwrap();
    let manifest = steamapps.join("appmanifest_1465360.acf");
    fs::write(&manifest, "\"StateFlags\" \"4\"").unwrap();
    let pak = install.join("preload/paks/client/initial.pak");
    let vanilla = fs::read(&pak).unwrap();
    let folder = w.dir.path().join("docs/Mods/.modio");
    let shared = || deploy::fingerprint(&folder);
    let before = shared();
    let game = w.app.begin_session(true).unwrap();
    assert_ne!(fs::read(&pak).unwrap(), vanilla);
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.follow_game(&game, true, false));
        w.run(&["epic"]);
        fs::write(&manifest, "\"StateFlags\" \"1030\"").unwrap();
        wait_for(&w.app, SessionPhase::Waiting);
        assert_eq!(fs::read(&pak).unwrap(), vanilla);
        assert_eq!(w.app.state().game_update, GameUpdate::Running);
        let message = w.app.session().message;
        assert!(message.starts_with(GAME_IS_UPDATED), "{message}");
        assert!(message.contains("tidies the Mods folder"), "{message}");
        assert_ne!(shared(), before);
        w.set_running(&[]);
        wait_for(&w.app, SessionPhase::Idle);
    });
    assert_eq!(shared(), before);
}

#[test]
fn a_game_that_cannot_be_told_counts_as_the_own_one() {
    let w = two_games();
    let before = w.prints();
    let cut_off = w.dir.path().join("epic/en_us/Sources/Bin/SnowRu");
    let elsewhere = w.dir.path().join("elsewhere/SnowRunner.exe");
    fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
    fs::write(&elsewhere, "").unwrap();
    let beside = w.dir.path().join("epic 2/SnowRunner.exe");
    fs::create_dir_all(beside.parent().unwrap()).unwrap();
    fs::write(&beside, "").unwrap();
    let unknown = [&cut_off, &elsewhere, &beside].map(|p| p.to_string_lossy().into_owned());
    for program in ["refused", ""]
        .into_iter()
        .chain(unknown.iter().map(String::as_str))
    {
        let game = w.app.begin_session(true).unwrap();
        let during = w.prints();
        std::thread::scope(|scope| {
            let _end = EndOnPanic(&w.app);
            scope.spawn(|| w.app.follow_game(&game, true, false));
            w.run(&[program]);
            assert_eq!(w.app.session().phase, SessionPhase::Running, "{program}");
            assert!(w.app.restore("").is_err());
            assert_eq!(w.prints(), during);
            w.set_running(&[]);
            wait_for(&w.app, SessionPhase::Idle);
        });
        assert_eq!(w.prints(), before);
        w.set_running(&[program]);
        let error = w.app.begin_session(true).unwrap_err();
        assert!(error.contains("already running"), "{error}");
        w.set_running(&[]);
    }
    // Spelled differently, it is still the other one.
    let epic = w.dir.path().join("EPIC/En_Us/sources/bin/snowrunner.EXE");
    w.set_running(&[&epic.to_string_lossy()]);
    let error = w.app.begin_session(true).unwrap_err();
    assert_eq!(error, "SnowRunner from Epic is running. Close it first.");
}

#[test]
fn the_journal_says_which_game_to_restore() {
    let w = two_games();
    let before = w.prints();
    let activate_steam = |app: &App| {
        app.edit(|l| {
            l.active_installation = l.installations[0].id.clone();
            Ok(())
        })
        .unwrap();
    };
    for is_damaged in [false, true] {
        w.switch_to(StoreId::Epic);
        w.app.begin_session(true).unwrap();
        // Steam's game has nothing to do with it.
        w.set_running(&["steam"]);
        activate_steam(&w.app);
        if is_damaged {
            fs::write(w.app.data.join("state.json"), "{broken").unwrap();
        }
        let again = w.restart();
        assert_eq!(again.state().session.game, "Epic");
        assert!(again.state().needs_restore);
        std::thread::scope(|scope| {
            let _end = EndOnPanic(&again);
            scope.spawn(|| again.recover());
            wait_for(&again, SessionPhase::Waiting);
            assert_eq!(w.prints()[..2], before[..2]);
            w.set_running(&[]);
            wait_for(&again, SessionPhase::Idle);
        });
        assert_eq!(w.prints(), before);
        w.app.set_session(SessionPhase::Idle, false, "");
    }
}

#[test]
fn a_journal_of_an_older_snowman_is_restored() {
    let w = two_games();
    let before = w.prints();
    w.app.begin_session(true).unwrap();
    let journal = w.app.data.join("journal.json");
    let mut json: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    assert!(json.as_object_mut().unwrap().remove("game").is_some());
    fs::write(&journal, json.to_string()).unwrap();

    // It belongs to the active installation.
    w.set_running(&["epic"]);
    let again = w.restart();
    assert_eq!(again.state().session.game, "Steam");
    let state = again.restore("").unwrap();
    assert_eq!(state.session.phase, SessionPhase::Waiting);
    assert_eq!(w.prints()[..2], before[..2]);
    w.set_running(&[]);
    again.finish_waiting();
    assert_eq!(w.prints(), before);

    // Without one, nothing may run.
    w.app.set_session(SessionPhase::Idle, false, "");
    w.app.begin_session(true).unwrap();
    fs::write(&journal, {
        let mut json: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
        json.as_object_mut().unwrap().remove("game");
        json.to_string()
    })
    .unwrap();
    fs::write(w.app.data.join("state.json"), "{broken").unwrap();
    w.set_running(&["epic"]);
    let again = w.restart();
    assert!(again.restore("").is_err());
    let game = again.recover().unwrap();
    w.set_running(&[]);
    again.follow_game(&game, true, true);
    assert_eq!(w.prints(), before);
}

#[test]
fn a_failed_start_is_undone_as_far_as_possible() {
    let w = two_games();
    let before = w.prints();
    let other = Arc::clone(&w.pretend);
    let epic = w.dir.path().join("epic/en_us/Sources/Bin/SnowRunner.exe");
    // The Epic game starts while the mods are put in place, and then something fails.
    let mods = w.app.data.join("mods");
    for entry in fs::read_dir(&mods).unwrap() {
        let _ = fs::create_dir(entry.unwrap().path().join("deployed-modio.tmp"));
    }
    assert!(w.app.begin_session(true).is_err());
    assert_eq!(w.app.session().phase, SessionPhase::Idle);
    assert!(!w.app.state().needs_restore);
    assert_eq!(w.prints(), before);
    for entry in fs::read_dir(&mods).unwrap() {
        let _ = fs::remove_dir(entry.unwrap().path().join("deployed-modio.tmp"));
    }

    w.app.begin_session(true).unwrap();
    lock(&other).running = vec![Some(epic)];
    {
        let _files = lock(&w.app.files);
        let error = w.app.undo_failed_start("It failed.".into());
        assert_eq!(error, "It failed.");
    }
    assert_eq!(w.app.session().phase, SessionPhase::Waiting);
    assert_eq!(w.prints()[..2], before[..2]);
    lock(&other).running.clear();
    w.app.finish_waiting();
    assert_eq!(w.app.session().phase, SessionPhase::Idle);
    assert_eq!(w.prints(), before);
}

#[test]
fn a_file_that_stays_locked_does_not_keep_snowman_waiting() {
    let w = two_games();
    let before = w.prints();
    let game = w.app.begin_session(true).unwrap();
    let pak = w.dir.path().join("game/preload/paks/client/initial.pak");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(pak)
        .unwrap();
    w.set_running(&["epic"]);
    w.app.follow_game(&game, true, true);
    let state = w.app.state();
    assert_eq!(state.session.phase, SessionPhase::Idle);
    assert!(state.needs_restore);
    assert!(state.session.message.contains("Use Restore"));
    assert!(w.app.forget_session().is_err(), "a game is running");
    drop(held);
    w.set_running(&[]);
    w.app.restore("").unwrap();
    assert_eq!(w.prints(), before);
}

#[test]
fn games_with_the_same_content_share_their_plans() {
    let w = two_games();
    let plans = || -> Vec<(PathBuf, std::time::SystemTime)> {
        let state = w.app.state();
        let file = |m: &LibraryMod| w.app.mod_folder(m).join("plan.json");
        let files = state.library.iter().map(file);
        files
            .map(|f| (f.clone(), f.metadata().unwrap().modified().unwrap()))
            .collect()
    };
    let mut watch = GameWatch::default();
    let mut look = || (0..3).for_each(|_| w.app.watch_game_version(&mut watch));
    look();
    let first = plans();
    let profiles = serde_json::to_value(w.app.state().profiles).unwrap();
    w.switch_to(StoreId::Epic);
    look();
    w.app.begin_session(true).unwrap();
    w.app.restore("").unwrap();
    w.switch_to(StoreId::Steam);
    look();
    assert_eq!(plans(), first);
    assert_eq!(
        serde_json::to_value(w.app.state().profiles).unwrap(),
        profiles
    );

    // Really another version.
    let paks = w.dir.path().join("epic/en_us/preload/paks/client");
    let content = || game_index::content_of(&paks).unwrap().unwrap();
    let steam = w.dir.path().join("game/preload/paks/client");
    let steam = game_index::content_of(&steam).unwrap().unwrap();
    assert_eq!(content(), steam);
    write_pak(
        &paks.join("initial.pak"),
        &[
            ("[media]\\classes\\trucks\\a.xml", b"<Newer/>"),
            ("[media]\\classes\\trucks\\b.xml", b"<Truck/>"),
        ],
    );
    assert_ne!(content(), steam);
    w.switch_to(StoreId::Epic);
    look();
    assert_ne!(plans(), first);
    // A pak that cannot be read counts by its size and date.
    let known = content();
    fs::write(paks.join("level_x.pak"), "damaged").unwrap();
    let damaged = content();
    assert_ne!(damaged, known);
    fs::write(paks.join("level_x.pak"), "damaged, larger").unwrap();
    assert_ne!(content(), damaged);
}

#[test]
fn each_account_keeps_its_own_save_backups() {
    let w = two_games();
    let backups = w.app.data.join("backups/saves");
    let steam_saves = |id: &str| {
        let folder = w
            .dir
            .path()
            .join(format!("userdata/{id}/1465360/remote/user_profile.cfg"));
        fs::create_dir_all(folder.parent().unwrap()).unwrap();
        fs::write(&folder, "{\"UserProfile\":{}}\0").unwrap();
        folder.to_string_lossy().into_owned()
    };
    let paths = [
        steam_saves("111"),
        steam_saves("222"),
        w.dir
            .path()
            .join(EPIC_PROFILE)
            .to_string_lossy()
            .into_owned(),
    ];
    let settings = |at: usize| Settings {
        store: if at == 2 {
            StoreId::Epic
        } else {
            StoreId::Steam
        },
        profile_config_path: paths[at].clone(),
        ..Settings::default()
    };
    let count = |name: &str| fs::read_dir(backups.join(name)).map_or(0, |f| f.count());
    fs::create_dir_all(&backups).unwrap();
    fs::write(backups.join("saves-20200101-000000.zip"), "earlier").unwrap();
    for at in 0..3 {
        w.app.back_up_saves(&settings(at)).unwrap();
    }
    assert_eq!(count("steam-222"), 1);
    // Fifteen sessions with one account.
    for number in 10..25 {
        let name = format!("steam-111/saves-202001{number}-000000.zip");
        fs::write(backups.join(name), "").unwrap();
        w.app.back_up_saves(&settings(0)).unwrap();
    }
    assert_eq!(
        ["steam-111", "steam-222", "epic-abc123"].map(count),
        [10, 1, 1]
    );
    assert!(backups.join("saves-20200101-000000.zip").is_file());

    // A folder with another kind of name must not decide where the zip goes.
    let odd = w.dir.path().join("My saves..").join("user_profile.cfg");
    let folder = w.dir.path().join("Müll & Söhne");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("user_profile.cfg"), "").unwrap();
    assert!(!odd.exists());
    let other = Settings {
        store: StoreId::Other,
        profile_config_path: folder
            .join("user_profile.cfg")
            .to_string_lossy()
            .into_owned(),
        ..Settings::default()
    };
    w.app.back_up_saves(&other).unwrap();
    let name = fs::read_dir(&backups)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .find(|n| n.starts_with("other-"))
        .unwrap();
    assert!(name["other-".len()..]
        .chars()
        .all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn a_modded_epic_start_explains_the_cloud_question() {
    let w = two_games();
    let is_told = |modded: bool| {
        w.app.begin_session(modded).unwrap();
        let message = w.app.session().message;
        w.app.restore("").unwrap();
        message.contains("“Use local saves”")
    };
    assert!(!is_told(true), "Steam does not ask");
    w.switch_to(StoreId::Epic);
    assert!(is_told(true));
    assert!(!is_told(false));
    // Started without Epic's launcher.
    let direct = Settings {
        launch_mode: LaunchMode::Direct,
        ..w.app.settings()
    };
    w.app.update_settings(direct.clone()).unwrap();
    assert!(!is_told(true));
    w.app
        .update_settings(Settings {
            launch_mode: LaunchMode::Store,
            ..direct
        })
        .unwrap();
    // Nothing that touches the profile file.
    let state = w.app.state();
    let shared = state.library.iter().find(|m| m.name == "Shared").unwrap();
    w.app.set_enabled(&shared.key, false).unwrap();
    assert!(!is_told(true));
}

#[test]
fn the_cloud_question_stays_explained_until_the_game_starts() {
    let w = two_games();
    w.switch_to(StoreId::Epic);
    let game = w.app.begin_session(true).unwrap();
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.follow_game(&game, true, false));
        w.run(&["steam"]);
        let message = w.app.session().message;
        assert!(message.starts_with("The Steam game was started, not"));
        assert!(message.ends_with(EPIC_CLOUD), "{message}");
        w.set_running(&[]);
        w.app.restore("").unwrap();
    });
}

/// A third copy of the game, which Steam does not manage but which uses Steam's profile file. Returns
/// its program.
fn add_unmanaged_copy(w: &World) -> String {
    let own = w.dir.path().join("own");
    for file in [
        "preload/paks/client/initial.pak",
        "Sources/Bin/SnowRunner.exe",
    ] {
        fs::create_dir_all(own.join(file).parent().unwrap()).unwrap();
        fs::copy(w.dir.path().join("game").join(file), own.join(file)).unwrap();
    }
    let copy = w.detected(StoreId::Other, "own", "saves/user_profile.cfg");
    lock(&w.pretend).found.push(copy);
    w.app.detect_games().unwrap();
    let program = own.join("Sources/Bin/SnowRunner.exe");
    program.to_string_lossy().into_owned()
}

#[test]
fn a_profile_file_that_another_running_copy_uses_is_restored_last() {
    let w = two_games();
    let copy = add_unmanaged_copy(&w);
    let profile = w.dir.path().join("saves/user_profile.cfg");
    let on = "{\"UserProfile\":{\"modStateList\":[{\"modId\":5,\"modState\":true}]}}\0";
    fs::write(&profile, on).unwrap();
    let before = w.prints();
    for modded in [true, false] {
        w.app.set_session(SessionPhase::Idle, false, "");
        let game = w.app.begin_session(modded).unwrap();
        let during = fs::read(&profile).unwrap();
        assert_ne!(during, on.as_bytes());
        std::thread::scope(|scope| {
            let _end = EndOnPanic(&w.app);
            scope.spawn(|| w.app.follow_game(&game, modded, false));
            w.run(&["steam"]);
            w.run(&["steam", &copy]);
            w.run(&[&copy]);
            wait_for(&w.app, SessionPhase::Waiting);
            assert_eq!(fs::read(&profile).unwrap(), during);
            assert_eq!(w.game_file(TRUCK), "<Truck/>");
            let message = w.app.session().message;
            assert!(message.contains("list of mods"), "{message}");
            kill(&w.app);
        });
        // The same after a crash.
        let again = w.restart();
        std::thread::scope(|scope| {
            let _end = EndOnPanic(&again);
            scope.spawn(|| assert!(again.recover().is_none()));
            wait_for(&again, SessionPhase::Waiting);
            // The copy saves what it read when it started.
            fs::write(&profile, &during).unwrap();
            w.set_running(&[]);
            wait_for(&again, SessionPhase::Idle);
        });
        assert_eq!(w.prints(), before);
    }
}

#[test]
fn a_path_that_is_refused_once_is_no_start() {
    let w = two_games();
    let before = w.prints();
    let game = w.app.begin_session(true).unwrap();
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.follow_game(&game, true, false));
        w.run(&["epic"]);
        // Windows gives no path for a game that is just closing.
        lock(&w.pretend).once = Some(None);
        w.run(&[]);
        assert_eq!(w.app.session().phase, SessionPhase::Starting);
        w.run(&["steam"]);
        assert_eq!(w.app.session().phase, SessionPhase::Running);
        w.set_running(&[]);
        wait_for(&w.app, SessionPhase::Idle);
    });
    assert_eq!(w.prints(), before);
}

#[test]
fn a_wrong_store_is_corrected_once_an_interrupted_session_is_restored() {
    let w = two_games();
    let steam = w.app.settings();
    w.app.begin_session(true).unwrap();
    let epic_file = game::text(Some(w.dir.path().join(EPIC_PROFILE)));
    w.app
        .edit(|l| {
            l.installations[0].store = StoreId::Epic;
            l.installations[0].profile_config_path = epic_file;
            l.installations[0].is_detected = false;
            Ok(())
        })
        .unwrap();
    let again = w.restart();
    assert_eq!(again.settings().store, StoreId::Epic, "not before");
    again.finish_interrupted_session();
    let state = again.state();
    assert!(state.installations[0].is_detected);
    assert_eq!(state.settings.store, StoreId::Steam);
    assert!(game::is_same_folder(
        &state.settings.profile_config_path,
        &steam.profile_config_path
    ));
}

#[test]
fn a_failed_start_with_the_own_game_running_is_followed() {
    let w = two_games();
    let before = w.prints();
    w.app.begin_session(true).unwrap();
    w.set_running(&["steam"]);
    {
        let _files = lock(&w.app.files);
        let error = w.app.undo_failed_start("It failed.".into());
        assert!(error.contains("until the game is closed"), "{error}");
    }
    assert!(w.app.is_playing(), "SnowMan has to stay open");
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.finish_failed_start());
        w.run(&["steam"]);
        // Another start is refused, and must not be followed as well.
        assert!(w.app.begin_session(true).is_err());
        w.app.finish_failed_start();
        assert_eq!(w.app.session().phase, SessionPhase::Running);
        w.set_running(&[]);
        wait_for(&w.app, SessionPhase::Idle);
    });
    assert_eq!(w.prints(), before);
}

#[test]
fn a_pak_that_is_held_changes_no_plan() {
    let w = world();
    let paks = w.dir.path().join("game/preload/paks/client");
    let pak = paks.join("shared.pak");
    write_pak(&pak, &[("[media]\\classes\\trucks\\c.xml", b"<Truck/>")]);
    let zip = w.archive("T.zip", &[("c.xml", "<Truck x=\"1\"/>")]);
    let state = w.app.import_again(&zip).unwrap();
    let plan = w.folder(&state.library[0].key).join("plan.json");
    let first = fs::read(&plan).unwrap();
    // As at a new start, which has not read the paks yet.
    let file = fs::OpenOptions::new().write(true).open(&pak).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
        .unwrap();
    drop(file);
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&pak)
        .unwrap();
    w.app.renew_old_plans();
    assert_eq!(fs::read(&plan).unwrap(), first);
    assert!(w.app.preview_deploy().unwrap_err().contains("shared.pak"));
    assert!(!GameIndex::cached(&paks).unwrap().is_complete);
    drop(held);
    assert_eq!(w.app.preview_deploy().unwrap().paks, ["shared.pak"]);
    assert!(w.app.state().profiles[0].mods[0].enabled);
    assert_eq!(fs::read(&plan).unwrap(), first);
}

#[test]
fn a_corrected_store_brings_its_own_profile_file() {
    let w = two_games();
    let own = w.dir.path().join("own");
    fs::rename(w.dir.path().join("epic"), &own).unwrap();
    w.app
        .add_installation(&own.to_string_lossy(), StoreId::Epic)
        .unwrap();
    let change = |store: StoreId| {
        let settings = Settings {
            store,
            ..w.app.settings()
        };
        let settings = w.app.update_settings(settings).unwrap().settings;
        (settings.profile_config_path, settings.launch_mode)
    };
    let file = |path: &str| game::text(Some(w.dir.path().join(path)));
    let steam = (file("saves/user_profile.cfg"), LaunchMode::Store);
    assert_eq!(change(StoreId::Steam), steam);
    assert_eq!(change(StoreId::Epic).0, file(EPIC_PROFILE));
    // The same for one that had no store.
    let id = w.app.state().active_installation_id;
    w.app.remove_installation(&id).unwrap();
    w.app
        .add_installation(&own.to_string_lossy(), StoreId::Other)
        .unwrap();
    assert_eq!(change(StoreId::Steam), steam);
}

#[test]
fn messages_name_the_game() {
    let w = world();
    let game = w.app.begin_session(false).unwrap();
    let message = w.app.session().message;
    assert_eq!(message, "Starting the Steam game without mods");
    w.app.restore("").unwrap();
    assert_eq!(w.app.state().session.game, "Steam");
    assert_eq!(game.settings.store, StoreId::Steam);

    assert_eq!(
        w.app.session().message,
        "The files of the Steam game are back to normal."
    );
}

fn hold(path: &Path) -> File {
    let mut options = fs::OpenOptions::new();
    options.read(true).share_mode(0).open(path).unwrap()
}

/// Gives a pak another date, as at a new start, which has not read the paks yet.
fn touch(pak: &Path) {
    let file = fs::OpenOptions::new().write(true).open(pak).unwrap();
    file.set_modified(std::time::SystemTime::now() - Duration::from_secs(77))
        .unwrap();
}

#[test]
fn a_game_that_starts_between_two_attempts_does_not_end_the_wait() {
    let w = two_games();
    let copy = add_unmanaged_copy(&w);
    let before = w.prints();
    let game = w.app.begin_session(true).unwrap();
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.follow_game(&game, true, false));
        w.run(&["steam", &copy]);
        w.run(&[&copy]);
        wait_for(&w.app, SessionPhase::Waiting);
        // Steam syncs the profile file, so that restoring it fails at first.
        let held = hold(&w.dir.path().join("saves/user_profile.cfg"));
        w.set_running(&[]);
        while !own_log(&w.app).contains("Cannot read the game's profile") {
            assert_ne!(w.app.session().phase, SessionPhase::Idle);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(w.app.session().phase, SessionPhase::Restoring);
        w.set_running(&["steam"]);
        drop(held);
        wait_for(&w.app, SessionPhase::Waiting);
        w.run(&["steam"]);
        assert_eq!(w.app.session().phase, SessionPhase::Waiting);
        w.set_running(&[]);
        wait_for(&w.app, SessionPhase::Idle);
    });
    assert_eq!(w.prints(), before);
}

#[test]
fn a_running_copy_with_an_unknown_profile_file_may_use_the_same_one() {
    let w = two_games();
    let program = add_unmanaged_copy(&w);
    let id = w.id_of(StoreId::Other);
    let before = w.prints();
    let profile = w.dir.path().join("saves/user_profile.cfg");
    let epic = w.dir.path().join("epic/en_us/Sources/Bin/SnowRunner.exe");
    let epic = epic.to_string_lossy();
    // The other copy's file is unknown, or one that is not there. Epic's is unknown too, but it is
    // certainly not Steam's.
    for (file, running, is_kept) in [
        ("", &*program, true),
        ("D:\\gone\\user_profile.cfg", &*program, true),
        ("", &*epic, false),
    ] {
        w.app
            .edit(|l| {
                l.set_profile_file(&id, file);
                let epic = l.installations[1].id.clone();
                l.set_profile_file(&epic, "");
                Ok(())
            })
            .unwrap();
        let game = w.app.begin_session(true).unwrap();
        let during = fs::read(&profile).unwrap();
        std::thread::scope(|scope| {
            let _end = EndOnPanic(&w.app);
            scope.spawn(|| w.app.follow_game(&game, true, false));
            w.run(&["steam", running]);
            w.run(&[running]);
            wait_for(&w.app, SessionPhase::Waiting);
            let is_modded = fs::read(&profile).unwrap() == during;
            assert_eq!(is_modded, is_kept, "{file} {running}");
            w.set_running(&[]);
            wait_for(&w.app, SessionPhase::Idle);
        });
        assert_eq!(w.prints(), before);
    }
}

#[test]
fn a_wrong_store_is_corrected_after_a_restore_by_hand() {
    for is_given_up in [false, true] {
        let w = two_games();
        w.app.begin_session(true).unwrap();
        let make_wrong = |l: &mut Library| {
            l.installations[0].store = StoreId::Epic;
            Ok(())
        };
        w.app.edit(make_wrong).unwrap();
        let held = hold(&w.dir.path().join("game/preload/paks/client/initial.pak"));
        let again = w.restart();
        again.finish_interrupted_session();
        assert!(again.state().needs_restore);
        assert_eq!(again.settings().store, StoreId::Epic, "not before");
        drop(held);
        if is_given_up {
            again.forget_session().unwrap();
        } else {
            again.restore("").unwrap();
            again.finish_waiting();
        }
        assert_eq!(again.settings().store, StoreId::Steam);
    }
}

#[test]
fn paks_that_cannot_be_opened_stop_nothing_that_does_not_need_them() {
    let w = world();
    let paks = w.dir.path().join("game/preload/paks/client");
    fs::create_dir(paks.join("folder.pak")).unwrap();
    for name in ["editor.pak", "shared_other.pak"] {
        write_pak(&paks.join(name), &[("[media]\\x.xml", b"<X/>")]);
    }
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    // Tools of the game, and folders, do not count at all.
    let tool = hold(&paks.join("editor.pak"));
    let state = w.app.import_again(&zip).unwrap();
    let key = state.library[0].key.clone();
    let plan = w.folder(&key).join("plan.json");
    let first = fs::read(&plan).unwrap();
    drop(tool);
    w.app.preview_deploy().unwrap();
    assert_eq!(fs::read(&plan).unwrap(), first, "it was complete");

    // One that the mods do not change.
    touch(&paks.join("shared_other.pak"));
    let held = hold(&paks.join("shared_other.pak"));
    let zip = w.archive("U.zip", &[("[media]/classes/trucks/b.xml", "<B/>")]);
    let state = w.app.import_again(&zip).unwrap();
    let new = state.library.iter().find(|m| m.name == "U").unwrap();
    assert_eq!(new.plan.strategy, Strategy::PakOverlay);
    let new_plan = w.folder(&new.key).join("plan.json");
    let second = fs::read(&new_plan).unwrap();
    assert_eq!(w.app.preview_deploy().unwrap().paks, ["initial.pak"]);
    w.app.set_selection(&key, Some(&[])).unwrap();
    w.app.set_selection(&key, None).unwrap();
    w.app.begin_session(true).unwrap();
    assert_eq!(w.game_file(TRUCK), "<A/>");
    w.app.restore("").unwrap();
    assert_eq!(fs::read(&plan).unwrap(), first);
    assert_eq!(fs::read(&new_plan).unwrap(), second);

    drop(held);
    w.app.preview_deploy().unwrap();
    assert_eq!(fs::read(&plan).unwrap(), first);
    assert_ne!(fs::read(&new_plan).unwrap(), second, "now it is complete");

    // Without the main one, nothing can be said about a mod.
    let initial = paks.join("initial.pak");
    touch(&initial);
    let _held = hold(&initial);
    assert!(w.app.import_local(&zip, None, "").is_err());
}

#[test]
fn an_incomplete_look_at_the_game_keeps_existing_plans() {
    let w = world();
    let paks = w.dir.path().join("game/preload/paks/client");
    let pak = paks.join("shared.pak");
    write_pak(&pak, &[("[media]\\classes\\trucks\\c.xml", b"<Truck/>")]);
    let try_install = |file: i64| {
        let zip = w.archive("v.zip", &[("c.xml", &format!("<Truck v=\"{file}\"/>"))]);
        let fill = |_: &Path, files: &Path| archive::import(Path::new(&zip), files);
        let profile = w.app.active_profile();
        w.app
            .install(&origin(7, file), Reach::Update(Some(&profile)), fill)
    };
    try_install(1).unwrap();
    let plan = || w.folder("modio-7").join("plan.json");
    let entry = || w.app.state().profiles[0].mods[0].clone();
    let first = fs::read(plan()).unwrap();
    let before = entry();
    assert!(before.enabled);

    touch(&pak);
    let held = hold(&pak);
    // The same version again, and a new one that would look as if it did not fit.
    try_install(1).unwrap();
    assert_eq!(fs::read(plan()).unwrap(), first);
    let error = try_install(2).unwrap_err();
    assert!(error.contains("cannot be opened"), "{error}");
    assert_eq!(entry(), before);
    // Neither does a plan of an older SnowMan change.
    let mut old: Value = serde_json::from_slice(&first).unwrap();
    old["game"] = "an older one".into();
    fs::write(plan(), old.to_string()).unwrap();
    w.app.renew_old_plans();
    assert!(w.app.preview_deploy().unwrap_err().contains("shared.pak"));
    assert_eq!(fs::read(plan()).unwrap(), old.to_string().as_bytes());
    assert_eq!(entry(), before);
    // A mod that was not here yet is analysed again later, without the player doing anything.
    let zip = w.archive("New.zip", &[("c.xml", "<Truck n=\"1\"/>")]);
    w.app.import_again(&zip).unwrap();
    let strategy = || {
        let library = w.app.state().library;
        let new = library.iter().find(|m| m.name == "New").unwrap();
        new.plan.strategy
    };
    assert_ne!(strategy(), Strategy::PakOverlay);
    let mut watch = GameWatch::default();
    let mut look = || (0..3).for_each(|_| w.app.watch_game_version(&mut watch));
    look();
    assert_ne!(strategy(), Strategy::PakOverlay);
    drop(held);
    look();
    assert_eq!(strategy(), Strategy::PakOverlay);
    assert_eq!(fs::read(plan()).unwrap(), first);
    try_install(2).unwrap();
    assert_eq!((entry().file_id, entry().enabled), (2, true));
}

/// Another pak that is always loaded, with truck C.
fn add_shared_pak(w: &World) -> PathBuf {
    let pak = w.dir.path().join("game/preload/paks/client/shared.pak");
    write_pak(&pak, &[("[media]\\classes\\trucks\\c.xml", b"<Truck/>")]);
    pak
}

#[test]
fn options_can_be_chosen_while_a_pak_is_held() {
    let w = world();
    let pak = add_shared_pak(&w);
    // As after a start: the content of the game is known, but no mod needed the list of its files.
    w.app.preview_deploy().unwrap();
    let held = hold(&pak);
    let zip = w.archive("T.zip", &[("a.xml", "<A/>"), ("Optional/b.xml", "<B/>")]);
    let state = w.app.import_again(&zip).unwrap();
    let item = &state.library[0];
    let plan = || read_plan(&w.folder(&item.key)).unwrap();
    assert!(!plan().is_complete());
    let options = item.plan.components.last();
    let option = options.filter(|c| !c.default_on).unwrap().id.clone();
    let choose = |ids: &[String]| w.app.set_selection(&item.key, Some(ids));
    for chosen in [vec![option.clone()], vec![]] {
        let state = choose(&chosen).unwrap();
        assert_eq!(state.profiles[0].mods[0].selected, Some(chosen));
    }

    // Now the options may really have become others.
    drop(held);
    let chosen = [option];
    let error = choose(&chosen).unwrap_err();
    assert!(error.contains("just renewed"), "{error}");
    assert!(plan().is_complete());
    choose(&chosen).unwrap();
}

#[test]
fn a_reinstall_never_mixes_the_old_plan_with_other_files() {
    let w = world();
    let pak = add_shared_pak(&w);
    // SnowMan unpacks this one if the game has all of its files.
    let try_install = || {
        let fill = |_: &Path, files: &Path| {
            let patch = files.join("patch.pak");
            write_pak(&patch, &[("classes\\trucks\\c.xml", b"<C/>")]);
            Ok(())
        };
        let profile = w.app.active_profile();
        w.app
            .install(&origin(7, 1), Reach::Update(Some(&profile)), fill)
    };
    let is_intact = || w.app.is_intact(&w.app.active_version("modio-7").unwrap());
    try_install().unwrap();
    let folder = w.folder("modio-7");
    assert!(!folder.join("files/patch.pak").exists());
    assert!(is_intact());

    touch(&pak);
    let held = hold(&pak);
    let error = try_install().unwrap_err();
    assert!(error.contains("cannot be opened"), "{error}");
    assert_eq!(w.folder("modio-7"), folder);
    assert!(is_intact());

    drop(held);
    try_install().unwrap();
    assert!(is_intact());
    assert_eq!(w.app.preview_deploy().unwrap().paks, ["shared.pak"]);
}

#[test]
fn an_update_with_an_incomplete_look_loses_no_choice() {
    let w = world();
    let pak = add_shared_pak(&w);
    let try_install = |file: i64| {
        let text = format!("<Truck v=\"{file}\"/>");
        let files = ["a.xml", "b.xml", "Optional/c.xml"].map(|name| (name, text.as_str()));
        let zip = w.archive("v.zip", &files);
        let fill = |_: &Path, files: &Path| archive::import(Path::new(&zip), files);
        let profile = w.app.active_profile();
        w.app
            .install(&origin(7, file), Reach::Update(Some(&profile)), fill)
    };
    let entry = || w.app.state().profiles[0].mods[0].clone();
    try_install(1).unwrap();
    let components = w.app.state().library[0].plan.components.clone();
    let option = components.last().filter(|c| !c.default_on).unwrap();
    // Off is a choice too: a part that is missing now would come back with its default.
    for (file, chosen) in [(2, vec![option.id.clone()]), (3, vec![])] {
        w.app.set_selection("modio-7", Some(&chosen)).unwrap();
        let before = entry();
        touch(&pak);
        let held = hold(&pak);
        let error = try_install(file).unwrap_err();
        assert!(error.contains("cannot be opened"), "{error}");
        assert_eq!(entry(), before);
        drop(held);
        try_install(file).unwrap();
        assert_eq!((entry().file_id, entry().selected), (file, Some(chosen)));
    }

    // Without a choice, nothing can be lost.
    w.app.set_selection("modio-7", None).unwrap();
    touch(&pak);
    let _held = hold(&pak);
    try_install(4).unwrap();
    assert_eq!((entry().file_id, entry().enabled), (4, true));
}

#[test]
fn a_mod_that_was_installed_with_an_incomplete_look_is_analysed_again() {
    let w = world();
    let mut watch = GameWatch::default();
    // The plans were renewed for this version of the game already, when there was no mod yet.
    let mut look = || (0..3).for_each(|_| w.app.watch_game_version(&mut watch));
    let pak = w
        .dir
        .path()
        .join("game/preload/paks/client/shared_other.pak");
    write_pak(&pak, &[("[media]\\x.xml", b"<X/>")]);
    look();
    let held = hold(&pak);
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    let state = w.app.import_again(&zip).unwrap();
    let plan = w.folder(&state.library[0].key).join("plan.json");
    let first = fs::read(&plan).unwrap();
    look();
    assert_eq!(fs::read(&plan).unwrap(), first);
    drop(held);
    look();
    assert_ne!(fs::read(&plan).unwrap(), first);
}

#[test]
fn a_mods_folder_that_cannot_be_tidied_is_not_called_the_game() {
    let w = two_games();
    let before = w.prints();
    let game = w.app.begin_session(true).unwrap();
    assert!(!w.app.state().only_mods_folder_left);
    let ours = |p: &PathBuf| {
        let text = p.to_string_lossy();
        text.contains(".modio") && !before[2].contains_key(p) && text.ends_with(".pak")
    };
    let pak = w.prints()[2].keys().find(|p| ours(p)).unwrap().clone();
    // Windows does not delete a file that somebody reads.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(pak)
        .unwrap();
    w.set_running(&["epic"]);
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.follow_game(&game, true, true));
        wait_for(&w.app, SessionPhase::Waiting);
        w.set_running(&[]);
        wait_for(&w.app, SessionPhase::Idle);
    });
    let state = w.app.state();
    assert!(state.needs_restore && state.only_mods_folder_left);
    let message = state.session.message;
    assert!(
        message.starts_with("The Mods folder could not be restored"),
        "{message}"
    );
    assert!(message.contains("The Steam game is back to normal"));
    assert_eq!(w.prints()[..2], before[..2]);
    drop(held);
    let state = w.app.restore("").unwrap();
    assert!(state.session.message.contains("The Mods folder"));
    assert!(!state.needs_restore && !state.only_mods_folder_left);
    assert_eq!(w.prints(), before);
}

#[test]
fn a_game_that_was_moved_keeps_its_settings() {
    let w = two_games();
    let own = w.dir.path().join("own");
    let moved = w.dir.path().join("moved");
    let text = |p: &Path| p.to_string_lossy().into_owned();
    w.switch_to(StoreId::Epic);
    let id = w.id_of(StoreId::Epic);
    let settings = |path: &Path| Settings {
        install_path: text(path),
        launch_mode: LaunchMode::Direct,
        ..w.app.settings()
    };
    let known = w.app.settings().install_path;
    let state = w.app.update_settings(settings(&own)).unwrap();
    assert_eq!(state.settings.install_path, known, "it was found there");

    // SnowMan found it by itself, but now it is gone.
    fs::rename(w.dir.path().join("epic"), &own).unwrap();
    for wrong in ["game", "saves", "nothing"] {
        let path = w.dir.path().join(wrong);
        assert!(w.app.update_settings(settings(&path)).is_err(), "{wrong}");
    }
    w.app
        .edit(|l| {
            l.installations[1].last_profile_id = "p".into();
            Ok(())
        })
        .unwrap();
    let before = lock(&w.app.library).installations[1].clone();
    assert!(before.is_detected);
    w.app.update_settings(settings(&own)).unwrap();
    let after = lock(&w.app.library).installations[1].clone();
    let expected = SavedInstallation {
        install_path: text(&own),
        is_detected: false,
        ..before
    };
    assert_eq!(after, expected);
    let state = w.app.state();
    assert!(state.game_ready);
    assert_eq!(state.active_installation_id, id);

    // Another setting can be saved while the folder is missing.
    fs::rename(&own, &moved).unwrap();
    let change = Settings {
        smart_merge: false,
        ..w.app.settings()
    };
    let state = w.app.update_settings(change).unwrap();
    assert!(!state.settings.smart_merge);

    // One that is not active, which cannot be made active while it is missing.
    w.switch_to(StoreId::Steam);
    assert!(w.app.select_installation(&id).is_err());
    let steam = w.id_of(StoreId::Steam);
    let move_to = |id: &str, path: &Path| w.app.change_installation_folder(id, &text(path));
    assert!(move_to(&steam, &moved).is_err(), "it is where it was found");
    assert!(move_to(&id, &w.dir.path().join("game")).is_err(), "listed");
    let state = move_to(&id, &moved).unwrap();
    assert_eq!(state.active_installation_id, steam);
    let state = w.switch_to(StoreId::Epic);
    assert!(state.game_ready);
    assert_eq!(state.settings.install_path, text(&moved));
    assert_eq!(state.settings.launch_mode, LaunchMode::Direct);
}

#[test]
fn a_corrected_store_keeps_the_launch_mode() {
    let w = two_games();
    w.switch_to(StoreId::Epic);
    for launch_mode in [LaunchMode::Direct, LaunchMode::Store] {
        w.app
            .edit(|l| {
                l.installations[1].store = StoreId::Other;
                l.installations[1].launch_mode = launch_mode;
                Ok(())
            })
            .unwrap();
        let settings = w.app.detect_games().unwrap().settings;
        assert_eq!(settings.store, StoreId::Epic);
        assert_eq!(settings.launch_mode, launch_mode);
    }
    // By hand. A copy without a store keeps the mode for the day it gets one.
    let own = w.dir.path().join("own");
    fs::rename(w.dir.path().join("epic"), &own).unwrap();
    let state = w
        .app
        .add_installation(&own.to_string_lossy(), StoreId::Other);
    let settings = state.unwrap().settings;
    assert_eq!(settings.launch_mode, LaunchMode::Store);
    let change = |store: StoreId, launch_mode: LaunchMode| {
        let settings = Settings {
            store,
            launch_mode,
            ..w.app.settings()
        };
        w.app
            .update_settings(settings)
            .unwrap()
            .settings
            .launch_mode
    };
    let direct = LaunchMode::Direct;
    assert_eq!(change(StoreId::Other, direct), direct);
    assert_eq!(change(StoreId::Steam, direct), direct);
}

#[test]
fn the_state_carries_the_wording_for_each_game() {
    let w = two_games();
    add_unmanaged_copy(&w);
    let state = w.app.state();
    let own = game::text(Some(w.dir.path().join("own")));
    let all: Vec<_> = state
        .installations
        .iter()
        .map(|i| (&*i.name, &*i.phrase))
        .collect();
    let (name, phrase) = (format!("Other ({own})"), format!("the game in {own}"));
    assert_eq!(
        all,
        [
            ("Steam", "the Steam game"),
            ("Epic", "the Epic game"),
            (&*name, &*phrase)
        ]
    );
    // That of the session, whichever is active.
    w.app.begin_session(false).unwrap();
    w.app
        .edit(|l| {
            l.active_installation = l.installations[1].id.clone();
            Ok(())
        })
        .unwrap();
    assert_eq!(w.app.state().session.phrase, "the Steam game");
    w.app.restore("").unwrap();
    assert_eq!(w.app.state().session.phrase, "the Epic game");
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
    let state = w.app.import_again(&zip).unwrap();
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
        w.app.import_again(&zip).unwrap()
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

#[test]
fn the_logs_are_those_of_the_session_or_else_of_the_active_game() {
    let w = two_games();
    fs::write(w.dir.path().join("game/Sources/Bin/steam.log"), "s").unwrap();
    fs::write(w.dir.path().join("epic/en_us/Sources/Bin/epic.log"), "e").unwrap();
    let listed = || -> Vec<String> {
        let logs = w.app.list_logs().into_iter().map(|l| l.name);
        logs.filter(|n| n != "snowman.log").collect()
    };
    assert_eq!(listed(), ["steam.log"]);
    w.app.begin_session(true).unwrap();
    // As after a crash that also damaged the list: the session belongs to a game that is not active.
    let activate = |at: usize| {
        let change = |l: &mut Library| {
            l.active_installation = l.installations[at].id.clone();
            Ok(())
        };
        w.app.edit(change).unwrap();
    };
    activate(1);
    assert_eq!(listed(), ["steam.log"]);
    w.app.restore("").unwrap();
    assert_eq!(listed(), ["epic.log"]);
}

// ----- starting with the game from Epic

impl World {
    fn epic_bin(&self) -> PathBuf {
        self.dir.path().join("epic/en_us/Sources/Bin")
    }

    /// What stands for the program of SnowMan.
    fn program(&self) -> PathBuf {
        let program = self.dir.path().join("SnowMan.exe");
        fs::write(&program, "").unwrap();
        program
    }

    fn set_starter(&self, is_wanted: bool) -> Result<()> {
        let id = self.id_of(StoreId::Epic);
        self.app.start_with_game(&id, is_wanted, &self.program())
    }

    /// Whether the starter is on, and what keeps the player from changing that.
    fn starter(&self) -> (bool, String) {
        let list = self.app.epic_starters();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].installation_id, self.id_of(StoreId::Epic));
        assert_eq!(list[0].name, "Epic");
        (list[0].is_on, list[0].problem.clone())
    }

    /// Installs a mod with a loader.
    fn add_loader(&self, name: &str, file: &str, bytes: &[u8]) {
        let path = self.dir.path().join(format!("{name}.zip"));
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        for (entry, bytes) in [
            (file, bytes),
            (&format!("mods/{name}.dll"), name.as_bytes()),
            ("Readme.txt", b"Or rename it to version.dll"),
        ] {
            zip.start_file(entry, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        let path = path.to_string_lossy();
        self.app.import_again(&path).unwrap();
    }
}

#[test]
fn a_game_from_epic_can_start_snowman() {
    let w = two_games();
    let before = w.prints();
    assert_eq!(w.starter(), (false, String::new()));
    w.set_starter(true).unwrap();
    assert_eq!(w.starter(), (true, String::new()));
    let mut now = w.prints();
    now[1]
        .retain(|path, _| !path.ends_with("snowman-starter.txt") && !path.ends_with("version.dll"));
    assert_eq!(now, before);
    assert!(w.restart().epic_starters()[0].is_on, "read from the disk");
    w.set_starter(false).unwrap();
    assert_eq!(w.starter(), (false, String::new()));
    assert_eq!(w.prints(), before);

    let steam = w.id_of(StoreId::Steam);
    for id in [&steam, "gone"] {
        assert!(w.app.start_with_game(id, true, &w.program()).is_err());
    }
    assert_eq!(w.prints(), before);
}

#[test]
fn a_version_dll_of_another_program_is_a_problem_to_show() {
    let w = two_games();
    fs::write(w.epic_bin().join("version.dll"), foreign()).unwrap();
    let before = w.prints();
    let (is_on, problem) = w.starter();
    assert!(!is_on && problem.contains("version.dll"));
    assert_eq!(w.set_starter(true), Err(problem));
    w.app.renew_starters(&w.program());
    assert_eq!(w.prints(), before);
    fs::remove_file(w.epic_bin().join("SnowRunner.exe")).unwrap();
    assert!(w.starter().1.contains("SnowRunner.exe"), "the game is gone");
}

#[test]
fn the_starter_stays_as_it_is_while_the_game_is_open() {
    let w = two_games();
    w.set_starter(true).unwrap();
    let library = w.epic_bin().join("version.dll");
    fs::write(&library, older()).unwrap();
    let is_untouched = || fs::read(&library).unwrap() == older();
    for running in [&["epic"][..], &["steam", "epic"], &["refused"]] {
        w.set_running(running);
        for is_wanted in [true, false] {
            let refused = Err("Close the game first.".to_string());
            assert_eq!(w.set_starter(is_wanted), refused);
        }
        w.app.renew_starters(&w.program());
        assert!(is_untouched());
        assert_eq!(w.starter(), (true, String::new()));
    }
    // Its session, before the game runs.
    w.set_running(&[]);
    w.switch_to(StoreId::Epic);
    for modded in [true, false] {
        w.app.begin_session(modded).unwrap();
        assert!(w.set_starter(false).is_err());
        w.app.renew_starters(&w.program());
        assert!(is_untouched());
        assert_eq!(w.starter(), (true, String::new()));
        w.app.restore("").unwrap();
    }
    // The other game says nothing about this one.
    w.switch_to(StoreId::Steam);
    w.app.begin_session(true).unwrap();
    w.set_running(&["steam"]);
    w.app.renew_starters(&w.program());
    assert!(!is_untouched());
    w.set_starter(false).unwrap();
    assert_eq!(w.starter(), (false, String::new()));
    w.set_running(&[]);
    w.app.restore("").unwrap();
}

/// Copies the game into another folder.
fn copy_game(w: &World, name: &str) -> PathBuf {
    let copy = w.dir.path().join(name);
    for file in [
        "preload/paks/client/initial.pak",
        "Sources/Bin/SnowRunner.exe",
    ] {
        let to = copy.join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(w.dir.path().join("game").join(file), to).unwrap();
    }
    copy
}

/// The two games, and a copy that the player has added as one from Epic, with its starter on. Returns
/// the folder and the id of the copy, which is the active one.
fn copy_with_a_starter() -> (World, PathBuf, String) {
    let w = two_games();
    let copy = copy_game(&w, "copy");
    let path = copy.to_string_lossy();
    let state = w.app.add_installation(&path, StoreId::Epic).unwrap();
    let id = state.active_installation_id;
    w.app.start_with_game(&id, true, &w.program()).unwrap();
    (w, copy, id)
}

fn is_only_the_game_in(install: &Path) -> bool {
    fs::read_dir(install.join("Sources/Bin")).unwrap().count() == 1
}

#[test]
fn a_starter_goes_with_the_installation_that_leaves_the_list() {
    let (w, copy, id) = copy_with_a_starter();
    let list = w.app.epic_starters();
    assert!(list.len() == 2 && list.iter().all(|s| s.name.starts_with("Epic (")));
    assert!(list.iter().all(|s| s.is_on == (s.installation_id == id)));
    w.app.remove_installation(&id).unwrap();
    assert!(is_only_the_game_in(&copy));
}

#[test]
fn a_starter_goes_when_its_game_is_no_longer_from_epic() {
    let (w, copy, _) = copy_with_a_starter();
    let mut settings = w.app.settings();
    settings.launch_mode = LaunchMode::Direct;
    w.app.update_settings(settings.clone()).unwrap();
    assert!(!is_only_the_game_in(&copy), "it is still from Epic");
    settings.store = StoreId::Other;
    w.app.update_settings(settings).unwrap();
    assert!(is_only_the_game_in(&copy));
}

#[test]
fn a_starter_goes_when_its_installation_gets_another_folder() {
    let (w, copy, id) = copy_with_a_starter();
    let second = copy_game(&w, "second");
    let path = second.to_string_lossy();
    w.app.change_installation_folder(&id, &path).unwrap();
    assert!(is_only_the_game_in(&copy));

    // The settings can change the folder too.
    w.app.start_with_game(&id, true, &w.program()).unwrap();
    let mut settings = w.app.settings();
    settings.install_path = copy.to_string_lossy().into();
    w.app.update_settings(settings).unwrap();
    assert!(is_only_the_game_in(&second));
}

#[test]
fn an_installation_stays_as_it_is_while_its_starter_cannot_go() {
    let (w, copy, id) = copy_with_a_starter();
    let second = copy_game(&w, "second");
    let settings = Settings {
        store: StoreId::Other,
        ..w.app.settings()
    };
    let exe = copy.join("Sources/Bin/SnowRunner.exe");
    let exe = exe.to_string_lossy();
    let attempts: [&dyn Fn() -> Result<AppState>; 3] = [
        &|| w.app.remove_installation(&id),
        &|| {
            w.app
                .change_installation_folder(&id, &second.to_string_lossy())
        },
        &|| w.app.update_settings(settings.clone()),
    ];
    for attempt in attempts {
        w.set_running(&[&exe]);
        assert_eq!(attempt().err().as_deref(), Some("Close the game first."));
        w.set_running(&[]);
        let library = File::options()
            .read(true)
            .share_mode(1)
            .open(copy.join("Sources/Bin/version.dll"))
            .unwrap();
        let error = attempt().err().unwrap();
        assert!(error.contains("cannot change its files"), "{error}");
        drop(library);
        let item = lock(&w.app.library).installation(&id).cloned().unwrap();
        assert!(item.store == StoreId::Epic && Path::new(&item.install_path) == copy);
    }
    // Without a starter there is nothing to wait for.
    w.app.start_with_game(&id, false, &w.program()).unwrap();
    w.set_running(&[&exe]);
    w.app.remove_installation(&id).unwrap();
}

#[test]
fn a_mod_takes_the_place_of_the_starter_for_a_session() {
    let functions = ["DirectInput8Create", "VerQueryValueW"];
    let [first, second] = ["First", "Second"]
        .map(|mark| write_library(&[functions[0], functions[1], mark], &[], b""));
    // One that brings the name itself, and two of which one gets it.
    for name in ["version.dll", "dinput8.dll"] {
        let w = two_games();
        let game = write_library(
            &[],
            &[
                ("DINPUT8.dll", &functions[..1]),
                ("VERSION.dll", &functions[1..]),
            ],
            b"",
        );
        fs::write(w.epic_bin().join("SnowRunner.exe"), game).unwrap();
        w.switch_to(StoreId::Epic);
        w.add_loader("First", name, &first);
        if name == "dinput8.dll" {
            w.add_loader("Second", name, &second);
        }
        for item in w.app.state().library {
            w.app.set_enabled(&item.key, true).unwrap();
        }
        let expected = w.app.preview_deploy().unwrap();
        assert!(expected.conflicts.is_empty());
        w.set_starter(true).unwrap();
        let before = w.prints();
        let preview = w.app.preview_deploy().unwrap();
        assert!(preview.conflicts.is_empty(), "{:?}", preview.conflicts);
        assert_eq!(preview.warnings, expected.warnings);
        assert_eq!(preview.notes, expected.notes);

        for is_crash in [false, true] {
            w.app.begin_session(true).unwrap();
            let library = fs::read(w.epic_bin().join("version.dll")).unwrap();
            assert!(library == first || library == second);
            assert_eq!(w.starter(), (true, String::new()), "it comes back");
            assert!(w.set_starter(false).is_err());
            if is_crash {
                kill(&w.app);
                assert_eq!(w.starter(), (true, String::new()));
                assert!(w.set_starter(false).is_err(), "not restored yet");
                assert!(w.restart().recover().is_none());
            } else {
                w.app.restore("").unwrap();
            }
            assert_eq!(w.prints(), before);
            assert_eq!(w.starter(), (true, String::new()));
        }
    }
}

/// Two mods as SnowMan's service publishes them: 7 needs 8. Their files cannot be downloaded.
fn publish_two_mods(generated_at: i64) {
    let record = |id: i64, needs: bool| {
        json!({
            "id": id, "name": format!("Mod {id}"), "summary": "Short", "date_updated": 9,
            "submitted_by": { "username": "olga" }, "dependencies": needs,
            "description_plaintext": "Long", "tags": [], "stats": { "downloads_total": 3 },
            "media": { "images": [{ "original": "https://image.modcdn.io/a.png" }] },
            "modfile": { "id": id * 10, "version": "2", "filesize": 5,
                "download": { "binary_url": "https://nowhere.invalid/x" } }
        })
    };
    let file = |id: i64, version: &str| {
        json!({ "id": id, "version": version, "date_added": 1, "filesize": 5, "changelog": "New",
            "download": { "binary_url": "https://nowhere.invalid/x" } })
    };
    published(vec![
        (
            "catalogue",
            pack(&json!({ "format": 1, "generated_at": generated_at,
                "mods": [record(7, true), record(8, false)] })),
        ),
        (
            "mods/7",
            pack(&json!({ "format": 1, "record": record(7, true),
                "files": [file(70, "2"), file(69, "1")],
                "dependencies": [{ "mod_id": 8, "name": "Mod 8" }] })),
        ),
        (
            "mods/8",
            pack(&json!({ "format": 1, "record": record(8, false),
                "files": [file(80, "2")], "dependencies": [] })),
        ),
    ]);
}

#[test]
fn a_new_player_browses_without_a_key() {
    let w = world();
    publish_two_mods(1000);
    w.app.sync_catalog().unwrap();
    let status = w.app.catalog.status().unwrap();
    assert_eq!((status.count, status.synced_at), (2, 1000));

    let details = w.app.mod_details(7).unwrap();
    assert_eq!(details.description, "Long");
    assert_eq!(details.images, ["https://image.modcdn.io/a.png"]);
    assert_eq!(details.dependencies[0].modio_id, 8);

    let list = w.app.mod_versions(7);
    assert_eq!(list.problem, "");
    let seen: Vec<_> = list
        .versions
        .iter()
        .map(|v| (v.file_id, v.is_newest))
        .collect();
    assert_eq!(seen, [(70, true), (69, false)]);
}

#[test]
fn finds_what_a_mod_needs_without_a_key() {
    let w = world();
    publish_two_mods(1000);
    let profile = w.app.state().active_profile_id;
    let (entry, record) = w.app.look_up(7).unwrap();
    assert!(entry.has_dependencies);
    assert_eq!(record.unwrap()["dependencies"], json!(true));

    // A mod's own file is rarely written again, so its numbers are old.
    let mut popular = w.app.catalog.get(7).unwrap();
    popular.downloads = 5000;
    w.app.catalog.save(&[popular]).unwrap();
    w.app.look_up(7).unwrap();
    assert_eq!(w.app.catalog.get(7).unwrap().downloads, 5000);
    // Mod 8 is found and tried, but this test has no files to download.
    let error = w
        .app
        .add_dependencies(7, &profile, &mut HashSet::from([7]))
        .unwrap_err();
    assert!(error.contains("Mod 8"), "{error}");
}

#[test]
fn an_older_shared_file_gets_its_own_record() {
    let w = world();
    publish_two_mods(1000);
    let wanted = |file: i64| -> SharedMod {
        serde_json::from_value(
            json!({ "id": 7, "name": "Seven", "file": file, "version": "1", "enabled": true }),
        )
        .unwrap()
    };
    let (entry, record) = w.app.look_up_file(&wanted(69)).unwrap();
    assert_eq!(entry.file_id, 69);
    assert_eq!(record.unwrap()["modfile"]["id"], 69);
    // A file that is newer than what was published: mod.io itself decides at the download.
    let (entry, record) = w.app.look_up_file(&wanted(71)).unwrap();
    assert!(entry.download_url.ends_with("/mods/7/files/71/download"));
    assert!(record.is_none());
}

#[test]
fn the_last_catalogue_works_while_the_service_is_down() {
    let w = world();
    publish_two_mods(1000);
    w.app.sync_catalog().unwrap();
    go_offline();
    assert!(w
        .app
        .sync_catalog()
        .unwrap_err()
        .contains("cannot be reached"));
    assert_eq!(w.app.catalog.status().unwrap().count, 2);
    // The dialog shows what the catalogue knows, says why there is no more, and can try again.
    let error = w.app.mod_details(7).unwrap_err();
    assert!(error.contains("internet connection"), "{error}");
    let (entry, record) = w.app.look_up(7).unwrap();
    assert!(record.is_none());
    // Remembered, so that the player hears that something is missing.
    assert!(entry.has_dependencies);
    let profile = w.app.state().active_profile_id;
    let error = w
        .app
        .add_dependencies(7, &profile, &mut HashSet::from([7]))
        .unwrap_err();
    assert!(error.contains("could not be looked up"), "{error}");
}

#[test]
fn an_older_published_catalogue_is_not_used() {
    let w = world();
    publish_two_mods(1000);
    w.app.sync_catalog().unwrap();
    let mut newer = w.app.catalog.get(7).unwrap();
    newer.name = "Newer".into();
    w.app.catalog.save(&[newer]).unwrap();
    publish_two_mods(900);
    w.app.sync_catalog().unwrap();
    assert_eq!(w.app.catalog.get(7).unwrap().name, "Newer");
    assert_eq!(w.app.catalog.status().unwrap().synced_at, 1000);
    // And one that lost a mod removes it here too.
    published(vec![(
        "catalogue",
        pack(&json!({ "format": 1, "generated_at": 1100, "mods": [{ "id": 8 }] })),
    )]);
    w.app.sync_catalog().unwrap();
    assert!(w.app.catalog.get(7).is_none());
}

#[test]
fn a_listed_change_is_not_undone_by_an_older_record() {
    let w = world();
    publish_two_mods(1000);
    w.app.sync_catalog().unwrap();
    let mut changed = w.app.catalog.get(7).unwrap();
    changed.date_updated += 1;
    changed.file_id = 71;
    w.app.catalog.save(&[changed]).unwrap();
    let (entry, record) = w.app.look_up(7).unwrap();
    assert_eq!((entry.file_id, record.is_none()), (71, true));
    assert_eq!(w.app.catalog.get(7).unwrap().file_id, 71);
}

// ----- shared profiles

impl World {
    /// Mods 7 and 8 from mod.io in a new profile, in version 1.
    fn crew(&self) -> String {
        let id = self.add_profile("Crew");
        self.install_version(1, Reach::Only(&id, None));
        self.install_other(8, 1, &id);
        id
    }

    /// Installs a mod from mod.io that adds a file of its own.
    fn install_other(&self, id: i64, file: i64, profile: &str) {
        let zip = self.archive("o.zip", &[("[media]/classes/trucks/b.xml", "<Truck/>")]);
        let fill = |_: &Path, files: &Path| archive::import(Path::new(&zip), files);
        self.app
            .install(&origin(id, file), Reach::Only(profile, None), fill)
            .unwrap();
    }

    fn mods_in(&self, id: &str) -> Vec<(String, i64, bool)> {
        let library = lock(&self.app.library);
        let mods = library.profile(id).unwrap().mods.iter();
        mods.map(|m| (m.key.clone(), m.file_id, m.enabled))
            .collect()
    }

    fn known(&self, code: &str) -> crate::model::KnownProfile {
        self.app.inspect_profile(code).unwrap().known.unwrap()
    }
}

/// Times of sharing are only that exact.
fn wait_a_second() {
    std::thread::sleep(Duration::from_millis(1100));
}

/// A host and a friend who has imported the host's profile. Returns the ids of the two profiles.
fn a_shared_crew() -> (World, World, String, String) {
    let (host, friend) = (world(), world());
    let theirs = host.crew();
    let spare = friend.app.state().active_profile_id;
    // Here already, so nothing has to be downloaded.
    for file in [1, 2] {
        friend.install_version(file, Reach::Only(&spare, Some(true)));
        let keep = friend.add_profile("Keep");
        friend
            .app
            .edit(|l| l.add_to_profile(&keep, "modio-7"))
            .unwrap();
        friend
            .app
            .edit(|l| l.place("modio-7", file, Reach::Only(&keep, Some(true))))
            .unwrap();
    }
    friend.install_other(8, 1, &spare);
    friend.install_other(9, 1, &spare);
    let code = host.app.export_profile(&theirs).unwrap();
    let result = friend.app.import_profile(&code, "Crew").unwrap();
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    let own = friend.app.state().active_profile_id;
    (host, friend, theirs, own)
}

fn entries(list: &[(i64, i64, bool)]) -> Vec<(String, i64, bool)> {
    list.iter()
        .map(|(id, file, on)| (modio_key(*id), *file, *on))
        .collect()
}

#[test]
fn a_newer_code_updates_the_profile_that_is_here() {
    let (host, friend, theirs, own) = a_shared_crew();
    let same = host.app.export_profile(&theirs).unwrap();
    let known = friend.known(&same);
    assert!(known.is_certain && known.has_base && known.changes.is_empty());

    host.install_version(2, Reach::Only(&theirs, None));
    host.app.remove_mod("modio-8", false).unwrap();
    let code = host.app.export_profile(&theirs).unwrap();
    let known = friend.known(&code);
    assert_eq!((known.id.as_str(), known.changes.len()), (own.as_str(), 2));
    assert!(known.own_changes.is_empty() && !known.can_merge && !known.is_older);

    let profiles = friend.app.state().profiles.len();
    let result = friend
        .app
        .update_profile(&code, &own, UpdateWay::Match, &[])
        .unwrap();
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(result.installed, ["T"]);
    assert_eq!(result.removed, ["T"]);
    assert_eq!(friend.mods_in(&own), entries(&[(7, 2, true)]));
    let state = friend.app.state();
    assert_eq!(state.profiles.len(), profiles);
    assert!(
        state.profiles.iter().all(|p| p.received.is_none()),
        "not for the UI"
    );
    assert!(friend.known(&code).changes.is_empty());

    // Every update can be undone.
    let copies = friend.app.list_profile_copies();
    assert_eq!(copies[0].reason, crate::model::CopyReason::Update);
    let result = friend
        .app
        .restore_profile(&copies[0].id, "Crew before")
        .unwrap();
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    let restored = friend.app.state().active_profile_id;
    assert_ne!(restored, own);
    assert_eq!(
        friend.mods_in(&restored),
        entries(&[(7, 1, true), (8, 1, true)])
    );
    let known = friend.known(&code);
    assert_eq!((known.id, known.has_base), (restored, true));
}

#[test]
fn merging_keeps_what_the_player_changed() {
    let (host, friend, theirs, own) = a_shared_crew();
    friend.app.set_enabled("modio-8", false).unwrap();
    friend
        .app
        .edit(|l| l.add_to_profile(&own, "modio-9"))
        .unwrap();
    host.install_version(2, Reach::Only(&theirs, None));
    let code = host.app.export_profile(&theirs).unwrap();
    let known = friend.known(&code);
    assert!(known.can_merge && known.own_changes.len() == 2);

    let result = friend
        .app
        .update_profile(&code, &own, UpdateWay::Merge, &[])
        .unwrap();
    // The player's own mod comes first, so that the shared ones win.
    let merged = entries(&[(9, 1, true), (7, 2, true), (8, 1, false)]);
    assert_eq!(friend.mods_in(&own), merged);
    assert_eq!(result.notes.len(), 1);
    assert!(result.removed.is_empty());
    let known = friend.known(&code);
    assert_eq!(known.own_changes.len(), 2, "still known as the player's");

    // Shared back, it is the host's profile, and is compared with what the host had shared.
    host.app.set_enabled("modio-7", false).unwrap();
    wait_a_second();
    let back = friend.app.export_profile(&own).unwrap();
    assert_eq!(
        friend.app.export_profile(&own).unwrap(),
        back,
        "nothing new"
    );
    let known = host.known(&back);
    assert_eq!(known.id, theirs);
    assert!(known.is_certain && known.has_base && !known.is_older);
    assert_eq!((known.changes.len(), known.own_changes.len()), (3, 1));
    host.install_other(9, 1, &host.app.state().active_profile_id);
    host.app
        .edit(|l| l.remove_from_profile(&theirs, "modio-9"))
        .unwrap();
    host.app
        .update_profile(&back, &theirs, UpdateWay::Merge, &[])
        .unwrap();
    let mut both = merged.clone();
    both[1].2 = false;
    assert_eq!(host.mods_in(&theirs), both);

    // And there again, it is compared with what came from here.
    friend.app.set_enabled("modio-8", true).unwrap();
    wait_a_second();
    let again = host.app.export_profile(&theirs).unwrap();
    let known = friend.known(&again);
    assert_eq!(known.own_changes.len(), 1, "{:?}", known.own_changes);
    assert!(known.own_changes[0].is_kept);

    friend
        .app
        .update_profile(&code, &own, UpdateWay::Match, &[])
        .unwrap();
    assert_eq!(friend.mods_in(&own), entries(&[(7, 2, true), (8, 1, true)]));
    assert!(friend.known(&code).own_changes.is_empty());
}

#[test]
fn an_update_is_refused_when_it_cannot_be_undone() {
    let (host, friend, theirs, own) = a_shared_crew();
    let code = host.app.export_profile(&theirs).unwrap();
    let before = friend.mods_in(&own);
    let folder = friend.app.data.join("backups/profiles");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(friend.app.data.join("backups")).unwrap();
    fs::write(&folder, "a file in its place").unwrap();
    let update = |id: &str| friend.app.update_profile(&code, id, UpdateWay::Match, &[]);
    assert!(update(&own).is_err());
    assert!(friend.app.delete_profile(&own).is_err());
    assert_eq!(friend.mods_in(&own), before);
    // Everything else goes on.
    friend.app.set_enabled("modio-8", false).unwrap();

    fs::remove_file(&folder).unwrap();
    assert!(update("gone").is_err());
    friend.app.begin_session(true).unwrap();
    assert!(update(&own).is_err(), "not during a session");
    friend.app.restore("").unwrap();
}

#[test]
fn a_deleted_profile_comes_back_as_it_was() {
    let w = world();
    let first = w.app.state().active_profile_id;
    let id = w.crew();
    let code = w.archive(
        "Code.zip",
        &[("dinput8.dll", "code"), ("mods/Walk.dll", "code")],
    );
    let code = w.import_new(&code, "");
    let other = w.import_new(&w.archive("Other.zip", &MILD_AND_WILD), "");
    let gone = w.import_new(&w.archive("Gone.zip", &MILD_AND_WILD[..1]), "");
    w.app.set_enabled(&code, true).unwrap();
    w.app.set_pinned("modio-7", true).unwrap();
    w.app.edit(|l| l.move_mod("modio-8", 0)).unwrap();
    let before = lock(&w.app.library).profile(&id).unwrap().mods.clone();

    w.app.delete_profile(&id).unwrap();
    let copies = w.app.list_profile_copies();
    assert_eq!(copies.len(), 1);
    assert_eq!((copies[0].name.as_str(), copies[0].mod_count), ("Crew", 5));
    let restore = |name: &str| {
        let result = w.app.restore_profile(&copies[0].id, name).unwrap();
        let id = w.app.state().active_profile_id;
        let mods = lock(&w.app.library).profile(&id).unwrap().mods.clone();
        (result, mods)
    };
    let (result, mods) = restore("Again");
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    let plain = |mods: &[ProfileMod]| -> Vec<_> {
        mods.iter()
            .map(|m| (m.key.clone(), m.file_id, m.pinned, m.enabled))
            .collect()
    };
    assert_eq!(plain(&mods), plain(&before));

    // One was replaced since, and one removed. Code that nobody has looked at stays off.
    let new = w.archive(
        "Code 2.zip",
        &[("dinput8.dll", "new"), ("mods/Walk.dll", "new")],
    );
    w.app.import_local(&new, Some(&code), "").unwrap();
    w.app.remove_mod(&gone, true).unwrap();
    let (result, mods) = restore("And again");
    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].name, "Gone");
    assert_eq!(result.notes.len(), 1);
    assert_eq!(result.left_off, ["Code"]);
    assert_eq!(mods.len(), 4);
    assert!(mods.iter().any(|m| m.key == other && m.enabled));

    assert!(w.app.restore_profile("../state", "No").is_err());
    w.select(&first);
}

#[test]
fn a_profile_that_is_being_filled_is_left_alone() {
    let (host, friend, theirs, own) = a_shared_crew();
    let hud = friend.import_new(&friend.archive("Hud.zip", &MILD_AND_WILD), "");
    let copies = friend.app.list_profile_copies().len();
    let _filling = friend.app.begin_filling(&own).unwrap();
    // From another thread, as every command runs in one of its own.
    std::thread::scope(|scope| {
        let others = scope.spawn(|| {
            let app = &friend.app;
            assert!(app.set_enabled("modio-8", false).is_err());
            assert!(app.remove_mod("modio-8", true).is_err());
            assert!(app.edit(|l| l.move_mod("modio-8", 0)).is_err());
            assert!(app.delete_profile(&own).is_err());
            let code = host.app.export_profile(&theirs).unwrap();
            let update = app.update_profile(&code, &own, UpdateWay::Match, &[]);
            assert!(update.is_err());
            assert_eq!(
                app.list_profile_copies().len(),
                copies,
                "nothing was deleted"
            );
            // The rest goes on, also an update that reaches this profile.
            let other = friend.add_profile("Other");
            friend.install_version(2, Reach::Update(Some(&other)));
            app.edit(|l| l.rename_profile(&own, "Renamed")).unwrap();
            // Code is turned off, and what an update needs is added.
            let code = [("dinput8.dll", "code"), ("mods/Walk.dll", "code")];
            app.import_local(&friend.archive("Hud 2.zip", &code), Some(&hud), "")
                .unwrap();
            app.edit(|l| l.add_to_profile(&own, "modio-9")).unwrap();
        });
        others.join().unwrap();
    });
    assert_eq!(friend.version_in(&own), (2, false));
    assert!(friend.mods_in(&own).contains(&(hud, 0, false)));
    friend
        .app
        .edit(|l| l.remove_from_profile(&own, "modio-8"))
        .unwrap();
}

#[test]
fn an_old_file_of_ones_own_is_recognised_after_an_import_too() {
    let (host, _friend, theirs, _own) = a_shared_crew();
    let received = crate::model::Received {
        at: "2026-01-01T00:00:00Z".into(),
        ..crate::model::Received::default()
    };
    host.app
        .edit(|l| {
            l.finish_import(&theirs, "", Some(received), &[])
                .map(|_| ())
        })
        .unwrap();
    let code = host.app.export_profile(&theirs).unwrap();
    assert!(!host.known(&code).is_older);
    host.app.remove_mod("modio-8", false).unwrap();
    host.app
        .edit(|l| {
            let profile = l.profiles.iter_mut().find(|p| p.id == theirs).unwrap();
            profile.changed_at = "2999-01-01T00:00:00Z".into();
            Ok(())
        })
        .unwrap();
    let known = host.known(&code);
    assert!(known.is_older && known.is_changed_since);
    assert!(host.app.state().profiles.iter().all(|p| p.sent.is_empty()));
}

#[test]
fn looking_at_a_newer_code_without_news_remembers_it() {
    let (host, friend, theirs, own) = a_shared_crew();
    let set_received_at = |at: &str| {
        friend
            .app
            .edit(|l| {
                let profile = l.profiles.iter_mut().find(|p| p.id == own).unwrap();
                profile.received.as_mut().unwrap().at = at.into();
                Ok(())
            })
            .unwrap();
    };
    set_received_at("2026-01-01T00:00:00Z");
    let code = host.app.export_profile(&theirs).unwrap();
    assert!(friend.known(&code).changes.is_empty());
    let received = lock(&friend.app.library)
        .profile(&own)
        .unwrap()
        .received
        .clone();
    assert!(received.unwrap().at.as_str() > "2026-01-01T00:00:00Z");
}

#[test]
fn an_update_of_the_order_alone_says_so() {
    let (host, friend, theirs, own) = a_shared_crew();
    host.app.edit(|l| l.move_mod("modio-8", 0)).unwrap();
    let code = host.app.export_profile(&theirs).unwrap();
    assert_eq!(friend.known(&code).changes.len(), 1);
    let result = friend
        .app
        .update_profile(&code, &own, UpdateWay::Match, &[])
        .unwrap();
    assert!(result.installed.is_empty());
    assert_eq!(result.notes.len(), 1);
    assert_eq!(friend.mods_in(&own), entries(&[(8, 1, true), (7, 1, true)]));
}

#[test]
fn what_could_not_be_restored_was_not_taken_out_by_the_player() {
    let (host, friend) = (world(), world());
    let hud = |w: &World| w.archive("Hud.zip", &MILD_AND_WILD);
    let truck = |w: &World| w.archive("Truck.zip", &MILD_AND_WILD[..1]);
    host.import_new(&hud(&host), "");
    host.import_new(&truck(&host), "");
    let gone = friend.import_new(&hud(&friend), "");
    friend.import_new(&truck(&friend), "");
    let code = host
        .app
        .export_profile(&host.app.state().active_profile_id)
        .unwrap();
    friend.app.import_profile(&code, "Crew").unwrap();
    let own = friend.app.state().active_profile_id;
    friend.app.delete_profile(&own).unwrap();
    let copy = friend.app.list_profile_copies().remove(0);
    friend.app.remove_mod(&gone, true).unwrap();
    let result = friend.app.restore_profile(&copy.id, "Crew").unwrap();
    assert_eq!(result.failed.len(), 1);
    let known = friend.known(&code);
    assert!(known.is_certain && known.has_base);
    assert_eq!(known.changes.len(), 1);
    assert!(known.own_changes.is_empty());
}

#[test]
fn a_restored_profile_still_knows_what_was_shared_from_it() {
    let (host, friend, _theirs, own) = a_shared_crew();
    wait_a_second();
    friend.app.set_enabled("modio-8", false).unwrap();
    let mine = friend.app.export_profile(&own).unwrap();
    friend.app.delete_profile(&own).unwrap();
    let copy = friend.app.list_profile_copies().remove(0);
    friend.app.restore_profile(&copy.id, "Crew").unwrap();
    let known = friend.known(&mine);
    assert!(known.changes.is_empty() && known.has_base);
    wait_a_second();
    friend.app.set_enabled("modio-7", false).unwrap();
    let known = friend.known(&mine);
    assert!(known.is_older && known.is_changed_since);
    assert_eq!(known.own_changes.len(), 1);
    drop(host);
}

#[test]
fn a_friend_who_lacks_mods_does_not_take_them_from_the_host() {
    let (host, friend) = (world(), world());
    let code = [("dinput8.dll", "code"), ("mods/Walk.dll", "code")];
    let hud = host.import_new(&host.archive("Hud.zip", &MILD_AND_WILD), "");
    let walk = host.import_new(&host.archive("Walk.zip", &code), "");
    friend.import_new(&friend.archive("Walk.zip", &code), "");
    host.app.set_enabled(&walk, true).unwrap();
    let theirs = host.app.state().active_profile_id;
    let shared = host.app.export_profile(&theirs).unwrap();
    let result = friend.app.import_profile(&shared, "Crew").unwrap();
    assert_eq!((result.to_fetch.len(), result.left_off.len()), (1, 1));
    let own = friend.app.state().active_profile_id;
    friend.install_other(9, 1, &own);
    host.install_other(9, 1, &host.add_profile("Other"));
    wait_a_second();
    let back = friend.app.export_profile(&own).unwrap();
    let known = host.known(&back);
    assert_eq!(known.changes.len(), 1, "{:?}", known.changes);
    host.app
        .update_profile(&back, &theirs, UpdateWay::Match, &[])
        .unwrap();
    let expected = [(hud, 0, true), (walk, 0, true), (modio_key(9), 1, true)];
    assert_eq!(host.mods_in(&theirs), expected);
}
