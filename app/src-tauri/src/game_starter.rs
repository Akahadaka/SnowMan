//! Has the game from Epic start SnowMan, with a small library in the folder of the game. The source of that
//! is `starter/starter.rs`, and the design is in `plan/spec-23-epic-starter.md`.

use crate::error::{Context, Result};
use crate::{game, pe};
use serde_json::Value;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Compiled by `build.rs`.
static LIBRARY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/snowman_starter.dll"));
/// The game loads a library of this name at its start, and has none of its own.
const LIBRARY_NAME: &str = "version.dll";
/// Holds the path of the program to start. The library knows the name too.
const PROGRAM_NAME: &str = "snowman-starter.txt";
/// A function that only SnowMan's library has.
const MARK: &str = "SnowManStarter";

const FOREIGN: &str = "The game's folder already has a version.dll that is not from SnowMan, so SnowMan cannot add its own.";

/// Whether a file is a starter, of whatever version of SnowMan.
pub fn is_starter(path: &Path) -> bool {
    fs::read(path).is_ok_and(|bytes| pe::exports(&bytes).contains(MARK))
}

/// Whether the starter is in the folder of a game.
pub fn is_in(bin: &Path) -> bool {
    is_starter(&bin.join(LIBRARY_NAME))
}

/// Whether the text that belongs to a starter is there. It stays when the library of a mod takes the
/// place of the starter for a session.
pub fn has_text(bin: &Path) -> bool {
    bin.join(PROGRAM_NAME).is_file()
}

/// Why the starter cannot be put into a folder. Empty if it can.
pub fn find_problem(bin: &Path) -> &'static str {
    if bin.join(LIBRARY_NAME).exists() && !is_in(bin) {
        FOREIGN
    } else {
        ""
    }
}

/// Replaces a file in one step, so that the game never finds half of it.
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".snowman-tmp");
    let temp = path.with_file_name(name);
    let result = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn remove(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn cannot_change(bin: &Path) -> String {
    format!(
        "SnowMan cannot change its files in {}. Check whether you may write there, and whether an antivirus program prevents it",
        bin.display()
    )
}

/// Has the game in `bin` start `program`.
pub fn put_in(bin: &Path, program: &Path) -> Result<()> {
    let problem = find_problem(bin);
    if !problem.is_empty() {
        return Err(problem.into());
    }
    let named = program
        .to_str()
        .ok_or("The path of SnowMan has characters that cannot be stored.")?;
    let result = write(&bin.join(PROGRAM_NAME), named.as_bytes())
        .and_then(|()| write(&bin.join(LIBRARY_NAME), LIBRARY));
    if result.is_err() && !is_in(bin) {
        let _ = remove(&bin.join(PROGRAM_NAME));
    }
    result.context(|| cannot_change(bin))
}

/// Removes the starter, and nothing of anybody else.
pub fn take_out(bin: &Path) -> Result<()> {
    let library = if is_in(bin) {
        remove(&bin.join(LIBRARY_NAME))
    } else {
        Ok(())
    };
    // Also if the library is in use: without the text it does nothing.
    let text = remove(&bin.join(PROGRAM_NAME));
    library.and(text).context(|| cannot_change(bin))
}

/// The program that the starter in a folder starts.
fn read_program(bin: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(bin.join(PROGRAM_NAME)).ok()?;
    Some(text.trim().into())
}

fn is_same(one: &Path, other: &Path) -> bool {
    game::resolve(one) == game::resolve(other)
}

/// Whether the starter belongs to another SnowMan, which looks after it.
fn is_of_another(bin: &Path, program: &Path) -> bool {
    read_program(bin).is_some_and(|named| named.is_file() && !is_same(&named, program))
}

/// Brings a starter up to date with this SnowMan. Returns whether it had to be changed.
pub fn renew(bin: &Path, program: &Path) -> Result<bool> {
    if !is_in(bin) || is_of_another(bin, program) {
        return Ok(false);
    }
    let is_current = fs::read(bin.join(LIBRARY_NAME)).is_ok_and(|bytes| bytes == LIBRARY);
    if is_current && read_program(bin).is_some_and(|named| is_same(&named, program)) {
        return Ok(false);
    }
    put_in(bin, program).map(|()| true)
}

/// The folders of the games in SnowMan's list. Another SnowMan can be using its data, which is therefore
/// only read here, and not brought up to date.
pub fn list_folders(data: &Path) -> Vec<String> {
    let state = fs::read(data.join("state.json")).unwrap_or_default();
    let state: Value = serde_json::from_slice(&state).unwrap_or_default();
    let list = state["installations"].as_array().into_iter().flatten();
    list.filter_map(|item| item["installPath"].as_str().map(String::from))
        .collect()
}

/// Removes all starters of `program`, which is about to be uninstalled.
pub fn remove_all(install_paths: &[String], program: &Path) {
    for folders in install_paths.iter().filter_map(|p| game::folders(p).ok()) {
        if !is_of_another(&folders.bin, program) {
            // Nobody is left to tell about an error.
            let _ = take_out(&folders.bin);
        }
    }
}

#[cfg(test)]
#[path = "game_starter_tests.rs"]
pub mod tests;
