//! SnowMan without a window: when it may quit, and how it is started together with the game.

use crate::error::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Starts SnowMan without a window, to look after the saves of one game session.
pub const BACKGROUND: &str = "--background";
/// Has it wait for the next game too, for as long as Windows runs.
pub const STAY: &str = "--stay";
/// How long a start without a window waits for a game. Steam can update the game first.
const WAIT_FOR_GAME: Duration = Duration::from_secs(600);

/// What SnowMan was started with.
#[derive(Debug, Default, PartialEq)]
pub struct Arguments {
    pub is_background: bool,
    pub must_stay: bool,
    /// Profile files to open.
    pub files: Vec<PathBuf>,
}

impl Arguments {
    /// `arguments` are without the program itself.
    pub fn read(arguments: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut read = Self::default();
        for argument in arguments {
            match argument.to_str() {
                Some(BACKGROUND) => read.is_background = true,
                Some(STAY) => read.must_stay = true,
                // One that a later version knows.
                Some(text) if text.starts_with("--") => {}
                _ => read.files.push(argument),
            }
        }
        read
    }
}

/// Why SnowMan may have to go on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Need {
    pub has_window: bool,
    /// A game runs, or a session is open.
    pub is_playing: bool,
    /// Saves are being copied or put back.
    pub has_save_work: bool,
}

/// Decides when SnowMan without a window has nothing left to do.
pub struct Unattended {
    must_stay: bool,
    /// Until when to wait for a game. `None` once there was one, or a window.
    waits_until: Option<Instant>,
}

impl Unattended {
    pub fn new(arguments: &Arguments, now: Instant) -> Self {
        let waits = arguments.is_background && !arguments.must_stay;
        Self {
            must_stay: arguments.is_background && arguments.must_stay,
            waits_until: waits.then(|| now + WAIT_FOR_GAME),
        }
    }

    /// SnowMan was started again while it runs, for example by Steam's launch option.
    pub fn join(&mut self, arguments: &Arguments, now: Instant) {
        let new = Self::new(arguments, now);
        self.must_stay |= new.must_stay;
        self.waits_until = new.waits_until.or(self.waits_until);
    }

    /// Asked every few seconds.
    pub fn may_quit(&mut self, need: Need, now: Instant) -> bool {
        // Not for saves: those that are not stored yet are copied right after the start.
        if need.has_window || need.is_playing {
            self.waits_until = None;
            return false;
        }
        let is_waiting = self.waits_until.is_some_and(|until| now < until);
        !need.has_save_work && !self.must_stay && !is_waiting
    }
}

/// The line for Steam's launch options. It goes through `cmd`, because the game has to start as well
/// when SnowMan was moved or removed.
pub fn steam_launch_option(program: &Path) -> String {
    let program = program.display();
    format!("cmd /c (if exist \"{program}\" start \"\" \"{program}\" {BACKGROUND}) & %command%")
}

#[cfg(windows)]
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// The uninstaller removes it by this name too, see `installer-hooks.nsh`.
const RUN_NAME: &str = "SnowMan";

fn run_command(program: &Path) -> String {
    format!("\"{}\" {BACKGROUND} {STAY}", program.display())
}

#[cfg(windows)]
pub fn is_started_with_windows() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<String, _>(RUN_NAME))
        .is_ok()
}

#[cfg(windows)]
pub fn start_with_windows(program: &Path, is_wanted: bool) -> Result<()> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(RUN)
        .context(|| "Windows does not allow the change")?;
    if is_wanted {
        return key
            .set_value(RUN_NAME, &run_command(program))
            .context(|| "Windows does not allow the change");
    }
    match key.delete_value(RUN_NAME) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).context(|| "Windows does not allow the change")
        }
        _ => Ok(()),
    }
}

#[cfg(not(windows))]
pub fn is_started_with_windows() -> bool {
    false
}

#[cfg(not(windows))]
pub fn start_with_windows(_program: &Path, _is_wanted: bool) -> Result<()> {
    Err("Only Windows can do this.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(arguments: &[&str]) -> Arguments {
        Arguments::read(arguments.iter().map(PathBuf::from))
    }

    const NOTHING: Need = Need {
        has_window: false,
        is_playing: false,
        has_save_work: false,
    };
    const WINDOW: Need = Need {
        has_window: true,
        ..NOTHING
    };
    const GAME: Need = Need {
        is_playing: true,
        has_save_work: true,
        ..NOTHING
    };
    const SAVES: Need = Need {
        has_save_work: true,
        ..NOTHING
    };

    #[test]
    fn options_are_not_taken_for_profile_files() {
        assert_eq!(read(&[]), Arguments::default());
        let both = read(&["--background", "C:\\Co-op.snowman", "--later"]);
        assert!(both.is_background && !both.must_stay);
        assert_eq!(both.files, [PathBuf::from("C:\\Co-op.snowman")]);
        assert!(read(&["--background", "--stay"]).must_stay);
    }

    #[test]
    fn quits_once_the_window_is_closed_and_all_is_done() {
        let now = Instant::now();
        let mut normal = Unattended::new(&read(&[]), now);
        assert!(!normal.may_quit(WINDOW, now));
        assert!(!normal.may_quit(GAME, now), "the game runs");
        assert!(normal.may_quit(NOTHING, now));
    }

    #[test]
    fn a_start_with_the_game_waits_for_it_but_not_for_ever() {
        let now = Instant::now();
        let mut background = Unattended::new(&read(&[BACKGROUND]), now);
        assert!(!background.may_quit(NOTHING, now));
        // Copies what is not stored yet, which says nothing about the game.
        assert!(!background.may_quit(SAVES, now));
        assert!(!background.may_quit(NOTHING, now + WAIT_FOR_GAME / 2));
        assert!(background.may_quit(NOTHING, now + WAIT_FOR_GAME));

        let mut background = Unattended::new(&read(&[BACKGROUND]), now);
        assert!(!background.may_quit(GAME, now));
        assert!(!background.may_quit(SAVES, now), "its last save");
        assert!(background.may_quit(NOTHING, now), "it has closed");
    }

    #[test]
    fn a_second_start_in_the_background_counts_for_the_first() {
        let now = Instant::now();
        let mut normal = Unattended::new(&read(&[]), now);
        normal.join(&read(&[BACKGROUND]), now);
        assert!(!normal.may_quit(NOTHING, now));
        normal.join(&read(&["a.snowman"]), now);
        assert!(!normal.may_quit(NOTHING, now));
        assert!(normal.may_quit(NOTHING, now + WAIT_FOR_GAME));
        normal.join(&read(&[BACKGROUND, STAY]), now);
        assert!(!normal.may_quit(NOTHING, now + WAIT_FOR_GAME));
    }

    #[test]
    fn a_start_with_windows_stays() {
        let now = Instant::now();
        let mut stays = Unattended::new(&read(&[BACKGROUND, STAY]), now);
        assert!(!stays.may_quit(GAME, now));
        assert!(!stays.may_quit(NOTHING, now + WAIT_FOR_GAME * 100));
    }

    #[test]
    fn the_game_also_starts_without_snowman() {
        let dir = tempfile::tempdir().unwrap();
        let marks = [dir.path().join("snowman.txt"), dir.path().join("game.txt")];
        // Stand-ins that write a file each; a name with a space, as in Program Files.
        let script = |name: &str, mark: &Path| {
            let path = dir.path().join(name);
            let text = format!("@echo %* > \"{}\"\r\n@exit\r\n", mark.display());
            std::fs::write(&path, text).unwrap();
            path
        };
        let snowman = script("Snow Man.cmd", &marks[0]);
        let game = script("The Game.cmd", &marks[1]);
        let start = || {
            use std::os::windows::process::CommandExt;
            let line = steam_launch_option(&snowman);
            let line = line.replace("%command%", &format!("\"{}\" -epic", game.display()));
            let line = line.strip_prefix("cmd ").unwrap().to_string();
            let mut command = std::process::Command::new("cmd");
            command.raw_arg(line).creation_flags(0x0800_0000);
            assert!(command.status().unwrap().success());
        };
        start();
        let started = Instant::now();
        while !marks[0].exists() && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(100));
        let text = |path: &Path| std::fs::read_to_string(path).unwrap();
        assert_eq!(text(&marks[0]).trim(), BACKGROUND);
        assert_eq!(text(&marks[1]).trim(), "-epic");

        std::fs::remove_file(&snowman).unwrap();
        std::fs::remove_file(&marks[1]).unwrap();
        start();
        assert!(marks[1].exists());
    }

    #[test]
    fn windows_gets_a_quoted_path() {
        let command = run_command(Path::new("C:\\Program Files\\SnowMan\\SnowMan.exe"));
        assert_eq!(
            command,
            "\"C:\\Program Files\\SnowMan\\SnowMan.exe\" --background --stay"
        );
    }
}
