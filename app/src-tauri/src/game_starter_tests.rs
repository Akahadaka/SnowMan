use super::*;
use crate::pe;
use crate::pe::tests::write_library;
use std::fs;
use std::os::windows::{fs::OpenOptionsExt, process::CommandExt};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// With `--background` it stands for SnowMan, and notes how it was started. Otherwise it stands for the
/// game: it says what it gets from `version.dll`, and runs until its input ends.
const STAND_IN: &str = r#"
use std::io::{Read, Write};
#[link(name = "version", kind = "raw-dylib")]
extern "system" {
    fn GetFileVersionInfoSizeA(file: *const u8, handle: *mut u32) -> u32;
    fn GetFileVersionInfoSizeW(file: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(file: *const u16, handle: u32, size: u32, data: *mut u8) -> i32;
    fn VerQueryValueW(data: *const u8, what: *const u16, at: *mut *const u8, size: *mut u32) -> i32;
    fn VerLanguageNameW(language: u32, name: *mut u16, size: u32) -> u32;
    fn VerFindFileW(flags: u32, file: *const u16, windows: *const u16, app: *const u16,
        current: *mut u16, current_size: *mut u32, best: *mut u16, best_size: *mut u32) -> u32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut u8;
    fn GetProcAddress(module: *mut u8, name: *const u8) -> *mut u8;
}
fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain([0]).collect() }
fn text(text: &[u16]) -> String {
    String::from_utf16_lossy(&text[..text.iter().position(|c| *c == 0).unwrap()])
}
fn main() {
    let program = std::env::current_exe().unwrap();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|a| a == "--background") {
        let list = program.with_file_name("started.txt");
        let mut list = std::fs::OpenOptions::new().create(true).append(true).open(list).unwrap();
        let folder = std::env::current_dir().unwrap();
        let line = format!("{} in {}\n", arguments.join(" "), folder.display());
        list.write_all(line.as_bytes()).unwrap();
        return;
    }
    unsafe {
        let beside = wide(program.with_file_name("version.dll").to_str().unwrap());
        let module = GetModuleHandleW(beside.as_ptr());
        let is_ours = !module.is_null()
            && !GetProcAddress(module, b"SnowManStarter\0".as_ptr()).is_null();
        println!("starter: {is_ours}");
        let file = format!("{}\\System32\\kernel32.dll", std::env::var("SystemRoot").unwrap());
        let mut handle = 0;
        println!("{}", GetFileVersionInfoSizeA(format!("{file}\0").as_ptr(), &mut handle));
        let file = wide(&file);
        let size = GetFileVersionInfoSizeW(file.as_ptr(), &mut handle);
        let mut data = vec![0u8; size as usize];
        println!("{size} {}", GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr()));
        let (mut at, mut length) = (std::ptr::null(), 0);
        println!("{}", VerQueryValueW(data.as_ptr(), wide("\\").as_ptr(), &mut at, &mut length));
        println!("{:?}", std::slice::from_raw_parts(at, length as usize));
        let mut name = [0; 100];
        println!("{} {}", VerLanguageNameW(0x409, name.as_mut_ptr(), 100), text(&name));
        let (mut current, mut best) = ([0; 300], [0; 300]);
        let (mut current_size, mut best_size) = (300, 300);
        let flags = VerFindFileW(0, wide("kernel32.dll").as_ptr(), std::ptr::null(),
            wide("C:\\App").as_ptr(), current.as_mut_ptr(), &mut current_size,
            best.as_mut_ptr(), &mut best_size);
        println!("{flags} {current_size} {} {best_size} {}", text(&current), text(&best));
    }
    std::io::stdout().flush().unwrap();
    std::io::stdin().read_to_string(&mut String::new()).unwrap();
}
"#;

/// Loads a library while it asks `version.dll` for the first time itself.
const RACING_GAME: &str = r#"
#[link(name = "version", kind = "raw-dylib")]
extern "system" { fn GetFileVersionInfoSizeW(file: *const u16, handle: *mut u32) -> u32; }
#[link(name = "kernel32")]
extern "system" { fn LoadLibraryW(path: *const u16) -> *mut u8; }
fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain([0]).collect() }
fn main() {
    let other = std::thread::spawn(|| unsafe { LoadLibraryW(wide("overlay.dll").as_ptr()) as usize });
    while std::env::var_os("OVERLAY_LOADS").is_none() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let size = unsafe { GetFileVersionInfoSizeW(wide("kernel32.dll").as_ptr(), &mut 0) };
    assert!(size > 0 && other.join().unwrap() != 0);
}
"#;

/// Asks `version.dll` while Windows loads it, once the game had time to begin asking.
const OVERLAY: &str = r#"
#[link(name = "version", kind = "raw-dylib")]
extern "system" { fn GetFileVersionInfoSizeW(file: *const u16, handle: *mut u32) -> u32; }
#[no_mangle]
pub unsafe extern "system" fn DllMain(_: *mut u8, reason: u32, _: *mut u8) -> i32 {
    if reason == 1 {
        std::env::set_var("OVERLAY_LOADS", "1");
        std::thread::sleep(std::time::Duration::from_millis(500));
        let file: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
        return (GetFileVersionInfoSizeW(file.as_ptr(), &mut 0) > 0) as i32;
    }
    1
}
"#;

const NO_WINDOW: u32 = 0x0800_0000;

/// Compiles a program, or a library if `kind` is `cdylib`.
fn compile(folder: &Path, name: &str, kind: &str, source: &str) {
    let file = format!("{name}.rs");
    fs::write(folder.join(&file), source).unwrap();
    let compiled = Command::new("rustc")
        .args(["--edition", "2021", "-C", "debuginfo=0", "--crate-type"])
        .args([kind, &file])
        .current_dir(folder)
        .creation_flags(NO_WINDOW)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&compiled.stderr);
    assert!(compiled.status.success(), "{errors}");
}

/// A folder for the game, and one with a stand-in for SnowMan beside it.
struct World {
    dir: tempfile::TempDir,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        compile(dir.path(), "stand-in", "bin", STAND_IN);
        let world = Self { dir };
        fs::create_dir(world.bin()).unwrap();
        fs::create_dir(world.program().parent().unwrap()).unwrap();
        fs::copy(world.dir.path().join("stand-in.exe"), world.program()).unwrap();
        world
    }

    fn bin(&self) -> PathBuf {
        self.dir.path().join("bin")
    }

    /// With a space, as in Program Files, and a letter that is not in every code page.
    fn program(&self) -> PathBuf {
        self.dir.path().join("Snow Mań").join("SnowMan.exe")
    }

    /// Every start of SnowMan, a line each.
    fn starts(&self) -> String {
        fs::read_to_string(self.program().with_file_name("started.txt")).unwrap_or_default()
    }

    /// Runs the game under a name until SnowMan was started, or long enough to see that it was not.
    /// Returns what the game says.
    fn run(&self, name: &str, starts_snowman: bool) -> String {
        let exe = self.bin().join(name);
        fs::copy(self.dir.path().join("stand-in.exe"), &exe).unwrap();
        let mut game = Command::new(&exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .creation_flags(NO_WINDOW)
            .spawn()
            .unwrap();
        let limit = Duration::from_secs(if starts_snowman { 20 } else { 1 });
        let begun = Instant::now();
        while self.starts().is_empty() && begun.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(20));
        }
        // Time for a second start, which would be wrong.
        std::thread::sleep(Duration::from_millis(300));
        assert!(game.try_wait().unwrap().is_none(), "the game still runs");
        drop(game.stdin.take());
        let output = game.wait_with_output().unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    }
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A `version.dll` of another program.
pub fn foreign() -> Vec<u8> {
    write_library(&["GetFileVersionInfoW"], &[], b"")
}

/// The starter of another version of SnowMan.
pub fn older() -> Vec<u8> {
    write_library(&["GetFileVersionInfoW", MARK], &[], b"")
}

/// The game's folder, and SnowMan's program beside it.
fn folders() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let (bin, program) = (dir.path().join("bin"), dir.path().join("SnowMan.exe"));
    fs::create_dir(&bin).unwrap();
    fs::write(&program, "").unwrap();
    (dir, bin, program)
}

fn named_in(bin: &Path) -> PathBuf {
    fs::read_to_string(bin.join(PROGRAM_NAME)).unwrap().into()
}

#[test]
fn the_starter_offers_all_that_windows_does() {
    let system = std::env::var("SystemRoot").unwrap();
    let original = fs::read(format!("{system}/System32/version.dll")).unwrap();
    let exports = pe::exports(LIBRARY);
    let missing: Vec<String> = pe::exports(&original)
        .difference(&exports)
        .cloned()
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    assert!(exports.contains(MARK), "{exports:?}");
    // It brings its own C runtime, and never asks for itself.
    let needs: Vec<String> = pe::imports(LIBRARY).unwrap().into_keys().collect();
    let extra = ["vcruntime", "ucrt", "crt-", "version"];
    let is_extra = |name: &String| extra.iter().any(|e| name.contains(e));
    assert!(!needs.iter().any(is_extra), "{needs:?}");
    assert!(LIBRARY.len() < 400_000, "{}", LIBRARY.len());
}

#[test]
fn a_program_gets_the_right_answers_through_the_starter() {
    let world = World::new();
    let without = world.run("Other.exe", false);
    let answers = without.strip_prefix("starter: false").unwrap();
    assert!(answers.to_lowercase().contains("system32"));
    put_in(&world.bin(), &world.program()).unwrap();
    for (name, is_game) in [("Other.exe", false), ("SnowRunner.exe", true)] {
        let with = world.run(name, is_game);
        assert_eq!(with.strip_prefix("starter: true"), Some(answers));
    }
}

#[test]
fn only_the_game_starts_snowman_and_only_once() {
    let world = World::new();
    put_in(&world.bin(), &world.program()).unwrap();
    world.run("CrashReport.exe", false);
    assert_eq!(world.starts(), "", "not the game");
    world.run("snowrunner.exe", true);
    let folder = world.program().parent().unwrap().display().to_string();
    assert_eq!(world.starts(), format!("--background in {folder}\n"));
}

#[test]
fn the_game_goes_on_if_another_library_asks_at_the_same_time() {
    let (_dir, bin, program) = folders();
    compile(&bin, "game", "bin", RACING_GAME);
    compile(&bin, "overlay", "cdylib", OVERLAY);
    put_in(&bin, &program).unwrap();
    let mut game = Command::new(bin.join("game.exe"))
        .current_dir(&bin)
        .creation_flags(NO_WINDOW)
        .spawn()
        .unwrap();
    let begun = Instant::now();
    while game.try_wait().unwrap().is_none() && begun.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
    }
    // Only has an effect if it hangs.
    let _ = game.kill();
    assert!(game.wait().unwrap().success(), "the game hangs or fails");
}

#[test]
fn the_game_runs_without_snowman_or_its_text() {
    let world = World::new();
    let run = || {
        let said = world.run("SnowRunner.exe", false);
        assert!(said.starts_with("starter: true"), "{said}");
        assert_eq!(world.starts(), "");
    };
    put_in(&world.bin(), &world.dir.path().join("gone/SnowMan.exe")).unwrap();
    run();
    fs::write(world.bin().join(PROGRAM_NAME), [0xff, 0xfe, 0]).unwrap();
    run();
    fs::remove_file(world.bin().join(PROGRAM_NAME)).unwrap();
    run();
}

#[test]
fn the_switch_puts_two_files_in_and_takes_them_out() {
    let (_dir, bin, program) = folders();
    fs::write(bin.join("other.dll"), "other").unwrap();
    put_in(&bin, &program).unwrap();
    put_in(&bin, &program).unwrap();
    assert_eq!(names(&bin), ["other.dll", PROGRAM_NAME, LIBRARY_NAME]);
    assert!(is_starter(&bin.join(LIBRARY_NAME)));
    assert_eq!(fs::read(bin.join(LIBRARY_NAME)).unwrap(), LIBRARY);
    assert_eq!(named_in(&bin), program);
    take_out(&bin).unwrap();
    take_out(&bin).unwrap();
    assert_eq!(names(&bin), ["other.dll"]);
}

#[test]
fn a_version_dll_of_somebody_else_is_never_touched() {
    for bytes in [foreign(), b"not a library".to_vec(), Vec::new()] {
        let (_dir, bin, program) = folders();
        assert_eq!(find_problem(&bin), "");
        let path = bin.join(LIBRARY_NAME);
        fs::write(&path, &bytes).unwrap();
        assert!(!is_starter(&path));
        assert!(find_problem(&bin).contains(LIBRARY_NAME));
        assert_eq!(put_in(&bin, &program), Err(find_problem(&bin).into()));
        assert!(!renew(&bin, &program).unwrap());
        take_out(&bin).unwrap();
        assert_eq!(names(&bin), [LIBRARY_NAME]);
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn a_folder_that_cannot_be_written_is_named() {
    let (_dir, bin, program) = folders();
    fs::write(bin.join(LIBRARY_NAME), older()).unwrap();
    // The game has it open.
    let mut options = fs::OpenOptions::new();
    let held = options.read(true).share_mode(1);
    let held = held.open(bin.join(LIBRARY_NAME)).unwrap();
    for error in [put_in(&bin, &program), take_out(&bin)] {
        let error = error.unwrap_err();
        assert!(error.contains(&bin.display().to_string()), "{error}");
    }
    drop(held);
    assert_eq!(fs::read(bin.join(LIBRARY_NAME)).unwrap(), older());

    // Nothing is left of a first attempt that fails half-way.
    let (_dir, bin, program) = folders();
    fs::create_dir(bin.join(format!("{LIBRARY_NAME}.snowman-tmp"))).unwrap();
    assert!(put_in(&bin, &program).is_err());
    assert_eq!(names(&bin), [format!("{LIBRARY_NAME}.snowman-tmp")]);

    fs::remove_dir_all(&bin).unwrap();
    assert!(put_in(&bin, &program).is_err());
    assert!(!bin.exists());
}

#[test]
fn an_old_starter_and_a_dead_path_are_corrected() {
    let (dir, bin, program) = folders();
    let library = bin.join(LIBRARY_NAME);
    assert!(!renew(&bin, &program).unwrap(), "it is switched off");
    assert!(names(&bin).is_empty());

    put_in(&bin, &program).unwrap();
    assert!(!renew(&bin, &program).unwrap(), "nothing to do");
    fs::write(&library, older()).unwrap();
    assert!(renew(&bin, &program).unwrap());
    assert_eq!(fs::read(&library).unwrap(), LIBRARY);

    // SnowMan was moved, or its text is gone.
    let gone = dir.path().join("gone.exe");
    fs::write(bin.join(PROGRAM_NAME), gone.to_str().unwrap()).unwrap();
    assert!(renew(&bin, &program).unwrap());
    assert_eq!(named_in(&bin), program);
    fs::remove_file(bin.join(PROGRAM_NAME)).unwrap();
    assert!(renew(&bin, &program).unwrap());
    assert_eq!(named_in(&bin), program);

    // It belongs to another SnowMan that still exists.
    let other = dir.path().join("Other.exe");
    fs::write(&other, "").unwrap();
    fs::write(&library, older()).unwrap();
    fs::write(bin.join(PROGRAM_NAME), other.to_str().unwrap()).unwrap();
    assert!(!renew(&bin, &program).unwrap());
    assert_eq!(fs::read(&library).unwrap(), older());
    assert_eq!(named_in(&bin), other);
}

#[test]
fn uninstalling_removes_the_starters_of_this_snowman() {
    let (dir, _, program) = folders();
    let other = dir.path().join("Other.exe");
    fs::write(&other, "").unwrap();
    let make = |name: &str| {
        let game = dir.path().join(name);
        let paks = game.join("preload/paks/client");
        let bin = game.join("Sources/Bin");
        fs::create_dir_all(&paks).unwrap();
        fs::create_dir_all(&bin).unwrap();
        fs::write(paks.join("initial.pak"), "").unwrap();
        fs::write(bin.join("SnowRunner.exe"), "").unwrap();
        (game.to_str().unwrap().to_string(), bin)
    };
    let [own, others, foreigns, off] = ["own", "others", "foreign", "off"].map(make);
    put_in(&own.1, &program).unwrap();
    put_in(&others.1, &other).unwrap();
    fs::write(foreigns.1.join(LIBRARY_NAME), foreign()).unwrap();

    // SnowMan can still be running, so its data is only read.
    let data = dir.path().join("data");
    fs::create_dir(&data).unwrap();
    assert!(list_folders(&data).is_empty());
    let listed = ["E:\\gone", &own.0, &others.0, &foreigns.0, &off.0]
        .map(|path| serde_json::json!({ "installPath": path }));
    let state = serde_json::json!({ "installations": listed }).to_string();
    fs::write(data.join("state.json"), state).unwrap();
    remove_all(&list_folders(&data), &program);

    let game = "SnowRunner.exe";
    assert_eq!(names(&own.1), [game]);
    assert_eq!(names(&others.1), [game, PROGRAM_NAME, LIBRARY_NAME]);
    assert_eq!(names(&foreigns.1), [game, LIBRARY_NAME]);
    assert_eq!(names(&off.1), [game]);
    assert_eq!(names(&data), ["state.json"]);
}
