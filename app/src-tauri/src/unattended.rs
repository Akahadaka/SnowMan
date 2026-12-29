//! SnowMan without a window: when it may quit, and how it is started together with the game.

use crate::error::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Starts SnowMan without a window, to look after the saves of one game session.
pub const BACKGROUND: &str = "--background";
/// Has it wait for the next game too, for as long as Windows runs.
pub const STAY: &str = "--stay";
/// Removes what starts SnowMan from the games' folders, and does nothing else. For the uninstaller, see
/// `installer-hooks.nsh`.
const REMOVE_STARTERS: &str = "--remove-starters";
/// How long a start without a window waits for a game. Steam can update the game first.
const WAIT_FOR_GAME: Duration = Duration::from_secs(600);

/// What SnowMan was started with.
#[derive(Debug, Default, PartialEq)]
pub struct Arguments {
    pub is_background: bool,
    pub must_stay: bool,
    pub must_remove_starters: bool,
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
                Some(REMOVE_STARTERS) => read.must_remove_starters = true,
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

    /// The player has switched starting with Windows on or off.
    pub fn set_stay(&mut self, must_stay: bool) {
        self.must_stay = must_stay;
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

/// Under this name in the registry. The uninstaller knows it too, see `installer-hooks.nsh`.
const RUN_NAME: &str = "SnowMan";
/// Exists for as long as the player wants SnowMan to start with Windows. The uninstaller knows the name.
const WISH: &str = "start-with-windows";

fn run_command(program: &Path) -> String {
    format!("\"{}\" {BACKGROUND} {STAY}", program.display())
}

/// Has Windows start SnowMan when the player signs in.
pub struct WindowsStart {
    /// Keys of the current user in the registry.
    run: String,
    /// Where Windows notes what the player has switched off in Task Manager or in Settings.
    approved: String,
    wish: PathBuf,
}

impl WindowsStart {
    pub fn new(data: &Path) -> Self {
        let key = |name: &str| format!("Software\\Microsoft\\Windows\\CurrentVersion\\{name}");
        Self {
            run: key("Run"),
            approved: key("Explorer\\StartupApproved\\Run"),
            wish: data.join(WISH),
        }
    }
}

const NOT_ALLOWED: &str = "Windows does not allow the change";

/// That there is nothing to remove is fine.
fn unless_missing(result: std::io::Result<()>) -> Result<()> {
    match result {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).context(|| NOT_ALLOWED)
        }
        _ => Ok(()),
    }
}

#[cfg(windows)]
impl WindowsStart {
    fn open(&self, key: &str) -> std::io::Result<winreg::RegKey> {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
        winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(key, KEY_READ | KEY_WRITE)
    }

    fn has_entry(&self) -> bool {
        let command = self.open(&self.run);
        command.and_then(|key| key.get_raw_value(RUN_NAME)).is_ok()
    }

    /// Whether Windows will do it: there is an entry, and the player has not switched that off in Windows.
    pub fn is_on(&self) -> bool {
        let mark = self.open(&self.approved);
        let mark = mark.and_then(|key| key.get_raw_value(RUN_NAME));
        // Windows writes an even first byte for on, and an odd one for off.
        let is_off = mark.is_ok_and(|mark| mark.bytes.first().is_some_and(|byte| byte % 2 == 1));
        self.has_entry() && !is_off
    }

    pub fn set(&self, program: &Path, is_wanted: bool) -> Result<()> {
        if is_wanted {
            self.write_entry(program)?;
            // What the player chooses here replaces an earlier choice in Windows.
            unless_missing(
                self.open(&self.approved)
                    .and_then(|key| key.delete_value(RUN_NAME)),
            )?;
            return std::fs::write(&self.wish, "").context(|| "The setting cannot be saved");
        }
        // First, so that the entry cannot come back.
        unless_missing(std::fs::remove_file(&self.wish))?;
        unless_missing(
            self.open(&self.run)
                .and_then(|key| key.delete_value(RUN_NAME)),
        )
    }

    /// Writes the entry again if it is wanted but gone: the setup of a new version uninstalls the old one
    /// first. A choice that the player has made in Windows is stored apart from it, and still counts.
    pub fn renew(&self, program: &Path) -> Result<()> {
        if !self.wish.exists() || self.has_entry() {
            return Ok(());
        }
        self.write_entry(program)
    }

    fn write_entry(&self, program: &Path) -> Result<()> {
        winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .create_subkey(&self.run)
            .and_then(|(key, _)| key.set_value(RUN_NAME, &run_command(program)))
            .context(|| NOT_ALLOWED)
    }
}

#[cfg(not(windows))]
impl WindowsStart {
    pub fn is_on(&self) -> bool {
        false
    }

    pub fn set(&self, _program: &Path, _is_wanted: bool) -> Result<()> {
        Err("Only Windows can do this.".into())
    }

    pub fn renew(&self, _program: &Path) -> Result<()> {
        Ok(())
    }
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
        assert!(!both.must_remove_starters && read(&["--remove-starters"]).must_remove_starters);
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
    fn switching_the_start_with_windows_off_counts_at_once() {
        let now = Instant::now();
        let mut stays = Unattended::new(&read(&[BACKGROUND, STAY]), now);
        stays.set_stay(false);
        assert!(!stays.may_quit(GAME, now), "not in the middle of a game");
        assert!(stays.may_quit(NOTHING, now));
        stays.set_stay(true);
        assert!(!stays.may_quit(NOTHING, now));
    }

    /// Keys of the test's own, never those that Windows reads.
    struct TestKeys {
        root: String,
        dir: tempfile::TempDir,
    }

    impl TestKeys {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let name = dir.path().file_name().unwrap().to_string_lossy();
            let root = format!("Software\\SnowMan test {name}");
            Self { root, dir }
        }

        fn start(&self) -> WindowsStart {
            WindowsStart {
                run: format!("{}\\Run", self.root),
                approved: format!("{}\\Approved", self.root),
                wish: self.dir.path().join(WISH),
            }
        }

        fn key(&self, name: &str) -> winreg::RegKey {
            let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
            let path = format!("{}\\{name}", self.root);
            user.create_subkey(path).unwrap().0
        }

        /// What Task Manager does.
        fn approve(&self, first_byte: u8) {
            let mut bytes = vec![0; 12];
            bytes[0] = first_byte;
            let vtype = winreg::enums::REG_BINARY;
            let value = winreg::RegValue { bytes, vtype };
            self.key("Approved")
                .set_raw_value(RUN_NAME, &value)
                .unwrap();
        }

        fn command(&self) -> Option<String> {
            self.key("Run").get_value(RUN_NAME).ok()
        }

        /// What the uninstaller does, also when it only makes room for a new version.
        fn uninstall(&self) {
            self.key("Run").delete_value(RUN_NAME).unwrap();
        }
    }

    impl Drop for TestKeys {
        fn drop(&mut self) {
            let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
            let _ = user.delete_subkey_all(&self.root);
        }
    }

    #[test]
    fn the_start_with_windows_outlives_an_update() {
        let keys = TestKeys::new();
        let start = keys.start();
        let program = Path::new("C:\\SnowMan.exe");
        start.renew(program).unwrap();
        assert!(!start.is_on(), "nobody has asked for it");
        start.set(program, true).unwrap();
        assert!(start.is_on());
        keys.uninstall();
        assert!(!start.is_on());
        // It can be installed somewhere else.
        let program = Path::new("D:\\SnowMan.exe");
        start.renew(program).unwrap();
        assert_eq!(keys.command(), Some(run_command(program)));
        start.set(program, false).unwrap();
        start.set(program, false).unwrap();
        start.renew(program).unwrap();
        assert!(!start.is_on() && keys.command().is_none());
    }

    #[test]
    fn a_start_that_was_switched_off_in_windows_stays_off() {
        let keys = TestKeys::new();
        let start = keys.start();
        let program = Path::new("C:\\SnowMan.exe");
        start.set(program, true).unwrap();
        keys.approve(2);
        assert!(start.is_on());
        keys.approve(3);
        assert!(!start.is_on());
        keys.uninstall();
        start.renew(program).unwrap();
        assert!(!start.is_on(), "the player's choice in Windows counts");
        // Until the player chooses again, in SnowMan.
        start.set(program, true).unwrap();
        assert!(start.is_on());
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
