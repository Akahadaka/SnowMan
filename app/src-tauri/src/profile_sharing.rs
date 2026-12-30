//! The part of [`App`] that hands out profiles, takes in those of other players, and goes back to
//! earlier copies of the player's own.

use super::{lock, modio_key, name_version, App, Event};
use crate::deploy;
use crate::error::{Context, Result};
use crate::library::{read_profile_code, Library, Reach, SharedMod, SharedOutcome};
use crate::model::{
    AppState, CopyReason, FileByHand, ImportFailure, ImportResult, LibraryMod, ProfileCopy,
    ProfileMod, Received, ReceivedMod, SharedModPreview, SharedModStatus, SharedProfilePreview,
    UpdateWay,
};
use crate::modio;
use crate::profile_copies::CopiedMod;
use crate::profile_updates::{describe_known, Comparison};
use crate::shared_imports::{describe_file, find_matches, Match};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_PROFILE_FILE: u64 = 1 << 20;

/// Mods to put into a profile, in their order.
struct Filling<'a> {
    profile: &'a str,
    /// None for those that the player does not want.
    wanted: &'a [Option<SharedMod>],
    /// The mods here that stand for those that are not from mod.io.
    matches: &'a [Option<Match>],
    /// It is the player's own list, not that of somebody else.
    is_own: bool,
}

impl App {
    pub fn export_profile(&self, id: &str) -> Result<String> {
        lock(&self.library).export_profile(id)
    }

    pub fn save_profile_file(&self, id: &str, path: &str) -> Result<()> {
        let code = self.export_profile(id)?;
        deploy::write_atomic(Path::new(path), code.as_bytes())
    }

    /// Returns the code in a profile file.
    pub fn read_profile_file(path: &Path) -> Result<String> {
        let mut code = String::new();
        fs::File::open(path)
            .and_then(|f| f.take(MAX_PROFILE_FILE).read_to_string(&mut code))
            .context(|| format!("Cannot read {}", path.display()))?;
        read_profile_code(&code)?;
        Ok(code.trim().into())
    }

    /// Remembers a profile file that the program was started with, and tells the UI.
    pub fn open_profile_file(&self, arguments: impl Iterator<Item = PathBuf>) {
        let is_profile = |p: &PathBuf| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("snowman"))
        };
        if let Some(path) = arguments.into_iter().find(is_profile) {
            *lock(&self.opened_profile) = Some(path);
            (self.emit)(Event::ProfileOpened);
        }
    }

    pub fn take_opened_profile(&self) -> Result<Option<String>> {
        let path = lock(&self.opened_profile).take();
        path.map(|p| Self::read_profile_file(&p)).transpose()
    }

    /// Lists what a shared profile holds, and what it would change here. Downloads nothing.
    pub fn inspect_profile(&self, code: &str) -> Result<SharedProfilePreview> {
        let shared = read_profile_code(code)?;
        let library = lock(&self.library);
        let matches = find_matches(&shared.mods, &library.mods);
        let status = |wanted: &SharedMod, found: &Option<Match>| {
            if wanted.id <= 0 {
                return match found {
                    Some(found) if found.is_same_file => SharedModStatus::Installed,
                    Some(_) => SharedModStatus::SamePage,
                    None => SharedModStatus::ByHand,
                };
            }
            let key = modio_key(wanted.id);
            // A code from an older SnowMan does not say which version, so any will do.
            let own = if wanted.file == 0 {
                library.newest(&key)
            } else {
                library.find(&key, wanted.file)
            };
            own.map_or(SharedModStatus::Download, |_| SharedModStatus::Installed)
        };
        Ok(SharedProfilePreview {
            known: describe_known(&library, &shared, &matches),
            mods: shared
                .mods
                .iter()
                .zip(&matches)
                .map(|(wanted, found)| SharedModPreview {
                    status: status(wanted, found),
                    name: wanted.name.clone(),
                    version: wanted.version.clone(),
                    pinned: wanted.pinned,
                    enabled: wanted.enabled,
                    page: wanted.page.clone(),
                    has_checksum: !wanted.sha256.is_empty(),
                })
                .collect(),
            name: shared.name,
            shared_at: shared.shared_at,
        })
    }

    /// Makes a new profile from a shared one.
    pub fn import_profile(&self, code: &str, name: &str) -> Result<ImportResult> {
        self.game()?;
        self.require_idle()?;
        let shared = read_profile_code(code)?;
        let profile = self.add_shared_profile(name, &shared.share_id)?;
        let matches = find_matches(&shared.mods, &lock(&self.library).mods);
        let wanted: Vec<Option<SharedMod>> = shared.mods.iter().cloned().map(Some).collect();
        let (result, got) = self.fill_profile(&Filling {
            profile: &profile,
            wanted: &wanted,
            matches: &matches,
            is_own: false,
        })?;
        let received = Received {
            at: shared.shared_at,
            mods: shared
                .mods
                .into_iter()
                .zip(got)
                .map(|(shared, entry)| ReceivedMod { shared, entry })
                .collect(),
        };
        self.edit(|l| {
            l.finish_import(&profile, "", Some(received), &[])
                .map(|_| ())
        })?;
        Ok(result)
    }

    /// Makes an empty profile and returns its id. The user can switch to another one while it is filled.
    fn add_shared_profile(&self, name: &str, share_id: &str) -> Result<String> {
        let mut profile = String::new();
        self.edit(|l| {
            profile = l.add_profile(name, Vec::new())?;
            l.finish_import(&profile, share_id, None, &[]).map(|_| ())
        })?;
        Ok(profile)
    }

    /// Updates a profile from a shared one. `drop` are the keys of own mods that a merge should not
    /// keep.
    pub fn update_profile(
        &self,
        code: &str,
        id: &str,
        way: UpdateWay,
        drop: &[String],
    ) -> Result<ImportResult> {
        self.game()?;
        self.require_idle()?;
        let shared = read_profile_code(code)?;
        let _busy = self.start(
            &format!("profile:{id}"),
            "This profile is being updated already.",
        )?;
        self.copy_profile(id, CopyReason::Update)?;
        let before = lock(&self.library).clone();
        let profile = before.profile(id).ok_or("That profile no longer exists.")?;
        let matches = find_matches(&shared.mods, &before.mods);
        let comparison = Comparison::new(&before, profile, &shared.mods, &matches);
        let plan = comparison.plan(way, drop);
        let (mut result, got) = self.fill_profile(&Filling {
            profile: id,
            wanted: &plan.wanted,
            matches: &matches,
            is_own: false,
        })?;
        let received = comparison.received(&shared.shared_at, &plan, way, got);
        self.edit(|l| {
            result.removed = l.finish_import(id, &shared.share_id, Some(received), &plan.gone)?;
            Ok(())
        })?;
        self.clean_up();
        if !plan.kept.is_empty() {
            result.notes.push(format!(
                "Different from the shared profile, as you wanted: {}. Playing together needs the same mods, so share this profile with the others if you keep it like this.",
                plan.kept.join(", ")
            ));
        }
        Ok(result)
    }

    /// Puts mods into a profile one after the other, each at the end. Returns what the profile has for
    /// each of them. The result only lists those that are not as they were before.
    fn fill_profile(&self, filling: &Filling) -> Result<(ImportResult, Vec<Option<ProfileMod>>)> {
        let Filling {
            profile,
            wanted,
            matches,
            is_own,
        } = *filling;
        let mut result = ImportResult::default();
        let mut got = Vec::new();
        for (wanted, found) in wanted.iter().zip(matches) {
            let Some(wanted) = wanted else {
                got.push(None);
                continue;
            };
            let key = found
                .as_ref()
                .map_or_else(|| modio_key(wanted.id), |m| m.key.clone());
            let entry = || lock(&self.library).entry(profile, &key).cloned();
            let before = entry();
            let fetched = match found {
                _ if wanted.id > 0 => self.fetch_shared(wanted, profile),
                Some(found) => self
                    .edit(|l| l.add_to_profile(profile, &found.key))
                    .map(|_| None),
                None if is_own => Err("Its file is no longer here. Import it again.".into()),
                None => {
                    let library = lock(&self.library);
                    let file = describe_file(wanted, matches, &library.mods);
                    result.to_fetch.push(file);
                    got.push(None);
                    continue;
                }
            };
            let error = match fetched {
                Ok(note) => {
                    result.notes.extend(note);
                    None
                }
                Err(error) => Some(error),
            };
            let is_same_file = match found {
                Some(found) => found.is_same_file,
                None => entry().is_some_and(|m| m.file_id == wanted.file),
            };
            if let Some(found) = found.as_ref().filter(|_| !is_same_file && error.is_none()) {
                let library = lock(&self.library);
                let name = library.newest(&found.key).map(|m| m.name.clone());
                if is_own {
                    result.notes.push(format!(
                        "{}: you have imported another file of it since. That one is used.",
                        wanted.name
                    ));
                } else {
                    result.to_compare.push(FileByHand {
                        here: name.into_iter().collect(),
                        ..describe_file(wanted, matches, &library.mods)
                    });
                }
            }
            if entry().is_some() {
                let mut added = SharedOutcome::default();
                self.edit(|l| {
                    added = l.add_shared(profile, &key, wanted, is_own && is_same_file)?;
                    Ok(())
                })?;
                if added.options_differ {
                    result.notes.push(format!(
                        "{}: some of the shared options do not exist here. Check its options.",
                        wanted.name
                    ));
                }
                if entry() == before {
                    // Nothing to report.
                } else if added.is_left_off {
                    result.left_off.push(wanted.name.clone());
                } else if error.is_none() {
                    result.installed.push(wanted.name.clone());
                }
            }
            if let Some(error) = error {
                result.failed.push(ImportFailure {
                    name: wanted.name.clone(),
                    error,
                });
            }
            got.push(entry());
        }
        Ok((result, got))
    }

    /// Adds a shared mod from mod.io to a profile, in the same version if possible. Other profiles
    /// keep theirs. Returns what is different, if anything.
    fn fetch_shared(&self, wanted: &SharedMod, profile: &str) -> Result<Option<String>> {
        if wanted.file == 0 {
            // A code from an older SnowMan, which does not say more.
            if !self.reuse(wanted.id, profile)?
                && self.install_one_modio(wanted.id, Reach::Only(profile, None), None)?
            {
                self.add_dependencies(wanted.id, profile, &mut HashSet::from([wanted.id]))?;
            }
            return Ok(None);
        }
        let key = modio_key(wanted.id);
        self.wait_until_free(&key);
        // Asking for it again would download it again.
        let used = lock(&self.library).used_by(profile, &key).cloned();
        if used.is_some_and(|item| item.file_id == wanted.file && self.is_intact(&item)) {
            return Ok(None);
        }
        // The list is complete as it is: what a mod needs is in it, unless the player removed it.
        let exactly = Reach::Only(profile, Some(wanted.pinned));
        let Err(error) = self.install_one_modio(wanted.id, exactly, Some(wanted)) else {
            return Ok(None);
        };
        // Any other version is better than nothing. Authors delete old files, and then the newest one
        // is what the others will move to.
        let is_gone = modio::is_gone(&error);
        let newest = if is_gone {
            self.install_one_modio(wanted.id, Reach::Only(profile, None), None)
                .map(|_| ())
                .map_err(|e| format!("The wanted version is no longer on mod.io. The newest: {e}"))
        } else {
            // Trying again can still give the right version.
            Err(error)
        };
        if let Err(error) = newest {
            if !self.reuse(wanted.id, profile)? {
                return Err(error);
            }
        }
        let version = lock(&self.library)
            .used_by(profile, &key)
            .map_or(String::new(), |m| m.version.clone());
        Ok(Some(format!(
            "{}: the wanted version {} {}. You have {}{}, so playing together may not work.",
            wanted.name,
            name_version(&wanted.version),
            if is_gone {
                "is no longer on mod.io"
            } else {
                "could not be downloaded"
            },
            name_version(&version),
            if wanted.pinned { ", not pinned" } else { "" }
        )))
    }

    pub fn delete_profile(&self, id: &str) -> Result<AppState> {
        self.copy_profile(id, CopyReason::Delete)?;
        self.edit(|l| l.delete_profile(id))?;
        // Versions that only this profile used have gone with it.
        self.clean_up();
        Ok(self.state())
    }

    // ----- earlier copies

    fn copy_profile(&self, id: &str, reason: CopyReason) -> Result<()> {
        let library = lock(&self.library);
        self.copies.add(&library, id, reason)
    }

    pub fn list_profile_copies(&self) -> Vec<ProfileCopy> {
        self.copies.list()
    }

    /// Makes a new profile from an earlier copy, so that nothing is lost by it.
    pub fn restore_profile(&self, copy: &str, name: &str) -> Result<ImportResult> {
        self.game()?;
        self.require_idle()?;
        let copy = self.copies.read(copy)?;
        let matches = find_copied(&copy.mods, &lock(&self.library));
        let wanted: Vec<Option<SharedMod>> =
            copy.mods.into_iter().map(|m| Some(m.shared)).collect();
        let profile = self.add_shared_profile(name, &copy.share_id)?;
        let (result, _) = self.fill_profile(&Filling {
            profile: &profile,
            wanted: &wanted,
            matches: &matches,
            is_own: true,
        })?;
        self.edit(|l| {
            l.finish_import(&profile, "", copy.received, &[])
                .map(|_| ())
        })?;
        Ok(result)
    }
}

/// The mods here that were in a copy, for those that are not from mod.io. Their keys never change, but
/// their files can.
fn find_copied(copied: &[CopiedMod], library: &Library) -> Vec<Option<Match>> {
    let find = |copied: &CopiedMod| {
        let is_same = |item: &&LibraryMod| item.modio_id <= 0;
        let item = library.newest(&copied.key).filter(is_same)?;
        Some(Match {
            key: item.key.clone(),
            is_same_file: item.sha256 == copied.shared.sha256,
        })
    };
    copied
        .iter()
        .map(|m| (m.shared.id <= 0).then(|| find(m)).flatten())
        .collect()
}
