//! Turns stored copies into the list that the player sees.

use crate::model::{SaveCopy, SaveModChange};
use crate::save_folder::{map_name, MapNames};
use crate::save_store::{PlayedMod, StoredCopy};
use std::collections::{HashMap, HashSet};

/// What a slot holds at the moment.
pub struct SlotNow {
    /// The copy that the slot comes from.
    pub id: String,
    /// The slot still equals it.
    pub is_equal: bool,
}

/// Describes the copies of one save folder, which come oldest first. Returns the newest first.
pub fn describe(
    copies: &[&StoredCopy],
    now: &HashMap<u8, SlotNow>,
    active: &[PlayedMod],
    maps: &MapNames,
) -> Vec<SaveCopy> {
    let by_id: HashMap<&str, &StoredCopy> = copies.iter().map(|c| (&*c.id, *c)).collect();
    let current: HashSet<&str> = now
        .values()
        .flat_map(|slot| history(&by_id, &slot.id))
        .map(|copy| &*copy.id)
        .collect();
    let mut list: Vec<SaveCopy> = copies
        .iter()
        .map(|copy| {
            let slot = now.get(&copy.slot);
            let previous = copy.previous.as_deref().and_then(|id| by_id.get(id));
            let info = copy.info.as_ref();
            let earlier = previous.and_then(|p| p.info.as_ref());
            let same_career = info
                .zip(earlier)
                .filter(|(now, before)| now.save_id == before.save_id);
            SaveCopy {
                id: copy.id.clone(),
                slot: copy.slot,
                made_at: copy.made_at,
                reason: copy.reason,
                name: copy.name.clone(),
                is_readable: info.is_some(),
                map: info.map_or(String::new(), |i| map_name(maps, &i.level)),
                rank: info.map_or(0, |i| i.rank),
                money: info.map_or(0, |i| i.money),
                difficulty: info.map(|i| i.difficulty).unwrap_or_default(),
                money_change: same_career.map(|(now, before)| now.money - before.money),
                distance_change: same_career.map(|(now, before)| now.distance - before.distance),
                is_in_folder: slot.is_some_and(|s| s.is_equal && s.id == copy.id),
                is_undone: slot.is_some() && !current.contains(&*copy.id),
                is_after_gap: copy.is_after_gap,
                is_new_game: info
                    .zip(earlier)
                    .is_some_and(|(now, before)| now.save_id != before.save_id),
                mod_change: find_mod_change(&by_id, copy),
                are_mods_known: copy.mods.is_some(),
                mods_off_now: names(copy.mods.iter().flatten(), |m| {
                    active.iter().all(|a| a.key != m.key)
                }),
                mods_new_now: match &copy.mods {
                    Some(mods) => names(active, |a| !has_version(mods, a)),
                    None => Vec::new(),
                },
            }
        })
        .collect();
    list.reverse();
    list
}

/// A copy and all that came before it, the newest first.
fn history<'a>(
    by_id: &'a HashMap<&str, &'a StoredCopy>,
    id: &str,
) -> impl Iterator<Item = &'a StoredCopy> {
    let first = by_id.get(id).copied();
    std::iter::successors(first, |copy| {
        let previous = by_id.get(copy.previous.as_deref()?).copied()?;
        // Ids only grow, so a damaged list cannot lead in a circle.
        (previous.id < copy.id).then_some(previous)
    })
}

/// Compares with the last save before it whose mods are known.
fn find_mod_change(by_id: &HashMap<&str, &StoredCopy>, copy: &StoredCopy) -> Option<SaveModChange> {
    let after = copy.mods.as_ref()?;
    let before = history(by_id, &copy.id)
        .skip(1)
        .find_map(|c| c.mods.as_ref())?;
    let is_in = |list: &[PlayedMod], key: &str| list.iter().any(|m| m.key == key);
    let change = SaveModChange {
        added: names(after, |m| !is_in(before, &m.key)),
        removed: names(before, |m| !is_in(after, &m.key)),
        updated: names(after, |m| is_in(before, &m.key) && !has_version(before, m)),
    };
    (change != SaveModChange::default()).then_some(change)
}

fn has_version(list: &[PlayedMod], wanted: &PlayedMod) -> bool {
    list.iter()
        .any(|m| m.key == wanted.key && m.file_id == wanted.file_id)
}

fn names<'a>(
    mods: impl IntoIterator<Item = &'a PlayedMod>,
    is_wanted: impl Fn(&PlayedMod) -> bool,
) -> Vec<String> {
    let wanted = mods.into_iter().filter(|m| is_wanted(m));
    wanted.map(|m| m.name.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save_folder::SaveInfo;

    fn played(key: &str, file_id: i64) -> PlayedMod {
        PlayedMod {
            key: key.into(),
            file_id,
            name: key.to_uppercase(),
        }
    }

    /// `line` is the id, the one before it, the career and the money.
    fn copy(line: (&str, &str, i64, i64), mods: Option<Vec<PlayedMod>>) -> StoredCopy {
        let (id, previous, save_id, money) = line;
        StoredCopy {
            id: id.into(),
            folder: "steam-1".into(),
            slot: 1,
            made_at: 0,
            reason: crate::model::SaveReason::Saved,
            name: String::new(),
            files: Default::default(),
            info: Some(SaveInfo {
                save_id,
                money,
                level: "level_us_01_01".into(),
                ..SaveInfo::default()
            }),
            previous: Some(previous.to_string()).filter(|p| !p.is_empty()),
            is_after_gap: false,
            mods,
            left_at: None,
        }
    }

    fn list(copies: &[StoredCopy], now: &str, active: &[PlayedMod]) -> Vec<SaveCopy> {
        let slot = SlotNow {
            id: now.into(),
            is_equal: true,
        };
        let copies: Vec<&StoredCopy> = copies.iter().collect();
        describe(
            &copies,
            &HashMap::from([(1, slot)]),
            active,
            &MapNames::new(),
        )
    }

    #[test]
    fn shows_what_the_slot_comes_from() {
        // From 1 to 3, back to 1, and on with 4.
        let copies = [
            copy(("1", "", 0, 100), None),
            copy(("2", "1", 0, 150), None),
            copy(("3", "2", 0, 120), None),
            copy(("4", "1", 0, 90), None),
        ];
        let list = list(&copies, "4", &[]);
        let undone: Vec<_> = list.iter().map(|c| c.is_undone).collect();
        assert_eq!(undone, [false, true, true, false], "newest first");
        let changes: Vec<_> = list.iter().map(|c| c.money_change).collect();
        assert_eq!(changes, [Some(-10), Some(-30), Some(50), None]);
        assert!(list[0].is_in_folder && !list[3].is_in_folder);
    }

    #[test]
    fn a_new_career_starts_from_nothing() {
        let copies = [copy(("1", "", 3, 100), None), copy(("2", "1", 4, 0), None)];
        let list = list(&copies, "2", &[]);
        assert!(list[0].is_new_game && !list[1].is_new_game);
        assert_eq!(list[0].money_change, None);
    }

    #[test]
    fn says_where_the_mods_changed() {
        let old = vec![played("a", 1), played("b", 1)];
        let new = vec![played("b", 2), played("c", 1)];
        let copies = [
            copy(("1", "", 0, 0), Some(old)),
            // Started without SnowMan.
            copy(("2", "1", 0, 0), None),
            copy(("3", "2", 0, 0), Some(new.clone())),
            copy(("4", "3", 0, 0), Some(new.clone())),
        ];
        let list = list(&copies, "4", &new);
        assert_eq!(list[0].mod_change, None);
        let change = list[1].mod_change.clone().unwrap();
        assert_eq!(
            (change.added, change.removed, change.updated),
            (vec!["C".into()], vec!["A".into()], vec!["B".into()])
        );
        assert!(!list[2].are_mods_known && list[2].mods_new_now.is_empty());
        assert_eq!(list[3].mods_off_now, ["A"]);
        assert_eq!(list[3].mods_new_now, ["B", "C"]);
        assert!(list[0].mods_off_now.is_empty() && list[0].mods_new_now.is_empty());
    }
}
