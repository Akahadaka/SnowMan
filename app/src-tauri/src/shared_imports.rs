//! Which of the mods that were imported here are the imported mods of a shared profile?

use crate::library::SharedMod;
use crate::model::{FileByHand, LibraryMod};

/// A mod that is here, for one of the shared profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub key: String,
    /// The very same file. Otherwise it is only from the same page, and can be another one.
    pub is_same_file: bool,
}

/// Decided for the whole profile at once, so that no mod here stands for two shared ones. The result
/// has one entry for each shared mod.
pub fn find_matches(shared: &[SharedMod], library: &[LibraryMod]) -> Vec<Option<Match>> {
    let mut found: Vec<Option<Match>> = vec![None; shared.len()];
    let mut free: Vec<&LibraryMod> = library.iter().filter(|m| m.modio_id <= 0).collect();
    for (wanted, found) in shared.iter().zip(&mut found) {
        if wanted.id > 0 || wanted.sha256.is_empty() {
            continue;
        }
        let is_same = |m: &&LibraryMod| m.sha256 == wanted.sha256;
        // It can have been imported twice. Then the name tells which one is meant.
        let named = free
            .iter()
            .position(|m| is_same(m) && m.name == wanted.name);
        if let Some(at) = named.or_else(|| free.iter().position(is_same)) {
            *found = Some(Match {
                key: free.remove(at).key.clone(),
                is_same_file: true,
            });
        }
    }

    // What is left can only be told by its page, if that is the page of one mod on each side.
    let missing: Vec<usize> = (0..shared.len())
        .filter(|at| {
            let wanted = &shared[*at];
            found[*at].is_none() && wanted.id <= 0 && !wanted.page.is_empty()
        })
        .collect();
    for at in &missing {
        let page = &shared[*at].page;
        let is_only_one = missing.iter().filter(|m| shared[**m].page == *page).count() == 1;
        let mut same = free.iter().filter(|m| m.page == *page);
        if let (true, Some(item), None) = (is_only_one, same.next(), same.next()) {
            found[*at] = Some(Match {
                key: item.key.clone(),
                is_same_file: false,
            });
        }
    }
    found
}

/// What to tell the player about a mod of another player.
pub fn describe_file(
    wanted: &SharedMod,
    matches: &[Option<Match>],
    library: &[LibraryMod],
) -> FileByHand {
    let is_free = |item: &&LibraryMod| !matches.iter().flatten().any(|m| m.key == item.key);
    let here = library
        .iter()
        .filter(|m| m.modio_id <= 0 && !m.page.is_empty() && m.page == wanted.page)
        .filter(is_free)
        .map(|m| m.name.clone())
        .collect();
    FileByHand {
        name: wanted.name.clone(),
        page: wanted.page.clone(),
        needs_page: needs_page(wanted),
        here,
    }
}

/// Whether only its page can tell that it is here.
pub fn needs_page(wanted: &SharedMod) -> bool {
    !wanted.page.is_empty() && wanted.sha256.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyse::Strategy;
    use crate::library::tests::item;

    fn shared(sha256: &str, page: &str) -> SharedMod {
        let json = serde_json::json!({
            "id": 0, "name": "M", "enabled": true, "sha256": sha256, "page": page
        });
        serde_json::from_value(json).unwrap()
    }

    fn here(key: &str, sha256: &str, page: &str) -> LibraryMod {
        LibraryMod {
            sha256: sha256.into(),
            page: page.into(),
            ..item(key, 0, Strategy::GameDir, &[])
        }
    }

    /// `=a` for the same file as mod a, `~a` for its page.
    fn matches(wanted: &[SharedMod], library: &[LibraryMod]) -> Vec<String> {
        find_matches(wanted, library)
            .into_iter()
            .map(|m| {
                m.map_or(String::new(), |m| {
                    format!("{}{}", if m.is_same_file { "=" } else { "~" }, m.key)
                })
            })
            .collect()
    }

    #[test]
    fn the_same_file_needs_no_page() {
        let library = [here("a", "1", ""), here("b", "2", "P")];
        assert_eq!(
            matches(&[shared("2", ""), shared("1", "Q")], &library),
            ["=b", "=a"]
        );
        assert_eq!(
            matches(&[shared("3", ""), shared("", "")], &library),
            ["", ""]
        );
        // Imported twice here, once there.
        let twice = [here("a", "1", ""), here("b", "1", "")];
        assert_eq!(matches(&[shared("1", "")], &twice), ["=a"]);
        assert_eq!(
            matches(&[shared("1", ""), shared("1", ""), shared("1", "")], &twice),
            ["=a", "=b", ""]
        );
    }

    #[test]
    fn a_page_counts_only_if_it_leaves_no_doubt() {
        let two = [shared("1", "P"), shared("2", "P")];
        // One of the two is here: the other one is still missing.
        assert_eq!(matches(&two, &[here("a", "1", "P")]), ["=a", ""]);
        assert_eq!(
            matches(&two, &[here("a", "2", "P"), here("b", "1", "P")]),
            ["=b", "=a"]
        );
        // An older file is left over for the other one.
        assert_eq!(
            matches(&two, &[here("a", "1", "P"), here("b", "0", "P")]),
            ["=a", "~b"]
        );
        // Nothing tells which is which.
        assert_eq!(
            matches(&two, &[here("a", "", "P"), here("b", "", "P")]),
            ["", ""]
        );
        assert_eq!(matches(&two, &[here("a", "", "P")]), ["", ""]);
        assert_eq!(
            matches(&two[..1], &[here("a", "", "P"), here("b", "", "P")]),
            [""]
        );
        assert_eq!(matches(&[shared("", "P")], &[here("a", "9", "P")]), ["~a"]);
        assert_eq!(matches(&[shared("", "P")], &[here("a", "9", "Q")]), [""]);
    }

    #[test]
    fn mods_from_modio_take_no_part() {
        let modio = LibraryMod {
            modio_id: 5,
            ..here("a", "1", "P")
        };
        assert_eq!(matches(&[shared("1", "P")], &[modio]), [""]);
        let from_modio = SharedMod {
            id: 5,
            ..shared("1", "P")
        };
        assert_eq!(
            matches(&[from_modio, shared("", "P")], &[here("a", "1", "P")]),
            ["", "~a"]
        );
    }
}
