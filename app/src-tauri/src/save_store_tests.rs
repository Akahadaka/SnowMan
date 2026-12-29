use super::*;

const DAY: i64 = 24 * 3600;
/// A day at noon, so that a few hours more are still the same day.
const START: i64 = 1_780_000_000 / DAY * DAY + DAY / 2;

fn files(text: &[(&str, &str)]) -> Files {
    let file = |(name, text): &(&str, &str)| (name.to_string(), text.as_bytes().to_vec());
    text.iter().map(file).collect()
}

fn draft(made_at: i64) -> Draft {
    Draft {
        folder: "steam-1".into(),
        slot: 1,
        made_at,
        reason: SaveReason::Saved,
        info: Some(SaveInfo::default()),
        is_after_gap: false,
        mods: None,
    }
}

fn stored_files(root: &Path) -> usize {
    crate::archive::walk(&root.join("files")).unwrap().len()
}

#[test]
fn stores_each_distinct_file_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let first = files(&[("CompleteSave.cfg", "a"), ("sts_level_x.cfg", "map")]);
    let second = files(&[("CompleteSave.cfg", "b"), ("sts_level_x.cfg", "map")]);
    let one = store.add(draft(START), &first).unwrap();
    assert_eq!(stored_files(dir.path()), 2);
    let two = store.add(draft(START), &second).unwrap();
    assert_eq!(stored_files(dir.path()), 3);
    assert!(two > one, "ids say in which order they were made");

    // The same after a restart.
    let store = SaveStore::open(dir.path());
    assert_eq!(store.read(&one).unwrap(), first);
    assert_eq!(store.read(&two).unwrap(), second);
    assert_eq!(store.get(&two).unwrap().previous.as_deref(), Some(&*one));
    assert_eq!(store.now("steam-1", 1), Some(&*two));
    let same = store.find_same("steam-1", 1, &hashes(&first)).unwrap();
    assert_eq!(same.id, one);
    assert!(store.find_same("steam-1", 2, &hashes(&first)).is_none());
    assert!(store.find_same("epic-1", 1, &hashes(&first)).is_none());
}

#[test]
fn a_damaged_file_is_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let id = store
        .add(draft(START), &files(&[("CompleteSave.cfg", "a")]))
        .unwrap();
    let path = crate::archive::walk(&dir.path().join("files")).unwrap();
    std::fs::write(&path[0], "damaged").unwrap();
    assert!(store.read(&id).unwrap_err().contains("damaged"));
    std::fs::remove_file(&path[0]).unwrap();
    assert!(store.read(&id).is_err());
    // The same contents come back with the next save that has them.
    let again = store
        .add(draft(START), &files(&[("CompleteSave.cfg", "a")]))
        .unwrap();
    assert!(store.read(&again).is_ok());
}

#[test]
fn a_damaged_stored_file_is_replaced_by_a_good_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let save = files(&[("CompleteSave.cfg", "a")]);
    let id = store.add(draft(START), &save).unwrap();
    let path = crate::archive::walk(&dir.path().join("files")).unwrap();
    std::fs::write(&path[0], "damaged").unwrap();
    // Before going back, the copy just made is read again. It must not fail because of an older one.
    store.add_verified(draft(START), &save).unwrap();
    assert_eq!(store.read(&id).unwrap(), save);
}

#[test]
fn a_new_copy_repairs_a_stored_file_that_was_damaged_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let id = store
        .add(draft(START), &files(&[("sts_level_x.cfg", "map")]))
        .unwrap();
    let path = crate::archive::walk(&dir.path().join("files")).unwrap();
    std::fs::write(&path[0], "damaged").unwrap();
    let mut store = SaveStore::open(dir.path());
    let next = files(&[("CompleteSave.cfg", "b"), ("sts_level_x.cfg", "map")]);
    let next_id = store.add(draft(START), &next).unwrap();
    assert_eq!(store.read(&next_id).unwrap(), next);
    assert!(store.read(&id).is_ok());
}

#[test]
fn deleting_leaves_what_others_need() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let save = |text| files(&[("CompleteSave.cfg", text), ("sts_level_x.cfg", "map")]);
    let ids: Vec<String> = ["a", "b", "c"]
        .iter()
        .map(|text| store.add(draft(START), &save(text)).unwrap())
        .collect();
    store.delete(&ids[1]).unwrap();
    assert_eq!(stored_files(dir.path()), 3);
    assert_eq!(store.read(&ids[2]).unwrap(), save("c"));
    // The chain stays whole.
    let next = store.get(&ids[2]).unwrap();
    assert_eq!(next.previous.as_deref(), Some(&*ids[0]));
    assert!(store.delete(&ids[1]).is_err());
}

#[test]
fn nothing_is_cleaned_up_while_a_list_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let one = store
        .add(draft(START), &files(&[("CompleteSave.cfg", "a")]))
        .unwrap();
    let two = store
        .add(draft(START), &files(&[("CompleteSave.cfg", "b")]))
        .unwrap();
    std::fs::write(
        dir.path().join("copies").join(format!("{one}.json")),
        "damaged",
    )
    .unwrap();
    let mut store = SaveStore::open(dir.path());
    assert!(store.get(&one).is_none());
    store.collect();
    store.delete(&two).unwrap();
    assert_eq!(stored_files(dir.path()), 2);
}

#[test]
fn leftovers_of_an_interrupted_copy_are_removed() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    store
        .add(draft(START), &files(&[("CompleteSave.cfg", "a")]))
        .unwrap();
    std::fs::create_dir_all(dir.path().join("files/ff")).unwrap();
    std::fs::write(dir.path().join("files/ff/ff00"), "no list has it").unwrap();
    std::fs::write(dir.path().join("files/ff/ff01.tmp"), "half").unwrap();
    let store = SaveStore::open(dir.path());
    store.collect();
    assert_eq!(stored_files(dir.path()), 1);
}

#[test]
fn a_name_keeps_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let id = store
        .add(draft(START), &files(&[("CompleteSave.cfg", "a")]))
        .unwrap();
    store.rename(&id, "  Before the bridge ").unwrap();
    let store = SaveStore::open(dir.path());
    assert_eq!(store.get(&id).unwrap().name, "Before the bridge");
}

/// Adds a save every `every` seconds. Returns the ids.
fn play(
    store: &mut SaveStore,
    from: i64,
    count: i64,
    every: i64,
    mods: &[PlayedMod],
) -> Vec<String> {
    (0..count)
        .map(|n| {
            let time = from + n * every;
            let text = format!("{time}");
            let draft = Draft {
                mods: Some(mods.to_vec()),
                ..draft(time)
            };
            store
                .add(draft, &files(&[("CompleteSave.cfg", &text)]))
                .unwrap()
        })
        .collect()
}

#[test]
fn keeps_fewer_copies_the_older_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    // Two hours on each of twelve days, a week apart: only days with play count.
    let days: Vec<Vec<String>> = (0..12)
        .map(|day| play(&mut store, START + day * 7 * DAY, 30, 240, &[]))
        .collect();
    store.rename(&days[0][3], "Keep me").unwrap();
    store.tidy(u64::MAX, &[]);
    let kept = |day: usize| {
        days[day]
            .iter()
            .filter(|id| store.get(id).is_some())
            .count()
    };
    assert_eq!(kept(11) + kept(10) + kept(9), 90, "of the newest hundred");
    assert!((12..=13).contains(&kept(7)), "one per ten minutes");
    assert!((12..=13).contains(&kept(5)), "the seventh day");
    assert_eq!(kept(4), 1, "the last of the day");
    assert!(store.get(days[4].last().unwrap()).is_some());
    assert_eq!(kept(0), 2, "the last and the named one");
    // Every file that is left can still be read.
    let ids: Vec<String> = store.copies().map(|c| c.id.clone()).collect();
    assert!(ids.iter().all(|id| store.read(id).is_ok()));
    assert_eq!(stored_files(dir.path()), ids.len());
}

#[test]
fn keeps_the_last_save_before_mods_changed_and_before_going_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let truck = PlayedMod {
        key: "modio-1".into(),
        file_id: 1,
        name: "Truck".into(),
    };
    let before = play(&mut store, START, 30, 60, &[]);
    let after = play(&mut store, START + 1800, 30, 60, &[truck]);
    let undo = Draft {
        reason: SaveReason::BeforeGoingBack,
        ..draft(START + 3600)
    };
    let undo = store
        .add(undo, &files(&[("CompleteSave.cfg", "undo")]))
        .unwrap();
    play(&mut store, START + 100 * DAY, 200, 60, &[]);
    for day in 0..70 {
        play(&mut store, START + (101 + day) * DAY, 2, 60, &[]);
    }
    store.tidy(u64::MAX, &[]);
    assert!(store.get(before.last().unwrap()).is_some());
    assert!(store.get(&undo).is_some());
    assert!(store.get(&before[5]).is_none());
    assert!(store.get(&after[5]).is_none());
}

#[test]
fn keeps_what_the_player_went_back_from_last() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let old = play(&mut store, START, 20, 10, &[]);
    // The one that was left last is the older copy.
    store.mark_left(&old[7], START + 300).unwrap();
    store.mark_left(&old[3], START + 400).unwrap();
    play(&mut store, START + 1000, 150, 10, &[]);
    let mut store = SaveStore::open(dir.path());
    store.tidy(u64::MAX, &[]);
    assert!(store.get(&old[3]).is_some());
    assert!(store.get(&old[7]).is_none());
}

#[test]
fn a_list_from_before_the_mark_can_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let id = store
        .add(draft(START), &files(&[("CompleteSave.cfg", "a")]))
        .unwrap();
    let path = store.list(&id);
    let bytes = std::fs::read(&path).unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(json.as_object_mut().unwrap().remove("leftAt").is_some());
    std::fs::write(&path, json.to_string()).unwrap();
    assert!(SaveStore::open(dir.path()).get(&id).is_some());
}

#[test]
fn a_full_store_gives_up_the_least_useful_copies_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let old = play(&mut store, START, 60, 60, &[]);
    let new = play(&mut store, START + DAY, 110, 60, &[]);
    store.rename(&old[7], "Mine").unwrap();
    store.tidy(1, std::slice::from_ref(&old[9]));
    let is_kept = |id: &String| store.get(id).is_some();
    assert!(new[90..].iter().all(is_kept), "the newest twenty");
    assert!(!new[..90].iter().any(is_kept));
    let left: Vec<&String> = old.iter().filter(|id| is_kept(id)).collect();
    assert_eq!(left, [&old[7], &old[9]], "named, and in use at the moment");
}

#[test]
fn careers_and_slots_do_not_push_each_other_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SaveStore::open(dir.path());
    let other = |slot, save_id, folder: &str| Draft {
        slot,
        folder: folder.into(),
        info: Some(SaveInfo {
            save_id,
            ..SaveInfo::default()
        }),
        ..draft(START)
    };
    let ids: Vec<String> = [
        other(1, 9, "steam-1"),
        other(2, 0, "steam-1"),
        other(1, 0, "epic-1"),
    ]
    .into_iter()
    .map(|draft| {
        store
            .add(draft, &files(&[("CompleteSave.cfg", "x")]))
            .unwrap()
    })
    .collect();
    play(&mut store, START + DAY, 300, 60, &[]);
    store.tidy(1, &[]);
    assert!(ids.iter().all(|id| store.get(id).is_some()));
}
