use super::*;
use crate::save_folder::tests::{map_file, save_text};
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;

const FOLDER: &str = "steam-1";

/// A save folder with two slots, and the store beside it.
struct Saves {
    dir: tempfile::TempDir,
    store: SaveStore,
}

fn saves() -> Saves {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("remote")).unwrap();
    let s = Saves {
        store: SaveStore::open(&dir.path().join("saves")),
        dir,
    };
    s.write("CompleteSave.cfg", &save_text(1, 0, 100));
    s.write("sts_level_us_01_01.cfg", &map_file(b"other slot"));
    s.write("CompleteSave1.cfg", &save_text(2, 5, 200));
    s.write("1_sts_level_us_01_01.cfg", &map_file(b"early"));
    s.write("1_fog_level_us_01_01.cfg", &map_file(b"fog"));
    s.write("user_profile.cfg", b"profile");
    s.write("CompleteSave3 - Copy.cfg", b"by hand");
    s
}

impl Saves {
    fn folder(&self) -> PathBuf {
        self.dir.path().join("remote")
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("saves")
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.folder().join(name), bytes).unwrap();
    }

    fn slot(&self) -> Files {
        read_slot(&self.folder(), 2).unwrap()
    }

    /// Everything except the slot.
    fn rest(&self) -> Files {
        let read = |path: PathBuf| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(path).unwrap())
        };
        let files = crate::archive::walk(&self.folder()).unwrap();
        let files = files.into_iter().map(read);
        files
            .filter(|(name, _)| save_folder::slot_of(name) != Some(2))
            .collect()
    }

    fn copy(&mut self) -> String {
        let files = self.slot();
        let draft = Draft {
            folder: FOLDER.into(),
            slot: 2,
            made_at: 1000,
            reason: SaveReason::Saved,
            info: save_folder::read_info(2, &files).unwrap(),
            is_after_gap: false,
            mods: None,
        };
        self.store.add(draft, &files).unwrap()
    }

    /// What the game does after the copy: changes, a new map, and one that it removes.
    fn play_on(&self) {
        self.write("CompleteSave1.cfg", &save_text(2, 5, 900));
        self.write("1_sts_level_us_01_01.cfg", &map_file(b"later"));
        self.write("1_sts_level_us_02_01.cfg", &map_file(b"new map"));
        std::fs::remove_file(self.folder().join("1_fog_level_us_01_01.cfg")).unwrap();
    }

    fn go_back(&mut self, id: &str) -> std::result::Result<(), Failure> {
        self.go_back_with(id, &mut |_| true)
    }

    fn go_back_with(&mut self, id: &str, probe: Probe) -> std::result::Result<(), Failure> {
        let (folder, root) = (self.folder(), self.root());
        let request = Request {
            saves: &folder,
            target: id,
            made_at: 2000,
            is_closed: &|| true,
        };
        go_back(&mut self.store, &root, &request, probe)
    }

    /// SnowMan started again.
    fn restart(&mut self) {
        self.store = SaveStore::open(&self.root());
    }

    fn is_tidy(&self) -> bool {
        !has_journal(&self.root()) && !stage_of(&self.folder()).exists()
    }
}

#[test]
fn goes_back_to_a_copy_and_leaves_everything_else_alone() {
    let mut s = saves();
    let good = s.slot();
    let id = s.copy();
    s.play_on();
    let rest = s.rest();
    s.go_back(&id).unwrap();
    assert_eq!(s.slot(), good);
    assert_eq!(s.rest(), rest);
    assert!(s.is_tidy());
    assert_eq!(s.store.now(FOLDER, 2), Some(&*id));
}

#[test]
fn going_back_can_be_undone_to_the_byte() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    // The very save that made the player go back.
    s.write("CompleteSave1.cfg", b"{\"CompleteSave1\": dam");
    let broken = s.slot();
    s.go_back(&id).unwrap();
    let copies: Vec<_> = s.store.copies().cloned().collect();
    let undo = copies.last().unwrap();
    assert_eq!(undo.reason, SaveReason::BeforeGoingBack);
    assert_eq!(undo.previous.as_ref(), Some(&id));
    assert!(undo.info.is_none());
    s.go_back(&undo.id).unwrap();
    assert_eq!(s.slot(), broken);
}

#[test]
fn goes_back_from_an_empty_slot() {
    let mut s = saves();
    let good = s.slot();
    let id = s.copy();
    for name in good.keys() {
        std::fs::remove_file(s.folder().join(name)).unwrap();
    }
    s.go_back(&id).unwrap();
    assert_eq!(s.slot(), good);
    let undo = s.store.copies().last().unwrap().id.clone();
    s.go_back(&undo).unwrap();
    assert!(s.slot().is_empty());
}

#[test]
fn does_not_copy_a_slot_twice_that_is_stored_already() {
    let mut s = saves();
    let one = s.copy();
    s.play_on();
    let two = s.copy();
    s.go_back(&one).unwrap();
    s.go_back(&two).unwrap();
    assert_eq!(s.store.copies().count(), 2);
}

#[test]
fn a_damaged_copy_changes_nothing() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let later = s.slot();
    let stored = crate::archive::walk(&s.root().join("files")).unwrap();
    std::fs::write(&stored[1], "damaged").unwrap();
    assert!(matches!(s.go_back(&id), Err(Failure::Unchanged(_))));
    assert_eq!(s.slot(), later);
    assert!(s.is_tidy());
}

#[test]
fn a_locked_file_changes_nothing() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let later = s.slot();
    let path = s.folder().join("1_sts_level_us_02_01.cfg");
    // As a virus scanner does it: others may read, but not replace the file.
    let held = File::options()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    assert!(matches!(s.go_back(&id), Err(Failure::Unchanged(_))));
    drop(held);
    assert_eq!(s.slot(), later);
    assert!(s.is_tidy());
}

#[test]
fn a_file_that_is_locked_halfway_puts_everything_back() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let later = s.slot();
    let path = s.folder().join("1_sts_level_us_02_01.cfg");
    let mut held = None;
    let mut lock = |step| {
        if step == Step::Begun {
            let file = File::options().read(true).share_mode(1).open(&path);
            held = Some(file.unwrap());
        }
        true
    };
    // The locked file is only removed, so the others can be put back.
    let failure = s.go_back_with(&id, &mut lock).unwrap_err();
    assert!(matches!(failure, Failure::Unchanged(_)), "{failure:?}");
    drop(held);
    assert_eq!(s.slot(), later);
    assert!(s.is_tidy());
}

#[test]
fn keeps_trying_when_it_cannot_put_everything_back_either() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let later = s.slot();
    let folder = s.folder();
    let mut held = Vec::new();
    let mut lock = |step| {
        if step == Step::Changed && held.is_empty() {
            // The fog is new already, and the save itself is still old.
            for name in ["1_fog_level_us_01_01.cfg", "CompleteSave1.cfg"] {
                let path = folder.join(name);
                let file = File::options().read(true).share_mode(1).open(path);
                held.push(file.unwrap());
            }
        }
        true
    };
    let failure = s.go_back_with(&id, &mut lock).unwrap_err();
    assert!(matches!(failure, Failure::Unfinished(_)), "{failure:?}");
    assert!(has_journal(&s.root()));
    drop(held);
    s.restart();
    let root = s.root();
    recover(&mut s.store, &root).unwrap();
    assert_eq!(s.slot(), later);
    assert!(s.is_tidy());
}

#[test]
fn a_stop_at_any_moment_leaves_the_slot_old_or_new() {
    let mut stops = 0;
    for stop_at in 0.. {
        let mut s = saves();
        let good = s.slot();
        let id = s.copy();
        s.play_on();
        let later = s.slot();
        let rest = s.rest();
        let mut count = 0;
        let mut last = None;
        let result = s.go_back_with(&id, &mut |step| {
            last = Some(step);
            count += 1;
            count <= stop_at
        });
        if result.is_ok() {
            break;
        }
        stops += 1;
        s.restart();
        let root = s.root();
        let recovered = recover(&mut s.store, &root).unwrap();
        let slot = s.slot();
        match recovered {
            Some(Recovered::New) => assert_eq!(slot, good, "stopped after {last:?}"),
            _ => assert_eq!(slot, later, "stopped after {last:?}"),
        }
        assert_eq!(s.rest(), rest);
        assert!(!has_journal(&s.root()));
        // Nothing is in the way of trying it again.
        s.go_back(&id).unwrap();
        assert_eq!(s.slot(), good);
        assert!(s.is_tidy());
    }
    assert!(stops >= 9, "{stops}");
}

#[test]
fn a_save_during_the_preparation_is_not_lost() {
    let mut s = saves();
    let good = s.slot();
    let id = s.copy();
    s.play_on();
    let path = s.folder().join("CompleteSave1.cfg");
    let mut is_first = true;
    let mut save = |step| {
        if step == Step::Staged && std::mem::take(&mut is_first) {
            std::fs::write(&path, save_text(2, 5, 7777)).unwrap();
        }
        true
    };
    s.go_back_with(&id, &mut save).unwrap();
    assert_eq!(s.slot(), good);
    let money = |c: &crate::save_store::StoredCopy| c.info.as_ref().unwrap().money;
    let newest = s.store.copies().last().unwrap();
    assert_eq!(money(newest), 7777);
}

#[test]
fn a_save_that_never_rests_changes_nothing() {
    let mut s = saves();
    let id = s.copy();
    let path = s.folder().join("CompleteSave1.cfg");
    let mut money = 1000;
    let mut save = |step| {
        if step == Step::Staged {
            money += 1;
            std::fs::write(&path, save_text(2, 5, money)).unwrap();
        }
        true
    };
    let failure = s.go_back_with(&id, &mut save).unwrap_err();
    assert!(matches!(failure, Failure::Unchanged(_)));
    assert_eq!(money, 1003);
    assert_eq!(s.slot()["CompleteSave1.cfg"], save_text(2, 5, 1003));
    assert!(s.is_tidy());
}

#[test]
fn what_the_game_writes_during_the_change_wins() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let path = s.folder().join("1_sts_level_us_01_01.cfg");
    let mut save = |step| {
        if step == Step::Filled {
            std::fs::write(&path, map_file(b"written by the game")).unwrap();
        }
        true
    };
    let failure = s.go_back_with(&id, &mut save).unwrap_err();
    assert!(matches!(failure, Failure::Mixed(_)), "{failure:?}");
    let slot = s.slot();
    assert_eq!(
        slot["1_sts_level_us_01_01.cfg"],
        map_file(b"written by the game")
    );
    let newest = s.store.copies().last().unwrap().clone();
    assert_eq!(newest.reason, SaveReason::Mixed);
    assert_eq!(s.store.read(&newest.id).unwrap(), slot);
    assert!(s.is_tidy());
}

#[test]
fn nothing_is_changed_when_the_game_has_started() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let later = s.slot();
    let (folder, root) = (s.folder(), s.root());
    let request = Request {
        saves: &folder,
        target: &id,
        made_at: 0,
        is_closed: &|| false,
    };
    let result = go_back(&mut s.store, &root, &request, &mut |_| true);
    assert!(matches!(result, Err(Failure::Unchanged(_))));
    assert_eq!(s.slot(), later);
    assert!(s.is_tidy());
}

#[test]
fn removes_what_steam_brings_back() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let (folder, root) = (s.folder(), s.root());
    s.go_back(&id).unwrap();
    let removed = "1_sts_level_us_02_01.cfg";
    assert!(!folder.join(removed).exists());
    assert!(returned_files(&root, FOLDER, &folder).is_empty());

    // Steam's download, twice: it can happen at every start.
    for _ in 0..2 {
        s.write(removed, &map_file(b"new map"));
        assert_eq!(returned_files(&root, FOLDER, &folder).len(), 1);
        assert!(remove_returned_files(&root, "epic-1", &folder)
            .unwrap()
            .is_empty());
        let gone = remove_returned_files(&root, FOLDER, &folder).unwrap();
        assert_eq!(gone, [removed]);
        assert!(!folder.join(removed).exists());
    }

    // The player visits the map again.
    s.write(removed, &map_file(b"visited again"));
    assert!(remove_returned_files(&root, FOLDER, &folder)
        .unwrap()
        .is_empty());
    s.write(removed, &map_file(b"new map"));
    assert!(remove_returned_files(&root, FOLDER, &folder)
        .unwrap()
        .is_empty());
    assert!(folder.join(removed).exists());
}

#[test]
fn a_copy_that_has_a_removed_map_brings_it_back_for_good() {
    let mut s = saves();
    let one = s.copy();
    s.play_on();
    let two = s.copy();
    let (folder, root) = (s.folder(), s.root());
    s.go_back(&one).unwrap();
    s.go_back(&two).unwrap();
    assert!(returned_files(&root, FOLDER, &folder).is_empty());
    s.go_back(&one).unwrap();
    s.write("1_sts_level_us_02_01.cfg", &map_file(b"new map"));
    accept_returned_files(&root, FOLDER, &folder).unwrap();
    assert!(remove_returned_files(&root, FOLDER, &folder)
        .unwrap()
        .is_empty());
}

const NEW_MAP: &str = "1_sts_level_us_02_01.cfg";

#[test]
fn a_whole_save_that_comes_back_keeps_its_maps() {
    // Back to an earlier copy, and back to an empty slot.
    for is_empty in [false, true] {
        let mut s = saves();
        let good = s.slot();
        if is_empty {
            for name in good.keys() {
                std::fs::remove_file(s.folder().join(name)).unwrap();
            }
        }
        let id = s.copy();
        for (name, bytes) in &good {
            s.write(name, bytes);
        }
        s.play_on();
        let later = s.slot();
        let (folder, root) = (s.folder(), s.root());
        s.go_back(&id).unwrap();
        // The player chose the files of the cloud, or unpacked a zip.
        for (name, bytes) in &later {
            s.write(name, bytes);
        }
        assert!(returned_files(&root, FOLDER, &folder).is_empty());
        let gone = remove_returned_files(&root, FOLDER, &folder).unwrap();
        assert!(gone.is_empty(), "{gone:?}");
        assert!(folder.join(NEW_MAP).exists());
        // The game saves, and the map is still a part of that save.
        s.write("CompleteSave1.cfg", &save_text(2, 5, 950));
        let gone = remove_returned_files(&root, FOLDER, &folder).unwrap();
        assert!(gone.is_empty(), "{gone:?}");
    }
}

#[test]
fn a_removed_map_stays_with_the_save_that_had_it_first() {
    let mut s = saves();
    let one = s.copy();
    s.play_on();
    let later = s.slot();
    let (folder, root) = (s.folder(), s.root());
    s.go_back(&one).unwrap();
    // Steam brings back the map alone, and the player goes back once more after that.
    s.write(NEW_MAP, &map_file(b"new map"));
    s.write("CompleteSave1.cfg", &save_text(2, 5, 210));
    s.go_back(&one).unwrap();
    for (name, bytes) in &later {
        s.write(name, bytes);
    }
    let gone = remove_returned_files(&root, FOLDER, &folder).unwrap();
    assert!(gone.is_empty(), "{gone:?}");
}

#[test]
fn a_whole_save_keeps_its_maps_though_another_copy_was_tried_first() {
    let mut s = saves();
    let one = s.copy();
    s.write("CompleteSave1.cfg", &save_text(2, 5, 300));
    s.write(NEW_MAP, &map_file(b"new map"));
    let two = s.copy();
    s.play_on();
    let later = s.slot();
    let (folder, root) = (s.folder(), s.root());
    // The second one has the same map file, the first one has none.
    s.go_back(&two).unwrap();
    s.go_back(&one).unwrap();
    for (name, bytes) in &later {
        s.write(name, bytes);
    }
    assert!(returned_files(&root, FOLDER, &folder).is_empty());
    let gone = remove_returned_files(&root, FOLDER, &folder).unwrap();
    assert!(gone.is_empty(), "{gone:?}");
    assert!(folder.join(NEW_MAP).exists());
}

#[test]
fn a_save_that_was_played_on_elsewhere_keeps_its_maps() {
    let mut s = saves();
    let one = s.copy();
    s.play_on();
    let later = s.slot();
    let (folder, root) = (s.folder(), s.root());
    s.go_back(&one).unwrap();
    // The files of the cloud were chosen and played on without SnowMan.
    for (name, bytes) in &later {
        s.write(name, bytes);
    }
    s.write("CompleteSave1.cfg", &save_text(2, 5, 990));
    assert!(returned_files(&root, FOLDER, &folder).is_empty());
    let gone = remove_returned_files(&root, FOLDER, &folder).unwrap();
    assert!(gone.is_empty(), "{gone:?}");
    assert!(folder.join(NEW_MAP).exists());
}

#[test]
fn a_map_is_removed_again_if_both_copies_have_the_same_progress() {
    let mut s = saves();
    let one = s.copy();
    s.write(NEW_MAP, &map_file(b"new map"));
    let (folder, root) = (s.folder(), s.root());
    s.go_back(&one).unwrap();
    s.write(NEW_MAP, &map_file(b"new map"));
    let gone = remove_returned_files(&root, FOLDER, &folder).unwrap();
    assert_eq!(gone, [NEW_MAP]);
}

#[test]
fn a_map_that_the_game_wrote_itself_is_not_removed_later() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let (folder, root) = (s.folder(), s.root());
    s.go_back(&id).unwrap();
    // Not there yet, so the entry stays.
    accept_returned_files(&root, FOLDER, &folder).unwrap();
    s.write(NEW_MAP, &map_file(b"new map"));
    assert_eq!(returned_files(&root, FOLDER, &folder).len(), 1);
    s.write(NEW_MAP, &map_file(b"visited again"));
    accept_returned_files(&root, FOLDER, &folder).unwrap();
    s.write(NEW_MAP, &map_file(b"new map"));
    assert!(returned_files(&root, FOLDER, &folder).is_empty());
}

#[test]
fn a_file_written_while_everything_is_put_back_is_not_lost() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    // The second file to be changed, so its old contents have to be put back.
    let name = "1_sts_level_us_01_01.cfg";
    let mut changes = 0;
    s.go_back_with(&id, &mut |step| {
        changes += usize::from(step == Step::Changed);
        changes < 2
    })
    .unwrap_err();
    let path = s.folder().join(name);
    let newer = map_file(b"written meanwhile");
    let root = s.root();
    let result = recover_with(&mut s.store, &root, &mut |step| {
        if step == Step::Staged {
            std::fs::write(&path, &newer).unwrap();
        }
        true
    });
    assert!(matches!(result, Err(Failure::Unfinished(_))), "{result:?}");
    assert_eq!(s.slot()[name], newer);
    // The next round sees that it is no part of either save.
    let result = recover(&mut s.store, &root);
    assert!(matches!(result, Err(Failure::Mixed(_))), "{result:?}");
    let newest = s.store.copies().last().unwrap().id.clone();
    let files = s.store.read(&newest).unwrap();
    assert_eq!(files[name], newer);
    assert!(s.is_tidy());
}

#[test]
fn the_record_stays_until_the_files_are_on_the_disk() {
    let mut s = saves();
    let good = s.slot();
    let id = s.copy();
    s.play_on();
    let (stage, root) = (stage_of(&s.folder()), s.root());
    // Nothing can be written to that drive any more.
    let mut block = |step| {
        if step == Step::Filled {
            std::fs::remove_dir_all(&stage).unwrap();
            std::fs::write(&stage, "in the way").unwrap();
        }
        true
    };
    let result = s.go_back_with(&id, &mut block);
    assert!(matches!(result, Err(Failure::Unfinished(_))), "{result:?}");
    assert!(has_journal(&root));
    std::fs::remove_file(&stage).unwrap();
    let recovered = recover(&mut s.store, &root).unwrap();
    assert_eq!(recovered, Some(Recovered::New));
    assert_eq!(s.slot(), good);
    assert!(s.is_tidy());
}

#[test]
fn the_state_before_going_back_is_kept_though_it_was_copied_already() {
    let mut s = saves();
    let one = s.copy();
    s.play_on();
    let two = s.copy();
    s.go_back(&one).unwrap();
    // All from the same ten minutes, so that nothing else protects the second.
    for money in 0..120 {
        s.write("CompleteSave1.cfg", &save_text(2, 5, 1000 + money));
        s.copy();
    }
    s.restart();
    s.store.tidy(u64::MAX, &[]);
    assert!(s.store.get(&one).is_none(), "older than the newest hundred");
    assert!(s.store.get(&two).is_some());
}

#[test]
fn a_damaged_record_is_set_aside() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let root = s.root();
    assert!(!set_aside_damaged_journal(&root).unwrap());
    s.go_back_with(&id, &mut |step| step != Step::Begun)
        .unwrap_err();
    assert!(!set_aside_damaged_journal(&root).unwrap());
    // One that cannot be read now may be fine the next time.
    let path = root.join(JOURNAL);
    let held = File::options()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert!(set_aside_damaged_journal(&root).is_err());
    drop(held);
    std::fs::write(&path, "{\"folder\":").unwrap();
    assert!(set_aside_damaged_journal(&root).unwrap());
    assert!(!has_journal(&root) && root.join(DAMAGED).exists());
    assert_eq!(recover(&mut s.store, &root).unwrap(), None);
    s.go_back(&id).unwrap();
}

#[test]
fn giving_up_leaves_the_slot_as_it_is_and_copies_it() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let root = s.root();
    assert!(give_up(&mut s.store, &root).unwrap().is_none());
    s.go_back_with(&id, &mut |step| step != Step::Changed)
        .unwrap_err();
    let half = s.slot();
    let given_up = give_up(&mut s.store, &root).unwrap().unwrap();
    assert_eq!((given_up.journal.slot, given_up.problem), (2, None));
    assert_eq!(s.slot(), half);
    assert!(s.is_tidy());
    let newest = s.store.copies().last().unwrap().clone();
    assert_eq!(newest.reason, SaveReason::Mixed);
    assert_eq!(s.store.read(&newest.id).unwrap(), half);
    s.go_back(&id).unwrap();
}

#[test]
fn giving_up_works_without_the_save_folder() {
    let mut s = saves();
    let id = s.copy();
    s.play_on();
    let root = s.root();
    s.go_back_with(&id, &mut |step| step != Step::Changed)
        .unwrap_err();
    std::fs::remove_dir_all(s.folder()).unwrap();
    let result = recover(&mut s.store, &root);
    assert!(matches!(result, Err(Failure::Unfinished(_))), "{result:?}");
    let given_up = give_up(&mut s.store, &root).unwrap().unwrap();
    assert!(given_up.problem.is_some());
    assert!(!has_journal(&root));
}

#[test]
fn steam_brings_back_the_newest_map_after_going_back_twice() {
    // Steam has the newest contents until the game has closed again, whatever was put back meanwhile.
    for is_first_tried in [false, true] {
        let mut s = saves();
        let one = s.copy();
        s.write("CompleteSave1.cfg", &save_text(2, 5, 300));
        s.write(NEW_MAP, &map_file(b"visited once"));
        let two = s.copy();
        s.play_on();
        let (folder, root) = (s.folder(), s.root());
        if is_first_tried {
            s.go_back(&one).unwrap();
        }
        s.go_back(&two).unwrap();
        assert!(returned_files(&root, FOLDER, &folder).is_empty());
        assert!(remove_returned_files(&root, FOLDER, &folder)
            .unwrap()
            .is_empty());
        assert!(folder.join(NEW_MAP).exists(), "this save has it");

        s.go_back(&one).unwrap();
        s.write(NEW_MAP, &map_file(b"new map"));
        assert_eq!(returned_files(&root, FOLDER, &folder).len(), 1);
        let gone = remove_returned_files(&root, FOLDER, &folder).unwrap();
        assert_eq!(gone, [NEW_MAP]);
    }
}
