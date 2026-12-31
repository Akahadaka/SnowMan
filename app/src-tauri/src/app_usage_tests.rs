//! Which usage data `App` notes, and when. How it is sent is tested in `telemetry_tests.rs`.

use super::*;
use crate::published_catalog::tests::ADDRESS_OF_TEST;
use crate::telemetry::tests::{hold as hold_choice, Relay};
use crate::telemetry::{Event as Noted, StartMode, Stores};

/// Lets SnowMan send to a pretend relay.
pub fn watch(app: &mut App) -> Relay {
    let relay = Relay::new();
    app.telemetry = relay.telemetry(&app.data);
    relay
}

/// The events since the last call, in short: the name and the values.
pub fn noted(app: &App, relay: &Relay) -> Vec<String> {
    // Events arrive in their order, so nothing can come after this one.
    app.telemetry.note(Noted::AppOpened {
        start_mode: StartMode::Background,
        stores: Stores::None,
        mod_count: ModCount::of(99),
    });
    let mut events = Vec::new();
    loop {
        let body = relay.next().body;
        let event = body["event"].as_object().unwrap();
        let values: Vec<&str> = event.values().map(|v| v.as_str().unwrap()).collect();
        let event = values.join(" ");
        if event == "app_opened background none over_50" {
            return events;
        }
        events.push(event);
    }
}

fn mod_archive(w: &World) -> String {
    w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")])
}

/// Installs a mod and lets SnowMan send.
fn world_with_a_mod() -> (World, Relay) {
    let mut w = world();
    w.app.import_local(&mod_archive(&w), None, "").unwrap();
    let relay = watch(&mut w.app);
    (w, relay)
}

#[test]
fn a_window_says_which_stores_and_how_many_mods() {
    let mut w = world();
    let relay = watch(&mut w.app);
    w.app.note_opening(StartMode::Background);
    w.app.note_opening(StartMode::Window);
    assert_eq!(
        noted(&w.app, &relay),
        ["app_opened background steam 0", "app_opened window steam 0"]
    );
    let mut w = two_games();
    let relay = watch(&mut w.app);
    w.app.note_opening(StartMode::Window);
    assert_eq!(noted(&w.app, &relay), ["app_opened window both 1_5"]);
}

#[test]
fn an_import_is_noted_once_and_a_refusal_never() {
    let mut w = world();
    let relay = watch(&mut w.app);
    let zip = mod_archive(&w);
    w.app.import_local(&zip, None, "").unwrap();
    let broken = w.dir.path().join("Broken.zip");
    fs::write(&broken, "damaged").unwrap();
    assert!(w
        .app
        .import_local(&broken.to_string_lossy(), None, "")
        .is_err());
    w.app.import_game_mods().unwrap();
    // It is here already.
    w.app.import_game_mods().unwrap();
    assert_eq!(
        noted(&w.app, &relay),
        [
            "mod_installed file ok",
            "mod_installed file failed",
            "mod_installed game ok"
        ]
    );

    w.app.begin_session(true).unwrap();
    assert!(w.app.import_local(&zip, None, "").is_err());
    assert!(w.app.install_modio(5).is_err());
    w.app.restore("").unwrap();
    let game = w.dir.path().join("game");
    fs::rename(&game, w.dir.path().join("away")).unwrap();
    assert!(w.app.import_local(&zip, None, "").is_err());
    assert!(noted(&w.app, &relay).is_empty());
}

#[test]
fn a_download_counts_only_if_it_was_tried() {
    go_offline();
    let mut w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Update(Some(&first)));
    w.publish(2);
    let relay = watch(&mut w.app);
    // The address of the pretend mod is not one of mod.io, so nothing goes online.
    assert!(w.app.install_modio(7).is_err());
    assert_eq!(noted(&w.app, &relay), ["mod_installed modio failed"]);
    let result = w.app.update_all().unwrap();
    assert_eq!(result.failed.len(), 1);
    assert_eq!(noted(&w.app, &relay), ["mod_installed modio failed"]);

    // The shared version cannot be downloaded, and the one that is here takes its place.
    let other = w.add_profile("Other");
    let shared = |file: i64| SharedMod {
        id: 7,
        name: "Seven".into(),
        file,
        version: String::new(),
        pinned: false,
        enabled: true,
        selected: None,
        page: String::new(),
        sha256: String::new(),
    };
    let note = w.app.fetch_shared(&shared(2), &other).unwrap();
    assert!(note.unwrap().contains("could not be downloaded"));
    assert_eq!(noted(&w.app, &relay), ["mod_installed modio failed"]);

    // Changing to a version that is here downloads nothing.
    let third = w.add_profile("Third");
    w.app.fetch_shared(&shared(1), &third).unwrap();
    assert!(noted(&w.app, &relay).is_empty());
    // The author offers no file for this platform.
    let mut entry = w.app.catalog.get(7).unwrap();
    entry.modio_id = 8;
    entry.installable = false;
    entry.download_url.clear();
    w.app.catalog.save(&[entry]).unwrap();
    let error = w.app.install_modio(8).unwrap_err();
    assert_eq!(error, NO_PC_FILE);
    assert!(noted(&w.app, &relay).is_empty());
}

#[test]
fn a_shared_profile_counts_only_what_it_downloads() {
    go_offline();
    let mut w = world();
    let first = w.app.state().active_profile_id;
    w.install_version(1, Reach::Update(Some(&first)));
    w.app.import_local(&mod_archive(&w), None, "").unwrap();
    let code = w.app.export_profile(&first).unwrap();
    let relay = watch(&mut w.app);
    // Both are here already.
    let result = w.app.import_profile(&code, "Again").unwrap();
    assert_eq!(result.installed.len(), 2);
    assert!(noted(&w.app, &relay).is_empty());

    // The mod from mod.io cannot be downloaded. For the other one the player has to find the file.
    let mut friend = world();
    friend.publish(1);
    let relay = watch(&mut friend.app);
    let result = friend.app.import_profile(&code, "Crew").unwrap();
    assert_eq!((result.failed.len(), result.to_fetch.len()), (1, 1));
    assert_eq!(noted(&friend.app, &relay), ["mod_installed modio failed"]);
}

#[test]
fn a_mod_that_is_not_there_is_no_failure() {
    let mut w = world();
    let relay = watch(&mut w.app);
    // Not in SnowMan's list, and not in the catalogue.
    publish_two_mods(1000);
    let error = w.app.install_modio(9).unwrap_err();
    assert!(error.contains("does not have this mod"), "{error}");
    assert!(noted(&w.app, &relay).is_empty());
    // mod.io's own answer. If one version was wanted, SnowMan then tries the newest, which counts.
    let gone = "This mod is no longer on mod.io.";
    assert!(modio::is_gone(gone));
    w.app.note_failed_install(ModSource::Modio, gone);
    w.app.note_failed_install(ModSource::Modio, CANNOT_TELL);
    assert!(noted(&w.app, &relay).is_empty());
    let missing = w.dir.path().join("Missing.zip");
    let missing = missing.to_string_lossy();
    assert!(w.app.import_local(&missing, None, "").is_err());
    assert!(noted(&w.app, &relay).is_empty());

    // Without the list nobody can tell whether the mod is there.
    go_offline();
    assert!(w.app.install_modio(9).is_err());
    assert_eq!(noted(&w.app, &relay), ["mod_installed modio failed"]);
}

#[test]
fn a_download_that_works_is_noted() {
    let mut w = world();
    let zip = fs::read(mod_archive(&w)).unwrap();
    published(vec![("download", zip)]);
    let server = ADDRESS_OF_TEST.with_borrow(Clone::clone).unwrap();
    w.publish(1);
    let mut entry = w.app.catalog.get(7).unwrap();
    entry.download_url = format!("{server}/download.json.gz");
    w.app.catalog.save(&[entry]).unwrap();
    let relay = watch(&mut w.app);
    w.app.install_modio(7).unwrap();
    assert_eq!(w.app.state().library[0].key, "modio-7");
    assert_eq!(noted(&w.app, &relay), ["mod_installed modio ok"]);
}

#[test]
fn what_else_goes_on_does_not_decide_whether_it_counts() {
    let mut w = world();
    let relay = watch(&mut w.app);
    let zip = mod_archive(&w);
    let begin = || w.app.begin_session(true).map(|_| ());
    let install = |fill: &dyn Fn(&Path) -> Result<()>| {
        let error = w
            .app
            .install(&origin(7, 1), Reach::Update(None), |_, files| fill(files))
            .unwrap_err();
        w.app.note_failed_install(ModSource::Modio, &error);
        noted(&w.app, &relay)
    };
    // The player starts the game during a download, and then the connection drops.
    let events = install(&|_| {
        begin()?;
        Err("The download was interrupted. Try again.".into())
    });
    assert_eq!(
        events,
        ["mod_installed modio failed"],
        "with an open session"
    );
    assert!(install(&|_| Ok(())).is_empty(), "it was open before");
    w.app.restore("").unwrap();
    // The download has worked, but by now the mod cannot be added.
    let events = install(&|files| {
        archive::import(Path::new(&zip), files)?;
        begin()
    });
    assert!(events.is_empty(), "{events:?}");
    w.app.restore("").unwrap();
    fs::rename(w.dir.path().join("game"), w.dir.path().join("away")).unwrap();
    assert!(install(&|_| Ok(())).is_empty(), "there is no game");
}

#[test]
fn a_start_counts_once_the_game_runs() {
    let (w, relay) = world_with_a_mod();
    for (modded, expected) in [
        (true, "game_started steam with ok"),
        (false, "game_started steam without ok"),
    ] {
        let game = w.app.begin_session(modded).unwrap();
        assert!(w.app.begin_session(modded).is_err(), "a session is open");
        std::thread::scope(|scope| {
            let _end = EndOnPanic(&w.app);
            scope.spawn(|| w.app.follow_game(&game, modded, false));
            w.run(&["steam"]);
            wait_for(&w.app, SessionPhase::Running);
            w.run(&[]);
        });
        assert_eq!(noted(&w.app, &relay), [expected]);
    }

    w.set_running(&["steam"]);
    assert!(w.app.begin_session(true).is_err(), "a game runs");
    w.set_running(&[]);
    // The player thinks better of it before the game starts.
    let game = w.app.begin_session(true).unwrap();
    w.app.restore("").unwrap();
    w.app.follow_game(&game, true, false);
    assert!(noted(&w.app, &relay).is_empty());
}

#[test]
fn a_start_that_fails_counts_once() {
    let (w, relay) = world_with_a_mod();
    // Backing up the saves is the first thing that can fail.
    fs::write(w.app.data.join("backups"), "").unwrap();
    assert!(w.app.begin_session(true).is_err());
    assert_eq!(noted(&w.app, &relay), ["game_started steam with failed"]);
    fs::remove_file(w.app.data.join("backups")).unwrap();

    // The store cannot be opened, but then the game runs all the same.
    let game = w.app.begin_session(true).unwrap();
    w.app.note_start(&game, true, Outcome::Failed);
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&w.app);
        scope.spawn(|| w.app.follow_game(&game, true, false));
        w.run(&["steam"]);
        wait_for(&w.app, SessionPhase::Running);
        w.run(&[]);
    });
    assert_eq!(noted(&w.app, &relay), ["game_started steam with failed"]);
}

#[test]
fn a_mod_that_no_longer_fits_is_no_failed_start() {
    let mut w = world();
    let zip = w.archive("T.zip", &[("b.xml", "<Truck x=\"1\"/>")]);
    w.app.import_local(&zip, None, "").unwrap();
    let relay = watch(&mut w.app);
    let pak = w.dir.path().join("game/preload/paks/client/initial.pak");
    write_pak(&pak, &[("[media]\\classes\\trucks\\a.xml", b"<Truck/>")]);
    let error = w.app.begin_session(true).unwrap_err();
    assert!(error.contains("Switched off"), "{error}");
    assert!(noted(&w.app, &relay).is_empty());
}

#[test]
fn a_recovered_session_is_no_start() {
    let (w, _relay) = world_with_a_mod();
    w.app.begin_session(true).unwrap();
    w.set_running(&["steam"]);
    let mut again = w.restart();
    let relay = watch(&mut again);
    std::thread::scope(|scope| {
        let _end = EndOnPanic(&again);
        scope.spawn(|| again.finish_interrupted_session());
        wait_for(&again, SessionPhase::Running);
        w.run(&[]);
    });
    assert_eq!(again.session().phase, SessionPhase::Idle);
    assert!(noted(&again, &relay).is_empty());
}

#[test]
fn a_game_that_cannot_be_restored_counts_once_snowman_gives_up() {
    let (w, relay) = world_with_a_mod();
    let game = w.app.begin_session(true).unwrap();
    let pak = w.dir.path().join("game/preload/paks/client/initial.pak");
    let mut options = fs::OpenOptions::new();
    let held = options.read(true).share_mode(1).open(pak).unwrap();
    w.app.follow_game(&game, true, true);
    assert_eq!(noted(&w.app, &relay), ["problem_met restore_game"]);
    // The player presses Restore, which fails again.
    assert!(w.app.restore("").is_err());
    assert_eq!(noted(&w.app, &relay), ["problem_met restore_game"]);
    {
        let _files = lock(&w.app.files);
        w.app.undo_failed_start("It failed.".into());
    }
    assert_eq!(noted(&w.app, &relay), ["problem_met restore_game"]);
    drop(held);
    w.set_running(&["steam"]);
    assert!(w.app.restore("").is_err(), "a refusal");
    w.set_running(&[]);
    w.app.restore("").unwrap();
    assert!(noted(&w.app, &relay).is_empty());
}

#[test]
fn only_what_the_player_asked_for_is_a_problem() {
    go_offline();
    let mut w = world();
    let relay = watch(&mut w.app);
    w.app.refresh_old_catalog();
    {
        let _busy = w.app.start("catalog", "").unwrap();
        assert!(w.app.sync_catalog().is_err(), "it is being refreshed");
    }
    assert!(w.app.request_email_code("nobody").is_err());
    // Signing in needs a key, and there is none.
    assert!(w.app.request_email_code("someone@example.invalid").is_err());
    assert!(w.app.exchange_email_code("", "ABCDE").is_err());
    let wrong: Result<()> = Err(modio::WRONG_CODE.into());
    w.app.note_sign_in(wrong).unwrap_err();
    assert!(noted(&w.app, &relay).is_empty());
    let offline: Result<()> = Err("mod.io cannot be reached.".into());
    w.app.note_sign_in(offline).unwrap_err();
    assert_eq!(noted(&w.app, &relay), ["problem_met sign_in"]);
    // The list cannot be reached.
    assert!(w.app.sync_catalog().is_err());
    assert_eq!(noted(&w.app, &relay), ["problem_met catalogue"]);
    published(vec![("catalogue", b"broken".to_vec())]);
    assert!(w.app.sync_catalog().is_err());
    assert_eq!(noted(&w.app, &relay), ["problem_met catalogue"]);
    publish_two_mods(1000);
    w.app.sync_catalog().unwrap();
    assert!(noted(&w.app, &relay).is_empty());
}

#[test]
fn the_switch_works_during_a_session_and_tells_the_window() {
    let (mut w, _relay) = world_with_a_mod();
    let told: Arc<Mutex<Vec<AppState>>> = Arc::default();
    let events = Arc::clone(&told);
    w.app.emit = Box::new(move |event| {
        if let Event::State(state) = event {
            lock(&events).push(*state);
        }
    });
    w.app.begin_session(true).unwrap();
    {
        // As while mods are put in place.
        let _files = lock(&w.app.files);
        let state = w.app.set_usage_data(false).unwrap();
        assert!(!state.usage.unwrap().is_on);
    }
    assert!(w.app.set_usage_data(true).unwrap().usage.unwrap().is_on);

    lock(&told).clear();
    let held = hold_choice(&w.app.data, 1);
    assert!(w.app.set_usage_data(false).is_err());
    let last = lock(&told).pop().expect("the window is told all the same");
    assert!(!last.usage.unwrap().is_on);
    drop(held);
    w.app.restore("").unwrap();
}

#[test]
fn the_window_reads_the_usage_data_in_camel_case() {
    let (w, _relay) = world_with_a_mod();
    let state = serde_json::to_value(w.app.state()).unwrap();
    let expected = json!({
        "isOn": true, "isSending": true, "isNoticeDue": false, "id": "", "formerId": ""
    });
    assert_eq!(state["usage"], expected);
    let state = serde_json::to_value(world().app.state()).unwrap();
    assert_eq!(state["usage"], Value::Null);
    assert!(state.as_object().unwrap().contains_key("usage"));
}

#[test]
fn a_relay_that_never_answers_does_not_slow_a_session_down() {
    let mut w = world();
    w.app.import_local(&mod_archive(&w), None, "").unwrap();
    let relay = Relay::silent();
    w.app.telemetry = relay.telemetry(&w.app.data);
    w.app.note_opening(StartMode::Window);
    relay.next();
    // The first request is under way for as long as this takes.
    let game = w.app.begin_session(true).unwrap();
    w.app.note_start(&game, true, Outcome::Ok);
    w.app.restore("").unwrap();
    assert_eq!(w.app.session().phase, SessionPhase::Idle);
    w.app.telemetry.set_on(false).unwrap();
}
