//! Usage data: which parts of SnowMan are used, and whether they work. Everything about it is in here: the
//! switch, the notice, the events and the thread that sends them to the relay. The rules are in
//! `plan/spec-26-usage-analytics.md`.

use crate::deploy;
use crate::error::{Context, Result};
use crate::model::{StoreId, UsageData};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const FILE: &str = "usage.json";
/// The number of the current notice. Raise it when something new is sent, or somebody new receives it.
const NOTICE: u32 = 1;
/// How many events can wait.
const WAITING: usize = 50;
/// How long a request may take.
const LIMIT: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 5000 });
/// How often to try if something else, such as a virus scanner, has the file open.
const ATTEMPTS: usize = 5;
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 100 });

/// One thing that happened. It has no text, so neither a path nor a name can get in. The relay knows the
/// same names and values, and refuses all others.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "name", rename_all = "snake_case")]
pub enum Event {
    AppOpened {
        start_mode: StartMode,
        stores: Stores,
        mod_count: ModCount,
    },
    ModInstalled {
        mod_source: ModSource,
        outcome: Outcome,
    },
    GameStarted {
        store: StoreId,
        mods: Mods,
        outcome: Outcome,
    },
    SaveRestored {
        outcome: Outcome,
    },
    ProblemMet {
        area: Area,
    },
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartMode {
    Window,
    Background,
}

/// Where the installations are from.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stores {
    None,
    Steam,
    Epic,
    Both,
    Other,
}

impl Stores {
    /// An installation from no store only counts if there is no other.
    pub fn of(stores: &[StoreId]) -> Self {
        let has = |store| stores.contains(&store);
        match (has(StoreId::Steam), has(StoreId::Epic)) {
            (true, true) => Self::Both,
            (true, false) => Self::Steam,
            (false, true) => Self::Epic,
            (false, false) if stores.is_empty() => Self::None,
            (false, false) => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub enum ModCount {
    #[serde(rename = "0")]
    None,
    #[serde(rename = "1_5")]
    UpTo5,
    #[serde(rename = "6_20")]
    UpTo20,
    #[serde(rename = "21_50")]
    UpTo50,
    #[serde(rename = "over_50")]
    Over50,
}

impl ModCount {
    pub fn of(count: usize) -> Self {
        match count {
            0 => Self::None,
            1..=5 => Self::UpTo5,
            6..=20 => Self::UpTo20,
            21..=50 => Self::UpTo50,
            _ => Self::Over50,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModSource {
    Modio,
    File,
    Game,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mods {
    With,
    Without,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Ok,
    Failed,
}

/// The part of SnowMan that has a problem.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    RestoreGame,
    Catalogue,
    SignIn,
}

/// What `usage.json` holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    is_on: bool,
    /// The numbers of the last notice that was on screen, and of the last that was answered.
    notice_shown: u32,
    notice_answered: u32,
    id: Option<String>,
}

impl Saved {
    fn new(is_on: bool) -> Self {
        Self {
            is_on,
            notice_shown: 0,
            notice_answered: 0,
            id: None,
        }
    }

    /// Off if the file cannot be read or understood, because that may be what it said.
    fn read(path: &Path) -> Self {
        let bytes = patiently(|| match fs::read(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            other => other.map(Some),
        });
        match bytes {
            // A new player.
            Ok(None) => Self::new(true),
            Ok(Some(bytes)) => serde_json::from_slice(&bytes).unwrap_or_else(|_| Self::new(false)),
            Err(_) => Self::new(false),
        }
    }

    /// Replaces the file.
    fn write(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec(self).context(|| "Cannot save the choice")?;
        patiently(|| deploy::write_atomic(path, &bytes))
    }

    /// Whoever has used the switch has seen the notice too.
    fn answer(&mut self, is_on: bool) {
        self.is_on = is_on;
        self.notice_shown = self.notice_shown.max(NOTICE);
        self.notice_answered = self.notice_answered.max(NOTICE);
    }
}

/// An event that has not been sent yet.
struct Waiting {
    /// What it was noted under. There is none before the first request.
    id: Option<String>,
    elapsed_ms: u64,
    event: Event,
}

struct State {
    /// As in the file, unless that could not be written.
    saved: Saved,
    /// The id that was deleted by switching off, for the player to copy.
    former_id: String,
    queue: VecDeque<Waiting>,
    /// When the last event was noted, or SnowMan was started.
    last: Instant,
}

impl State {
    fn stop(&mut self) {
        self.queue.clear();
        self.saved.answer(false);
        if let Some(id) = self.saved.id.take() {
            self.former_id = id;
        }
    }
}

struct Shared {
    path: PathBuf,
    /// The notice was on screen in an earlier run. Never changes during a run, so nothing is sent in the
    /// one that shows it first.
    may_send: bool,
    /// Only held for a moment, never during a request or while the file is written: events are noted while
    /// other locks are held.
    state: Mutex<State>,
    /// Something is in the queue.
    is_noted: Condvar,
    /// Held while the file is changed. Taken before `state`.
    file: Mutex<()>,
}

/// Does nothing at all in a SnowMan that has no relay to send to.
pub struct Telemetry {
    shared: Option<Arc<Shared>>,
}

impl Telemetry {
    pub fn new(data: &Path, address: Option<String>) -> Self {
        let shared = address.map(|address| {
            let path = data.join(FILE);
            let saved = Saved::read(&path);
            let shared = Arc::new(Shared {
                path,
                may_send: saved.notice_shown >= NOTICE,
                state: Mutex::new(State {
                    saved,
                    former_id: String::new(),
                    queue: VecDeque::new(),
                    last: Instant::now(),
                }),
                is_noted: Condvar::new(),
                file: Mutex::default(),
            });
            if shared.may_send {
                let shared = Arc::clone(&shared);
                // Nobody waits for it when SnowMan quits.
                std::thread::spawn(move || shared.send_all(&address));
            }
            shared
        });
        Self { shared }
    }

    /// Never waits and never fails, so it can be called from anywhere.
    pub fn note(&self, event: Event) {
        let Some(shared) = self.shared.as_ref().filter(|s| s.may_send) else {
            return;
        };
        let mut state = lock(&shared.state);
        if !state.saved.is_on || state.queue.len() >= WAITING {
            return;
        }
        let waiting = Waiting {
            id: state.saved.id.clone(),
            elapsed_ms: elapsed_ms(state.last.elapsed()),
            event,
        };
        state.last = Instant::now();
        state.queue.push_back(waiting);
        shared.is_noted.notify_one();
    }

    /// The notice is on screen. If that cannot be saved, the next run shows it for the first time again.
    pub fn notice_shown(&self) {
        if let Some(shared) = &self.shared {
            let _ = shared.change(|saved| saved.notice_shown = saved.notice_shown.max(NOTICE));
        }
    }

    /// The player's choice, in the notice or in the settings.
    pub fn set_on(&self, is_on: bool) -> Result<()> {
        match &self.shared {
            Some(shared) if is_on => shared.switch_on(),
            Some(shared) => shared.switch_off(),
            None => Ok(()),
        }
    }

    pub fn state(&self) -> Option<UsageData> {
        let shared = self.shared.as_ref()?;
        let state = lock(&shared.state);
        let saved = &state.saved;
        Some(UsageData {
            is_on: saved.is_on,
            is_sending: saved.is_on && shared.may_send,
            is_notice_due: saved.is_on && saved.notice_answered < NOTICE,
            id: saved.id.clone().unwrap_or_default(),
            former_id: state.former_id.clone(),
        })
    }
}

impl Shared {
    fn switch_on(&self) -> Result<()> {
        let _file = lock(&self.file);
        let mut next = lock(&self.state).saved.clone();
        next.answer(true);
        // Not before it is saved: the next start would not know of it.
        next.write(&self.path).map_err(|_| {
            "Your choice could not be saved, so nothing has changed. Try again in a moment."
        })?;
        let mut state = lock(&self.state);
        state.saved = next;
        state.former_id.clear();
        Ok(())
    }

    fn switch_off(&self) -> Result<()> {
        // First of all, however long the file takes.
        lock(&self.state).stop();
        let _file = lock(&self.file);
        let next = {
            // Again, in case it was being switched on.
            let mut state = lock(&self.state);
            state.stop();
            state.saved.clone()
        };
        next.write(&self.path)
            // An empty file means off as well.
            .or_else(|_| patiently(|| fs::File::create(&self.path)?.sync_all()))
            .map_err(|_| {
                "Usage data is off, but your choice could not be saved. It lasts only until SnowMan is closed.".into()
            })
    }

    /// Changes something that is not the player's choice. That never happens while the data is off, or a
    /// file that cannot be read would be replaced.
    fn change(&self, change: impl FnOnce(&mut Saved)) -> Result<()> {
        let _file = lock(&self.file);
        let mut next = lock(&self.state).saved.clone();
        if !next.is_on {
            return Ok(());
        }
        change(&mut next);
        next.write(&self.path)?;
        let mut state = lock(&self.state);
        // Otherwise it was switched off meanwhile, which is written next.
        if state.saved.is_on {
            state.saved = next;
        }
        Ok(())
    }

    /// Makes the id, right before it is needed for the first time.
    fn make_id(&self) -> Result<()> {
        let id = format!("{}.{}", random_number()?, random_number()?);
        self.change(|saved| saved.id = Some(id))
    }

    /// Sends events for as long as SnowMan runs. One that fails is lost, and nobody is told.
    fn send_all(&self, address: &str) {
        let client = Client::builder().timeout(LIMIT).build();
        let (Ok(client), Ok(session)) = (client, random_number()) else {
            return;
        };
        let (windows, country) = (windows_version(), country());
        loop {
            let (id, waiting) = self.next();
            let message = Message {
                format: 1,
                client: &id,
                session,
                elapsed_ms: waiting.elapsed_ms,
                version: env!("CARGO_PKG_VERSION"),
                windows,
                country: country.as_deref(),
                event: waiting.event,
            };
            let _ = client.post(address).json(&message).send();
        }
    }

    /// Waits for an event that may be sent now, and says under which id.
    fn next(&self) -> (String, Waiting) {
        loop {
            let mut state = lock(&self.state);
            // Switching off empties the queue, so whatever is in it may be sent.
            while state.queue.is_empty() {
                let woken = self.is_noted.wait(state);
                state = woken.unwrap_or_else(PoisonError::into_inner);
            }
            let Some(id) = state.saved.id.clone() else {
                drop(state);
                if self.make_id().is_err() {
                    // Without one nothing is sent. The next event tries again.
                    lock(&self.state).queue.clear();
                }
                continue;
            };
            let waiting = state.queue.pop_front();
            let is_of_id = |w: &Waiting| w.id.as_ref().is_none_or(|own| *own == id);
            if let Some(waiting) = waiting.filter(is_of_id) {
                return (id, waiting);
            }
        }
    }
}

/// What the relay expects.
#[derive(Serialize)]
struct Message<'a> {
    format: u32,
    client: &'a str,
    session: u32,
    elapsed_ms: u64,
    version: &'a str,
    windows: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    country: Option<&'a str>,
    event: Event,
}

/// The limit keeps a window that is open but not used from counting as use.
fn elapsed_ms(elapsed: Duration) -> u64 {
    let time = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    time.clamp(1, 300_000)
}

/// From 1 to 2^31 - 1.
fn random_number() -> Result<u32> {
    loop {
        let number = getrandom::u32().context(|| "Windows gave no random number")? >> 1;
        if number > 0 {
            return Ok(number);
        }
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Usage data must never be the reason for a crash.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Windows can also name a part of the world, which is a number.
fn as_country(name: &str) -> Option<String> {
    let is_country = name.len() == 2 && name.bytes().all(|b| b.is_ascii_uppercase());
    is_country.then(|| name.into())
}

/// The country or region that is set in Windows.
#[cfg(windows)]
fn country() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultGeoName;
    let mut buffer = [0u16; 16];
    // SAFETY: the length is that of `buffer`.
    let length = unsafe { GetUserDefaultGeoName(buffer.as_mut_ptr(), buffer.len() as i32) };
    // The length includes the zero at the end, and is 0 after an error.
    let length = usize::try_from(length).ok()?.checked_sub(1)?;
    as_country(&String::from_utf16(buffer.get(..length)?).ok()?)
}

#[cfg(not(windows))]
fn country() -> Option<String> {
    as_country("")
}

/// Windows 11 still calls itself 10 and only has a higher build.
fn windows_name(build: &str) -> &'static str {
    match build.parse::<u32>() {
        Ok(22000..) => "11",
        Ok(10240..) => "10",
        _ => "other",
    }
}

#[cfg(windows)]
fn windows_version() -> &'static str {
    let build = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .and_then(|key| key.get_value::<String, _>("CurrentBuildNumber"));
    windows_name(&build.unwrap_or_default())
}

#[cfg(not(windows))]
fn windows_version() -> &'static str {
    windows_name("")
}

#[cfg(test)]
#[path = "telemetry_tests.rs"]
pub mod tests;
