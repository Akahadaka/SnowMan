use super::*;
use crate::sending_choice::PAUSE;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::mpsc::{self, Receiver};

/// What the relay was sent.
pub struct Received {
    /// The first line and the headers, in lower case.
    pub head: String,
    /// The lines as a list, if there are several.
    pub body: Value,
}

/// A pretend relay on this computer.
pub struct Relay {
    address: String,
    received: Receiver<Received>,
}

impl Relay {
    pub fn new() -> Self {
        Self::start(true)
    }

    /// Takes every request and never answers.
    pub fn silent() -> Self {
        Self::start(false)
    }

    fn start(answers: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/usage", listener.local_addr().unwrap());
        let (sender, received) = mpsc::channel();
        std::thread::spawn(move || {
            let mut open = Vec::new();
            for stream in listener.incoming() {
                let mut stream = BufReader::new(stream.unwrap());
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert_ne!(stream.read_line(&mut head).unwrap(), 0);
                }
                let head = head.to_lowercase();
                let length = head.split("content-length: ").nth(1).unwrap();
                let length = length.lines().next().unwrap().parse().unwrap();
                let mut body = vec![0; length];
                stream.read_exact(&mut body).unwrap();
                let body = serde_json::from_slice(&body).unwrap_or_else(|_| {
                    let lines = body.split(|byte| *byte == b'\n').filter(|l| !l.is_empty());
                    lines
                        .map(|l| serde_json::from_slice::<Value>(l).unwrap())
                        .collect()
                });
                if sender.send(Received { head, body }).is_err() {
                    return;
                }
                if answers {
                    let answer = b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n";
                    let _ = stream.get_mut().write_all(answer);
                } else {
                    open.push(stream);
                }
            }
        });
        Self { address, received }
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn next(&self) -> Received {
        let limit = Duration::from_secs(20);
        self.received.recv_timeout(limit).expect("a request")
    }

    pub fn has_more(&self) -> bool {
        self.received.try_recv().is_ok()
    }

    /// SnowMan in a run that may send, because the notice was answered in an earlier one.
    pub fn telemetry(&self, data: &Path) -> Telemetry {
        write(data, &known(None));
        self.run(data)
    }

    fn run(&self, data: &Path) -> Telemetry {
        Telemetry::new(data, Some(self.address.clone()))
    }
}

/// What the file of a player holds who has kept the usage data on.
fn known(id: Option<&str>) -> Value {
    json!({ "isOn": true, "noticeShown": NOTICE, "noticeAnswered": NOTICE, "id": id })
}

fn write(data: &Path, content: &Value) {
    fs::write(data.join(FILE), content.to_string()).unwrap();
}

fn text(data: &Path) -> String {
    fs::read_to_string(data.join(FILE)).unwrap()
}

fn data() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn problem(area: Area) -> Event {
    Event::ProblemMet { area }
}

fn state(telemetry: &Telemetry) -> UsageData {
    telemetry.state().expect("there is an address")
}

/// Waits until the thread has taken every event.
fn wait_until_nothing_waits(telemetry: &Telemetry) {
    let started = Instant::now();
    let shared = telemetry.shared.as_ref().unwrap();
    while !lock(&shared.state).queue.is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(PAUSE);
    }
}

/// Has the file open, and lets others only do what `share` allows: 1 is reading, 2 is writing.
pub fn hold(data: &Path, share: u32) -> File {
    let mut options = File::options();
    let options = options.read(true).share_mode(share);
    options.open(data.join(FILE)).unwrap()
}

/// Keeps the file from being replaced, but not from being emptied. Returns what is in the way.
fn block(data: &Path) -> PathBuf {
    let folder = data.join(FILE).with_extension("tmp");
    fs::create_dir(&folder).unwrap();
    folder
}

#[test]
fn every_event_equals_its_example() {
    let events = [
        Event::AppOpened {
            start_mode: StartMode::Window,
            stores: Stores::of(&[StoreId::Steam, StoreId::Epic]),
            mod_count: ModCount::of(6),
        },
        Event::ModInstalled {
            mod_source: ModSource::Modio,
            outcome: Outcome::Ok,
        },
        Event::GameStarted {
            store: StoreId::Steam,
            mods: Mods::With,
            outcome: Outcome::Ok,
        },
        Event::SaveRestored {
            outcome: Outcome::Failed,
        },
        problem(Area::RestoreGame),
    ];
    let examples: Value =
        serde_json::from_str(include_str!("../../../functions/tests/events.json")).unwrap();
    assert_eq!(serde_json::to_value(events).unwrap(), examples);
}

#[test]
fn every_value_is_called_as_the_relay_expects() {
    use StoreId::{Epic, Other, Steam};
    let counts = [0, 1, 5, 6, 20, 21, 50, 51].map(ModCount::of);
    let stores = [
        Stores::of(&[]),
        Stores::of(&[Steam, Other]),
        Stores::of(&[Other, Epic]),
        Stores::of(&[Epic, Other, Steam]),
        Stores::of(&[Other]),
    ];
    let values = json!([
        [StartMode::Window, StartMode::Background],
        stores,
        counts,
        [ModSource::Modio, ModSource::File, ModSource::Game],
        [Outcome::Ok, Outcome::Failed],
        [Steam, Epic, Other],
        [Mods::With, Mods::Without],
        [Area::RestoreGame, Area::Catalogue, Area::SignIn],
    ]);
    let expected = json!([
        ["window", "background"],
        ["none", "steam", "epic", "both", "other"],
        ["0", "1_5", "1_5", "6_20", "6_20", "21_50", "21_50", "over_50"],
        ["modio", "file", "game"],
        ["ok", "failed"],
        ["steam", "epic", "other"],
        ["with", "without"],
        ["restore_game", "catalogue", "sign_in"],
    ]);
    assert_eq!(values, expected);
}

#[test]
fn nothing_happens_without_an_address() {
    let dir = data();
    let telemetry = Telemetry::new(dir.path(), None);
    telemetry.note(problem(Area::Catalogue));
    telemetry.notice_shown();
    telemetry.set_on(true).unwrap();
    telemetry.set_on(false).unwrap();
    assert_eq!(telemetry.state(), None);
    assert!(telemetry.shared.is_none(), "so there is no thread either");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn the_run_that_first_shows_the_notice_sends_nothing() {
    let (dir, relay) = (data(), Relay::new());
    let data = dir.path();
    // Without a window nobody can see the notice.
    let run = relay.run(data);
    run.note(problem(Area::Catalogue));
    assert!(state(&run).is_on && state(&run).is_notice_due);
    assert!(!state(&run).is_sending);
    assert!(!data.join(FILE).exists());

    // A window that is opened twice in one run.
    let run = relay.run(data);
    for _ in 0..2 {
        run.note(problem(Area::Catalogue));
        run.notice_shown();
        run.note(problem(Area::Catalogue));
    }
    assert!(state(&run).is_notice_due, "until it is answered");
    assert!(!state(&run).is_sending, "not in this run");
    assert_eq!(state(&run).id, "");
    assert!(text(data).contains("\"id\":null"), "{}", text(data));

    let run = relay.run(data);
    assert!(state(&run).is_sending && state(&run).is_notice_due);
    run.note(problem(Area::SignIn));
    run.note(problem(Area::RestoreGame));
    let first = relay.next().body;
    assert_eq!(first["event"]["area"], "sign_in", "the others were dropped");
    let second = relay.next().body;
    let id = first["client"].as_str().unwrap();
    assert_eq!(state(&run).id, id);
    assert!(text(data).contains(id));
    assert_eq!(second["client"], first["client"]);
    assert_eq!(second["session"], first["session"]);

    let run = relay.run(data);
    assert!(state(&run).is_notice_due);
    run.note(problem(Area::SignIn));
    let later = relay.next().body;
    assert_eq!(later["client"], first["client"]);
    assert_ne!(later["session"], first["session"]);
}

#[test]
fn a_message_holds_what_the_relay_expects() {
    let (dir, relay) = (data(), Relay::new());
    let run = relay.telemetry(dir.path());
    run.note(Event::GameStarted {
        store: StoreId::Epic,
        mods: Mods::Without,
        outcome: Outcome::Ok,
    });
    let Received { head, body } = relay.next();
    assert!(head.starts_with("post /usage http/1.1"), "{head}");
    assert!(head.contains("content-type: application/json"), "{head}");
    let client = body["client"].as_str().unwrap();
    let numbers: Vec<u64> = client.split('.').map(|n| n.parse().unwrap()).collect();
    assert_eq!(numbers.len(), 2);
    let session = body["session"].as_u64().unwrap();
    for number in numbers.into_iter().chain([session]) {
        assert!((1..=0x7fff_ffff).contains(&number), "{number}");
    }
    assert!((1..=300_000).contains(&body["elapsed_ms"].as_u64().unwrap()));
    let mut expected = json!({
        "format": 1,
        "client": client,
        "session": session,
        "elapsed_ms": body["elapsed_ms"],
        "version": env!("CARGO_PKG_VERSION"),
        "windows": windows_version(),
        "event": { "name": "game_started", "store": "epic", "mods": "without", "outcome": "ok" }
    });
    if let Some(country) = country() {
        expected["country"] = json!(country);
    }
    assert_eq!(body, expected);
}

#[test]
fn time_counts_from_the_event_before() {
    let (dir, relay) = (data(), Relay::new());
    let run = relay.telemetry(dir.path());
    let pause = Duration::from_millis(200);
    std::thread::sleep(pause);
    let started = Instant::now();
    run.note(problem(Area::Catalogue));
    run.note(problem(Area::Catalogue));
    let most = elapsed_ms(started.elapsed());
    let next = || relay.next().body["elapsed_ms"].as_u64().unwrap();
    assert!(next() >= elapsed_ms(pause), "since the start of SnowMan");
    assert!(next() <= most, "since the first event");
}

#[test]
fn time_is_at_least_something_and_an_idle_window_does_not_count() {
    assert_eq!(elapsed_ms(Duration::ZERO), 1);
    assert_eq!(elapsed_ms(Duration::from_millis(5300)), 5300);
    assert_eq!(elapsed_ms(Duration::from_secs(3600)), 300_000);
}

#[test]
fn only_countries_with_two_letters_are_told() {
    assert_eq!(as_country("CA").as_deref(), Some("CA"));
    // The world and Europe can be chosen in Windows too.
    for other in ["001", "150", "", "ca", "C", "CAN", "É"] {
        assert_eq!(as_country(other), None, "{other}");
    }
}

#[test]
fn windows_is_told_from_its_build() {
    let names = ["9600", "10240", "19045", "22000", "26200", "", "x"].map(windows_name);
    assert_eq!(names, ["other", "10", "10", "11", "11", "other", "other"]);
    assert_ne!(windows_version(), "");
}

#[test]
fn using_the_switch_answers_the_notice() {
    for is_on in [true, false] {
        let (dir, relay) = (data(), Relay::new());
        let run = relay.run(dir.path());
        run.set_on(is_on).unwrap();
        assert_eq!(state(&run).is_on, is_on);
        assert!(!state(&run).is_notice_due);
        run.note(problem(Area::Catalogue));

        let run = relay.run(dir.path());
        assert_eq!(state(&run).is_on, is_on);
        assert!(!state(&run).is_notice_due);
        // It counts as having seen the notice too.
        run.note(problem(Area::SignIn));
        if is_on {
            assert_eq!(relay.next().body["event"]["area"], "sign_in");
        } else {
            run.set_on(true).unwrap();
            run.note(problem(Area::RestoreGame));
            assert_eq!(relay.next().body["event"]["area"], "restore_game");
        }
    }
}

#[test]
fn a_new_notice_is_shown_to_everybody_whose_switch_is_on() {
    let (dir, relay) = (data(), Relay::new());
    let mut content = known(Some("1.2"));
    content["noticeShown"] = json!(NOTICE - 1);
    content["noticeAnswered"] = json!(NOTICE - 1);
    write(dir.path(), &content);
    let run = relay.run(dir.path());
    assert!(state(&run).is_notice_due);
    run.note(problem(Area::Catalogue));
    run.notice_shown();
    let run = relay.run(dir.path());
    run.note(problem(Area::SignIn));
    let body = relay.next().body;
    assert_eq!(body["event"]["area"], "sign_in");
    assert_eq!(body["client"], "1.2");

    content["isOn"] = json!(false);
    write(dir.path(), &content);
    let before = text(dir.path());
    let run = relay.run(dir.path());
    run.notice_shown();
    assert!(!state(&run).is_on && !state(&run).is_notice_due);
    assert_eq!(text(dir.path()), before);
}

#[test]
fn switching_off_drops_what_waits_and_the_id() {
    let (dir, relay) = (data(), Relay::silent());
    let run = relay.telemetry(dir.path());
    run.note(problem(Area::Catalogue));
    let first = relay.next().body;
    let id = first["client"].as_str().unwrap();
    // The first request is still under way.
    run.note(problem(Area::RestoreGame));
    run.note(problem(Area::RestoreGame));
    run.set_on(false).unwrap();
    assert!(!text(dir.path()).contains(id));
    let off = UsageData {
        is_on: false,
        is_sending: false,
        is_notice_due: false,
        id: String::new(),
        former_id: id.into(),
    };
    assert_eq!(state(&run), off);
    run.note(problem(Area::RestoreGame));
    run.set_on(false).unwrap();
    assert_eq!(state(&run), off, "the old id stays on the screen");

    run.set_on(true).unwrap();
    assert_eq!(state(&run).former_id, "");
    run.note(problem(Area::SignIn));
    let next = relay.next().body;
    assert_eq!(next["event"]["area"], "sign_in");
    assert_ne!(next["client"], first["client"]);
    assert_eq!(state(&run).id, next["client"].as_str().unwrap());
    assert!(!relay.has_more());
    run.set_on(false).unwrap();
    // Only this run knows it.
    assert_eq!(state(&relay.run(dir.path())).former_id, "");
}

#[test]
fn switching_off_wins_over_switching_on_at_the_same_time() {
    // The computer that runs the tests can be too busy for the right moment.
    let was_tried = (0..30).any(|_| {
        let (dir, relay) = (data(), Relay::new());
        write(dir.path(), &known(Some("1.2")));
        let run = relay.run(dir.path());
        let shared = run.shared.as_ref().unwrap();
        // Keeps the first one busy until the second has begun.
        let folder = block(dir.path());
        let was_on = std::thread::scope(|scope| {
            let on = scope.spawn(|| run.set_on(true));
            while shared.file.try_lock().is_ok() && !on.is_finished() {
                std::thread::yield_now();
            }
            let off = scope.spawn(|| run.set_on(false));
            while state(&run).is_on {
                std::thread::yield_now();
            }
            fs::remove_dir(folder).unwrap();
            off.join().unwrap().unwrap();
            on.join().unwrap().is_ok()
        });
        assert!(!state(&run).is_on);
        assert!(!state(&relay.run(dir.path())).is_on);
        was_on
    });
    assert!(was_tried);
}

#[test]
fn a_damaged_file_means_off_and_stays_as_it_is() {
    for damaged in ["", "{", "{}", "[1]", "{\"isOn\":\"yes\"}"] {
        let (dir, relay) = (data(), Relay::new());
        fs::write(dir.path().join(FILE), damaged).unwrap();
        let run = relay.run(dir.path());
        assert!(!state(&run).is_on && !state(&run).is_notice_due);
        run.notice_shown();
        run.note(problem(Area::Catalogue));
        assert_eq!(text(dir.path()), damaged);
        // Only the player can change that.
        run.set_on(true).unwrap();
        run.note(problem(Area::Catalogue));
        let run = relay.run(dir.path());
        assert!(state(&run).is_on);
        run.note(problem(Area::SignIn));
        assert_eq!(relay.next().body["event"]["area"], "sign_in");
    }
}

#[test]
fn a_file_that_cannot_be_read_means_off() {
    let (dir, relay) = (data(), Relay::new());
    write(dir.path(), &known(Some("1.2")));
    let before = text(dir.path());
    let held = hold(dir.path(), 0);
    let run = relay.run(dir.path());
    assert!(!state(&run).is_on);
    drop(held);
    run.notice_shown();
    assert_eq!(text(dir.path()), before);
    // A scanner lets go of it in a moment.
    let held = hold(dir.path(), 0);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(PAUSE / 2);
            drop(held);
        });
        assert!(state(&relay.run(dir.path())).is_on);
    });
}

#[test]
fn off_is_kept_although_the_file_cannot_be_replaced() {
    for is_held in [true, false] {
        let (dir, relay) = (data(), Relay::new());
        write(dir.path(), &known(Some("1.2")));
        let run = relay.run(dir.path());
        assert_eq!(state(&run).id, "1.2");
        let held = is_held.then(|| hold(dir.path(), 3));
        if !is_held {
            block(dir.path());
        }
        run.set_on(false).unwrap();
        assert_eq!(state(&run).former_id, "1.2");
        drop(held);
        assert_eq!(text(dir.path()), "", "off, and without the id");
        assert!(!state(&relay.run(dir.path())).is_on);
    }
}

#[test]
fn the_player_is_told_if_nothing_can_be_written() {
    let (dir, relay) = (data(), Relay::new());
    write(dir.path(), &known(Some("1.2")));
    let run = relay.run(dir.path());
    let held = hold(dir.path(), 1);
    let error = run.set_on(false).unwrap_err();
    assert!(error.contains("until SnowMan is closed"), "{error}");
    let now = state(&run);
    assert!(!now.is_on);
    assert_eq!((now.id.as_str(), now.former_id.as_str()), ("", "1.2"));
    run.note(problem(Area::Catalogue));

    assert!(run.set_on(true).is_err());
    assert!(!state(&run).is_on);
    run.note(problem(Area::Catalogue));
    drop(held);
    run.set_on(true).unwrap();
    run.note(problem(Area::SignIn));
    let body = relay.next().body;
    assert_eq!(body["event"]["area"], "sign_in");
    assert_ne!(body["client"], "1.2");
}

#[test]
fn nothing_is_sent_under_an_id_that_cannot_be_stored() {
    let (dir, relay) = (data(), Relay::new());
    let run = relay.telemetry(dir.path());
    let folder = block(dir.path());
    run.note(problem(Area::Catalogue));
    wait_until_nothing_waits(&run);
    assert_eq!(state(&run).id, "");
    fs::remove_dir(folder).unwrap();
    run.note(problem(Area::SignIn));
    assert_eq!(relay.next().body["event"]["area"], "sign_in");
}

#[test]
fn a_relay_that_never_answers_holds_nothing_up() {
    let (dir, relay) = (data(), Relay::silent());
    let run = relay.telemetry(dir.path());
    run.note(problem(Area::SignIn));
    relay.next();
    let started = Instant::now();
    for _ in 0..WAITING * 2 {
        run.note(problem(Area::Catalogue));
    }
    assert!(started.elapsed() < LIMIT, "noting never waits");
    let waiting = lock(&run.shared.as_ref().unwrap().state).queue.len();
    assert!(waiting <= WAITING, "{waiting}");
    // The next one gets its turn after the limit.
    assert_eq!(relay.next().body["event"]["area"], "catalogue");
    let started = Instant::now();
    drop(run);
    assert!(started.elapsed() < LIMIT, "quitting does not wait");
}

#[test]
fn a_relay_that_is_not_there_is_no_problem() {
    let dir = data();
    // Nobody listens there once the relay is gone.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", listener.local_addr().unwrap());
    drop(listener);
    write(dir.path(), &known(None));
    let run = Telemetry::new(dir.path(), Some(address));
    run.note(problem(Area::Catalogue));
    wait_until_nothing_waits(&run);
    assert!(state(&run).is_on);
    run.set_on(false).unwrap();
}
