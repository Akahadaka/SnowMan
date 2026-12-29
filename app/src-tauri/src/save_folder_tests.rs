use super::*;
use flate2::{write::ZlibEncoder, Compression};
use std::io::Write;

/// The contents of a `CompleteSave` as the game writes it.
pub fn save_text(slot: u8, save_id: i64, money: i64) -> Vec<u8> {
    let name = match slot {
        1 => "CompleteSave".to_string(),
        n => format!("CompleteSave{}", n - 1),
    };
    format!(
        "{{\"{name}\":{{\"SslType\":\"CompleteSave\",\"SslValue\":{{\"saveId\":{save_id},\
         \"lastLoadedLevel\":\"level_us_01_01\",\"gameDifficultyMode\":0,\"isHardMode\":false,\
         \"persistentProfileData\":{{\"money\":{money},\"rank\":2,\
         \"distance\":{{\"us_01\":1000,\"us_02\":{money}}}}}}}}},\"cfg_version\":1}}\0"
    )
    .into_bytes()
}

/// A map file as the game writes it: the unpacked length, then the compressed contents.
pub fn map_file(contents: &[u8]) -> Vec<u8> {
    let mut bytes = (contents.len() as u32).to_le_bytes().to_vec();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(contents).unwrap();
    bytes.extend(encoder.finish().unwrap());
    bytes.extend([0; 4]);
    bytes
}

#[test]
fn every_file_goes_to_its_slot() {
    for (name, slot) in [
        ("CompleteSave.cfg", Some(1)),
        ("CompleteSave1.cfg", Some(2)),
        ("CompleteSave3.dat", Some(4)),
        ("sts_level_us_01_01.cfg", Some(1)),
        ("1_fog_level_ru_02_01_crop.dat", Some(2)),
        ("3_sts_mudmaps_level_us_01_01.cfg", Some(4)),
        ("field_level_ru_17_01_ru_17_01_farm.cfg", Some(1)),
        // Made by hand.
        ("CompleteSave3 - Copy.cfg", None),
        ("CompleteSave12.cfg", None),
        ("CompleteSave0.cfg", None),
        ("1_sts_level_us_01_01 - Copy.cfg", None),
        ("CompleteSave.cfg.bak", None),
        ("12_sts_level_us_01_01.cfg", None),
        // Belong to all slots.
        ("CommonSslSave.cfg", None),
        ("user_profile.cfg", None),
        ("user_settings.dat", None),
        ("GameVersionSave.cfg", None),
        ("achievements.cfg", None),
        ("video.cfg", None),
    ] {
        assert_eq!(slot_of(name), slot, "{name}");
    }
}

#[test]
fn every_map_file_belongs_to_a_save() {
    let save = |map: &str| save_of_map(map).unwrap();
    assert_eq!(save("sts_level_us_01_01.cfg"), "CompleteSave.cfg");
    assert_eq!(save("1_fog_level_ru_02_01_crop.dat"), "CompleteSave1.dat");
    assert!(save_of_map("user_profile.cfg").is_none());
}

#[test]
fn a_save_folder_is_known_by_its_account() {
    let id = |path: &str| folder_id(Path::new(path));
    let steam = id("C:\\Steam\\userdata\\79561\\1465360\\remote");
    assert_eq!(steam, "steam-79561");
    assert_eq!(
        id("D:\\Other\\userdata\\79561\\1465360\\remote"),
        steam,
        "Steam was moved"
    );
    let epic = "434308073ca045fc909468f3ad1368f9";
    assert_eq!(
        id(&format!("C:\\Docs\\base\\storage\\{epic}")),
        format!("epic-{epic}")
    );
    // Any other name says nothing.
    assert_ne!(id("C:\\One\\saves"), id("C:\\Two\\saves"));
    assert_eq!(id("C:\\One\\saves"), id("c:/one/saves"));
}

#[test]
fn reads_what_a_save_is_about() {
    let files = |bytes: Vec<u8>| Files::from([("CompleteSave1.cfg".into(), bytes)]);
    let info = read_info(2, &files(save_text(2, 5, 3600)))
        .unwrap()
        .unwrap();
    assert_eq!(
        (info.save_id, info.money, info.rank, info.distance),
        (5, 3600, 2, 4600)
    );
    assert_eq!(info.level, "level_us_01_01");
    assert_eq!(info.difficulty, SaveDifficulty::Normal);

    let text = String::from_utf8(save_text(2, 5, 3600)).unwrap();
    let hard = text.replace("\"isHardMode\":false", "\"isHardMode\":true");
    let info = read_info(2, &files(hard.into())).unwrap().unwrap();
    assert_eq!(info.difficulty, SaveDifficulty::Hard);
    let plus = text.replace("DifficultyMode\":0", "DifficultyMode\":2");
    let info = read_info(2, &files(plus.into())).unwrap().unwrap();
    assert_eq!(info.difficulty, SaveDifficulty::NewGamePlus);

    // Epic writes this for a slot that nobody uses.
    let unused = r#"{"CompleteSave1":{"SslValue":{"saveId":0,"persistentProfileData":null}}}"#;
    assert!(read_info(2, &files(unused.into())).unwrap().is_none());
    assert!(read_info(2, &Files::new()).unwrap().is_none());

    // Cut off, or the save of another slot.
    assert!(read_info(2, &files(text.as_bytes()[..200].to_vec())).is_err());
    assert!(read_info(2, &files(save_text(3, 5, 1))).is_err());
}

#[test]
fn sees_that_a_map_file_is_cut_off() {
    let whole = map_file(b"trucks and cargo on this map");
    let cut = whole[..whole.len() - 12].to_vec();
    assert!(check_map_file("1_sts_level_us_01_01.cfg", &whole).is_ok());
    assert!(check_map_file("1_sts_level_us_01_01.cfg", &cut).is_err());
    assert!(check_map_file("fog_level_us_01_01.dat", &cut).is_err());
    assert!(check_map_file("fog_level_us_01_01.dat", b"").is_err());
    let mut wrong_length = whole;
    wrong_length[0] += 1;
    assert!(check_map_file("1_sts_level_us_01_01.cfg", &wrong_length).is_err());
    // These are written in another way.
    assert!(check_map_file("field_level_ru_17_01.cfg", b"anything").is_ok());
}

#[test]
fn reads_the_time_of_a_save() {
    let at = |hex: &str| parse_save_time(&serde_json::json!({ "timestamp": hex }), 7200);
    // 2026-12-27 12:00:00 on a clock that is two hours ahead.
    let noon = 1_798_372_800;
    assert_eq!(at(&format!("0x{:016x}", noon * 1000)), Some(noon - 7200));
    assert_eq!(at("soon"), None);
    assert_eq!(parse_save_time(&serde_json::Value::Null, 0), None);
}

#[test]
fn maps_have_the_names_that_the_game_gives_them() {
    let text = "US_01_01_NAME\t\t\"Black River\"\r\nlevel_ru_05_02_NAME \"Reserve\"\r\n\
        LEVEL_US_01_04_NEW_NAME\t\"Drummond Island\"\r\nRU_08_04_NAME \"\\\"HarvestCorp\\\"\"\r\n\
        US_01_01_BRIDGE_NAME \"Old Bridge\"\r\nUS_02_02_NAME \"Mountain River\"\r\n";
    let mut bytes = vec![0xff, 0xfe];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    let names = parse_map_names(&bytes);
    let name = |level: &str| map_name(&names, level);
    assert_eq!(name("level_us_01_01"), "Black River");
    assert_eq!(name("level_ru_05_02"), "Reserve");
    assert_eq!(name("level_us_01_04_new"), "Drummond Island");
    assert_eq!(name("level_us_02_02_new"), "Mountain River");
    assert_eq!(name("level_ru_08_04"), "\"HarvestCorp\"");
    assert_eq!(name("level_my_own_map"), "my_own_map");
    assert_eq!(name(""), "");
}

#[test]
fn looks_only_at_slots_and_tells_which_have_changed() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, bytes: &[u8]| std::fs::write(dir.path().join(name), bytes).unwrap();
    write("CompleteSave.cfg", b"1");
    write("1_sts_level_us_01_01.cfg", b"2");
    write("user_profile.cfg", b"3");
    let before = look(dir.path()).unwrap();
    assert_eq!(before.keys().copied().collect::<Vec<_>>(), [1, 2]);
    write("1_fog_level_us_01_01.cfg", b"4");
    let after = look(dir.path()).unwrap();
    assert_eq!(before[&1], after[&1]);
    assert_ne!(before[&2], after[&2]);
    let files = read_slot(dir.path(), 2).unwrap();
    assert_eq!(files.len(), 2);
    assert!(look(&dir.path().join("gone")).is_err());
}

#[test]
fn notices_that_another_account_played_last() {
    let dir = tempfile::tempdir().unwrap();
    let account = |id: &str| dir.path().join(id).join("1465360").join("remote");
    let write = |id: &str, hours: u64| {
        std::fs::create_dir_all(account(id)).unwrap();
        let path = account(id).join("CompleteSave.cfg");
        std::fs::write(&path, "x").unwrap();
        let time = SystemTime::now() - std::time::Duration::from_secs(hours * 3600);
        let file = std::fs::OpenOptions::new().write(true).open(path);
        file.unwrap().set_modified(time).unwrap();
    };
    write("111", 5);
    assert!(!is_another_account_newer(&account("111")));
    write("222", 1);
    assert!(is_another_account_newer(&account("111")));
    assert!(!is_another_account_newer(&account("222")));
}

/// Reads the saves of this computer, and changes nothing. Run it with `cargo test -- --ignored real_saves`
/// and the folder in `SNOWMAN_REAL_SAVES`.
#[test]
#[ignore = "needs real saves"]
fn real_saves_can_be_read() {
    let folder = std::env::var("SNOWMAN_REAL_SAVES").unwrap();
    for slot in look(Path::new(&folder)).unwrap().into_keys() {
        let files = read_slot(Path::new(&folder), slot).unwrap();
        for (name, bytes) in &files {
            check_map_file(name, bytes).unwrap();
        }
        println!(
            "{slot}: {} files, {:?}",
            files.len(),
            read_info(slot, &files).unwrap()
        );
    }
}
