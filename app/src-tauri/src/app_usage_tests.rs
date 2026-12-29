//! Which usage data `App` notes, and when. How it is sent is tested in `telemetry_tests.rs`.

use super::*;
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
    w.app.import_local(&mod_archive(&w), true).unwrap();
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
    w.app.import_local(&zip, true).unwrap();
    let broken = w.dir.path().join("Broken.zip");
    fs::write(&broken, "damaged").unwrap();
    assert!(w.app.import_local(&broken.to_string_lossy(), true).is_err());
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
    assert!(w.app.import_local(&zip, true).is_err());
    assert!(w.app.install_modio(5).is_err());
    w.app.restore("").unwrap();
    let game = w.dir.path().join("game");
    fs::rename(&game, w.dir.path().join("away")).unwrap();
    assert!(w.app.import_local(&zip, true).is_err());
    assert!(noted(&w.app, &relay).is_empty());
}

#[test]
fn a_download_counts_only_if_it_was_tried() {
    if modio::built_in_key().is_some() {
        // With one, SnowMan would ask mod.io about the pretend mod.
        return;
    }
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
fn a_wanted_file_that_is_gone_leaves_the_result_to_the_next_try() {
    let mut w = world();
    let relay = watch(&mut w.app);
    let gone = "This mod is no longer on mod.io.";
    assert!(modio::is_gone(gone));
    w.app.note_failed_download(gone, true);
    w.app.note_failed_download(CANNOT_TELL, false);
    assert!(noted(&w.app, &relay).is_empty());
    w.app.note_failed_download(gone, false);
    assert_eq!(noted(&w.app, &relay), ["mod_installed modio failed"]);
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
    w.app.import_local(&zip, true).unwrap();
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
    let mut w = world();
    let relay = watch(&mut w.app);
    w.app.refresh_old_catalog();
    {
        let _busy = w.app.start("catalog", "").unwrap();
        assert!(w.app.sync_catalog().is_err(), "it is being refreshed");
    }
    assert!(w.app.request_email_code("nobody").is_err());
    let wrong: Result<()> = Err(modio::WRONG_CODE.into());
    w.app.note_sign_in(wrong).unwrap_err();
    assert!(noted(&w.app, &relay).is_empty());
    let offline: Result<()> = Err("mod.io cannot be reached.".into());
    w.app.note_sign_in(offline).unwrap_err();
    assert_eq!(noted(&w.app, &relay), ["problem_met sign_in"]);
    // Without a key each of these fails before it goes online.
    if modio::built_in_key().is_none() {
        assert!(w.app.sync_catalog().is_err());
        assert!(w.app.request_email_code("someone@example.invalid").is_err());
        assert!(w.app.exchange_email_code("", "ABCDE").is_err());
        assert_eq!(
            noted(&w.app, &relay),
            [
                "problem_met catalogue",
                "problem_met sign_in",
                "problem_met sign_in"
            ]
        );
    }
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
    let expected = json!({ "isOn": true, "isNoticeDue": false, "id": "", "formerId": "" });
    assert_eq!(state["usage"], expected);
    let state = serde_json::to_value(world().app.state()).unwrap();
    assert_eq!(state["usage"], Value::Null);
    assert!(state.as_object().unwrap().contains_key("usage"));
}

#[test]
fn a_relay_that_never_answers_does_not_slow_a_session_down() {
    let mut w = world();
    w.app.import_local(&mod_archive(&w), true).unwrap();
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
