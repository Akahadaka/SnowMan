//! Finds the readme that explains a single option: the one beside the option's own folders.

use crate::analyse::{common_folder, Component, ComponentKind, InstallPlan};

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn is_below(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The texts of one option: those in the nearest folder that no other option shares.
fn find_texts<'a>(at: usize, components: &[Component], texts: &'a [String]) -> Vec<&'a String> {
    let own = &components[at];
    let is_related = |other: &Component| !own.group.is_empty() && other.group == own.group;
    let folders: Vec<String> = own
        .files
        .iter()
        .map(|f| parent(&f.source).to_string())
        .collect();
    let mut folder = common_folder(&folders);
    while !folder.is_empty() {
        let holds = |c: &Component| c.files.iter().any(|f| is_below(&f.source, &folder));
        let is_shared = components
            .iter()
            .enumerate()
            .any(|(i, c)| i != at && !is_related(c) && holds(c));
        // A folder that holds the whole mod has the mod's readme.
        if is_shared || components.iter().all(holds) {
            break;
        }
        let found: Vec<&String> = texts.iter().filter(|t| parent(t) == folder).collect();
        if !found.is_empty() {
            return found;
        }
        folder = parent(&folder).to_string();
    }
    Vec::new()
}

/// Adds the notes to a plan's options. Returns the texts that were used.
pub fn add_notes(
    plan: &mut InstallPlan,
    texts: &[String],
    read: impl Fn(&str) -> String,
) -> Vec<String> {
    let mut used = Vec::new();
    for at in 0..plan.components.len() {
        if plan.components[at].kind == ComponentKind::Base {
            continue;
        }
        let found = find_texts(at, &plan.components, texts);
        let notes: Vec<String> = found.iter().map(|path| read(path)).collect();
        let notes = notes.join("\n\n").trim().to_string();
        // Without a readme, an explanation of SnowMan's own stays.
        if !notes.is_empty() {
            plan.components[at].notes = notes;
        }
        used.extend(found.into_iter().cloned());
    }
    used
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyse::{PlanFile, Strategy, Target};

    fn part(id: &str, group: &str, sources: &[&str]) -> Component {
        Component {
            id: id.into(),
            label: String::new(),
            kind: match (id, group) {
                ("base", _) => ComponentKind::Base,
                (_, "") => ComponentKind::Addon,
                _ => ComponentKind::Variant,
            },
            group: group.into(),
            strategy: Strategy::PakOverlay,
            default_on: false,
            file_count: 0,
            targets: Vec::new(),
            notes: String::new(),
            files: sources
                .iter()
                .map(|s| PlanFile {
                    source: (*s).into(),
                    target: Target::Game { path: "x".into() },
                })
                .collect(),
        }
    }

    fn notes(components: Vec<Component>, texts: &[&str]) -> (Vec<String>, Vec<String>) {
        let mut plan = InstallPlan {
            strategy: Strategy::PakOverlay,
            components,
            confidence: 1.0,
            warnings: Vec::new(),
            readme: String::new(),
            opt_in: false,
        };
        let texts: Vec<String> = texts.iter().map(|t| (*t).to_string()).collect();
        let used = add_notes(&mut plan, &texts, |path| path.to_uppercase());
        (plan.components.into_iter().map(|c| c.notes).collect(), used)
    }

    #[test]
    fn gives_each_option_the_readme_of_its_folder() {
        let (notes, used) = notes(
            vec![
                part("base", "", &["Mod/[media]/a.xml"]),
                part(
                    "mud",
                    "",
                    &["Mod/A. Mud/[media]/a.xml", "Mod/A. Mud/[media]/b/c.xml"],
                ),
                part("ru", "driver", &["Mod/D. Drivers/RU/[media]/a.xml"]),
                part("us", "driver", &["Mod/D. Drivers/US/[media]/a.xml"]),
                part("plain", "", &["Mod/Plain/a.xml"]),
            ],
            &[
                "Mod/readme.txt",
                "Mod/A. Mud/mud.txt",
                "Mod/D. Drivers/who.txt",
            ],
        );
        let (mud, who) = ("MOD/A. MUD/MUD.TXT", "MOD/D. DRIVERS/WHO.TXT");
        assert_eq!(notes, ["", mud, who, who, ""]);
        assert!(!used.contains(&"Mod/readme.txt".to_string()));
    }

    #[test]
    fn leaves_the_readme_of_the_whole_mod_alone() {
        let versions = vec![
            part("mild", "power", &["Mod/Mild/a.xml"]),
            part("wild", "power", &["Mod/Wild/a.xml"]),
        ];
        assert_eq!(notes(versions, &["Mod/readme.txt"]).0, ["", ""]);
        let only = vec![part("one", "", &["Mod/One/a.xml"])];
        assert_eq!(notes(only, &["Mod/One/readme.txt"]).0, [""]);
    }
}
