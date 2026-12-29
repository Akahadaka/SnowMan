//! Addresses of mods on Nexus Mods. SnowMan only opens these pages in the browser; it never contacts
//! Nexus itself.

use crate::error::Result;
use reqwest::Url;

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
