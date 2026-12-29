use super::super::tests::usage::{noted, watch};
use super::super::tests::{two_games, world, World, EPIC_PROFILE};
use super::*;
use crate::model::{SaveCopy, SaveDifficulty};
use crate::save_folder::tests::{map_file, save_text};
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const SLOT: &str = "CompleteSave1.cfg";
const MAP: &str = "1_sts_level_us_01_01.cfg";
const NEW_MAP: &str = "1_sts_level_us_02_01.cfg";

impl World {
    fn save_file(&self, name: &str) -> PathBuf {
        self.dir.path().join("saves").join(name)
    }

    /// What the game does when it saves slot 2.
    fn save(&self, money: i64) {
        fs::write(self.save_file(MAP), map_file(money.to_string().as_bytes())).unwrap();
        fs::write(self.save_file(SLOT), save_text(2, 5, money)).unwrap();
    }

    fn look_for(&self, time: Duration) {
        let started = Instant::now();
        while started.elapsed() < time {
            self.app.look_after_saves();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Goes on until something has happened. The computer that runs the tests can be busy.
    fn wait_for(&self, what: &str, has_happened: impl Fn() -> bool) {
        let started = Instant::now();
        loop {
            self.app.look_after_saves();
            if has_happened() {
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Until every slot has been looked at that has changed.
    fn settle(&self) {
        // Notes what has changed since the last look.
        self.app.look_after_saves();
        self.wait_for("slots are done", || {
            let work = lock(&self.app.saves.work);
            let mut slots = work.folders.values().flat_map(|f| f.slots.values());
            slots.all(|slot| slot.is_done)
        });
    }

    fn wait_for_phase(&self, phase: Option<GoingBackPhase>) {
        self.wait_for("the phase", || self.phase() == phase);
    }

    fn saves(&self) -> SaveList {
        self.app.list_saves(None)
    }

    /// The copy of slot 2 with this much money.
    fn copy_with(&self, money: i64) -> SaveCopy {
        let copies = self.saves().copies;
        let found = copies.into_iter().find(|c| c.money == money && c.slot == 2);
        found.unwrap_or_else(|| panic!("no copy with {money}"))
    }

    fn money(&self) -> i64 {
        let files = save_folder::read_slot(&self.dir.path().join("saves"), 2).unwrap();
        save_folder::read_info(2, &files).unwrap().unwrap().money
    }

    fn start_game(&self, folder: &str) {
        let program = self
            .dir
            .path()
            .join(folder)
            .join("Sources/Bin/SnowRunner.exe");
        assert!(program.is_file());
        lock(&self.pretend).running.push(Some(program));
    }

    fn quit_games(&self) {
        lock(&self.pretend).running.clear();
    }

    fn go_back_to(&self, money: i64) -> SavesStatus {
        self.app.go_back_to_save(&self.copy_with(money).id).unwrap()
    }

    fn notice(&self) -> SaveNotice {
        self.app.saves_status().notice.expect("a notice")
    }

    /// Leaves slot 2 half done on the way back to `target`, as when the PC stops.
    fn interrupt(&self, target: &str) {
        self.interrupt_at(target, save_manager::Step::Changed);
    }

    fn interrupt_at(&self, target: &str, last: save_manager::Step) {
        let mut work = lock(&self.app.saves.work);
        let request = Request {
            saves: &self.dir.path().join("saves"),
            target,
            made_at: 0,
            is_closed: &|| true,
        };
        let root = self.app.data.join("saves");
        let mut stop = |step| step != last;
        save_manager::go_back(&mut work.store, &root, &request, &mut stop).unwrap_err();
    }

    /// Keeps a file from being replaced, though everybody can read it.
    fn hold(&self, name: &str) -> File {
        let mut options = File::options();
        let options = options.read(true).share_mode(1);
        options.open(self.save_file(name)).unwrap()
    }

    fn set_copying(&self, copy_saves: bool) {
        let settings = Settings {
            copy_saves,
            ..self.app.settings()
        };
        self.app.update_settings(settings).unwrap();
    }

    /// Slot 2 went back to a save from before the map of [`NEW_MAP`].
    fn go_back_before_the_new_map(&self) -> PathBuf {
        self.save(100);
        self.settle();
        self.save(200);
        let new_map = self.save_file(NEW_MAP);
        fs::write(&new_map, map_file(b"new")).unwrap();
        self.settle();
        self.go_back_to(100);
        new_map
    }

    fn wait_until_the_game_is_closed(&self) {
        self.wait_for("the game is closed", || !self.app.is_playing());
    }

    fn phase(&self) -> Option<GoingBackPhase> {
        self.app.saves_status().going_back.map(|g| g.phase)
    }
}

/// How long until going back is certainly done after the game has closed.
fn after_the_cloud() -> Duration {
    CLOUD_PAUSE + QUIET * 4
}

#[test]
fn copies_every_save_that_the_game_makes() {
    let w = world();
    w.save(100);
    w.settle();
    w.start_game("game");
    for money in [200, 300] {
        w.save(money);
        w.settle();
    }
    w.settle();
    let list = w.saves();
    let money: Vec<i64> = list.copies.iter().map(|c| c.money).collect();
    assert_eq!(money, [300, 200, 100], "newest first, and each once");
    let reasons: Vec<SaveReason> = list.copies.iter().map(|c| c.reason).collect();
    use SaveReason::{Found, Saved};
    assert_eq!(reasons, [Saved, Saved, Found]);
    assert!(list.copies[0].is_in_folder && !list.copies[1].is_in_folder);
    assert!(list.is_running);
    assert_eq!((list.last_slot, list.slots.len()), (2, 1));
    assert_eq!(list.slots[0].difficulty, SaveDifficulty::Normal);
    assert_eq!(list.problem, "");
    assert!(list.last_copy_at > 0);
}

#[test]
fn a_save_that_is_still_being_written_is_not_copied() {
    let w = world();
    w.save(100);
    w.settle();
    // The map comes first, and the rest a moment later.
    fs::write(w.save_file(MAP), map_file(b"half")).unwrap();
    w.app.look_after_saves();
    fs::write(w.save_file(SLOT), &save_text(2, 5, 200)[..90]).unwrap();
    w.app.look_after_saves();
    assert_eq!(w.saves().copies.len(), 1);
    // Damaged for good: said once, and copied as soon as it is whole.
    w.settle();
    let list = w.saves();
    assert_eq!(list.copies.len(), 1);
    assert!(list.problem.contains("Slot 2"), "{}", list.problem);
    assert!(!list.copies[0].is_in_folder);
    // The player came for this one.
    assert!(list.last_slot == 2 && list.slots[0].is_in_use);
    w.save(200);
    w.settle();
    assert_eq!(w.saves().problem, "");
    assert_eq!(w.saves().copies.len(), 2);
    // New dates with the same contents are no new save.
    w.save(200);
    w.settle();
    assert_eq!(w.saves().copies.len(), 2);
}

#[test]
fn an_unused_slot_is_not_copied() {
    let w = world();
    let unused = r#"{"CompleteSave2":{"SslValue":{"saveId":0,"persistentProfileData":null}}}"#;
    fs::write(w.save_file("CompleteSave2.cfg"), unused).unwrap();
    w.settle();
    assert!(w.saves().copies.is_empty() && w.saves().slots.is_empty());
    assert_eq!(w.saves().problem, "");
    assert!(!w.app.has_save_work());
}

#[test]
fn says_that_saves_were_missed_while_snowman_was_closed() {
    let mut w = world();
    w.save(100);
    w.settle();
    w.save(900);
    w.app = w.restart();
    w.settle();
    let list = w.saves();
    assert!(list.copies[0].is_after_gap && !list.copies[1].is_after_gap);
    w.app = w.restart();
    w.settle();
    assert_eq!(w.saves().copies.len(), 2);
    assert!(w.saves().copies[0].is_in_folder);
}

#[test]
fn copies_nothing_when_that_is_switched_off() {
    let w = world();
    w.set_copying(false);
    w.save(100);
    w.settle();
    assert!(w.saves().copies.is_empty());
    assert_eq!(w.saves().slots.len(), 1, "the slot is there all the same");
    assert!(w.app.copy_last_save(&w.saves().folder_id, 2).is_err());
    w.set_copying(true);
    w.settle();
    assert_eq!(w.saves().copies.len(), 1);
}

#[test]
fn a_full_drive_stops_copying_and_says_so() {
    let w = world();
    lock(&w.pretend).free_space = Some(FREE_SPACE - 1);
    w.save(100);
    w.wait_for("a problem", || !w.saves().problem.is_empty());
    let list = w.saves();
    assert!(list.copies.is_empty());
    assert!(list.problem.contains("500 MB"), "{}", list.problem);
    lock(&w.pretend).free_space = Some(FREE_SPACE);
    w.settle();
    assert_eq!(w.saves().copies.len(), 1);
    assert_eq!(w.saves().problem, "");
}

#[test]
fn goes_back_at_once_while_the_game_is_closed() {
    let w = world();
    w.save(100);
    w.settle();
    w.save(200);
    fs::write(w.save_file(NEW_MAP), map_file(b"new")).unwrap();
    w.settle();
    let status = w.go_back_to(100);
    assert_eq!(status.going_back, None);
    let notice = status.notice.unwrap();
    assert!(!notice.is_error && notice.can_start, "{}", notice.message);
    assert_eq!(w.money(), 100);
    assert!(!w.save_file(NEW_MAP).exists());
    w.settle();
    let list = w.saves();
    assert_eq!(list.copies.len(), 2, "the slot had been copied already");
    assert!(list.copies[0].is_undone && list.copies[1].is_in_folder);
    // What follows comes from the older one.
    w.save(150);
    w.settle();
    let copy = w.copy_with(150);
    assert_eq!(copy.money_change, Some(50));
    assert!(w.copy_with(200).is_undone && !w.copy_with(100).is_undone);
    assert_eq!(w.app.dismiss_save_notice().notice, None);
}

#[test]
fn waits_until_the_game_has_closed_and_the_store_is_done() {
    let w = world();
    w.save(100);
    w.settle();
    w.start_game("game");
    w.save(200);
    w.settle();
    let status = w.go_back_to(100);
    let going = status.going_back.unwrap();
    assert_eq!(going.phase, GoingBackPhase::WaitingForGame);
    assert!(going.can_cancel && going.message.contains("Quit the Steam game"));
    assert_eq!(w.money(), 200);
    // The game saves once more while it quits.
    w.save(250);
    w.quit_games();
    w.wait_for_phase(Some(GoingBackPhase::WaitingForStore));
    assert_eq!(w.money(), 250);
    assert!(w.app.has_save_work());
    assert!(
        w.app.begin_session(false).is_err(),
        "not in the middle of it"
    );
    w.wait_for_phase(None);
    assert_eq!(w.money(), 100);
    assert!(w.copy_with(250).is_undone, "kept all the same");
    assert!(w.notice().can_start);
    w.wait_for("SnowMan is done", || !w.app.has_save_work());
    w.app.begin_session(false).unwrap();
    assert_eq!(w.app.saves_status().notice, None);
}

#[test]
fn a_change_of_mind_changes_nothing() {
    let w = world();
    w.save(100);
    w.settle();
    w.start_game("game");
    w.save(200);
    w.settle();
    w.go_back_to(100);
    assert!(w.app.delete_save_copy(&w.copy_with(100).id).is_err());
    assert_eq!(w.app.cancel_going_back().going_back, None);
    w.quit_games();
    w.look_for(after_the_cloud());
    assert_eq!(w.money(), 200);
    assert_eq!(w.app.saves_status().notice, None);
}

#[test]
fn a_game_that_is_started_again_too_early_keeps_its_save() {
    let w = world();
    w.save(100);
    w.settle();
    w.start_game("game");
    w.save(200);
    w.settle();
    w.go_back_to(100);
    w.quit_games();
    w.wait_for_phase(Some(GoingBackPhase::WaitingForStore));
    w.start_game("game");
    w.app.look_after_saves();
    assert_eq!(w.phase(), None);
    assert!(w.notice().is_error && w.notice().message.contains("started again"));
    w.quit_games();
    w.look_for(after_the_cloud());
    assert_eq!(w.money(), 200);
}

#[test]
fn going_back_waits_for_the_session_and_leaves_the_profile_alone() {
    let w = world();
    let zip = w.archive("T.zip", &[("[media]/classes/trucks/a.xml", "<A/>")]);
    w.app.import_local(&zip, true).unwrap();
    w.save(100);
    w.settle();
    let game = w.app.begin_session(true).unwrap();
    w.save(200);
    w.settle();
    w.go_back_to(100);
    // Starting: the game does not run yet, and its files hold the mods.
    w.look_for(QUIET * 3);
    assert_eq!(w.phase(), Some(GoingBackPhase::WaitingForGame));
    w.start_game("game");
    let profile = w.save_file("user_profile.cfg");
    fs::write(&profile, "{\"UserProfile\":{\"played\":1}}\0").unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| w.app.follow_game(&game, true, true));
        w.wait_for("the session runs", || {
            w.app.session().phase == SessionPhase::Running
        });
        w.quit_games();
    });
    assert_eq!(w.app.session().phase, SessionPhase::Idle);
    w.wait_for_phase(None);
    assert_eq!(w.money(), 100);
    let text = fs::read_to_string(&profile).unwrap();
    assert!(text.contains("\"played\":1"));
}

#[test]
fn copies_know_the_mods_that_they_were_played_with() {
    let mut w = world();
    let zip = w.archive(
        "Better Truck.zip",
        &[("[media]/classes/trucks/a.xml", "<A/>")],
    );
    let state = w.app.import_local(&zip, true).unwrap();
    let key = state.library[0].key.clone();
    w.save(100);
    w.settle();
    let game = w.app.begin_session(false).unwrap();
    w.start_game("game");
    w.save(200);
    w.settle();
    w.quit_games();
    w.app.follow_game(&game, false, true);
    w.look_for(QUIET * 3);

    w.app.begin_session(true).unwrap();
    w.start_game("game");
    // The profile changes, and SnowMan is started again: what counts is what was started.
    w.app.set_enabled(&key, false).unwrap();
    w.app = w.restart();
    w.settle();
    w.save(300);
    w.settle();
    let copy = w.copy_with(300);
    assert_eq!(copy.mod_change.clone().unwrap().added, ["Better Truck"]);
    assert_eq!(copy.mods_off_now, ["Better Truck"]);
    assert!(!w.copy_with(100).are_mods_known);
    assert!(w.copy_with(200).are_mods_known && w.copy_with(200).mods_off_now.is_empty());
    w.app.edit(|l| l.set_enabled(&key, true)).unwrap();
    assert_eq!(w.copy_with(200).mods_new_now, ["Better Truck"]);
    assert!(w.copy_with(300).mods_off_now.is_empty());

    // Later the game is started without SnowMan.
    w.quit_games();
    w.app.restore("").unwrap();
    w.look_for(QUIET * 3);
    let later = SystemTime::now() + Duration::from_secs(100);
    w.save(400);
    let file = File::options().write(true).open(w.save_file(SLOT)).unwrap();
    file.set_modified(later).unwrap();
    w.settle();
    assert!(!w.copy_with(400).are_mods_known);
}

#[test]
fn slots_are_copied_before_the_game_starts_but_a_problem_does_not_stop_it() {
    let w = world();
    w.save(100);
    fs::write(w.save_file("CompleteSave.cfg"), "damaged").unwrap();
    w.app.begin_session(false).unwrap();
    assert_eq!(w.saves().copies.len(), 1);
    let message = w.app.session().message;
    assert!(message.contains("Slot 1 is not copied"), "{message}");
}

#[test]
fn removes_what_steam_brings_back_when_the_game_starts() {
    let w = world();
    let new_map = w.go_back_before_the_new_map();
    w.settle();
    // Steam downloads it, and the game's process appears.
    fs::write(&new_map, map_file(b"new")).unwrap();
    w.look_for(QUIET * 3);
    assert!(new_map.exists(), "not while the game is closed");
    assert_eq!(w.saves().copies.len(), 2, "it is no new save");
    w.start_game("game");
    w.app.look_after_saves();
    assert!(!new_map.exists());
    // Once the game reads its saves it is too late.
    w.look_for(BEFORE_READING);
    fs::write(&new_map, map_file(b"new")).unwrap();
    w.settle();
    assert!(new_map.exists());
}

#[test]
fn what_steam_brought_back_before_snowman_ran_stays() {
    let mut w = world();
    let new_map = w.go_back_before_the_new_map();
    fs::write(&new_map, map_file(b"new")).unwrap();
    w.start_game("game");
    lock(&w.pretend).age = Some(BEFORE_READING);
    w.app = w.restart();
    w.settle();
    assert!(new_map.exists());
    assert_eq!(w.saves().copies.len(), 3, "it belongs to the save now");
}

#[test]
fn an_interrupted_change_is_finished_before_anything_else() {
    let mut w = world();
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    let target = w.copy_with(100).id;
    w.interrupt(&target);
    // The game was started before SnowMan.
    w.start_game("game");
    w.app = w.restart();
    w.look_for(QUIET * 3);
    assert_eq!(w.phase(), Some(GoingBackPhase::Recovering));
    assert!(w.app.go_back_to_save(&target).is_err());
    assert_eq!(w.saves().copies.len(), 2, "half a save is not copied");
    w.quit_games();
    w.wait_for_phase(None);
    assert!(w.notice().is_error && w.notice().message.contains("as it was before"));
    assert_eq!(w.money(), 200);

    // Starting the game does it as well.
    w.interrupt(&target);
    let held = w.hold(MAP);
    let error = w.app.begin_session(false).unwrap_err();
    assert!(error.contains("interrupted"), "{error}");
    drop(held);
    w.app.begin_session(false).unwrap();
    assert_eq!(w.money(), 200);
}

#[test]
fn a_locked_slot_is_reported_and_nothing_changes() {
    let w = world();
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    let held = w.hold(SLOT);
    let notice = w.go_back_to(100).notice.unwrap();
    assert!(notice.is_error && !notice.can_start);
    assert!(notice.message.contains(SLOT), "{}", notice.message);
    drop(held);
    assert_eq!(w.money(), 200);
}

#[test]
fn copies_the_last_save_on_demand() {
    let w = world();
    assert!(w.app.copy_last_save("steam-1", 2).is_err());
    w.save(100);
    let folder = w.saves().folder_id;
    // Without waiting for the next look.
    let id = w.app.copy_last_save(&folder, 2).unwrap();
    let copy = w.copy_with(100);
    assert_eq!((&copy.id, &*copy.name), (&id, ""));
    assert_eq!(w.app.copy_last_save(&folder, 2).unwrap(), id, "stored once");
    w.app.name_save_copy(&id, "Before the bridge").unwrap();
    assert_eq!(w.copy_with(100).name, "Before the bridge");
    assert!(w.app.copy_last_save(&folder, 3).is_err());
    w.app.name_save_copy(&id, "").unwrap();
    assert_eq!(w.copy_with(100).name, "");
    w.app.delete_save_copy(&id).unwrap();
    assert!(w.saves().copies.is_empty());
}

#[test]
fn a_copy_on_demand_waits_until_the_game_has_finished_its_save() {
    let w = world();
    w.save(100);
    w.settle();
    let folder = w.saves().folder_id;
    fs::write(w.save_file(MAP), map_file(b"half")).unwrap();
    let written = Instant::now();
    w.app.copy_last_save(&folder, 2).unwrap();
    assert!(written.elapsed() >= QUIET, "the rest could still have come");
}

#[test]
fn snowman_stays_until_the_last_save_is_copied() {
    let w = world();
    w.settle();
    assert!(!w.app.has_save_work());
    w.start_game("game");
    w.app.look_after_saves();
    assert!(w.app.has_save_work() && w.app.is_playing());
    w.save(300);
    w.quit_games();
    w.app.look_after_saves();
    assert!(w.app.has_save_work());
    w.wait_for("SnowMan is done", || !w.app.has_save_work());
    assert!(!w.app.is_playing());
    assert_eq!(w.copy_with(300).reason, SaveReason::Saved);
}

#[test]
fn each_store_has_its_own_saves() {
    let w = two_games();
    let epic_slot = w
        .dir
        .path()
        .join(EPIC_PROFILE)
        .with_file_name("CompleteSave1.dat");
    w.save(100);
    fs::write(&epic_slot, save_text(2, 5, 1100)).unwrap();
    w.settle();
    w.save(200);
    fs::write(&epic_slot, save_text(2, 5, 1200)).unwrap();
    w.settle();
    let steam = w.saves();
    let names: Vec<&str> = steam.folders.iter().map(|f| &*f.name).collect();
    assert_eq!(names, ["Steam", "Epic"]);
    let epic = w.app.list_saves(Some("epic-abc123"));
    let money = |list: &SaveList| list.copies.iter().map(|c| c.money).collect::<Vec<_>>();
    assert_eq!(money(&steam), [200, 100]);
    assert_eq!(money(&epic), [1200, 1100]);

    // Epic's game is closed, although Steam's runs.
    w.start_game("game");
    w.settle();
    assert!(w.saves().is_running && !w.app.list_saves(Some("epic-abc123")).is_running);
    let status = w.app.go_back_to_save(&epic.copies[1].id).unwrap();
    let notice = status.notice.unwrap();
    assert!(!notice.is_error, "{}", notice.message);
    assert!(!notice.can_start, "another game is active");
    assert_eq!(fs::read(&epic_slot).unwrap(), save_text(2, 5, 1100));
    assert_eq!(w.money(), 200);

    // A game that Windows says nothing about can be either.
    w.quit_games();
    lock(&w.pretend).running.push(None);
    let status = w.app.go_back_to_save(&epic.copies[0].id).unwrap();
    assert_eq!(
        status.going_back.unwrap().phase,
        GoingBackPhase::WaitingForGame
    );
}

#[test]
fn what_steam_brought_back_is_removed_though_the_game_was_faster_than_snowman() {
    let mut w = world();
    let new_map = w.go_back_before_the_new_map();
    // Steam's launch option starts both at the same moment.
    fs::write(&new_map, map_file(b"new")).unwrap();
    w.start_game("game");
    lock(&w.pretend).age = Some(Duration::ZERO);
    w.app = w.restart();
    w.app.look_after_saves();
    assert!(!new_map.exists());
    assert!(w.saves().is_running);
}

#[test]
fn a_map_file_that_the_game_writes_again_belongs_to_the_save() {
    let mut w = world();
    let new_map = w.go_back_before_the_new_map();
    // Steam has brought nothing back, and the game has read its saves.
    w.start_game("game");
    lock(&w.pretend).age = Some(BEFORE_READING);
    w.app = w.restart();
    w.settle();
    w.save(300);
    fs::write(&new_map, map_file(b"new")).unwrap();
    w.settle();
    w.quit_games();
    w.wait_until_the_game_is_closed();
    w.start_game("game");
    w.wait_for("the game runs", || w.app.is_playing());
    assert!(new_map.exists());
}

#[test]
fn a_cut_off_map_file_is_not_copied() {
    let w = world();
    w.save(100);
    w.settle();
    w.save(200);
    let whole = map_file(b"200");
    fs::write(w.save_file(MAP), &whole[..whole.len() - 12]).unwrap();
    w.settle();
    let list = w.saves();
    assert_eq!(list.copies.len(), 1);
    assert!(list.problem.contains("Slot 2"), "{}", list.problem);
    w.save(200);
    w.settle();
    assert_eq!(w.saves().copies.len(), 2);
    assert_eq!(w.saves().problem, "");
}

#[test]
fn a_game_whose_save_folder_changes_does_not_keep_snowman_open() {
    let w = world();
    w.save(100);
    w.settle();
    w.start_game("game");
    w.app.look_after_saves();
    assert!(w.app.is_playing());
    let other = w.dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("user_profile.cfg"), "{}").unwrap();
    let settings = Settings {
        profile_config_path: other.join("user_profile.cfg").to_string_lossy().into(),
        ..w.app.settings()
    };
    w.app.update_settings(settings).unwrap();
    w.app.look_after_saves();
    assert!(w.app.is_playing(), "it still runs");
    w.quit_games();
    w.wait_for("SnowMan is done", || !w.app.has_save_work());
    assert!(!w.app.is_playing());
}

#[test]
fn saves_from_when_copying_was_off_have_their_own_time() {
    let w = world();
    w.save(100);
    w.settle();
    w.set_copying(false);
    // More than any time zone makes a difference.
    let time = (chrono::Utc::now().timestamp() - 2 * 86400) * 1000;
    let time = format!("\"saveTime\":{{\"timestamp\":\"0x{time:x}\"}},\"saveId\"");
    let text = String::from_utf8(save_text(2, 5, 200)).unwrap();
    fs::write(w.save_file(SLOT), text.replace("\"saveId\"", &time)).unwrap();
    w.settle();
    let files = save_folder::read_slot(&w.dir.path().join("saves"), 2).unwrap();
    let info = save_folder::read_info(2, &files).unwrap().unwrap();
    w.set_copying(true);
    w.settle();
    let copy = w.copy_with(200);
    assert_eq!(Some(copy.made_at), info.saved_at);
    assert!(copy.is_after_gap);
}

#[test]
fn the_last_copy_is_the_newest_save_of_all_slots() {
    let w = world();
    w.save(100);
    let text = String::from_utf8(save_text(3, 6, 1)).unwrap();
    // From 2022.
    let old = "\"saveTime\":{\"timestamp\":\"0x18000000000\"},\"saveId\"";
    let old = text.replace("\"saveId\"", old);
    fs::write(w.save_file("CompleteSave2.cfg"), old).unwrap();
    w.settle();
    let list = w.saves();
    assert_eq!(list.copies.len(), 2);
    assert_eq!(list.last_copy_at, w.copy_with(100).made_at);
}

#[test]
fn how_going_back_ended_is_still_told_after_a_restart() {
    let mut w = world();
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    let held = w.hold(SLOT);
    let notice = w.go_back_to(100).notice.unwrap();
    drop(held);
    w.app = w.restart();
    assert_eq!(w.notice(), notice);
    w.app.dismiss_save_notice();
    w.app = w.restart();
    assert_eq!(w.app.saves_status().notice, None);
}

#[test]
fn a_start_outside_snowman_ends_the_good_news() {
    let mut w = world();
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    w.go_back_to(100);
    assert!(!w.notice().is_error);
    w.start_game("game");
    w.app.look_after_saves();
    assert_eq!(w.app.saves_status().notice, None);

    // The same if the game was there before SnowMan.
    w.quit_games();
    w.wait_until_the_game_is_closed();
    w.go_back_to(200);
    w.wait_for_phase(None);
    assert!(!w.notice().is_error);
    w.start_game("game");
    w.app = w.restart();
    w.app.look_after_saves();
    assert_eq!(w.app.saves_status().notice, None);

    // Bad news stays.
    w.quit_games();
    w.wait_until_the_game_is_closed();
    let held = w.hold(SLOT);
    w.go_back_to(100);
    w.wait_for_phase(None);
    drop(held);
    w.start_game("game");
    w.app.look_after_saves();
    assert!(w.notice().is_error);
}

#[test]
fn the_good_news_offers_to_start_the_game_only_while_it_is_active() {
    let mut w = two_games();
    let told: std::sync::Arc<Mutex<Vec<SavesStatus>>> = std::sync::Arc::default();
    let events = std::sync::Arc::clone(&told);
    w.app.emit = Box::new(move |event| {
        if let Event::Saves(status) = event {
            lock(&events).push(status);
        }
    });
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    w.go_back_to(100);
    let can_start = || {
        let told = lock(&told).last().and_then(|status| status.notice.clone());
        let can_start = w.notice().can_start;
        assert_eq!(told.unwrap().can_start, can_start, "every page knows");
        can_start
    };
    assert!(can_start());
    w.switch_to(StoreId::Epic);
    assert!(!can_start());
    w.switch_to(StoreId::Steam);
    assert!(can_start());
}

#[test]
fn a_change_that_cannot_be_finished_can_be_given_up_and_blocks_only_its_own_game() {
    let w = two_games();
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    let target = w.copy_with(100).id;
    assert!(w.app.give_up_going_back().is_err(), "nothing to give up");
    w.interrupt(&target);
    let held = w.hold(MAP);
    w.app.look_after_saves();
    assert_eq!(w.phase(), Some(GoingBackPhase::Recovering));
    assert!(w.app.has_save_work(), "it may still work");
    w.wait_for("SnowMan may close", || !w.app.has_save_work());

    assert!(w.app.begin_session(false).is_err());
    w.switch_to(StoreId::Epic);
    w.app.begin_session(false).unwrap();
    w.app.restore("").unwrap();
    w.switch_to(StoreId::Steam);

    w.start_game("game");
    assert!(w.app.give_up_going_back().is_err(), "the game runs");
    w.quit_games();
    w.app.give_up_going_back().unwrap();
    assert_eq!(w.phase(), None);
    let notice = w.notice();
    assert!(notice.is_error && !notice.can_start);
    assert!(notice.message.contains("Slot 2"), "{}", notice.message);
    let copies = w.saves().copies;
    assert!(copies.iter().any(|c| c.reason == SaveReason::Mixed));
    drop(held);
    w.go_back_to(100);
    w.wait_for_phase(None);
    assert_eq!(w.money(), 100);
}

#[test]
fn a_damaged_record_of_going_back_is_set_aside() {
    let w = world();
    w.save(100);
    w.settle();
    let record = w.app.data.join("saves/going-back.json");
    fs::write(&record, "{\"folder\":").unwrap();
    w.save(200);
    w.settle();
    assert_eq!(w.saves().copies.len(), 2, "copying goes on");
    assert_eq!(w.phase(), None);
    assert!(w.notice().is_error && w.notice().message.contains("two saves"));
    assert!(record.with_file_name("going-back.damaged.json").exists());

    // Also if the start of the game finds it first.
    w.app.dismiss_save_notice();
    fs::write(&record, "").unwrap();
    w.app.begin_session(false).unwrap();
    assert!(w.notice().is_error);
}

#[test]
fn what_steam_brings_back_is_still_removed_after_the_save_was_played_on() {
    let w = world();
    let new_map = w.go_back_before_the_new_map();
    w.start_game("game");
    w.look_for(BEFORE_READING * 2);
    w.save(110);
    w.settle();
    w.quit_games();
    w.wait_until_the_game_is_closed();
    fs::write(&new_map, map_file(b"new")).unwrap();
    w.start_game("game");
    w.app.look_after_saves();
    assert!(!new_map.exists(), "this save has never had it");
}

#[test]
fn a_save_folder_that_is_gone_for_a_moment_does_not_end_the_game() {
    let w = world();
    w.save(100);
    w.settle();
    w.start_game("game");
    w.app.look_after_saves();
    let (saves, away) = (w.dir.path().join("saves"), w.dir.path().join("away"));
    fs::rename(&saves, &away).unwrap();
    w.app.look_after_saves();
    assert!(w.app.is_playing() && w.app.has_save_work());
    fs::rename(&away, &saves).unwrap();
    w.save(200);
    w.settle();
    let copy = w.copy_with(200);
    assert!(copy.reason == SaveReason::Saved && !copy.is_after_gap);

    // That the game closes is noticed all the same.
    fs::rename(&saves, &away).unwrap();
    w.quit_games();
    w.wait_until_the_game_is_closed();
}

#[test]
fn the_good_news_ends_once_the_slot_holds_something_else() {
    let mut w = world();
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    w.go_back_to(100);
    w.app = w.restart();
    w.settle();
    assert!(!w.notice().is_error, "still true");

    // Played while SnowMan was closed.
    w.save(300);
    w.app = w.restart();
    w.settle();
    assert_eq!(w.app.saves_status().notice, None);
    w.app = w.restart();
    assert_eq!(w.app.saves_status().notice, None);

    // The same without copies, but not for another slot.
    w.go_back_to(100);
    w.set_copying(false);
    let other = w.save_file("CompleteSave2.cfg");
    fs::write(other, save_text(3, 6, 1)).unwrap();
    w.settle();
    assert!(!w.notice().is_error);
    w.save(400);
    w.settle();
    assert_eq!(w.app.saves_status().notice, None);
}

#[test]
fn a_save_folder_that_is_gone_for_a_moment_does_not_end_the_wish() {
    let w = world();
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    w.start_game("game");
    w.app.look_after_saves();
    w.app.go_back_to_save(&w.copy_with(100).id).unwrap();
    let (saves, away) = (w.dir.path().join("saves"), w.dir.path().join("away"));
    fs::rename(&saves, &away).unwrap();
    w.app.look_after_saves();
    assert_eq!(w.phase(), Some(GoingBackPhase::WaitingForGame));
    fs::rename(&away, &saves).unwrap();
    w.quit_games();
    w.wait_for_phase(None);
    assert_eq!(w.money(), 100);
}

#[test]
fn going_back_is_noted_once_it_has_ended_for_good() {
    let mut w = world();
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    let target = w.copy_with(100).id;
    let relay = watch(&mut w.app);
    w.go_back_to(100);
    assert_eq!(noted(&w.app, &relay), ["save_restored ok"]);
    w.go_back_to(200);
    assert_eq!(noted(&w.app, &relay), ["save_restored ok"]);
    let held = w.hold(SLOT);
    w.go_back_to(100);
    drop(held);
    assert_eq!(noted(&w.app, &relay), ["save_restored failed"]);

    // A wish that the player takes back.
    w.start_game("game");
    w.settle();
    w.go_back_to(100);
    w.app.cancel_going_back();
    w.quit_games();
    w.look_for(after_the_cloud());
    assert!(noted(&w.app, &relay).is_empty());

    // Interrupted, and finished by the next SnowMan: once too early to be done, once almost done.
    use save_manager::Step::{Changed, Filled};
    for (last, expected) in [
        (Changed, "save_restored failed"),
        (Filled, "save_restored ok"),
    ] {
        w.interrupt_at(&target, last);
        w.start_game("game");
        w.app = w.restart();
        let relay = watch(&mut w.app);
        w.look_for(QUIET * 3);
        assert_eq!(w.phase(), Some(GoingBackPhase::Recovering));
        assert!(noted(&w.app, &relay).is_empty(), "it is not over yet");
        w.quit_games();
        w.wait_for_phase(None);
        w.look_for(QUIET);
        assert_eq!(noted(&w.app, &relay), [expected]);
    }
}

#[test]
fn a_change_that_is_given_up_or_forgotten_is_a_failure() {
    let mut w = world();
    w.save(100);
    w.settle();
    w.save(200);
    w.settle();
    let target = w.copy_with(100).id;
    let relay = watch(&mut w.app);
    w.interrupt(&target);
    let held = w.hold(MAP);
    w.look_for(QUIET * 2);
    assert_eq!(w.phase(), Some(GoingBackPhase::Recovering));
    assert!(noted(&w.app, &relay).is_empty(), "SnowMan tries again");
    w.app.give_up_going_back().unwrap();
    drop(held);
    assert_eq!(noted(&w.app, &relay), ["save_restored failed"]);

    fs::write(w.app.data.join("saves/going-back.json"), "{").unwrap();
    w.look_for(QUIET);
    assert_eq!(noted(&w.app, &relay), ["save_restored failed"]);
}

#[test]
fn a_game_that_starts_in_the_middle_of_going_back_is_no_failure() {
    let mut was_told = false;
    for asked in 1..12 {
        let mut w = world();
        w.save(100);
        w.settle();
        w.save(200);
        w.settle();
        let copy = w.copy_with(100).id;
        let relay = watch(&mut w.app);
        // Starts at a later moment each time.
        let program = w.dir.path().join("game/Sources/Bin/SnowRunner.exe");
        let left = Mutex::new(asked);
        w.app.computer.running = Box::new(move || {
            let mut left = lock(&left);
            *left -= i32::from(*left > 0);
            let is_running = *left == 0;
            is_running
                .then(|| Some(program.clone()))
                .into_iter()
                .collect()
        });
        w.app.go_back_to_save(&copy).unwrap();
        let notice = w.app.saves_status().notice;
        if notice.is_some_and(|n| n.message.contains("started again")) {
            was_told = true;
            assert_eq!(w.money(), 200);
            assert!(noted(&w.app, &relay).is_empty());
        }
    }
    assert!(was_told);
}

#[test]
fn going_back_that_fails_counts_although_the_game_runs_by_then() {
    // Whether the game also writes to the slot.
    for (writes, told) in [(true, "parts of two saves"), (false, "as it was before")] {
        // Holds the slot's file at a later moment each time: the right one is after it was found to be
        // free, and before it is replaced. More than one round, as the computer can be busy.
        let was_told = (1..12).cycle().take(36).any(|asked| {
            let mut w = world();
            w.save(100);
            w.settle();
            w.save(200);
            w.settle();
            let copy = w.copy_with(100).id;
            let relay = watch(&mut w.app);
            let held: Arc<Mutex<Option<File>>> = Arc::default();
            let (hold, slot) = (Arc::clone(&held), w.save_file(SLOT));
            let (pretend, left) = (Arc::clone(&w.pretend), Mutex::new(asked));
            w.app.computer.running = Box::new(move || {
                let mut left = lock(&left);
                *left -= 1;
                if *left == 0 {
                    let mut options = File::options();
                    let options = options.read(true).share_mode(1);
                    *lock(&hold) = Some(options.open(&slot).unwrap());
                }
                lock(&pretend).running.clone()
            });
            let is_over = AtomicBool::new(false);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    // The map file is replaced first.
                    let is_new = || fs::read(w.save_file(MAP)).is_ok_and(|f| f == map_file(b"100"));
                    while !is_new() && !is_over.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    w.start_game("game");
                    if writes {
                        let _ = fs::write(w.save_file(MAP), map_file(b"300"));
                    }
                });
                w.app.go_back_to_save(&copy).unwrap();
                is_over.store(true, Ordering::Relaxed);
            });
            let notice = w.app.saves_status().notice;
            let was_told = notice.is_some_and(|n| n.message.contains(told));
            if was_told {
                assert_eq!(noted(&w.app, &relay), ["save_restored failed"], "{told}");
            }
            was_told
        });
        assert!(was_told, "never: {told}");
    }
}
