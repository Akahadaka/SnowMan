#![allow(non_snake_case, clippy::missing_safety_doc)]
//! A `version.dll` for the folder of the game from Epic. It starts SnowMan together with the game, and
//! passes everything else on to Windows' own `version.dll`. `build.rs` compiles it, and
//! `src/game_starter.rs` puts it in place.

use std::ffi::{c_char, c_void, OsStr};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Holds the path of the program to start, beside the game's own.
const PROGRAM_NAME: &str = "snowman-starter.txt";
const DETACHED: u32 = 0x0000_0008;
const OWN_GROUP: u32 = 0x0000_0200;
const PROCESS_ATTACH: u32 = 1;

type Module = *mut c_void;

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn LoadLibraryW(path: *const u16) -> Module;
    fn GetProcAddress(module: Module, name: *const c_char) -> *mut c_void;
    fn CreateThread(
        security: *const c_void,
        stack: usize,
        start: extern "system" fn(*mut c_void) -> u32,
        parameter: *mut c_void,
        flags: u32,
        id: *mut u32,
    ) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn DisableThreadLibraryCalls(module: Module) -> i32;
}

/// Windows' own library, by its full path: the name alone would lead back here.
fn load_original() -> Module {
    let mut folder = [0; 260];
    // SAFETY: the buffer is as long as it says, and the path ends with a zero.
    unsafe {
        let length = GetSystemDirectoryW(folder.as_mut_ptr(), 260) as usize;
        if length == 0 || length >= folder.len() {
            return null_mut();
        }
        let mut path = folder[..length].to_vec();
        path.extend("\\version.dll\0".encode_utf16());
        LoadLibraryW(path.as_ptr())
    }
}

/// A function of the original, or null. `name` ends with a zero.
fn find(name: &str) -> *mut c_void {
    // Loaded when it is first needed, as nothing may be loaded while Windows loads this file.
    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    let mut module = ORIGINAL.load(Ordering::Acquire);
    if module == 0 {
        // Not under a lock: a library that asks while Windows loads it would wait for this thread, and this
        // thread for Windows. Loading it twice does no harm.
        module = load_original() as usize;
        if module == 0 {
            return null_mut();
        }
        ORIGINAL.store(module, Ordering::Release);
    }
    // SAFETY: the module is never unloaded.
    unsafe { GetProcAddress(module as Module, name.as_ptr().cast()) }
}

/// Every argument and result is a number or an address, so their real types do not matter.
macro_rules! pass_on {
    ($($name:ident($($argument:ident),*);)*) => {$(
        #[no_mangle]
        pub unsafe extern "system" fn $name($($argument: usize),*) -> usize {
            let original = find(concat!(stringify!($name), "\0"));
            if original.is_null() {
                return 0;
            }
            let original: unsafe extern "system" fn($(pass_on!(@type $argument)),*) -> usize =
                std::mem::transmute(original);
            original($($argument),*)
        }
    )*};
    (@type $argument:ident) => { usize };
}

pass_on! {
    GetFileVersionInfoA(a, b, c, d);
    GetFileVersionInfoW(a, b, c, d);
    GetFileVersionInfoByHandle(a, b, c, d);
    GetFileVersionInfoExA(a, b, c, d, e);
    GetFileVersionInfoExW(a, b, c, d, e);
    GetFileVersionInfoSizeA(a, b);
    GetFileVersionInfoSizeW(a, b);
    GetFileVersionInfoSizeExA(a, b, c);
    GetFileVersionInfoSizeExW(a, b, c);
    VerFindFileA(a, b, c, d, e, f, g, h);
    VerFindFileW(a, b, c, d, e, f, g, h);
    VerInstallFileA(a, b, c, d, e, f, g, h);
    VerInstallFileW(a, b, c, d, e, f, g, h);
    VerLanguageNameA(a, b, c);
    VerLanguageNameW(a, b, c);
    VerQueryValueA(a, b, c, d);
    VerQueryValueW(a, b, c, d);
}

/// SnowMan tells its own file from others by this name.
#[no_mangle]
pub extern "system" fn SnowManStarter() -> u32 {
    1
}

/// The path of the game's program. `None` in any other program of the folder, which loads this file too.
fn find_game() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let is_game = program
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(OsStr::new("SnowRunner.exe")));
    is_game.then_some(program)
}

fn start_snowman() -> Option<Child> {
    let text = std::fs::read_to_string(find_game()?.with_file_name(PROGRAM_NAME)).ok()?;
    let program = Path::new(text.trim());
    Command::new(program)
        .arg("--background")
        .current_dir(program.parent()?)
        .creation_flags(DETACHED | OWN_GROUP)
        .spawn()
        .ok()
}

extern "system" fn run_thread(_: *mut c_void) -> u32 {
    // Whatever happens, the game goes on.
    let _ = std::panic::catch_unwind(start_snowman);
    0
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(module: Module, reason: u32, _: *mut c_void) -> i32 {
    if reason == PROCESS_ATTACH {
        DisableThreadLibraryCalls(module);
        // Another program could unload this file while the thread still runs.
        if find_game().is_some() {
            // It begins once Windows has loaded everything. Starting a program in here could hang.
            let thread = CreateThread(null(), 0, run_thread, null_mut(), 0, null_mut());
            if !thread.is_null() {
                CloseHandle(thread);
            }
        }
    }
    1
}
