//! What a shared profile would change in the profile that is here, and what merging the two leads to.
//! Nothing is changed here: `App` carries it out.

use crate::app::modio_key;
use crate::library::{has_other_options, starts_enabled, Library, SharedMod, SharedProfile};
use crate::model::{
    KnownProfile, LibraryMod, ModChange, ModChangeKind, OwnChange, Profile, ProfileMod, Received,
    ReceivedMod, UpdateWay,
};
use crate::shared_imports::{find_matches, Match};
use std::collections::HashSet;

/// What can differ about a mod that both sides have.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Fields {
    /// With the pin.
    version: bool,
    enabled: bool,
    selected: bool,
}

impl Fields {
    fn and(self, other: Self) -> Self {
        Self {
            version: self.version && other.version,
            enabled: self.enabled && other.enabled,
            selected: self.selected && other.selected,
        }
    }
}

/// A mod of the shared profile.
struct Pair<'a> {
    wanted: &'a SharedMod,
    now: Option<(&'a ProfileMod, &'a LibraryMod)>,
    base: Option<&'a ReceivedMod>,
    differs: Fields,
    /// What the player has changed since the profile was received.
    own: Fields,
    /// What the other player has not.
    unchanged: Fields,
    /// It was imported by hand on both sides, from different files.
    is_other_file: bool,
    /// The player has had it, and has it no longer.
    is_taken_out: bool,
}

impl Pair<'_> {
    /// What stays as the player has it when the two are merged.
    fn kept(&self) -> Fields {
        self.differs.and(self.own).and(self.unchanged)
    }
}

/// A mod that only the profile here has.
struct Rest<'a> {
    item: &'a LibraryMod,
    /// It came with the shared profile, so the other player has taken it out.
    was_shared: bool,
}

pub struct Comparison<'a> {
    pairs: Vec<Pair<'a>>,
    rest: Vec<Rest<'a>>,
    has_base: bool,
    is_order_different: bool,
    is_order_own: bool,
}

/// What to do to the profile here.
#[derive(Debug, PartialEq)]
pub struct Plan {
    /// One for each mod of the shared profile. None for those that stay out.
    pub wanted: Vec<Option<SharedMod>>,
    /// The keys of the mods to take out.
    pub gone: Vec<String>,
    /// The names of the mods that will differ from the shared profile, because the player wants that.
    pub kept: Vec<String>,
}

/// The profile here that a shared one is about, and whether that is certain.
pub fn find_known<'a>(library: &'a Library, shared: &SharedProfile) -> Option<(&'a Profile, bool)> {
    let choose = |is_it: &dyn Fn(&&Profile) -> bool| {
        let active = Some(library.active()).filter(is_it);
        active.or_else(|| library.profiles.iter().rev().find(is_it))
    };
    let by_id = |p: &&Profile| !shared.share_id.is_empty() && p.share_id() == shared.share_id;
    let name = shared.name.trim().to_lowercase();
    // A profile that was received under another id is a different one, whatever its name.
    let by_name = |p: &&Profile| {
        !name.is_empty()
            && p.name.trim().to_lowercase() == name
            && (shared.share_id.is_empty() || p.share_id.is_empty())
    };
    choose(&by_id)
        .map(|p| (p, true))
        .or_else(|| choose(&by_name).map(|p| (p, false)))
}

/// What a shared profile is compared with, to tell who has changed what.
pub struct Base<'a> {
    pub list: Option<&'a Received>,
    kind: BaseKind,
}

#[derive(Clone, Copy, PartialEq)]
enum BaseKind {
    /// The shared profile is one that was shared from here.
    Own,
    /// The last one that both players had, and the shared one is new.
    Common,
    /// The last one that was received. The shared one does not say what it was made from.
    Last,
    /// The same, and the shared one went into this profile long ago.
    Past,
    /// They have gone different ways, and nobody knows since when.
    Lost,
}

pub fn find_base<'a>(profile: &'a Profile, shared: &SharedProfile) -> Base<'a> {
    let base = |list, kind| Base { list, kind };
    let received = profile.received.as_ref();
    if shared.share_id.is_empty() || shared.share_id != profile.share_id() {
        return base(received, BaseKind::Last);
    }
    let sent = profile.sent.iter().find(|s| s.at == shared.shared_at);
    if let Some(sent) = sent {
        if sent.mods.is_empty() {
            return base(received, BaseKind::Own);
        }
        // Two players can share in the same second.
        if sent.mods.iter().map(|m| &m.shared).eq(&shared.mods) {
            return base(Some(sent), BaseKind::Own);
        }
    }
    if received.is_some_and(|r| r.at == shared.shared_at) {
        return base(received, BaseKind::Last);
    }
    if profile.history().contains(&shared.shared_at) {
        return base(received, BaseKind::Past);
    }
    let sent = profile.sent.iter().filter(|s| !s.mods.is_empty());
    let common = sent
        .chain(&profile.received_before)
        .chain(received)
        .filter(|list| shared.history.contains(&list.at))
        .max_by(|a, b| a.at.cmp(&b.at));
    match common {
        Some(list) => base(Some(list), BaseKind::Common),
        None if shared.history.is_empty() => base(received, BaseKind::Last),
        None => base(None, BaseKind::Lost),
    }
}

/// The mods of a profile for a code. What the player could not have is no decision, so it is passed on
/// as it was received: a mod that is still missing, and code that was left off.
pub fn describe_shared(library: &Library, profile: &Profile) -> Vec<ReceivedMod> {
    let mut list: Vec<ReceivedMod> = library
        .describe_mods(profile)
        .map(|(key, shared)| ReceivedMod {
            shared,
            entry: profile.mods.iter().find(|m| m.key == key).cloned(),
        })
        .collect();
    let received = profile.received.as_ref().map_or(&[][..], |r| &r.mods);
    let keys = find_keys(received, library, profile);
    let mut next = 0;
    for (old, key) in received.iter().zip(keys) {
        let is_it = |m: &ReceivedMod| m.entry.as_ref().map(|e| &e.key) == key.as_ref();
        let found = list.iter().position(|m| m.entry.is_some() && is_it(m));
        match (found, &old.entry) {
            (Some(at), entry) => {
                let is_left_off = entry.as_ref().is_some_and(|e| !e.enabled);
                list[at].shared.enabled |= is_left_off && old.shared.enabled;
                next = at + 1;
            }
            (None, None) => {
                list.insert(next, old.clone());
                next += 1;
            }
            (None, Some(_)) => {}
        }
    }
    list
}

/// As [`find_matches`], for a profile that is here. What was received for a mod stays the one that is
/// meant, also if it is another file by now. A mod that can only be told by its name is the one that the
/// player imported when asked to.
pub fn find_matches_in(
    library: &Library,
    profile: &Profile,
    base: Option<&Received>,
    shared: &[SharedMod],
) -> Vec<Option<Match>> {
    let base = base.map_or(&[][..], |r| &r.mods);
    let mut matches = find_matches(shared, &library.mods);
    let find_here = |key: &str| {
        let entry = profile.mods.iter().find(|m| m.key == key)?;
        library.find(key, entry.file_id)
    };
    for at in 0..shared.len() {
        let wanted = &shared[at];
        let is_found = |m: &Match| m.is_same_file || find_here(&m.key).is_some();
        if wanted.id > 0 || matches[at].as_ref().is_some_and(is_found) {
            continue;
        }
        let is_free = |m: &&LibraryMod| !matches.iter().flatten().any(|found| found.key == m.key);
        let received = find_received(base, shared, wanted)
            .and_then(|at| find_here(&base[at].entry.as_ref()?.key))
            .filter(is_free);
        let item = received.or_else(|| {
            let is_only_one = shared
                .iter()
                .filter(|m| m.id <= 0 && m.name == wanted.name)
                .count()
                == 1;
            let mut named = profile
                .mods
                .iter()
                .filter_map(|m| library.find(&m.key, m.file_id))
                .filter(|m| m.modio_id <= 0 && m.name == wanted.name)
                .filter(|m| m.page.is_empty() || wanted.page.is_empty())
                .filter(is_free);
            let item = named.next().filter(|_| named.next().is_none());
            item.filter(|_| is_only_one && wanted.sha256.is_empty())
        });
        if let Some(item) = item {
            // Without a checksum, that is as far as anybody can tell.
            let is_unknown = item.sha256.is_empty() || wanted.sha256.is_empty();
            matches[at] = Some(Match {
                key: item.key.clone(),
                is_same_file: is_unknown && item.name == wanted.name,
            });
        }
    }
    matches
}

/// What to remember if a shared profile is newer than what was received last, but has nothing new. Later
/// ones are then compared with it.
pub fn receive_same(library: &Library, shared: &SharedProfile) -> Option<(String, Received)> {
    let (profile, is_certain) = find_known(library, shared)?;
    let base = find_base(profile, shared);
    let received = profile.received.as_ref();
    let is_news = received.is_none_or(|r| r.at < shared.shared_at);
    if !is_certain || !is_news || base.kind == BaseKind::Own || shared.shared_at.is_empty() {
        return None;
    }
    let matches = find_matches_in(library, profile, base.list, &shared.mods);
    let comparison = Comparison::new(library, profile, base.list, &shared.mods, &matches);
    if !comparison.changes().is_empty() {
        return None;
    }
    let remember = |pair: &Pair| ReceivedMod {
        shared: pair.wanted.clone(),
        entry: pair.now.map(|(entry, _)| entry.clone()),
    };
    let received = Received {
        at: shared.shared_at.clone(),
        history: shared.history.clone(),
        mods: comparison.pairs.iter().map(remember).collect(),
    };
    Some((profile.id.clone(), received))
}

/// Everything that the player should know before deciding about a shared profile.
pub fn describe_known(
    library: &Library,
    shared: &SharedProfile,
    matches: &[Option<Match>],
) -> Option<KnownProfile> {
    let (profile, is_certain) = find_known(library, shared)?;
    let base = find_base(profile, shared);
    let comparison = Comparison::new(library, profile, base.list, &shared.mods, matches);
    // A file of the player's own is old as soon as the profile was changed after it.
    let list = base.list.filter(|_| base.kind != BaseKind::Own);
    let known_at = list.map_or(&profile.changed_at, |r| &r.at);
    let is_before =
        !shared.shared_at.is_empty() && !known_at.is_empty() && shared.shared_at < *known_at;
    let is_older = match base.kind {
        BaseKind::Common | BaseKind::Lost => false,
        BaseKind::Past => true,
        BaseKind::Own | BaseKind::Last => is_before,
    };
    let own_changes = comparison.own_changes();
    Some(KnownProfile {
        id: profile.id.clone(),
        name: profile.name.clone(),
        is_certain,
        is_older,
        known_at: known_at.clone(),
        is_changed_since: list.is_none(),
        has_base: comparison.has_base,
        can_merge: own_changes.iter().any(|c| c.is_kept) && !(is_older && comparison.has_base),
        changes: comparison.changes(),
        own_changes,
    })
}

impl<'a> Comparison<'a> {
    pub fn new(
        library: &'a Library,
        profile: &'a Profile,
        compared: Option<&'a Received>,
        shared: &'a [SharedMod],
        matches: &[Option<Match>],
    ) -> Self {
        let base: &[ReceivedMod] = compared.map_or(&[], |r| &r.mods);
        let base_keys = find_keys(base, library, profile);
        let now = |key: &str| {
            let entry = profile.mods.iter().find(|m| m.key == key)?;
            Some((entry, library.find(key, entry.file_id)?))
        };
        let keys: Vec<Option<String>> = shared
            .iter()
            .zip(matches)
            .map(|(wanted, found)| key_of(wanted, found.as_ref()))
            .collect();
        let pairs: Vec<Pair> = shared
            .iter()
            .zip(&keys)
            .zip(matches)
            .map(|((wanted, key), found)| {
                let is_same_key = |at: &usize| key.is_some() && base_keys[*at] == *key;
                let at = (0..base.len())
                    .find(is_same_key)
                    .or_else(|| find_received(base, shared, wanted));
                let is_same_file = found.as_ref().is_none_or(|m| m.is_same_file);
                let now = key.as_deref().and_then(now);
                let base = at.map(|at| &base[at]);
                // Not if it is here as another mod than the shared one.
                let had = base.and_then(|b| b.entry.as_ref());
                let is_taken_out = now.is_none()
                    && had.is_some_and(|had| profile.mods.iter().all(|m| m.key != had.key));
                Pair::new(wanted, now, base, is_same_file, is_taken_out)
            })
            .collect();
        let shared_keys: Vec<&str> = keys.iter().flatten().map(String::as_str).collect();
        let here: Vec<&str> = profile.mods.iter().map(|m| m.key.as_str()).collect();
        let received: Vec<&str> = base
            .iter()
            .filter_map(|b| b.entry.as_ref().map(|e| e.key.as_str()))
            .collect();
        let is_order_different = !is_same_order(&here, &shared_keys);
        Self {
            rest: profile
                .mods
                .iter()
                .filter(|m| !shared_keys.contains(&&*m.key))
                .filter_map(|m| now(&m.key))
                .map(|(entry, item)| Rest {
                    item,
                    was_shared: base_keys.iter().flatten().any(|key| *key == entry.key),
                })
                .collect(),
            pairs,
            has_base: compared.is_some(),
            is_order_different,
            is_order_own: is_order_different && !is_same_order(&here, &received),
        }
    }

    pub fn is_order_different(&self) -> bool {
        self.is_order_different
    }

    /// What would be different afterwards if the profile became the shared one.
    pub fn changes(&self) -> Vec<ModChange> {
        let mut changes = Vec::new();
        for pair in &self.pairs {
            let wanted = pair.wanted;
            let mut add = |kind, from: &str| {
                changes.push(ModChange {
                    name: wanted.name.clone(),
                    kind,
                    from: from.into(),
                    to: wanted.version.clone(),
                });
            };
            let Some((entry, item)) = pair.now else {
                add(ModChangeKind::Added, "");
                continue;
            };
            if pair.differs.version {
                let kind = if wanted.file != 0 && wanted.file != entry.file_id {
                    ModChangeKind::Version
                } else if entry.pinned {
                    ModChangeKind::Unpinned
                } else {
                    ModChangeKind::Pinned
                };
                add(kind, &item.version);
            }
            if pair.is_other_file {
                add(ModChangeKind::File, "");
            }
            if pair.differs.enabled {
                add(switched(wanted.enabled), &item.version);
            }
            if pair.differs.selected {
                add(ModChangeKind::Options, &item.version);
            }
        }
        changes.extend(self.rest.iter().map(|rest| ModChange {
            name: rest.item.name.clone(),
            kind: ModChangeKind::Removed,
            from: rest.item.version.clone(),
            to: String::new(),
        }));
        if self.is_order_different {
            changes.push(ModChange::order());
        }
        changes
    }

    /// What the player has changed, as far as the shared profile is different. Without a received
    /// list, these are the mods that only the player has: nobody can tell who made that difference.
    pub fn own_changes(&self) -> Vec<OwnChange> {
        let mut changes = Vec::new();
        for pair in &self.pairs {
            let mut add = |kind, is_kept| {
                changes.push(OwnChange {
                    key: String::new(),
                    name: pair.wanted.name.clone(),
                    kind,
                    is_kept,
                });
            };
            if pair.is_taken_out {
                add(ModChangeKind::Removed, true);
            }
            let Some((entry, _)) = pair.now else {
                continue;
            };
            let (own, kept) = (pair.differs.and(pair.own), pair.kept());
            if own.version {
                let kind = if entry.pinned {
                    ModChangeKind::Pinned
                } else {
                    ModChangeKind::Unpinned
                };
                add(kind, kept.version);
            }
            if own.enabled {
                add(switched(entry.enabled), kept.enabled);
            }
            if own.selected {
                add(ModChangeKind::Options, kept.selected);
            }
        }
        for rest in self.rest.iter().filter(|r| !r.was_shared) {
            changes.push(OwnChange {
                key: rest.item.key.clone(),
                name: rest.item.name.clone(),
                kind: ModChangeKind::Added,
                is_kept: true,
            });
        }
        if self.has_base && self.is_order_own {
            changes.push(OwnChange {
                key: String::new(),
                name: String::new(),
                kind: ModChangeKind::Order,
                is_kept: false,
            });
        }
        changes
    }

    /// `drop` are the keys of the player's own mods that a merge should not keep.
    pub fn plan(&self, way: UpdateWay, drop: &[String]) -> Plan {
        if way == UpdateWay::Match {
            return Plan {
                wanted: self.pairs.iter().map(|p| Some(p.wanted.clone())).collect(),
                gone: self.rest.iter().map(|r| r.item.key.clone()).collect(),
                kept: Vec::new(),
            };
        }
        let is_gone = |rest: &&Rest| rest.was_shared || drop.contains(&rest.item.key);
        let gone: Vec<String> = self
            .rest
            .iter()
            .filter(is_gone)
            .map(|r| r.item.key.clone())
            .collect();
        let mut kept: Vec<String> = Vec::new();
        for change in self.own_changes() {
            if change.is_kept && !gone.contains(&change.key) && !kept.contains(&change.name) {
                kept.push(change.name);
            }
        }
        Plan {
            wanted: self.pairs.iter().map(Pair::merge).collect(),
            gone,
            kept,
        }
    }

    /// The list to remember, from what the profile has `got` for each shared mod. What the player has
    /// kept is still their change next time, so there it stays as it was received.
    pub fn received(
        &self,
        shared: &SharedProfile,
        plan: &Plan,
        way: UpdateWay,
        got: Vec<Option<ProfileMod>>,
    ) -> Received {
        let remember =
            |((pair, wanted), got): ((&Pair, &Option<SharedMod>), Option<ProfileMod>)| {
                let old = pair.base.and_then(|b| b.entry.clone());
                let entry = match (wanted, got, old) {
                    (None, _, old) => old,
                    (_, Some(got), old) if way == UpdateWay::Merge => {
                        let shared = pair.wanted;
                        let old = old.unwrap_or_else(|| ProfileMod {
                            key: got.key.clone(),
                            file_id: shared.file,
                            pinned: shared.pinned,
                            enabled: shared.enabled,
                            selected: shared.selected.clone(),
                        });
                        Some(put_back(got, old, pair.kept()))
                    }
                    (_, got, _) => got,
                };
                ReceivedMod {
                    shared: pair.wanted.clone(),
                    entry,
                }
            };
        Received {
            at: shared.shared_at.clone(),
            history: shared.history.clone(),
            mods: self
                .pairs
                .iter()
                .zip(&plan.wanted)
                .zip(got)
                .map(remember)
                .collect(),
        }
    }
}

impl<'a> Pair<'a> {
    fn new(
        wanted: &'a SharedMod,
        now: Option<(&'a ProfileMod, &'a LibraryMod)>,
        base: Option<&'a ReceivedMod>,
        is_same_file: bool,
        is_taken_out: bool,
    ) -> Self {
        let differs = now.map_or(Fields::default(), |(entry, item)| Fields {
            version: item.modio_id > 0
                && if wanted.file == 0 {
                    entry.pinned
                } else {
                    entry.file_id != wanted.file || entry.pinned != wanted.pinned
                },
            // It is not turned on for the player, but what is on can stay on.
            enabled: entry.enabled
                != (wanted.enabled && (entry.enabled || starts_enabled(&item.plan))),
            selected: has_other_options(
                &item.plan,
                wanted.selected.as_deref(),
                entry.selected.as_deref(),
            ),
        });
        let received = base.and_then(|b| b.entry.as_ref());
        // Another mod can have taken its place, which starts as any other.
        let received = received.filter(|r| now.is_some_and(|(entry, _)| r.key == entry.key));
        let own = match (now, received) {
            (Some((entry, item)), Some(received)) => Fields {
                // An unpinned mod moves with the updates of other profiles, which decides nothing.
                version: entry.pinned != received.pinned
                    || entry.pinned && entry.file_id != received.file_id,
                enabled: entry.enabled != received.enabled,
                selected: has_other_options(
                    &item.plan,
                    received.selected.as_deref(),
                    entry.selected.as_deref(),
                ),
            },
            // It could not be had, and the player has got it since. Only what is not as it starts is a
            // choice.
            (Some((entry, item)), None) if base.is_some() => Fields {
                version: entry.pinned,
                enabled: entry.enabled != starts_enabled(&item.plan),
                selected: has_other_options(&item.plan, None, entry.selected.as_deref()),
            },
            _ => Fields::default(),
        };
        let unchanged = base.map_or(Fields::default(), |ReceivedMod { shared, .. }| Fields {
            version: shared.file == wanted.file && shared.pinned == wanted.pinned,
            enabled: shared.enabled == wanted.enabled,
            selected: shared.selected == wanted.selected,
        });
        Self {
            wanted,
            now,
            base,
            differs,
            own,
            unchanged,
            is_other_file: now.is_some_and(|(_, item)| {
                !is_same_file && !item.sha256.is_empty() && !wanted.sha256.is_empty()
            }),
            is_taken_out,
        }
    }

    /// The shared mod with what the player keeps.
    fn merge(&self) -> Option<SharedMod> {
        if self.is_taken_out {
            return None;
        }
        let mut wanted = self.wanted.clone();
        if let Some((entry, item)) = self.now {
            let kept = self.kept();
            if kept.version {
                wanted.file = entry.file_id;
                wanted.version.clone_from(&item.version);
                wanted.pinned = entry.pinned;
            }
            if kept.enabled {
                wanted.enabled = entry.enabled;
            }
            if kept.selected {
                wanted.selected.clone_from(&entry.selected);
            }
        }
        Some(wanted)
    }
}

fn put_back(got: ProfileMod, old: ProfileMod, kept: Fields) -> ProfileMod {
    let (file_id, pinned) = if kept.version {
        (old.file_id, old.pinned)
    } else {
        (got.file_id, got.pinned)
    };
    ProfileMod {
        key: got.key,
        file_id,
        pinned,
        enabled: if kept.enabled {
            old.enabled
        } else {
            got.enabled
        },
        selected: if kept.selected {
            old.selected
        } else {
            got.selected
        },
    }
}

fn switched(enabled: bool) -> ModChangeKind {
    if enabled {
        ModChangeKind::SwitchedOn
    } else {
        ModChangeKind::SwitchedOff
    }
}

fn key_of(shared: &SharedMod, found: Option<&Match>) -> Option<String> {
    if shared.id > 0 {
        Some(modio_key(shared.id))
    } else {
        found.map(|m| m.key.clone())
    }
}

/// The keys here of the mods that were received. One that had to be fetched by hand can be here by now.
fn find_keys(base: &[ReceivedMod], library: &Library, profile: &Profile) -> Vec<Option<String>> {
    let shared: Vec<SharedMod> = base.iter().map(|b| b.shared.clone()).collect();
    let matches = find_matches_in(library, profile, None, &shared);
    base.iter()
        .zip(&matches)
        .map(|(b, found)| match &b.entry {
            Some(entry) => Some(entry.key.clone()),
            None => key_of(&b.shared, found.as_ref()),
        })
        .collect()
}

/// Whether two codes mean the same mod, for one that is not here.
fn is_same_mod(a: &SharedMod, b: &SharedMod) -> bool {
    if a.id > 0 || b.id > 0 {
        a.id == b.id
    } else if a.sha256.is_empty() && b.sha256.is_empty() {
        a.name == b.name && a.page == b.page
    } else {
        a.sha256 == b.sha256
    }
}

/// The received mod that a shared one stands for, also if it has another file or page by now.
fn find_received(base: &[ReceivedMod], shared: &[SharedMod], wanted: &SharedMod) -> Option<usize> {
    base.iter()
        .position(|b| is_same_mod(&b.shared, wanted))
        .or_else(|| find_by_page(base, shared, wanted))
        .or_else(|| find_by_name(base, shared, wanted))
}

/// The received mod of the same name, if that leaves no doubt and nothing else tells them apart.
fn find_by_name(base: &[ReceivedMod], shared: &[SharedMod], wanted: &SharedMod) -> Option<usize> {
    let is_same = |m: &SharedMod| m.id <= 0 && m.name == wanted.name;
    let mut found = (0..base.len()).filter(|at| is_same(&base[*at].shared));
    let at = found.next()?;
    let is_only_one = found.next().is_none() && shared.iter().filter(|m| is_same(m)).count() == 1;
    let old = &base[at].shared;
    let can_be = (old.sha256.is_empty() || wanted.sha256.is_empty())
        && (old.page.is_empty() || wanted.page.is_empty() || old.page == wanted.page);
    (wanted.id <= 0 && is_only_one && can_be).then_some(at)
}

/// The received mod from the same page, if that leaves no doubt.
fn find_by_page(base: &[ReceivedMod], shared: &[SharedMod], wanted: &SharedMod) -> Option<usize> {
    let is_same = |m: &SharedMod| m.id <= 0 && !m.page.is_empty() && m.page == wanted.page;
    let mut found = (0..base.len()).filter(|at| is_same(&base[*at].shared));
    let at = found.next()?;
    let is_only_one = found.next().is_none() && shared.iter().filter(|m| is_same(m)).count() == 1;
    (wanted.id <= 0 && is_only_one).then_some(at)
}

/// Whether what is in both lists is in the same order there.
fn is_same_order(a: &[&str], b: &[&str]) -> bool {
    let (in_a, in_b): (HashSet<&&str>, HashSet<&&str>) = (a.iter().collect(), b.iter().collect());
    a.iter()
        .filter(|key| in_b.contains(key))
        .eq(b.iter().filter(|key| in_a.contains(key)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyse::Strategy;
    use crate::library::tests::item;

    /// A mod of a shared profile, in version 1 unless it is changed.
    fn shared(id: i64) -> SharedMod {
        let json = serde_json::json!({
            "id": id, "name": format!("M{id}"), "file": 1, "version": "v1", "enabled": true
        });
        serde_json::from_value(json).unwrap()
    }

    fn with_file(id: i64, file: i64) -> SharedMod {
        SharedMod {
            file,
            version: format!("v{file}"),
            ..shared(id)
        }
    }

    fn off(id: i64) -> SharedMod {
        SharedMod {
            enabled: false,
            ..shared(id)
        }
    }

    fn installed(id: i64, file_id: i64, strategy: Strategy) -> LibraryMod {
        let options = [("x", "g"), ("y", "g")];
        LibraryMod {
            name: format!("M{id}"),
            file_id,
            version: format!("v{file_id}"),
            ..item(&modio_key(id), id, strategy, &options)
        }
    }

    fn entry(id: i64) -> ProfileMod {
        ProfileMod {
            key: modio_key(id),
            file_id: 1,
            pinned: false,
            enabled: true,
            selected: None,
        }
    }

    /// Mods 1 to 6 in versions 1 to 3. Mod 6 has program code.
    fn library(mods: Vec<ProfileMod>, received: Option<Vec<ReceivedMod>>) -> Library {
        let mut library = Library {
            profiles: vec![Profile {
                id: "own".into(),
                name: "Crew".into(),
                created_at: String::new(),
                share_id: String::new(),
                changed_at: String::new(),
                sent: Vec::new(),
                received_before: Vec::new(),
                received: received.map(|mods| Received {
                    at: "2026-12-01T00:00:00Z".into(),
                    mods,
                    ..Received::default()
                }),
                mods,
            }],
            active_profile_id: "own".into(),
            ..Library::default()
        };
        for id in 1..=6 {
            let strategy = if id == 6 {
                Strategy::WholePak
            } else {
                Strategy::PakOverlay
            };
            library
                .mods
                .extend((1..=3).map(|file| installed(id, file, strategy)));
        }
        library
    }

    /// The received list of a profile that got exactly what was shared.
    fn received(ids: &[i64]) -> Vec<ReceivedMod> {
        ids.iter()
            .map(|id| ReceivedMod {
                shared: shared(*id),
                entry: Some(entry(*id)),
            })
            .collect()
    }

    struct Outcome {
        changes: Vec<String>,
        own: Vec<String>,
        merged: Plan,
    }

    fn say(kind: ModChangeKind, name: &str) -> String {
        format!("{name} {kind:?}")
    }

    /// With what was received.
    fn compared<'a>(library: &'a Library, wanted: &'a [SharedMod]) -> Comparison<'a> {
        let profile = &library.profiles[0];
        let base = profile.received.as_ref();
        let matches = find_matches_in(library, profile, base, wanted);
        Comparison::new(library, profile, base, wanted, &matches)
    }

    fn code(at: &str, history: &[&str], mods: Vec<SharedMod>) -> SharedProfile {
        SharedProfile {
            name: "Crew".into(),
            share_id: "own".into(),
            shared_at: at.into(),
            history: history.iter().map(|at| (*at).into()).collect(),
            mods,
        }
    }

    /// What was shared from here, with each mod as it is in the profile.
    fn sent(at: &str, mods: &[ReceivedMod]) -> Received {
        Received {
            at: at.into(),
            mods: mods.to_vec(),
            ..Received::default()
        }
    }

    fn compare(library: &Library, wanted: &[SharedMod]) -> Outcome {
        let comparison = compared(library, wanted);
        let changes = comparison.changes();
        let own = comparison.own_changes();
        Outcome {
            changes: changes.iter().map(|c| say(c.kind, &c.name)).collect(),
            own: own
                .iter()
                .map(|c| {
                    let lost = if c.is_kept { "" } else { " lost" };
                    format!("{}{lost}", say(c.kind, &c.name))
                })
                .collect(),
            merged: comparison.plan(UpdateWay::Merge, &[]),
        }
    }

    fn ids(plan: &Plan) -> Vec<i64> {
        plan.wanted.iter().flatten().map(|m| m.id).collect()
    }

    #[test]
    fn a_profile_that_the_player_left_alone_has_no_changes_of_its_own() {
        let mut mods = vec![entry(1), entry(2), entry(3)];
        // Another profile was updated, and this mod went along.
        mods[1].file_id = 2;
        let library = library(mods, Some(received(&[1, 2, 3])));
        let new = [with_file(1, 3), shared(2), off(3), shared(4)];
        let outcome = compare(&library, &new);
        assert_eq!(
            outcome.changes,
            ["M1 Version", "M2 Version", "M3 SwitchedOff", "M4 Added"]
        );
        assert!(outcome.own.is_empty(), "{:?}", outcome.own);
        assert!(outcome.merged.gone.is_empty() && outcome.merged.kept.is_empty());
        assert_eq!(outcome.merged.wanted, new.map(Some));

        assert!(!compare(&library, &[shared(1), shared(3)])
            .changes
            .is_empty());
        let same = [shared(1), with_file(2, 2), shared(3)];
        assert!(compare(&library, &same).changes.is_empty());
    }

    #[test]
    fn merging_takes_what_only_one_side_changed() {
        let mut mods = vec![entry(5), entry(2), entry(3), entry(4)];
        mods[1].enabled = false;
        mods[2].selected = Some(vec!["x".into()]);
        // Mod 1 was taken out, mod 5 added. The other player updated 2, and took out 4.
        let library = library(mods, Some(received(&[1, 2, 3, 4])));
        let new = [with_file(1, 2), with_file(2, 2), shared(3)];
        let outcome = compare(&library, &new);
        assert_eq!(
            outcome.own,
            ["M1 Removed", "M2 SwitchedOff", "M3 Options", "M5 Added"]
        );
        let plan = outcome.merged;
        assert_eq!(ids(&plan), [2, 3]);
        assert_eq!(plan.gone, ["modio-4"]);
        assert_eq!(plan.kept, ["M1", "M2", "M3", "M5"]);
        let second = plan.wanted[1].as_ref().unwrap();
        assert_eq!((second.file, second.enabled), (2, false));
        let third = plan.wanted[2].as_ref().unwrap();
        assert_eq!(third.selected, Some(vec!["x".to_string()]));
    }

    #[test]
    fn the_shared_profile_wins_where_both_changed_the_same() {
        let mut mods = vec![entry(2), entry(1), entry(3)];
        (mods[1].pinned, mods[1].file_id) = (true, 2);
        (mods[2].pinned, mods[2].file_id) = (true, 2);
        let library = library(mods, Some(received(&[1, 2, 3])));
        let new = [with_file(1, 3), shared(2), shared(3)];
        let outcome = compare(&library, &new);
        assert_eq!(outcome.own, ["M1 Pinned lost", "M3 Pinned", " Order lost"]);
        let files: Vec<_> = outcome
            .merged
            .wanted
            .iter()
            .flatten()
            .map(|m| (m.file, m.pinned))
            .collect();
        assert_eq!(files, [(3, false), (1, false), (2, true)]);
        assert_eq!(outcome.merged.kept, ["M3"]);

        // Both did the same: there is nothing left to ask.
        let mut mods = vec![entry(1)];
        mods[0].enabled = false;
        let library = super::tests::library(mods, Some(received(&[1])));
        assert!(compare(&library, &[off(1)]).own.is_empty());
    }

    #[test]
    fn what_could_not_be_had_is_no_change_of_the_player() {
        // Program code was left off, the version had gone, and a file was still to be fetched.
        let mut code = entry(6);
        code.enabled = false;
        let mut newest = entry(2);
        newest.file_id = 3;
        let by_hand = SharedMod {
            sha256: "a".repeat(64),
            ..with_file(0, 0)
        };
        let base = vec![
            ReceivedMod {
                shared: shared(6),
                entry: Some(code.clone()),
            },
            ReceivedMod {
                shared: shared(2),
                entry: Some(newest.clone()),
            },
            ReceivedMod {
                shared: by_hand.clone(),
                entry: None,
            },
        ];
        let mut library = library(vec![code, newest], Some(base));
        let new = [shared(6), shared(2), by_hand.clone()];
        let outcome = compare(&library, &new);
        assert_eq!(outcome.changes, ["M2 Version", "M0 Added"]);
        assert!(outcome.own.is_empty(), "{:?}", outcome.own);
        assert_eq!(outcome.merged.wanted.iter().flatten().count(), 3);

        // The player has fetched it by now, and the other one has taken it out.
        library.mods.push(LibraryMod {
            sha256: by_hand.sha256.clone(),
            ..item("hand", 0, Strategy::PakOverlay, &[])
        });
        library.profiles[0].mods.push(ProfileMod {
            key: "hand".into(),
            ..entry(1)
        });
        let outcome = compare(&library, &new[..2]);
        assert!(outcome.own.is_empty(), "{:?}", outcome.own);
        assert_eq!(outcome.merged.gone, ["hand"]);
    }

    #[test]
    fn program_code_that_is_on_stays_on() {
        let library = library(vec![entry(6)], Some(Vec::new()));
        assert!(compare(&library, &[shared(6)]).changes.is_empty());
        let mut mods = vec![entry(6)];
        mods[0].enabled = false;
        let library = super::tests::library(mods, None);
        assert!(compare(&library, &[shared(6)]).changes.is_empty());
    }

    #[test]
    fn without_a_received_list_the_player_decides_about_each_mod() {
        let mut mods = vec![entry(1), entry(2), entry(3)];
        mods[0].enabled = false;
        let library = library(mods, None);
        let wanted = [shared(1)];
        let outcome = compare(&library, &wanted);
        assert_eq!(outcome.own, ["M2 Added", "M3 Added"]);
        assert!(outcome.merged.gone.is_empty());
        assert!(outcome.merged.wanted[0].as_ref().unwrap().enabled);

        let comparison = compared(&library, &wanted);
        let plan = comparison.plan(UpdateWay::Merge, &["modio-2".into(), "modio-1".into()]);
        assert_eq!(
            (plan.gone, plan.kept),
            (vec!["modio-2".into()], vec!["M3".into()])
        );
        let plan = comparison.plan(UpdateWay::Match, &[]);
        assert_eq!(plan.gone, ["modio-2", "modio-3"]);
    }

    #[test]
    fn what_was_kept_is_still_a_change_the_next_time() {
        let mut mods = vec![entry(5), entry(2), entry(3)];
        mods[1].enabled = false;
        (mods[2].pinned, mods[2].file_id) = (true, 2);
        let mut library = library(mods.clone(), Some(received(&[1, 2, 3])));
        let new = [shared(1), with_file(2, 2), shared(3)];
        let matches = find_matches(&new, &library.mods);
        let next = {
            let comparison = Comparison::new(
                &library,
                &library.profiles[0],
                library.profiles[0].received.as_ref(),
                &new,
                &matches,
            );
            let plan = comparison.plan(UpdateWay::Merge, &[]);
            mods[1].file_id = 2;
            let got = vec![None, Some(mods[1].clone()), Some(mods[2].clone())];
            comparison.received(
                &code("2026-12-02T00:00:00Z", &[], Vec::new()),
                &plan,
                UpdateWay::Merge,
                got,
            )
        };
        assert_eq!(next.at, "2026-12-02T00:00:00Z");
        library.profiles[0].mods = mods;
        library.profiles[0].received = Some(next);
        let own = ["M1 Removed", "M2 SwitchedOff", "M3 Pinned", "M5 Added"];
        assert_eq!(compare(&library, &new).own, own);
        // The other player updates one of them, and turns off the one that is off here.
        let new = [with_file(1, 2), SharedMod { file: 2, ..off(2) }, shared(3)];
        assert_eq!(
            compare(&library, &new).own,
            ["M1 Removed", "M3 Pinned", "M5 Added"]
        );
    }

    #[test]
    fn the_id_says_which_profile_it_is_and_the_name_only_suggests_it() {
        let mut library = library(vec![entry(1)], None);
        let profile = |id: &str, name: &str, share_id: &str| Profile {
            id: id.into(),
            name: name.into(),
            share_id: share_id.into(),
            ..library.profiles[0].clone()
        };
        let more = [
            profile("a", "Renamed", "shared"),
            profile("b", "Other", "shared"),
            profile("c", "Trip", "elsewhere"),
        ];
        library.profiles.extend(more);
        let find = |library: &Library, id: &str, name: &str| {
            let shared = SharedProfile {
                name: name.into(),
                share_id: id.into(),
                shared_at: String::new(),
                history: Vec::new(),
                mods: Vec::new(),
            };
            find_known(library, &shared).map(|(p, is_certain)| (p.id.clone(), is_certain))
        };
        let known = |id: &str, is_certain| Some((id.to_string(), is_certain));
        assert_eq!(find(&library, "shared", "Crew"), known("b", true));
        library.active_profile_id = "a".into();
        assert_eq!(find(&library, "shared", "Crew"), known("a", true));
        assert_eq!(find(&library, "own", "Anything"), known("own", true));
        assert_eq!(find(&library, "new", " crew "), known("own", false));
        assert_eq!(find(&library, "new", "Trip"), None);
        assert_eq!(find(&library, "", "Trip"), known("c", false));
        assert_eq!(find(&library, "", ""), None);
    }

    #[test]
    fn an_older_file_is_recognised() {
        let look = |library: &Library, at: &str| {
            let shared = code(at, &[], vec![shared(1)]);
            let matches = find_matches(&shared.mods, &library.mods);
            describe_known(library, &shared, &matches).unwrap()
        };
        let received = library(vec![entry(1), entry(2)], Some(received(&[1])));
        let old = look(&received, "2026-11-30T00:00:00Z");
        assert!(old.is_older && old.has_base && !old.can_merge);
        let new = look(&received, "2026-12-02T00:00:00Z");
        assert!(!new.is_older && new.can_merge);
        assert!(!look(&received, "").is_older);

        // The player's own profile, which was changed after it was shared.
        let mut own = library(vec![entry(1), entry(2)], None);
        assert!(!look(&own, "2026-11-30T00:00:00Z").is_older);
        own.profiles[0].changed_at = "2026-12-01T00:00:00Z".into();
        let old = look(&own, "2026-11-30T00:00:00Z");
        assert!(old.is_older && !old.has_base && old.can_merge && old.is_changed_since);

        // The same with a received list: the file is newer than that, but older than the changes.
        let mut both = received;
        both.profiles[0].changed_at = "2026-12-05T00:00:00Z".into();
        both.profiles[0].sent = vec![sent("2026-12-03T00:00:00Z", &[])];
        let old = look(&both, "2026-12-03T00:00:00Z");
        assert!(old.is_older && old.is_changed_since);
        assert_eq!(old.known_at, "2026-12-05T00:00:00Z");
        let others = look(&both, "2026-12-04T00:00:00Z");
        assert!(!others.is_older && !others.is_changed_since);
    }

    /// A mod that was imported by hand, here and in a shared profile.
    fn by_hand(name: &str, sha256: &str, page: &str) -> (LibraryMod, SharedMod) {
        let item = LibraryMod {
            name: name.into(),
            sha256: sha256.into(),
            page: page.into(),
            file_id: 0,
            ..item(name, 0, Strategy::PakOverlay, &[("x", "g"), ("y", "g")])
        };
        let shared = SharedMod {
            name: name.into(),
            file: 0,
            sha256: sha256.into(),
            page: page.into(),
            ..shared(0)
        };
        (item, shared)
    }

    fn hand_entry(name: &str) -> ProfileMod {
        ProfileMod {
            key: name.into(),
            file_id: 0,
            ..entry(1)
        }
    }

    #[test]
    fn another_file_of_a_mod_imported_by_hand_is_a_difference() {
        let (here, old) = by_hand("hud", "1", "P");
        let (_, new) = by_hand("hud", "2", "P");
        let base = ReceivedMod {
            shared: old.clone(),
            entry: Some(hand_entry("hud")),
        };
        let mut library = library(vec![hand_entry("hud")], Some(vec![base]));
        library.mods.push(here);
        assert!(compare(&library, &[old]).changes.is_empty());
        let outcome = compare(&library, std::slice::from_ref(&new));
        assert_eq!(outcome.changes, ["hud File"]);
        assert!(outcome.own.is_empty());

        // Taken out by the player, also if it is uninstalled and the other one has a newer file.
        library.profiles[0].mods.clear();
        library.mods.pop();
        let outcome = compare(&library, &[new]);
        assert_eq!(outcome.own, ["hud Removed"]);
        assert_eq!(outcome.merged.wanted, [None]);
    }

    #[test]
    fn a_mod_that_was_fetched_later_can_be_changed_too() {
        let (here, wanted) = by_hand("hud", "1", "");
        let wanted = SharedMod {
            selected: Some(vec!["x".into()]),
            ..wanted
        };
        let base = ReceivedMod {
            shared: wanted.clone(),
            entry: None,
        };
        let mut library = library(vec![hand_entry("hud")], Some(vec![base]));
        library.mods.push(here);
        let outcome = compare(&library, std::slice::from_ref(&wanted));
        assert_eq!(outcome.changes, ["hud Options"]);
        assert!(outcome.own.is_empty(), "as it starts, nobody chose that");

        library.profiles[0].mods[0].enabled = false;
        library.profiles[0].mods[0].selected = Some(vec!["y".into()]);
        let own = ["hud SwitchedOff", "hud Options"];
        assert_eq!(compare(&library, std::slice::from_ref(&wanted)).own, own);
        let next = {
            let shared = [wanted.clone()];
            let comparison = compared(&library, &shared);
            let plan = comparison.plan(UpdateWay::Merge, &[]);
            let got = vec![Some(library.profiles[0].mods[0].clone())];
            comparison.received(
                &code("2026-12-02T00:00:00Z", &[], Vec::new()),
                &plan,
                UpdateWay::Merge,
                got,
            )
        };
        library.profiles[0].received = Some(next);
        assert_eq!(compare(&library, &[wanted]).own, own, "and stays one");
    }

    #[test]
    fn a_mod_without_checksum_and_page_is_told_by_its_name_in_the_profile() {
        let (here, wanted) = by_hand("folder", "", "");
        let base = ReceivedMod {
            shared: wanted.clone(),
            entry: None,
        };
        let mut library = library(vec![hand_entry("folder")], Some(vec![base]));
        library.mods.push(here);
        let outcome = compare(&library, std::slice::from_ref(&wanted));
        assert!(outcome.changes.is_empty() && outcome.own.is_empty());
        assert_eq!(compare(&library, &[]).merged.gone, ["folder"]);
        let twice = [wanted.clone(), wanted];
        let matches = find_matches_in(&library, &library.profiles[0], None, &twice);
        assert_eq!(matches, [None, None]);
        library.profiles[0].mods.clear();
        let matches = find_matches_in(&library, &library.profiles[0], None, &twice[..1]);
        assert_eq!(matches, [None], "only in the profile");
    }

    #[test]
    fn a_newer_code_without_news_is_the_next_base() {
        let mut library = library(vec![entry(1), entry(5)], Some(received(&[1, 2])));
        let code = |at: &str, mods| super::tests::code(at, &[], mods);
        let same = || vec![shared(1), shared(5)];
        let new = "2026-12-02T00:00:00Z";
        assert!(receive_same(&library, &code("2026-11-01T00:00:00Z", same())).is_none());
        assert!(receive_same(&library, &code("", same())).is_none());
        assert!(receive_same(&library, &code(new, vec![shared(1)])).is_none());
        let (id, next) = receive_same(&library, &code(new, same())).unwrap();
        assert_eq!((id.as_str(), next.at.as_str()), ("own", new));
        library.profiles[0].received = Some(next);
        // What the other player does now is theirs alone.
        let outcome = compare(&library, &[shared(1), shared(2)]);
        assert!(outcome.own.is_empty(), "{:?}", outcome.own);
        library.profiles[0].received = None;
        library.profiles[0].sent = vec![sent(new, &[])];
        assert!(receive_same(&library, &code(new, same())).is_none());
    }

    #[test]
    fn a_file_replaced_here_is_not_taken_out() {
        let (mut here, wanted) = by_hand("hud", "1", "");
        let base = ReceivedMod {
            shared: wanted.clone(),
            entry: Some(hand_entry("hud")),
        };
        here.sha256 = "2".into();
        let mut library = library(vec![hand_entry("hud")], Some(vec![base]));
        library.mods.push(here);
        let outcome = compare(&library, std::slice::from_ref(&wanted));
        assert_eq!(outcome.changes, ["hud File"]);
        assert!(outcome.own.is_empty() && outcome.merged.gone.is_empty());
        assert_eq!(outcome.merged.wanted, [Some(wanted)]);
    }

    #[test]
    fn another_mod_from_the_same_page_does_not_take_out_the_one_here() {
        let (here, old) = by_hand("hud", "1", "P");
        let (_, new) = by_hand("hud", "2", "P");
        let base = ReceivedMod {
            shared: old,
            entry: Some(hand_entry("hud")),
        };
        let mut library = library(vec![hand_entry("hud")], Some(vec![base]));
        library.mods.push(here);
        // It belongs to another profile, and has nothing to do with it.
        library.mods.push(by_hand("extra", "3", "P").0);
        let outcome = compare(&library, std::slice::from_ref(&new));
        assert_eq!(outcome.changes, ["hud File"]);
        assert!(outcome.own.is_empty() && outcome.merged.gone.is_empty());

        // The other file is here as a mod of its own: that one takes its place.
        library.mods.last_mut().unwrap().sha256 = "2".into();
        let outcome = compare(&library, std::slice::from_ref(&new));
        assert_eq!(outcome.changes, ["hud Added", "hud Removed"]);
        assert!(outcome.own.is_empty(), "{:?}", outcome.own);
        assert_eq!(outcome.merged.wanted, [Some(new)]);
        assert_eq!(outcome.merged.gone, ["hud"]);
    }

    #[test]
    fn a_page_that_was_added_later_makes_no_other_mod() {
        let (here, old) = by_hand("folder", "", "");
        let (_, new) = by_hand("folder", "", "P");
        for entry in [Some(hand_entry("folder")), None] {
            let base = ReceivedMod {
                shared: old.clone(),
                entry,
            };
            let mut library = library(vec![hand_entry("folder")], Some(vec![base]));
            library.mods.push(here.clone());
            let outcome = compare(&library, std::slice::from_ref(&new));
            assert!(outcome.changes.is_empty(), "{:?}", outcome.changes);
            assert!(outcome.own.is_empty());
        }
    }

    #[test]
    fn code_that_was_fetched_later_and_turned_on_is_a_choice() {
        let (mut here, wanted) = by_hand("code", "1", "");
        here.plan.opt_in = true;
        let wanted = SharedMod {
            enabled: false,
            ..wanted
        };
        let base = ReceivedMod {
            shared: wanted.clone(),
            entry: None,
        };
        let mut library = library(vec![hand_entry("code")], Some(vec![base]));
        library.mods.push(here);
        let outcome = compare(&library, &[wanted]);
        assert_eq!(outcome.own, ["code SwitchedOn"]);
        assert!(outcome.merged.wanted[0].as_ref().unwrap().enabled);
    }

    #[test]
    fn options_as_they_start_are_no_choice_however_they_are_written() {
        let mut mods = vec![entry(1)];
        let library = library(mods.clone(), Some(received(&[1])));
        let defaults = library.describe_mods(&library.profiles[0]);
        mods[0].selected = defaults.map(|(_, m)| m.selected).next().unwrap();
        assert!(mods[0].selected.is_some());
        let library = super::tests::library(mods, Some(received(&[1])));
        let wanted = SharedMod {
            selected: Some(vec!["x".into()]),
            ..shared(1)
        };
        let outcome = compare(&library, &[wanted]);
        assert_eq!(outcome.changes, ["M1 Options"]);
        assert!(outcome.own.is_empty(), "{:?}", outcome.own);
    }

    #[test]
    fn a_profile_that_went_back_and_forth_is_compared_with_the_last_common_one() {
        let [t1, t2, t3, t4] =
            ["01", "02", "03", "04"].map(|day| format!("2026-12-{day}T00:00:00Z"));
        // Received with 1 on, shared back with 1 off and with 2, then both undone.
        let mut library = library(vec![entry(1)], Some(received(&[1])));
        let mut back = received(&[1, 2]);
        back[0].shared.enabled = false;
        back[0].entry.as_mut().unwrap().enabled = false;
        library.profiles[0].sent = vec![sent(&t2, &back)];
        let describe = |library: &Library, code: &SharedProfile| {
            let profile = &library.profiles[0];
            let base = find_base(profile, code).list;
            let matches = find_matches_in(library, profile, base, &code.mods);
            describe_known(library, code, &matches).unwrap()
        };
        let kinds = |known: &KnownProfile| -> Vec<ModChangeKind> {
            known.own_changes.iter().map(|c| c.kind).collect()
        };

        // The other player had taken that over.
        let new = code(&t3, &[&t2, &t1], vec![off(1), shared(2), shared(3)]);
        let known = describe(&library, &new);
        assert_eq!(
            kinds(&known),
            [ModChangeKind::SwitchedOn, ModChangeKind::Removed]
        );
        assert!(known.can_merge && known.has_base && !known.is_older);

        // Or not: then it is compared with what both had.
        let new = code(&t3, &[&t1], vec![shared(1), shared(3)]);
        let known = describe(&library, &new);
        assert!(known.own_changes.is_empty(), "{:?}", known.own_changes);

        // Another friend has changed the same version at the same time. That is not older.
        library.profiles[0]
            .received
            .as_mut()
            .unwrap()
            .at
            .clone_from(&t4);
        library.profiles[0].received.as_mut().unwrap().history = vec![t2.clone()];
        let new = code(&t3, &[&t2], vec![off(1), shared(2), shared(3)]);
        let known = describe(&library, &new);
        assert!(!known.is_older && known.can_merge);
        // What went into this one is.
        library.profiles[0].received.as_mut().unwrap().history = vec![t3.clone(), t2];
        let known = describe(&library, &new);
        assert!(known.is_older && !known.can_merge);
    }

    fn look(library: &Library, code: &SharedProfile) -> KnownProfile {
        let profile = &library.profiles[0];
        let base = find_base(profile, code).list;
        let matches = find_matches_in(library, profile, base, &code.mods);
        describe_known(library, code, &matches).unwrap()
    }

    #[test]
    fn friends_can_change_the_same_version_at_the_same_time() {
        let [t1, t2, t3] = ["01", "02", "03"].map(|day| format!("2026-12-{day}T00:00:00Z"));
        // The first friend had added 2, and that was taken over.
        let mut library = library(vec![entry(1), entry(2)], Some(received(&[1])));
        let id = "own".to_string();
        let second = Received {
            at: t2.clone(),
            history: vec![t1.clone()],
            mods: received(&[1, 2]),
        };
        library.finish_import(&id, "", Some(second), &[]).unwrap();
        // The second one had added 3 to the version before.
        let other = code(&t3, &[&t1], vec![shared(1), shared(3)]);
        let known = look(&library, &other);
        assert!(known.can_merge && !known.is_older);
        assert_eq!(known.own_changes[0].kind, ModChangeKind::Added);
        assert_eq!(known.own_changes[0].name, "M2");

        // With that version forgotten, nobody can tell, and nothing is called old or an update.
        library.profiles[0].received_before.clear();
        let known = look(&library, &other);
        assert!(!known.has_base && !known.is_older && known.can_merge);

        // What went into the profile is old, also if an earlier one went in after it.
        library.profiles[0].received.as_mut().unwrap().history = vec![t3, t1];
        let known = look(&library, &other);
        assert!(known.is_older && !known.can_merge);
    }

    #[test]
    fn what_a_friend_could_not_have_is_passed_on() {
        let by_hand = SharedMod {
            sha256: "a".repeat(64),
            ..with_file(0, 0)
        };
        let mut base = received(&[1, 6, 3]);
        base[1].entry.as_mut().unwrap().enabled = false;
        base.insert(
            1,
            ReceivedMod {
                shared: by_hand.clone(),
                entry: None,
            },
        );
        let mut left_off = entry(6);
        left_off.enabled = false;
        // The friend took out 3 and added 4.
        let library = library(vec![entry(1), left_off, entry(4)], Some(base));
        let list = describe_shared(&library, &library.profiles[0]);
        let mods: Vec<_> = list
            .iter()
            .map(|m| (m.shared.id, m.shared.enabled, m.entry.is_some()))
            .collect();
        let expected = [
            (1, true, true),
            (0, true, false),
            (6, true, true),
            (4, true, true),
        ];
        assert_eq!(mods, expected);
        assert_eq!(list[1].shared, by_hand);
        assert!(!list[2].entry.as_ref().unwrap().enabled, "still off here");
    }

    #[test]
    fn a_mod_that_took_the_place_of_another_starts_without_choices() {
        let (old, _) = by_hand("old", "1", "P");
        let (new, wanted) = by_hand("new", "2", "P");
        let wanted = SharedMod {
            enabled: false,
            ..wanted
        };
        let mut had = hand_entry("old");
        had.enabled = false;
        let base = ReceivedMod {
            shared: wanted.clone(),
            entry: Some(had.clone()),
        };
        let mut library = library(vec![had, hand_entry("new")], Some(vec![base]));
        library.mods.extend([old, new]);
        let outcome = compare(&library, &[wanted]);
        assert_eq!(outcome.changes, ["new SwitchedOff", "old Removed"]);
        assert!(outcome.own.is_empty(), "{:?}", outcome.own);
    }
}
