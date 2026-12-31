//! What SnowMan's own service publishes about mod.io's mods, so that players need no key. The files are
//! made by `functions/src/catalogue-publisher.ts`. Records have the same form as mod.io's answers.

use crate::error::Result;
use flate2::read::GzDecoder;
use reqwest::blocking::Client;
use reqwest::StatusCode;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;
use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

/// The bucket is also named in `functions/src/publish-catalogue.ts`.
#[cfg(not(test))]
const ADDRESS: &str = "https://storage.googleapis.com/snowrunner-mod-manager-catalogue/v1";
const FORMAT: u32 = 1;
/// Far more than the real sizes of 0.7 and 4 MB.
const MAX_DOWNLOAD: u64 = 16 << 20;
const MAX_UNPACKED: u64 = 128 << 20;

const UNREACHABLE: &str =
    "SnowMan's list of mods cannot be reached. Check your internet connection, or try again later.";
const UNAVAILABLE: &str = "SnowMan's list of mods is not available right now. Try again later, or use your own mod.io API key, see Settings.";
const UNREADABLE: &str = "SnowMan's list of mods could not be read. Try again later.";
const TOO_NEW: &str = "SnowMan's list of mods needs a newer SnowMan. Update SnowMan.";
pub const NOT_LISTED: &str =
    "SnowMan's list does not have this mod. It is new, or no longer on mod.io.";

/// All mods, with the fields that `modio::parse_mod` reads.
#[derive(Deserialize)]
pub struct PublishedCatalog {
    /// Unix seconds.
    pub generated_at: i64,
    pub mods: Vec<Value>,
}

/// Everything about one mod.
#[derive(Deserialize)]
pub struct PublishedMod {
    /// The complete record.
    pub record: Value,
    /// The complete records of its files, newest first.
    pub files: Vec<Value>,
    pub dependencies: Vec<Value>,
}

pub fn fetch_catalog() -> Result<PublishedCatalog> {
    let catalog: PublishedCatalog = fetch("catalogue")?;
    if catalog.mods.is_empty() {
        return Err(UNREADABLE.into());
    }
    Ok(catalog)
}

pub fn fetch_mod(id: i64) -> Result<PublishedMod> {
    fetch(&format!("mods/{id}"))
}

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .user_agent(concat!("SnowMan/", env!("CARGO_PKG_VERSION")))
        .https_only(!cfg!(debug_assertions))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .build()
        .expect("the HTTP client has a fixed configuration")
});

fn fetch<T: DeserializeOwned>(name: &str) -> Result<T> {
    let address = address().ok_or(UNREACHABLE)?;
    let response = CLIENT
        .get(format!("{address}/{name}.json.gz"))
        .send()
        .map_err(|_| UNREACHABLE)?;
    match response.status() {
        StatusCode::OK => {}
        // Google says "forbidden" for a missing file, unless one may list the files.
        StatusCode::NOT_FOUND | StatusCode::FORBIDDEN if is_available(&address) => {
            return Err(NOT_LISTED.into())
        }
        _ => return Err(UNAVAILABLE.into()),
    }
    let mut packed = Vec::new();
    response
        .take(MAX_DOWNLOAD)
        .read_to_end(&mut packed)
        .map_err(|_| UNREACHABLE)?;
    read(&packed)
}

/// Google gives the same answer for a missing file and for a service that is switched off.
fn is_available(address: &str) -> bool {
    CLIENT
        .head(format!("{address}/catalogue.json.gz"))
        .send()
        .is_ok_and(|response| response.status() == StatusCode::OK)
}

fn read<T: DeserializeOwned>(packed: &[u8]) -> Result<T> {
    let mut text = Vec::new();
    // What is cut off here is no longer valid JSON.
    GzDecoder::new(packed)
        .take(MAX_UNPACKED)
        .read_to_end(&mut text)
        .map_err(|_| UNREADABLE)?;
    #[derive(Deserialize)]
    struct Header {
        format: u32,
    }
    let header: Header = serde_json::from_slice(&text).map_err(|_| UNREADABLE)?;
    if header.format != FORMAT {
        return Err(TOO_NEW.into());
    }
    serde_json::from_slice(&text).map_err(|_| UNREADABLE.into())
}

/// Development builds can read from another place, such as a folder served on this computer.
#[cfg(not(test))]
fn address() -> Option<String> {
    let other = std::env::var("SNOWMAN_CATALOGUE_URL").ok();
    Some(
        other
            .filter(|_| cfg!(debug_assertions))
            .unwrap_or_else(|| ADDRESS.into()),
    )
}

#[cfg(test)]
fn address() -> Option<String> {
    tests::ADDRESS_OF_TEST.with_borrow(Clone::clone)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use serde_json::json;
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    thread_local! {
        /// Without one, the service is unreachable. No test goes online.
        pub static ADDRESS_OF_TEST: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    pub fn pack(value: &Value) -> Vec<u8> {
        let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
        packed.write_all(value.to_string().as_bytes()).unwrap();
        packed.finish().unwrap()
    }

    /// Serves files to this test, by the name that `fetch` asks for. Others are "forbidden".
    pub fn serve(files: Vec<(&str, Vec<u8>)>) {
        let files: Vec<(String, Vec<u8>)> = files
            .into_iter()
            .map(|(name, content)| (format!(" /{name}.json.gz "), content))
            .collect();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|l| !l.unwrap().is_empty()) {}
                let found = files.iter().find(|(name, _)| request.contains(name));
                let (status, content) =
                    found.map_or(("403 Forbidden", &[][..]), |(_, c)| ("200 OK", c));
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    content.len()
                );
                let _ = stream.write_all(content);
            }
        });
        ADDRESS_OF_TEST.set(Some(address));
    }

    pub fn go_offline() {
        ADDRESS_OF_TEST.set(None);
    }

    #[test]
    fn reads_what_is_published() {
        serve(vec![
            (
                "catalogue",
                pack(&json!({ "format": 1, "generated_at": 5, "mods": [{ "id": 1 }] })),
            ),
            (
                "mods/1",
                pack(
                    &json!({ "format": 1, "record": { "id": 1 }, "files": [], "dependencies": [] }),
                ),
            ),
        ]);
        let catalog = fetch_catalog().unwrap();
        assert_eq!((catalog.generated_at, catalog.mods.len()), (5, 1));
        assert_eq!(fetch_mod(1).unwrap().record["id"], 1);
        assert_eq!(fetch_mod(2).err().unwrap(), NOT_LISTED);
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        let error = |content| {
            serve(vec![("catalogue", content)]);
            fetch_catalog().err().unwrap()
        };
        let good = json!({ "format": 1, "generated_at": 5, "mods": [{ "id": 1 }] });
        let mut cut_off = pack(&good);
        cut_off.truncate(cut_off.len() - 12);
        assert_eq!(error(cut_off), UNREADABLE);
        assert_eq!(error(b"<html>".to_vec()), UNREADABLE);
        assert_eq!(error(pack(&json!({ "format": 1 }))), UNREADABLE);
        let empty = json!({ "format": 1, "generated_at": 5, "mods": [] });
        assert_eq!(error(pack(&empty)), UNREADABLE);
        assert_eq!(error(pack(&json!({ "format": 2 }))), TOO_NEW);
        // A small file that unpacks to more than any computer has.
        let mut bomb = GzEncoder::new(Vec::new(), Compression::fast());
        let zeros = vec![b' '; 1 << 20];
        for _ in 0..(MAX_UNPACKED >> 20) + 8 {
            bomb.write_all(&zeros).unwrap();
        }
        assert_eq!(error(bomb.finish().unwrap()), UNREADABLE);
    }

    #[test]
    fn says_so_when_the_service_is_missing() {
        go_offline();
        assert_eq!(fetch_catalog().err().unwrap(), UNREACHABLE);
        serve(vec![]);
        // Not even the list: nothing was published yet, or the service is switched off.
        assert_eq!(fetch_catalog().err().unwrap(), UNAVAILABLE);
        assert_eq!(fetch_mod(1).err().unwrap(), UNAVAILABLE);
    }
}
