#![allow(non_snake_case, clippy::missing_safety_doc)]
//! Starts SnowMan together with the game, and passes everything else on to Windows' own version.dll.
use std::ffi::{c_char, c_void, OsString};
use std::os::windows::{ffi::OsStringExt, process::CommandExt};
use std::path::PathBuf;
use std::sync::OnceLock;
#[link(name = "kernel32")]
extern "system" {
    fn GetSystemDirectoryW(b: *mut u16, n: u32) -> u32;
    fn LoadLibraryW(n: *const u16) -> *mut c_void;
    fn GetProcAddress(m: *mut c_void, n: *const c_char) -> *mut c_void;
    fn CreateThread(a: *mut c_void, s: usize, f: extern "system" fn(*mut c_void) -> u32, p: *mut c_void, c: u32, i: *mut u32) -> *mut c_void;
    fn CloseHandle(h: *mut c_void) -> i32;
    fn DisableThreadLibraryCalls(m: *mut c_void) -> i32;
}
static REAL: OnceLock<usize> = OnceLock::new();
fn real(name: &[u8]) -> *mut c_void {
    let m = *REAL.get_or_init(|| unsafe {
        let mut b = [0u16; 300];
        let n = GetSystemDirectoryW(b.as_mut_ptr(), 280) as usize;
        for (i, c) in "\\version.dll\0".encode_utf16().enumerate() { b[n + i] = c; }
        LoadLibraryW(b.as_ptr()) as usize
    });
    if m == 0 { return std::ptr::null_mut(); }
    unsafe { GetProcAddress(m as _, name.as_ptr() as _) }
}
macro_rules! pass { ($($f:ident($($a:ident),*);)*) => {$(
    #[no_mangle] pub unsafe extern "system" fn $f($($a: usize),*) -> usize {
        let p = real(concat!(stringify!($f), "\0").as_bytes());
        if p.is_null() { return 0; }
        let f: unsafe extern "system" fn($(pass!(@t $a)),*) -> usize = std::mem::transmute(p);
        f($($a),*)
    })*};
    (@t $a:ident) => { usize };
}
pass! {
    GetFileVersionInfoA(a,b,c,d); GetFileVersionInfoW(a,b,c,d); GetFileVersionInfoByHandle(a,b,c,d);
    GetFileVersionInfoExA(a,b,c,d,e); GetFileVersionInfoExW(a,b,c,d,e);
    GetFileVersionInfoSizeA(a,b); GetFileVersionInfoSizeW(a,b);
    GetFileVersionInfoSizeExA(a,b,c); GetFileVersionInfoSizeExW(a,b,c);
    VerFindFileA(a,b,c,d,e,f,g,h); VerFindFileW(a,b,c,d,e,f,g,h);
    VerInstallFileA(a,b,c,d,e,f,g,h); VerInstallFileW(a,b,c,d,e,f,g,h);
    VerLanguageNameA(a,b,c); VerLanguageNameW(a,b,c);
    VerQueryValueA(a,b,c,d); VerQueryValueW(a,b,c,d);
}
extern "system" fn start(_: *mut c_void) -> u32 {
    let _ = std::panic::catch_unwind(|| {
        let exe = std::env::current_exe().ok()?;
        // Other programs in this folder load this file too.
        if !exe.file_name()?.eq_ignore_ascii_case("SnowRunner.exe") { return None; }
        let line = std::fs::read(exe.with_file_name("snowman-starter.txt")).ok()?;
        let wide: Vec<u16> = String::from_utf8(line).ok()?.trim().encode_utf16().collect();
        let program = PathBuf::from(OsString::from_wide(&wide));
        let folder = program.parent()?.to_path_buf();
        std::process::Command::new(&program).arg("--background").current_dir(folder)
            .creation_flags(0x0000_0208) // detached, own process group
            .spawn().ok()
    });
    0
}
#[no_mangle]
pub unsafe extern "system" fn DllMain(m: *mut c_void, reason: u32, _: *mut c_void) -> i32 {
    if reason == 1 {
        DisableThreadLibraryCalls(m);
        // The thread runs once Windows has loaded everything. Starting programs in here could hang.
        let t = CreateThread(std::ptr::null_mut(), 0, start, std::ptr::null_mut(), 0, std::ptr::null_mut());
        if !t.is_null() { CloseHandle(t); }
    }
    1
}
