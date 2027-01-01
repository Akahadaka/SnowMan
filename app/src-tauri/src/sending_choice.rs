//! Whether SnowMan may send a kind of data: the player's choice, and which notice about it was on screen.
//! Usage data and crash reports each have a file with this.

use crate::deploy;
use crate::error::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

/// How often to try if something else, such as a virus scanner, has the file open.
const ATTEMPTS: usize = 5;
pub const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 100 });

/// What the file holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub is_on: bool,
    /// The numbers of the last notice that was on screen, and of the last that was answered.
    pub notice_shown: u32,
    pub notice_answered: u32,
    /// The random id that the data is sent under. Crash reports never have one.
    pub id: Option<String>,
}

impl Choice {
    pub fn new(is_on: bool) -> Self {
        Self {
            is_on,
            notice_shown: 0,
            notice_answered: 0,
            id: None,
        }
    }

    /// `of_new_player` is the switch while there is no file. Off if the file cannot be read or understood,
    /// because that may be what it said.
    pub fn read(path: &Path, of_new_player: impl FnOnce() -> bool) -> Self {
        let bytes = patiently(|| match fs::read(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            other => other.map(Some),
        });
        match bytes {
            Ok(None) => Self::new(of_new_player()),
            Ok(Some(bytes)) => serde_json::from_slice(&bytes).unwrap_or_else(|_| Self::new(false)),
            Err(_) => Self::new(false),
        }
    }

    /// Replaces the file.
    pub fn write(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec(self).context(|| "Cannot save the choice")?;
        patiently(|| deploy::write_atomic(path, &bytes))
    }

    /// As `write`, for a switch that has to be off at the next start whatever happens. `what` is off.
    pub fn write_off(&self, path: &Path, what: &str) -> Result<()> {
        self.write(path)
            // An empty file means off as well.
            .or_else(|_| patiently(|| fs::File::create(path)?.sync_all()))
            .map_err(|_| {
                format!("{what} off, but your choice could not be saved. It lasts only until SnowMan is closed.")
            })
    }

    /// As `write`, for a switch that is only on once that is saved: the next start would not know of it.
    pub fn write_on(&self, path: &Path) -> Result<()> {
        self.write(path).map_err(|_| {
            "Your choice could not be saved, so nothing has changed. Try again in a moment.".into()
        })
    }

    /// Whoever has used the switch has seen the current notice too.
    pub fn answer(&mut self, is_on: bool, notice: u32) {
        self.is_on = is_on;
        self.notice_shown = self.notice_shown.max(notice);
        self.notice_answered = self.notice_answered.max(notice);
    }
}

/// Tries again for a moment after an error.
fn patiently<T, E>(
    mut work: impl FnMut() -> std::result::Result<T, E>,
) -> std::result::Result<T, E> {
    for _ in 1..ATTEMPTS {
        if let Ok(done) = work() {
            return Ok(done);
        }
        std::thread::sleep(PAUSE);
    }
    work()
}
