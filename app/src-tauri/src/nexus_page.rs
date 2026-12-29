//! Addresses of mods on Nexus Mods. SnowMan only opens these pages in the browser; it never contacts
//! Nexus itself. Also tidies the names of files that come from there.

use crate::error::Result;
use regex::Regex;
use reqwest::Url;
use std::sync::LazyLock;

const PAGES: &str = "https://www.nexusmods.com/snowrunner/mods/";

/// The stored form of the address of a SnowRunner mod. Also for shared codes, which are untrusted: the
/// address becomes a button.
pub fn read(address: &str) -> Result<String> {
    let number = Url::parse(address.trim()).ok().as_ref().and_then(number);
    number
        .map(|number| format!("{PAGES}{number}"))
        .ok_or_else(|| {
            format!("That is not the page of a SnowRunner mod on Nexus Mods. It looks like this: {PAGES}53")
        })
}

fn number(address: &Url) -> Option<u32> {
    let is_nexus = address.scheme() == "https"
        && matches!(
            address.host_str(),
            Some("nexusmods.com" | "www.nexusmods.com")
        )
        && address.port().is_none()
        && address.username().is_empty()
        && address.password().is_none();
    let mut parts = address.path_segments().filter(|_| is_nexus)?.peekable();
    parts.next_if(|part| *part == "games");
    let is_mod = parts.next()?.eq_ignore_ascii_case("snowrunner") && parts.next()? == "mods";
    let digits = parts.next().filter(|_| is_mod)?;
    // `parse` alone would accept a plus sign.
    let is_number = digits.chars().all(|c| c.is_ascii_digit());
    let number: u32 = digits.parse().ok().filter(|_| is_number)?;
    (number > 0).then_some(number)
}

/// The number of the mod, its version, the time and a code, and what a browser adds to a second download.
/// A version with spaces cannot be told from the name, so it stays with the number.
static DOWNLOAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(.+?)(?: \d+ (\S+))? \d{4}-\d\d-\d\dT\d\d-\d\dZ [A-Za-z0-9_-]+(?: \(\d+\))?$")
        .expect("valid pattern")
});

/// Only the name and version of a file that Nexus named, and any other name as it is.
pub fn tidy_file_name(name: &str) -> String {
    let Some(parts) = DOWNLOAD.captures(name) else {
        return name.to_string();
    };
    match parts.get(2).map(|version| version.as_str()) {
        Some(version) if !parts[1].contains(version) => format!("{} {version}", &parts[1]),
        _ => parts[1].to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_one_form() {
        for address in [
            "https://www.nexusmods.com/snowrunner/mods/53",
            "  https://nexusmods.com/snowrunner/mods/53/\n",
            "https://www.nexusmods.com/games/snowrunner/mods/53",
            "https://www.nexusmods.com/snowrunner/mods/53?tab=files&file_id=218",
            "https://www.nexusmods.com/snowrunner/mods/53#content",
            "https://www.nexusmods.com/snowrunner/mods/53/files",
            "https://WWW.NexusMods.com/snowrunner/mods/053",
            "https://www.nexusmods.com/SnowRunner/mods/53",
        ] {
            let page = read(address);
            assert_eq!(
                page.as_deref(),
                Ok("https://www.nexusmods.com/snowrunner/mods/53"),
                "{address}"
            );
        }
    }

    #[test]
    fn refuses_everything_else() {
        for address in [
            "",
            "53",
            "http://www.nexusmods.com/snowrunner/mods/53",
            "https://nexusmods.com.evil.com/snowrunner/mods/53",
            "https://evilnexusmods.com/snowrunner/mods/53",
            "https://www.nexusmods.com@evil.com/snowrunner/mods/53",
            "https://evil.com@www.nexusmods.com/snowrunner/mods/53",
            "https://www.nexusmods.com:8443/snowrunner/mods/53",
            "https://www.nexusmods.com/skyrim/mods/53",
            "https://www.nexusmods.com/games/skyrim/mods/53",
            "https://www.nexusmods.com/snowrunner/mods",
            "https://www.nexusmods.com/snowrunner/mods/",
            "https://www.nexusmods.com/snowrunner/mods/0",
            "https://www.nexusmods.com/snowrunner/mods/+53",
            "https://www.nexusmods.com/snowrunner/mods/53x",
            "https://www.nexusmods.com/snowrunner/mods/123456789012345678901234567890",
            "https://www.nexusmods.com/snowrunner/collections/53",
            "javascript:alert(1)",
        ] {
            let error = read(address).expect_err(address);
            assert!(error.contains("https://www.nexusmods.com/snowrunner/mods/"));
        }
    }
}
