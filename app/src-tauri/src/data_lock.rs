//! Keeps two SnowMen from using the same data. Usually the second only opens the window of the first, but
//! neither sees the other if one of them runs as administrator.

use crate::error::{Context, Result};
use std::fs::{self, File, OpenOptions};
use std::path::Path;
use std::time::{Duration, Instant};

/// Windows says this if another program has the file open.
const SHARING_VIOLATION: i32 = 32;

/// Held for as long as this exists. Windows lets go of it however SnowMan ends.
pub struct DataLock(#[expect(dead_code)] File);

impl DataLock {
    /// Returns `None` if another SnowMan still has it after `patience`. One that is quitting needs a moment.
    pub fn take(data: &Path, patience: Duration) -> Result<Option<Self>> {
        fs::create_dir_all(data).context(|| "Cannot create SnowMan's data folder")?;
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
        let started = Instant::now();
        loop {
            match options.open(data.join("snowman.lock")) {
                Ok(file) => return Ok(Some(Self(file))),
                Err(error) if error.raw_os_error() != Some(SHARING_VIOLATION) => {
                    return Err(error).context(|| "SnowMan's data folder cannot be used");
                }
                Err(_) if started.elapsed() >= patience => return Ok(None),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_snowman_uses_the_data() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("new");
        let take = |patience| DataLock::take(&data, patience).unwrap();
        let first = take(Duration::ZERO).expect("nobody else is there");
        assert!(take(Duration::ZERO).is_none());
        // Started again while the first one is still quitting.
        std::thread::scope(|scope| {
            let next = scope.spawn(|| take(Duration::from_secs(20)));
            drop(first);
            assert!(next.join().unwrap().is_some());
        });
        assert!(take(Duration::ZERO).is_some());
        assert!(DataLock::take(&data.join("snowman.lock"), Duration::ZERO).is_err());
    }
}
