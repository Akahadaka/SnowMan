use super::*;
use crate::sending_choice::PAUSE;
use crate::telemetry::tests::Relay;
use serde_json::json;
use std::fs;
use std::time::Instant;

const SECRET: &str = "C:\\Users\\Jane Doe\\saves";

fn data() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// A DSN whose server is the relay on this computer.
fn dsn(relay: &Relay) -> String {
    let server = relay.address().trim_end_matches("/usage");
    format!("{}/42", server.replace("http://", "http://key@"))
}

fn run(data: &Path, relay: &Relay) -> CrashReports {
    CrashReports::new(data, Some(dsn(relay)))
}

fn write(data: &Path, file: &str, is_on: bool, notice: u32) {
    let content =
        json!({ "isOn": is_on, "noticeShown": notice, "noticeAnswered": notice, "id": null });
    fs::write(data.join(file), content.to_string()).unwrap();
}

/// A run that may send, because the notice was answered in an earlier one.
fn known(data: &Path, relay: &Relay) -> CrashReports {
    write(data, FILE, true, NOTICE);
    run(data, relay)
}

fn panic_at(line: u32) -> Report {
    Report::Panic(Panic {
        place: format!("src/deploy.rs:{line}"),
        calls: vec![0x10, 0x20],
    })
}

fn state(reports: &CrashReports) -> CrashReportState {
    reports.state().expect("there is an address")
}

/// The event in the next request, which has to be an envelope with nothing else in it.
fn next_event(relay: &Relay) -> Value {
    let body = relay.next().body;
    let lines = body.as_array().unwrap();
    assert_eq!(lines.len(), 3, "{body}");
    assert_eq!(lines[1]["type"], "event");
    assert_eq!(lines[0]["event_id"], lines[2]["event_id"]);
    lines[2].clone()
}

fn place(event: &Value) -> &str {
    event["exception"]["values"][0]["value"].as_str().unwrap()
}

fn ui_error(stack: &str) -> UiError {
    UiError {
        name: "TypeError".into(),
        code: None,
        stack: stack.into(),
        debug_ids: HashMap::new(),
    }
}

#[test]
fn nothing_happens_without_an_address() {
    for address in [
        None,
        Some("nonsense".into()),
        Some("https://no-key/1".into()),
    ] {
        let dir = data();
        let reports = CrashReports::new(dir.path(), address);
        reports.report(panic_at(1));
        reports.notice_shown();
        reports.set_on(true).unwrap();
        reports.set_on(false).unwrap();
        assert_eq!(reports.state(), None);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn the_address_is_read_from_the_dsn() {
    let address = Address::parse("https://abc@o1.ingest.de.sentry.io/42").unwrap();
    assert_eq!(
        address.url,
        "https://o1.ingest.de.sentry.io/api/42/envelope/"
    );
    assert_eq!(address.key, "abc");
}

#[test]
fn the_run_that_first_shows_the_notice_sends_nothing() {
    let (dir, relay) = (data(), Relay::new());
    let first = run(dir.path(), &relay);
    first.report(panic_at(1));
    first.notice_shown();
    first.report(panic_at(2));
    let expected = CrashReportState {
        is_on: true,
        is_sending: false,
        is_notice_due: true,
    };
    assert_eq!(state(&first), expected);

    let second = run(dir.path(), &relay);
    assert!(state(&second).is_sending && state(&second).is_notice_due);
    second.report(panic_at(3));
    assert_eq!(place(&next_event(&relay)), "src/deploy.rs:3");
}

#[test]
fn who_turned_usage_data_off_starts_with_crash_reports_off() {
    let (dir, relay) = (data(), Relay::new());
    write(dir.path(), telemetry::FILE, false, 1);
    let reports = run(dir.path(), &relay);
    assert!(!state(&reports).is_on && !state(&reports).is_notice_due);

    // The player's own choice counts more.
    reports.set_on(true).unwrap();
    assert!(state(&run(dir.path(), &relay)).is_on);

    // A file that cannot be understood may have said so.
    let dir = data();
    fs::write(dir.path().join(telemetry::FILE), "{").unwrap();
    assert!(!state(&run(dir.path(), &relay)).is_on);

    let dir = data();
    write(dir.path(), telemetry::FILE, true, 1);
    assert!(state(&run(dir.path(), &relay)).is_notice_due);
}

#[test]
fn a_damaged_file_means_off_until_the_player_changes_it() {
    let (dir, relay) = (data(), Relay::new());
    fs::write(dir.path().join(FILE), "{").unwrap();
    let reports = run(dir.path(), &relay);
    assert!(!state(&reports).is_on);
    reports.notice_shown();
    assert_eq!(fs::read_to_string(dir.path().join(FILE)).unwrap(), "{");
    reports.set_on(true).unwrap();
    assert!(state(&run(dir.path(), &relay)).is_sending);
}

#[test]
fn switching_off_drops_what_waits() {
    let (dir, relay) = (data(), Relay::silent());
    let reports = known(dir.path(), &relay);
    reports.report(panic_at(1));
    assert_eq!(place(&next_event(&relay)), "src/deploy.rs:1");
    // The first request is still under way.
    reports.report(panic_at(2));
    reports.set_on(false).unwrap();
    reports.report(panic_at(3));
    reports.set_on(true).unwrap();
    reports.report(panic_at(4));
    assert_eq!(place(&next_event(&relay)), "src/deploy.rs:4");
}

#[test]
fn off_is_kept_although_the_file_cannot_be_replaced() {
    let (dir, relay) = (data(), Relay::new());
    let reports = known(dir.path(), &relay);
    fs::create_dir(dir.path().join(FILE).with_extension("tmp")).unwrap();
    reports.set_on(false).unwrap();
    assert!(!state(&run(dir.path(), &relay)).is_on);
    assert!(reports.set_on(true).is_err());
    assert!(!state(&reports).is_on);
}

#[test]
fn a_place_counts_once_and_there_is_a_limit() {
    let (dir, relay) = (data(), Relay::new());
    let reports = known(dir.path(), &relay);
    for line in 0..MOST as u32 + 5 {
        reports.report(panic_at(line));
        reports.report(panic_at(line));
        if (line as usize) < MOST {
            assert_eq!(place(&next_event(&relay)), format!("src/deploy.rs:{line}"));
        }
    }
    std::thread::sleep(PAUSE * 20);
    assert!(!relay.has_more());
}

#[test]
fn a_panic_is_reported_without_its_text() {
    let (dir, relay) = (data(), Relay::new());
    let reports = known(dir.path(), &relay);
    reports.listen_for_panics();
    let line = line!() + 1;
    let crashed = std::thread::spawn(|| panic!("Cannot read {SECRET}")).join();
    assert!(crashed.is_err());
    let here = format!("src/crash_reports_tests.rs:{line}");
    // Other tests can panic on purpose at the same time.
    let request = loop {
        let request = relay.next();
        if request.body[2]["exception"]["values"][0]["value"] == json!(here) {
            break request;
        }
    };
    assert!(request.head.starts_with("post /api/42/envelope/ http/1.1"));
    assert!(request.head.contains("sentry_key=key"), "{}", request.head);
    let event = &request.body[2];
    let whole = request.body.to_string();
    for private in ["Jane", "Cannot read", "Users", "\\\\"] {
        assert!(!whole.contains(private), "{private} is in {whole}");
    }
    assert_eq!(event["platform"], "native");
    assert_eq!(
        event["release"],
        concat!("snowman@", env!("CARGO_PKG_VERSION"))
    );
    let fields: Vec<&String> = event.as_object().unwrap().keys().collect();
    assert_eq!(
        fields,
        [
            "event_id",
            "timestamp",
            "level",
            "release",
            "environment",
            "contexts",
            "platform",
            "exception",
            "debug_meta"
        ]
    );
    let crash = &event["exception"]["values"][0];
    assert_eq!(crash["type"], "panic");
    assert_eq!(crash["mechanism"]["handled"], false);

    // The calls lie in the program, which the server needs to name them.
    let images = event["debug_meta"]["images"].as_array().unwrap();
    assert_eq!(images.len(), 1, "no other library is named");
    let number = |value: &Value| {
        let text = value.as_str().unwrap().trim_start_matches("0x");
        u64::from_str_radix(text, 16).unwrap()
    };
    let start = number(&images[0]["image_addr"]);
    let end = start + images[0]["image_size"].as_u64().unwrap();
    let calls = crash["stacktrace"]["frames"].as_array().unwrap();
    let own = calls
        .iter()
        .filter(|call| (start..end).contains(&number(&call["instruction_addr"])));
    assert!(own.count() > 2);
    assert_eq!(calls[0].as_object().unwrap().len(), 1, "only the address");
}

#[test]
fn places_hold_no_folder_of_the_computer() {
    let places = [
        ("src\\app.rs", "src/app.rs"),
        (
            "C:\\Users\\Jane\\.cargo\\registry\\src\\index.crates.io-1949\\zip-2.1.0\\src\\read.rs",
            "zip-2.1.0/src/read.rs",
        ),
        (
            "/rustc/59807616e/library\\core\\src\\option.rs",
            "library/core/src/option.rs",
        ),
        ("D:\\Work of Jane\\thing\\lib.rs", "lib.rs"),
        ("/home/jane/lib.rs", "lib.rs"),
        ("..\\..\\Jane\\lib.rs", "lib.rs"),
    ];
    for (path, expected) in places {
        assert_eq!(short_place(path), expected);
    }
}

#[test]
fn an_error_of_the_window_is_reported_without_its_text() {
    let (dir, relay) = (data(), Relay::new());
    let reports = known(dir.path(), &relay);
    let id = "0c3fa08c-6ff4-4dd8-ac79-c0e51c259bf4";
    let mut error = ui_error(&format!(
        "TypeError: {SECRET} at main-ABC.js:9:9\n\
         \x20   at Te.save (http://tauri.localhost/main-ABC123.js:12:3456)\n\
         \x20   at http://tauri.localhost/chunk-XY.js:1:2\n\
         \x20   at async Jane (file:///C:/Users/Jane/x.js:1:2)\n\
         \x20   at new Oe (http://tauri.localhost/main-ABC123.js:1:77)"
    ));
    error.code = Some(-100);
    error.debug_ids = HashMap::from([
        ("main-ABC123.js".into(), id.into()),
        ("chunk-XY.js".into(), "Jane".into()),
        ("other.js".into(), id.into()),
    ]);
    reports.report(Report::of_ui(error).unwrap());
    let event = next_event(&relay);
    assert!(!event.to_string().contains("Jane"), "{event}");
    assert_eq!(event["platform"], "javascript");
    let crash = &event["exception"]["values"][0];
    assert_eq!(crash["type"], "TypeError");
    assert_eq!(crash["value"], "NG0100 in main-ABC123.js:12:3456");
    let script = "http://tauri.localhost/main-ABC123.js";
    // The outermost call comes first.
    assert_eq!(
        crash["stacktrace"]["frames"],
        json!([
            { "function": "new Oe", "abs_path": script, "filename": script, "lineno": 1, "colno": 77, "in_app": true },
            { "abs_path": "http://tauri.localhost/chunk-XY.js", "filename": "http://tauri.localhost/chunk-XY.js",
              "lineno": 1, "colno": 2, "in_app": true },
            { "function": "Te.save", "abs_path": script, "filename": script, "lineno": 12, "colno": 3456, "in_app": true },
        ])
    );
    assert_eq!(
        event["debug_meta"]["images"],
        json!([{ "type": "sourcemap", "code_file": script, "debug_id": id }])
    );
}

#[test]
fn an_error_from_elsewhere_is_no_report() {
    for stack in [
        "",
        "Error: no calls",
        "Error\n    at x (https://example.com/main.js:1:2)",
        "Error\n    at x (http://tauri.localhost.example.com/main.js:1:2)",
    ] {
        assert!(Report::of_ui(ui_error(stack)).is_none(), "{stack}");
    }
}

#[test]
fn a_kind_of_error_is_a_plain_word() {
    let stack = "\n    at http://tauri.localhost/main.js:1:2";
    for name in ["Jane Doe", "", "C:\\x", &"x".repeat(60)] {
        let error = UiError {
            name: name.into(),
            ..ui_error(stack)
        };
        let Some(Report::Ui(report)) = Report::of_ui(error) else {
            panic!("a report");
        };
        assert_eq!(report.kind, "Error");
    }
}

#[test]
fn a_server_that_never_answers_holds_nothing_up() {
    let (dir, relay) = (data(), Relay::silent());
    let reports = known(dir.path(), &relay);
    let started = Instant::now();
    for line in 0..MOST as u32 {
        reports.report(panic_at(line));
    }
    drop(reports);
    assert!(started.elapsed() < LIMIT);
}
