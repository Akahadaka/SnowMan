//! Crash reports: where SnowMan's own code failed, sent to Sentry. Everything about them is in here: the switch,
//! the notice, what a report holds and the thread that sends it. The rules are in
//! `plan/spec-28-crash-reports.md`.
//!
//! A report is put together from a fixed list of fields. The text of an error is never one of them, because it
//! can hold a path or a name.

use crate::error::{Context, Result};
use crate::model::CrashReportState;
use crate::sending_choice::Choice;
use crate::telemetry;
use regex::Regex;
use reqwest::blocking::Client;
use sentry::protocol::DebugImage;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FILE: &str = "crash-reports.json";
/// The number of the current notice. Raise it when something new is sent, or somebody new receives it.
const NOTICE: u32 = 1;
/// How many reports a run sends. A fault that comes back all the time says nothing new.
const MOST: usize = 10;
/// How many calls of a stack are sent.
const DEEPEST: usize = 100;
/// How long a request may take.
const LIMIT: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 5000 });
/// How long a panic on the main thread waits for its report, because SnowMan may end then.
const LAST_WAIT: Duration = Duration::from_secs(3);

/// Where the reports go, as the DSN of a Sentry project says.
struct Address {
    url: String,
    key: String,
}

impl Address {
    fn parse(dsn: &str) -> Option<Self> {
        let (scheme, rest) = dsn.trim().split_once("://")?;
        let (key, rest) = rest.split_once('@')?;
        let (server, project) = rest.rsplit_once('/')?;
        let is_complete = ![key, server, project].contains(&"");
        is_complete.then(|| Self {
            url: format!("{scheme}://{server}/api/{project}/envelope/"),
            key: key.into(),
        })
    }
}

/// An error that nothing in the window has caught, as the window describes it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiError {
    name: String,
    /// Angular's number for it.
    code: Option<i32>,
    stack: String,
    /// The ids of the source maps, by the name of the script.
    debug_ids: HashMap<String, String>,
}

pub enum Report {
    Panic(Panic),
    Ui(UiReport),
}

pub struct Panic {
    /// The file and line of the source code.
    place: String,
    /// The addresses of the calls, the innermost first. The server finds out their names.
    calls: Vec<u64>,
}

pub struct UiReport {
    kind: String,
    code: Option<i32>,
    /// The innermost first. Never empty.
    calls: Vec<Call>,
    /// The script and the id of its source map.
    maps: Vec<(String, String)>,
}

struct Call {
    function: Option<String>,
    /// The name of one of SnowMan's own scripts.
    script: String,
    line: u32,
    column: u32,
}

/// A line of a stack as WebView2 writes it, if the call is in one of SnowMan's own scripts.
static CALL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?m)^\s+at (?:((?:new |async )?[\w$.<>]{1,80}) )?\(?http://tauri\.localhost/([\w.-]{1,80}\.js):(\d+):(\d+)\)?$",
    )
    .expect("the pattern is valid")
});
static KIND: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^[A-Za-z]{1,40}$").expect("the pattern is valid"));
static MAP_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$")
        .expect("the pattern is valid")
});

impl Report {
    /// `None` if no call was in SnowMan's own scripts.
    pub fn of_ui(error: UiError) -> Option<Self> {
        let calls: Vec<Call> = CALL
            .captures_iter(&error.stack)
            .take(DEEPEST)
            .filter_map(|call| {
                Some(Call {
                    function: call.get(1).map(|name| name.as_str().into()),
                    script: call[2].into(),
                    line: call[3].parse().ok()?,
                    column: call[4].parse().ok()?,
                })
            })
            .collect();
        if calls.is_empty() {
            return None;
        }
        let scripts: BTreeSet<&String> = calls.iter().map(|call| &call.script).collect();
        let maps = scripts
            .into_iter()
            .filter_map(|script| Some((script.clone(), error.debug_ids.get(script)?.clone())))
            .filter(|(_, id)| MAP_ID.is_match(id))
            .collect();
        let is_plain = KIND.is_match(&error.name);
        Some(Self::Ui(UiReport {
            kind: if is_plain { error.name } else { "Error".into() },
            code: error.code,
            calls,
            maps,
        }))
    }

    fn of_panic(info: &PanicHookInfo) -> Self {
        // The names are left to the server: looking them up here takes long, and needs files that no
        // player has.
        let stack = backtrace::Backtrace::new_unresolved();
        let calls = stack.frames().iter().take(DEEPEST);
        Self::Panic(Panic {
            place: info.location().map_or("unknown".into(), |place| {
                format!("{}:{}", short_place(place.file()), place.line())
            }),
            calls: calls.map(|call| call.ip() as u64).collect(),
        })
    }

    /// Where it happened, which the report also has as its title.
    fn place(&self) -> String {
        match self {
            Self::Panic(panic) => panic.place.clone(),
            Self::Ui(error) => {
                let call = &error.calls[0];
                let place = format!("{}:{}:{}", call.script, call.line, call.column);
                match error.code {
                    Some(code) => format!("NG{:04} in {place}", code.unsigned_abs()),
                    None => place,
                }
            }
        }
    }

    /// All that is sent.
    fn to_event(&self, id: &str) -> Value {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let mut event = json!({
            "event_id": id,
            "timestamp": now.unwrap_or_default().as_secs_f64(),
            "level": "error",
            "release": concat!("snowman@", env!("CARGO_PKG_VERSION")),
            "environment": if cfg!(debug_assertions) { "development" } else { "production" },
            "contexts": { "os": { "name": "Windows", "version": telemetry::windows_version() } },
        });
        let (platform, kind, mechanism, frames, images) = match self {
            Self::Panic(panic) => {
                let frame = |call: &u64| json!({ "instruction_addr": hex(*call) });
                let frames: Vec<Value> = panic.calls.iter().rev().map(frame).collect();
                let images = own_image().into_iter().collect();
                ("native", "panic", "panic", frames, images)
            }
            Self::Ui(error) => {
                let frames = error.calls.iter().rev().map(Call::to_frame).collect();
                let image = |(script, id): &(String, String)| json!({ "type": "sourcemap", "code_file": script_url(script), "debug_id": id });
                let images: Vec<Value> = error.maps.iter().map(image).collect();
                ("javascript", &*error.kind, "angular", frames, images)
            }
        };
        event["platform"] = json!(platform);
        event["exception"] = json!({ "values": [{
            "type": kind,
            "value": self.place(),
            "mechanism": { "type": mechanism, "handled": false },
            "stacktrace": { "frames": frames },
        }] });
        event["debug_meta"] = json!({ "images": images });
        event
    }
}

impl Call {
    fn to_frame(&self) -> Value {
        let url = script_url(&self.script);
        let mut frame = json!({});
        if let Some(function) = &self.function {
            frame["function"] = json!(function);
        }
        frame["abs_path"] = json!(url);
        frame["filename"] = json!(url);
        frame["lineno"] = json!(self.line);
        frame["colno"] = json!(self.column);
        frame["in_app"] = json!(true);
        frame
    }
}

fn script_url(script: &str) -> String {
    format!("http://tauri.localhost/{script}")
}

fn hex(address: u64) -> String {
    format!("{address:#x}")
}

/// The place in the source code without the folders of the computer that built SnowMan.
fn short_place(path: &str) -> String {
    let path = path.replace('\\', "/");
    if let Some((_, in_registry)) = path.split_once("/registry/src/") {
        // The next folder is the name of the registry.
        return in_registry.split_once('/').map_or("", |(_, p)| p).into();
    }
    if let Some((_, in_rust)) = path
        .strip_prefix("/rustc/")
        .and_then(|rest| rest.split_once('/'))
    {
        return in_rust.into();
    }
    if path.starts_with("src/") {
        return path;
    }
    path.rsplit('/').next().unwrap_or_default().into()
}

/// The program itself, as the server needs it to name its calls. The other libraries that are loaded are
/// nobody's business.
fn own_image() -> Option<Value> {
    let here = own_image as *const () as u64;
    let images = sentry::integrations::debug_images::debug_images();
    images.into_iter().find_map(|image| {
        let DebugImage::Symbolic(image) = image else {
            return None;
        };
        let start = image.image_addr.0;
        (start..start + image.image_size).contains(&here).then(|| {
            json!({
                "type": "pe",
                "code_file": "SnowMan.exe",
                "debug_file": "SnowMan.pdb",
                "debug_id": image.id,
                "code_id": image.code_id,
                "image_addr": hex(start),
                "image_size": image.image_size,
                "arch": std::env::consts::ARCH,
            })
        })
    })
}

struct Waiting {
    report: Report,
    /// Which use of the switch it was reported after.
    switched: u32,
    /// Is told when the report has been dealt with.
    done: Option<SyncSender<()>>,
}

struct Shared {
    path: PathBuf,
    /// The notice was on screen in an earlier run. Never changes during a run.
    may_send: bool,
    is_on: AtomicBool,
    /// Goes up whenever the switch is used, so that what waited before is not sent.
    switched: AtomicU32,
    /// Also held while the file is changed. Never taken to report something: that can happen anywhere.
    choice: Mutex<Choice>,
    /// The places that were reported in this run.
    reported: Mutex<BTreeSet<String>>,
    queue: SyncSender<Waiting>,
}

/// Does nothing at all in a SnowMan that has no address to send to.
#[derive(Clone)]
pub struct CrashReports {
    shared: Option<Arc<Shared>>,
}

impl CrashReports {
    pub fn new(data: &Path, dsn: Option<String>) -> Self {
        let address = dsn.and_then(|dsn| Address::parse(&dsn));
        let shared = address.map(|address| {
            let path = data.join(FILE);
            // Who wants no usage data to be sent was promised that nothing else would be either.
            let choice = Choice::read(&path, || {
                Choice::read(&data.join(telemetry::FILE), || true).is_on
            });
            let (queue, waiting) = mpsc::sync_channel(MOST);
            let shared = Arc::new(Shared {
                path,
                may_send: choice.notice_shown >= NOTICE,
                is_on: AtomicBool::new(choice.is_on),
                switched: AtomicU32::default(),
                choice: Mutex::new(choice),
                reported: Mutex::default(),
                queue,
            });
            if shared.may_send {
                let shared = Arc::clone(&shared);
                // Nobody waits for it when SnowMan quits.
                std::thread::spawn(move || shared.send_all(&address, &waiting));
            }
            shared
        });
        Self { shared }
    }

    /// Reports every panic from now on, whatever becomes of it.
    pub fn listen_for_panics(&self) {
        if self.shared.as_ref().is_none_or(|shared| !shared.may_send) {
            return;
        }
        let reports = self.clone();
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            before(info);
            if !reports.is_wanted() {
                return;
            }
            let report = Report::of_panic(info);
            if std::thread::current().name() == Some("main") {
                let (done, is_done) = mpsc::sync_channel(1);
                if reports.queue(report, Some(done)) {
                    let _ = is_done.recv_timeout(LAST_WAIT);
                }
            } else {
                reports.report(report);
            }
        }));
    }

    fn is_wanted(&self) -> bool {
        let shared = self.shared.as_ref();
        shared.is_some_and(|shared| shared.may_send && shared.is_on.load(Ordering::SeqCst))
    }

    /// Never waits and never fails, so it can be called from anywhere.
    pub fn report(&self, report: Report) {
        self.queue(report, None);
    }

    /// Returns whether it will be dealt with.
    fn queue(&self, report: Report, done: Option<SyncSender<()>>) -> bool {
        let Some(shared) = self.shared.as_ref().filter(|_| self.is_wanted()) else {
            return false;
        };
        let switched = shared.switched.load(Ordering::SeqCst);
        // A panic can come at any moment, so it must not wait for a lock.
        let Ok(mut reported) = shared.reported.try_lock() else {
            return false;
        };
        if reported.len() >= MOST || !reported.insert(report.place()) {
            return false;
        }
        drop(reported);
        let waiting = Waiting {
            report,
            switched,
            done,
        };
        shared.queue.try_send(waiting).is_ok()
    }

    /// The notice is on screen. If that cannot be saved, the next run shows it for the first time again.
    pub fn notice_shown(&self) {
        let Some(shared) = &self.shared else {
            return;
        };
        let mut choice = lock(&shared.choice);
        // While it is off, only the player changes the file: it may be one that cannot be read.
        if choice.is_on && choice.notice_shown < NOTICE {
            let next = Choice {
                notice_shown: NOTICE,
                ..choice.clone()
            };
            if next.write(&shared.path).is_ok() {
                *choice = next;
            }
        }
    }

    /// The player's choice, in the notice or in the settings.
    pub fn set_on(&self, is_on: bool) -> Result<()> {
        let Some(shared) = &self.shared else {
            return Ok(());
        };
        if !is_on {
            // First of all, however long the file takes.
            shared.switch(false);
        }
        let mut choice = lock(&shared.choice);
        let mut next = choice.clone();
        next.answer(is_on, NOTICE);
        if is_on {
            next.write_on(&shared.path)?;
        }
        *choice = next;
        // Again, in case it was being switched the other way.
        shared.switch(is_on);
        if is_on {
            return Ok(());
        }
        choice.write_off(&shared.path, "Crash reports are")
    }

    pub fn state(&self) -> Option<CrashReportState> {
        let shared = self.shared.as_ref()?;
        let choice = lock(&shared.choice);
        Some(CrashReportState {
            is_on: choice.is_on,
            is_sending: choice.is_on && shared.may_send,
            is_notice_due: choice.is_on && choice.notice_answered < NOTICE,
        })
    }
}

impl Shared {
    fn switch(&self, is_on: bool) {
        self.is_on.store(is_on, Ordering::SeqCst);
        self.switched.fetch_add(1, Ordering::SeqCst);
    }

    /// Sends reports for as long as SnowMan runs. One that fails is lost, and nobody is told.
    fn send_all(&self, address: &Address, waiting: &Receiver<Waiting>) {
        let Ok(client) = Client::builder().timeout(LIMIT).build() else {
            return;
        };
        for Waiting {
            report,
            switched,
            done,
        } in waiting
        {
            if self.is_on.load(Ordering::SeqCst) && self.switched.load(Ordering::SeqCst) == switched
            {
                let _ = send(&client, address, &report);
            }
            if let Some(done) = done {
                let _ = done.try_send(());
            }
        }
    }
}

fn send(client: &Client, address: &Address, report: &Report) -> Result<()> {
    let id = report_id()?;
    let event = report.to_event(&id).to_string();
    let header = json!({ "event_id": id });
    let item = json!({ "type": "event", "length": event.len() });
    let key = &address.key;
    let auth = format!("Sentry sentry_version=7, sentry_client=snowman/1, sentry_key={key}");
    client
        .post(&address.url)
        .header("Content-Type", "application/x-sentry-envelope")
        .header("X-Sentry-Auth", auth)
        .body(format!("{header}\n{item}\n{event}\n"))
        .send()
        .context(|| "The report was not sent")?;
    Ok(())
}

/// Random, and new for each report.
fn report_id() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).context(|| "Windows gave no random number")?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "crash_reports_tests.rs"]
mod tests;
