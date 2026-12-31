//! The mod.io web API for SnowRunner. Downloads are public; everything else needs a key or a sign-in.
//! Players who have neither get the same answers from the files that SnowMan's own service publishes.

use crate::error::{Context, Result};
use crate::model::{CatalogMod, Dependency, ModVersion};
use crate::published_catalog;
use regex::Regex;
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::StatusCode;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

pub const GAME_ID: i64 = 306;
const API: &str = "https://g-306.modapi.io/v1";
const NOT_FOUND: &str = "This mod is no longer on mod.io.";
const FILE_NOT_FOUND: &str =
    "This file has been replaced on mod.io. Refresh the catalogue and try again.";
const VERSION_NOT_FOUND: &str = "This version is no longer on mod.io. Choose another one.";

/// What the player can do something about, unlike other errors of a sign-in.
pub const WRONG_CODE: &str = "That code is not right or has expired. Request a new one.";

pub const NO_KEY: &str = "Signing in by email needs a mod.io API key first. Add one in Settings.";

/// Whether an error means that trying again will not help.
pub fn is_gone(error: &str) -> bool {
    [NOT_FOUND, FILE_NOT_FOUND, VERSION_NOT_FOUND].contains(&error)
}

/// What an error means when one particular version was asked for: the mod itself may still be there,
/// and refreshing the catalogue does not bring that version back.
pub fn for_one_version(error: String) -> String {
    if is_gone(&error) {
        VERSION_NOT_FOUND.into()
    } else {
        error
    }
}

pub const PAGE_SIZE: u32 = 100;
/// How often mod.io may ask to wait before a refresh gives up.
pub const MOST_WAITS: u32 = 3;
const LONGEST_WAIT: Duration = Duration::from_secs(120);

#[derive(Clone, Default)]
pub struct Credentials {
    pub token: Option<String>,
    pub api_key: Option<String>,
}

impl Credentials {
    /// Whether mod.io itself answers. Otherwise the published files are read.
    pub fn can_ask_modio(&self) -> bool {
        self.token.is_some() || self.api_key.is_some()
    }

    fn authorise(&self, request: RequestBuilder) -> RequestBuilder {
        match (&self.token, &self.api_key) {
            (Some(token), _) => request.bearer_auth(token),
            (None, Some(key)) => request.query(&[("api_key", key)]),
            (None, None) => request,
        }
    }
}

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .user_agent(concat!("SnowMan/", env!("CARGO_PKG_VERSION")))
        // A test has its server on this computer, see `tests::only_local`.
        .https_only(!cfg!(test))
        .connect_timeout(Duration::from_secs(15))
        // In the blocking client this limits each read, not the length of a download.
        .timeout(Duration::from_secs(60))
        .build()
        .expect("the HTTP client has a fixed configuration")
});

fn send(request: RequestBuilder) -> Result<Response> {
    check(reach(request)?)
}

/// The address is left out of errors, because it can contain the API key.
fn reach(request: RequestBuilder) -> Result<Response> {
    #[cfg(test)]
    let request = tests::only_local(request);
    request.send().map_err(|e| {
        if e.is_timeout() {
            "mod.io took too long to answer.".to_string()
        } else {
            "mod.io cannot be reached. Check your internet connection.".to_string()
        }
    })
}

/// How long mod.io wants to be left alone, unless that is too long to wait for.
fn wait_after(retry_after: Option<&str>) -> Option<Duration> {
    // 0 stands for a rolling limit of one minute.
    let seconds = retry_after
        .and_then(|s| s.trim().parse().ok())
        .filter(|&s| s > 0)
        .unwrap_or(60);
    Some(Duration::from_secs(seconds)).filter(|w| *w <= LONGEST_WAIT)
}

fn check(response: Response) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let detail = response
        .json::<Value>()
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_default();
    Err(match status {
        StatusCode::UNAUTHORIZED => {
            "mod.io did not accept the sign-in or API key. Check it in Settings.".into()
        }
        StatusCode::NOT_FOUND => NOT_FOUND.into(),
        StatusCode::TOO_MANY_REQUESTS => "mod.io is busy. Try again in a minute.".into(),
        _ => format!(
            "mod.io answered with an error ({}). {detail}",
            status.as_u16()
        ),
    })
}

fn get(path: &str, query: &[(&str, String)], credentials: &Credentials) -> Result<Value> {
    read(send(request(path, query, credentials))?)
}

fn read(response: Response) -> Result<Value> {
    response
        .json()
        .map_err(|_| "mod.io sent an answer that could not be read.".into())
}

fn request(path: &str, query: &[(&str, String)], credentials: &Credentials) -> RequestBuilder {
    let request = CLIENT
        .get(format!("{API}{path}"))
        .timeout(Duration::from_secs(60))
        // Mods have separate files per platform; without this the console file can come back.
        .header("X-Modio-Platform", "Windows")
        .query(query);
    credentials.authorise(request)
}

pub struct ModsPage {
    pub mods: Vec<CatalogMod>,
    pub received: u32,
    pub total: u32,
}

/// One page of all mods, or of those changed since a moment (Unix seconds). If mod.io is busy, waits as
/// long as it asks, but only so many times.
pub fn list_mods(
    offset: u32,
    since: Option<i64>,
    credentials: &Credentials,
    most_waits: u32,
) -> Result<ModsPage> {
    let mut query = vec![
        ("_limit", PAGE_SIZE.to_string()),
        ("_offset", offset.to_string()),
        ("_sort", "id".to_string()),
    ];
    if let Some(since) = since {
        query.push(("date_updated-min", since.to_string()));
    }
    let path = format!("/games/{GAME_ID}/mods");
    let mut waits = 0;
    let response = loop {
        let response = reach(request(&path, &query, credentials))?;
        let is_busy = response.status() == StatusCode::TOO_MANY_REQUESTS;
        let header = response.headers().get("retry-after");
        match wait_after(header.and_then(|h| h.to_str().ok())) {
            Some(wait) if is_busy && waits < most_waits => std::thread::sleep(wait),
            _ => break check(response)?,
        }
        waits += 1;
    };
    let page = read(response)?;
    let data = page["data"].as_array().cloned().unwrap_or_default();
    Ok(ModsPage {
        received: data.len() as u32,
        mods: data.iter().filter_map(parse_mod).collect(),
        total: page["result_total"].as_u64().unwrap_or(0) as u32,
    })
}

/// The complete record, in the form the game itself stores beside a mod.
pub fn fetch_mod(id: i64, credentials: &Credentials) -> Result<Value> {
    if !credentials.can_ask_modio() {
        return Ok(published_catalog::fetch_mod(id)?.record);
    }
    get(&format!("/games/{GAME_ID}/mods/{id}"), &[], credentials)
}

/// One file of a mod, which need not be its newest.
pub fn fetch_file(id: i64, file: i64, credentials: &Credentials) -> Result<Value> {
    if !credentials.can_ask_modio() {
        let files = published_catalog::fetch_mod(id)?.files;
        let found = files.into_iter().find(|f| f["id"] == file);
        return found.ok_or_else(|| VERSION_NOT_FOUND.into());
    }
    let path = format!("/games/{GAME_ID}/mods/{id}/files/{file}");
    get(&path, &[], credentials).map_err(for_one_version)
}

/// Where any file of a mod can be downloaded, also without a key.
pub fn file_url(id: i64, file: i64) -> String {
    format!("{API}/games/{GAME_ID}/mods/{id}/files/{file}/download")
}

/// Every file of a mod that this platform can use.
pub fn list_files(id: i64, credentials: &Credentials) -> Result<Vec<ModVersion>> {
    if !credentials.can_ask_modio() {
        let files = published_catalog::fetch_mod(id)?.files;
        return Ok(files.iter().filter_map(parse_file).collect());
    }
    let path = format!("/games/{GAME_ID}/mods/{id}/files");
    let mut files = Vec::new();
    let mut offset = 0;
    loop {
        let page = get(&path, &file_query(offset), credentials)?;
        let data = page["data"].as_array().cloned().unwrap_or_default();
        files.extend(data.iter().filter_map(parse_file));
        offset += data.len() as u64;
        if data.is_empty() || offset >= page["result_total"].as_u64().unwrap_or(0) {
            return Ok(files);
        }
    }
}

fn file_query(offset: u64) -> [(&'static str, String); 4] {
    [
        // By default only the current file comes back. Older ones are approved but no longer live.
        ("platform_status", "live_and_approved".to_string()),
        ("_limit", PAGE_SIZE.to_string()),
        ("_offset", offset.to_string()),
        ("_sort", "-id".to_string()),
    ]
}

fn parse_file(json: &Value) -> Option<ModVersion> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    if text(&json["download"]["binary_url"]).is_empty() {
        return None;
    }
    Some(ModVersion {
        file_id: json["id"].as_i64()?,
        version: text(&json["version"]),
        changelog: strip_tags(&text(&json["changelog"])),
        date_added: json["date_added"].as_i64().unwrap_or(0),
        file_size: json["filesize"].as_u64().unwrap_or(0),
        ..ModVersion::default()
    })
}

/// Authors can write a changelog as HTML. Keeps the text and its lines.
fn strip_tags(html: &str) -> String {
    static BREAK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<br\s*/?>|</(p|div|li|ul|ol|h[1-6])>").expect("a fixed pattern")
    });
    static TAG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"</?[A-Za-z][^<>]*>").expect("a fixed pattern"));
    let text = BREAK.replace_all(html, "\n");
    let text = TAG.replace_all(&text, "");
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines
        .split(|line| line.is_empty())
        .filter(|block| !block.is_empty())
        .map(|block| block.join("\n"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn fetch_dependencies(id: i64, credentials: &Credentials) -> Result<Vec<Dependency>> {
    let data = if credentials.can_ask_modio() {
        let path = format!("/games/{GAME_ID}/mods/{id}/dependencies");
        let page = get(&path, &[("_limit", PAGE_SIZE.to_string())], credentials)?;
        page["data"].as_array().cloned().unwrap_or_default()
    } else {
        published_catalog::fetch_mod(id)?.dependencies
    };
    Ok(data
        .iter()
        .filter_map(|d| {
            Some(Dependency {
                modio_id: d["mod_id"].as_i64()?,
                name: d["name"].as_str().unwrap_or_default().to_string(),
            })
        })
        .collect())
}

pub fn parse_mod(json: &Value) -> Option<CatalogMod> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let file = &json["modfile"];
    let tags: Vec<String> = json["tags"]
        .as_array()
        .map(|t| t.iter().map(|t| text(&t["name"])).collect())
        .unwrap_or_default();
    let download_url = text(&file["download"]["binary_url"]);
    Some(CatalogMod {
        modio_id: json["id"].as_i64()?,
        name: text(&json["name"]),
        summary: text(&json["summary"]),
        author: text(&json["submitted_by"]["username"]),
        profile_url: text(&json["profile_url"]),
        thumbnail_url: text(&json["logo"]["thumb_320x180"]),
        file_id: file["id"].as_i64().unwrap_or(0),
        version: text(&file["version"]),
        file_size: file["filesize"].as_u64().unwrap_or(0),
        manual: is_manual(&tags),
        tags,
        date_updated: json["date_updated"].as_i64().unwrap_or(0),
        downloads: json["stats"]["downloads_total"].as_i64().unwrap_or(0),
        subscribers: json["stats"]["subscribers_total"].as_i64().unwrap_or(0),
        installable: !download_url.is_empty(),
        download_url,
        has_dependencies: json["dependencies"] == true,
    })
}

pub fn is_manual(tags: &[String]) -> bool {
    tags.iter().any(|t| t.to_lowercase().contains("manual"))
}

pub fn request_email_code(email: &str, credentials: &Credentials) -> Result<()> {
    let form = [("email", email)];
    email_auth("emailrequest", &form, credentials).map(|_| ())
}

/// Returns the access token.
pub fn exchange_email_code(code: &str, credentials: &Credentials) -> Result<String> {
    let form = [("security_code", code)];
    let answer = email_auth("emailexchange", &form, credentials).map_err(|e| {
        if e.contains("sign-in or API key") {
            WRONG_CODE.into()
        } else {
            e
        }
    })?;
    answer["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "mod.io did not return a sign-in.".into())
}

fn email_auth(endpoint: &str, form: &[(&str, &str)], credentials: &Credentials) -> Result<Value> {
    let key = credentials.api_key.as_deref().ok_or(NO_KEY)?;
    let request = CLIENT
        .post(format!("{API}/oauth/{endpoint}"))
        .timeout(Duration::from_secs(60))
        .form(&[form, &[("api_key", key)]].concat());
    send(request)?
        .json()
        .map_err(|_| "mod.io sent an answer that could not be read.".into())
}

/// The address comes from mod.io's catalogue, but only mod.io's own servers are contacted.
fn is_modio_address(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some_and(|h| {
                ["modapi.io", "mod.io"]
                    .iter()
                    .any(|d| h == *d || h.ends_with(&format!(".{d}")))
            })
    })
}

/// Downloads a file, reporting (received, total) as it goes. The total is 0 when unknown.
pub fn download(url: &str, dest: &Path, mut progress: impl FnMut(u64, u64)) -> Result<()> {
    let is_allowed = is_modio_address(url) || (cfg!(test) && url.starts_with("http://127.0.0.1:"));
    if !is_allowed {
        return Err("This mod has no download on mod.io.".into());
    }
    let mut response =
        send(CLIENT.get(url).header("X-Modio-Platform", "Windows")).map_err(|e| {
            if e == NOT_FOUND {
                FILE_NOT_FOUND.into()
            } else {
                e
            }
        })?;
    let total = response.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(dest).context(|| "Cannot save the download")?;
    let mut buffer = vec![0; 1 << 18];
    let mut received = 0;
    progress(0, total);
    loop {
        let read = response
            .read(&mut buffer)
            .map_err(|_| "The download was interrupted. Try again.")?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .context(|| "Cannot save the download (is the disk full?)")?;
        received += read as u64;
        progress(received, total);
    }
    if total > 0 && received != total {
        return Err("The download is incomplete. Try again.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Everything in this file is sent through here, so that no test can reach mod.io.
    pub fn only_local(request: RequestBuilder) -> RequestBuilder {
        let copy = request.try_clone().unwrap().build().unwrap();
        assert_eq!(
            copy.url().host_str(),
            Some("127.0.0.1"),
            "tests ask only this computer"
        );
        request
    }

    #[test]
    #[should_panic(expected = "only this computer")]
    fn no_test_can_ask_modio() {
        // Nobody answers there, should this ever fail.
        let _ = reach(CLIENT.get("http://127.0.0.2:9/"));
    }

    #[test]
    fn a_missing_version_is_not_a_missing_mod() {
        for error in [NOT_FOUND, FILE_NOT_FOUND] {
            let error = for_one_version(error.into());
            assert!(is_gone(&error) && error.contains("This version"));
        }
        assert_eq!(for_one_version("Offline.".into()), "Offline.");
    }

    #[test]
    fn reads_a_mod_record() {
        let m = parse_mod(&json!({
            "id": 5, "name": "Truck", "summary": "S", "date_updated": 9,
            "submitted_by": { "username": "someone" },
            "profile_url": "https://mod.io/g/snowrunner/m/truck",
            "logo": { "thumb_320x180": "https://thumb" },
            "modfile": { "id": 7, "version": null, "filesize": 10,
                "download": { "binary_url": "https://g-306.modapi.io/v1/x/download" } },
            "tags": [{ "name": "PC Manual Install" }],
            "stats": { "downloads_total": 3, "subscribers_total": 2 }
        }))
        .unwrap();
        assert_eq!((m.modio_id, m.file_id, m.file_size), (5, 7, 10));
        assert!(m.manual && m.installable);
        assert_eq!(m.version, "");
        // A mod without a file for this platform can be listed but not installed.
        assert!(!parse_mod(&json!({ "id": 6 })).unwrap().installable);
        assert!(parse_mod(&json!({})).is_none());
    }

    #[test]
    fn asks_for_older_files_too() {
        let query = file_query(100);
        assert!(query.contains(&("platform_status", "live_and_approved".into())));
        assert!(query.contains(&("_offset", "100".into())));
    }

    #[test]
    fn reads_a_file_record() {
        let mut json = json!({
            "id": 7, "version": "1.2", "date_added": 9, "filesize": 10,
            "changelog": "<p>New <b>winch</b></p><ul><li>5 &lt; 6 tonnes</li><li>Fixes</li></ul>",
            "download": { "binary_url": "https://g-306.modapi.io/v1/x/download" }
        });
        let file = parse_file(&json).unwrap();
        assert_eq!((file.file_id, file.date_added, file.file_size), (7, 9, 10));
        assert_eq!(file.version, "1.2");
        // Entities are decoded by the UI, like those in names.
        assert_eq!(file.changelog, "New winch\n5 &lt; 6 tonnes\nFixes");
        json["changelog"] = Value::Null;
        json["version"] = Value::Null;
        let file = parse_file(&json).unwrap();
        assert_eq!((file.version.as_str(), file.changelog.as_str()), ("", ""));
        json["download"] = Value::Null;
        assert!(parse_file(&json).is_none(), "nothing to download");
    }

    #[test]
    fn downloads_only_from_modio() {
        assert!(is_modio_address(
            "https://g-306.modapi.io/v1/games/306/mods/1/files/2/download"
        ));
        assert!(is_modio_address(&file_url(1, 2)));
        for url in [
            "http://g-306.modapi.io/x",
            "https://evilmodapi.io/x",
            "file:///c:/x",
            "",
        ] {
            assert!(!is_modio_address(url), "{url}");
        }
    }

    #[test]
    fn waits_as_long_as_modio_says() {
        let seconds = |header| wait_after(header).map(|w| w.as_secs());
        assert_eq!(seconds(Some("7")), Some(7));
        assert_eq!(seconds(Some("0")), Some(60));
        assert_eq!(seconds(None), Some(60));
        assert_eq!(seconds(Some("3600")), None);
    }
}
