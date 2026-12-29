use std::path::PathBuf;
use std::process::Command;

fn main() {
    build_starter();
    tauri_build::build()
}

/// Compiles the library that starts SnowMan together with the game from Epic. `src/game_starter.rs`
/// contains the result.
fn build_starter() {
    const SOURCE: &str = "starter/starter.rs";
    println!("cargo:rerun-if-changed={SOURCE}");
    let env = |name: &str| std::env::var_os(name).unwrap_or_else(|| panic!("cargo sets {name}"));
    let library = PathBuf::from(env("OUT_DIR")).join("snowman_starter.dll");
    // Only the game on Windows has a use for it.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        std::fs::write(&library, "").expect("OUT_DIR can be written");
        return;
    }
    let result = Command::new(env("RUSTC"))
        .args(["--crate-name", "snowman_starter", "--crate-type", "cdylib"])
        .args(["--edition", "2021", "-C", "opt-level=z", "-C", "lto=fat"])
        .args(["-C", "codegen-units=1", "-C", "strip=symbols"])
        // The player's computer may not have the C runtime.
        .args(["-C", "target-feature=+crt-static"])
        .arg("--target")
        .arg(env("TARGET"))
        .arg("-o")
        .arg(&library)
        .arg(SOURCE)
        .output();
    match result {
        Ok(output) if output.status.success() => {}
        Ok(output) => panic!(
            "{SOURCE} could not be compiled:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(error) => panic!("The compiler for {SOURCE} could not be started: {error}"),
    }
}
