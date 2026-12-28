//! Lets mods that bring a loader under the same name work side by side.
//!
//! A loader takes the name of a Windows library that the game uses, so that Windows starts it together
//! with the game. Only one file can have the name, but many loaders work under several. One is moved
//! to another name only if three things agree: the game asks for that name when it starts, the loader
//! has every function the game needs from it, and the mod's own texts mention it.

use crate::analyse::Target;
use crate::archive::decode_text;
use crate::deploy::DeployMod;
use crate::game::PROCESS_NAME;
use crate::pe;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Names a loader can get, best first. `dinput8.dll` is not among them: the game from the Epic Games
/// Store does not start with some loaders of that name. Neither are those of the graphics libraries,
/// where the order in which wrappers call each other matters.
const NEW_NAMES: [&str; 3] = ["version.dll", "winmm.dll", "powrprof.dll"];

/// A setting that every version of the Ultimate ASI Loader reads. It may have the functions of
/// `version.dll`, but under that name the game from Steam crashes at its start.
const ASI_LOADER: &str = "DontLoadFromDllMain";

const MAX_TEXT: u64 = 1024 * 1024;
/// How deep below the mod's folder its texts are looked for.
const TEXT_DEPTH: usize = 3;

/// What compilers and drivers put into libraries. It does not tell programs apart.
const COMMON_EXPORTS: [&str; 9] = [
    "DllMain",
    "DllEntryPoint",
    "_fltused",
    "memcmp",
    "memcpy",
    "memmove",
    "memset",
    "NvOptimusEnablement",
    "AmdPowerXpressRequestHighPerformance",
];

/// The functions of Windows' own libraries, which loaders pass on.
static SYSTEM_EXPORTS: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let system = std::env::var_os("SystemRoot").map(PathBuf::from);
    let folder = system.unwrap_or_default().join("System32");
    crate::analyse::LOADER_NAMES
        .iter()
        .filter_map(|name| fs::read(folder.join(name)).ok())
        .flat_map(|bytes| pe::exports(&bytes))
        .collect()
});

/// A loader that a mod puts beside `SnowRunner.exe`.
#[derive(Clone)]
pub struct Loader {
    /// Position of the mod in the load order.
    pub writer: usize,
    /// The file's name, as the mod spells it.
    pub name: String,
    pub source: PathBuf,
}

impl Loader {
    fn key(&self) -> String {
        self.name.to_lowercase()
    }
}

#[derive(Default)]
pub struct Settled {
    pub loaders: Vec<Loader>,
    /// A name, and the mods that want it. The last one gets it.
    pub conflicts: Vec<(String, Vec<usize>)>,
    /// What was solved, for the player to read.
    pub notes: Vec<String>,
    pub warnings: Vec<String>,
}

struct Program {
    bytes: Vec<u8>,
    exports: BTreeSet<String>,
    /// Functions that only this program has.
    marks: BTreeSet<String>,
    is_asi_loader: bool,
}

impl Program {
    fn read(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        let exports = pe::exports(&bytes);
        let marks = exports
            .iter()
            .filter(|e| !COMMON_EXPORTS.contains(&e.as_str()) && !SYSTEM_EXPORTS.contains(*e))
            .cloned()
            .collect();
        let wide: Vec<u8> = ASI_LOADER
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let is_asi_loader = !exports.is_empty()
            && (contains(&bytes, ASI_LOADER.as_bytes()) || contains(&bytes, &wide));
        Some(Self {
            bytes,
            exports,
            marks,
            is_asi_loader,
        })
    }

    /// Whether both are the same loader, perhaps in different versions. One of them is then enough.
    fn is_same_as(&self, other: &Self) -> bool {
        let shares_marks = |a: &Self, b: &Self| !a.marks.is_empty() && a.marks.is_subset(&b.marks);
        self.bytes == other.bytes
            || (self.is_asi_loader && other.is_asi_loader)
            || (self.is_asi_loader == other.is_asi_loader
                && (shares_marks(self, other) || shares_marks(other, self)))
    }

    /// A later version of a loader has all functions of the earlier one, and more.
    fn is_newer_than(&self, other: &Self) -> bool {
        self.exports.len() > other.exports.len() && self.exports.is_superset(&other.exports)
    }
}

fn contains(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|w| w == part)
}

/// What the game needs from the libraries whose names loaders take. Read only when it is asked for.
struct Game<'a> {
    bin: &'a Path,
    needs: OnceCell<BTreeMap<String, Option<BTreeSet<String>>>>,
}

impl Game<'_> {
    fn needs(&self) -> &BTreeMap<String, Option<BTreeSet<String>>> {
        self.needs.get_or_init(|| {
            let read =
                |path: &Path| fs::read(path).map_or_else(|_| BTreeMap::new(), |b| pe::imports(&b));
            // Only what the program itself asks for is loaded for certain, and in time.
            let mut needs = read(&self.bin.join(PROCESS_NAME));
            needs.retain(|name, _| NEW_NAMES.contains(&name.as_str()));
            // The game's other libraries then get the same file.
            for entry in fs::read_dir(self.bin).into_iter().flatten().flatten() {
                let path = entry.path();
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("dll"))
                {
                    continue;
                }
                for (name, functions) in read(&path) {
                    if let Some(known) = needs.get_mut(&name) {
                        *known = match (known.take(), functions) {
                            (Some(a), Some(b)) => Some(a.into_iter().chain(b).collect()),
                            _ => None,
                        };
                    }
                }
            }
            needs
        })
    }

    fn accepts(&self, program: &Program, name: &str) -> bool {
        let functions = self.needs().get(name).and_then(Option::as_ref);
        functions.is_some_and(|f| !f.is_empty() && f.is_subset(&program.exports))
    }
}

/// Everything the mod's author wrote about it, in lower case.
fn read_texts(folder: &Path, depth: usize) -> String {
    let mut texts = String::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 1 {
                texts += &read_texts(&path, depth - 1);
            }
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let is_text = [".txt", ".md", ".json"].iter().any(|e| name.ends_with(e));
        if is_text && entry.metadata().is_ok_and(|m| m.len() <= MAX_TEXT) {
            texts += &fs::read(&path).map_or_else(|_| String::new(), |b| decode_text(&b));
            texts.push('\n');
        }
    }
    texts.to_lowercase()
}

/// Whether the mod has settings that go by the loader's name, such as `dinput8.ini`.
fn has_companion(item: &DeployMod, loader: &str) -> bool {
    let stem = |name: &str| {
        name.rsplit_once('.')
            .map_or(String::new(), |(s, _)| s.to_lowercase())
    };
    item.files.iter().any(|f| match &f.target {
        Target::Game { path } => {
            !path.eq_ignore_ascii_case(loader)
                && !path.contains(['/', '\\'])
                && stem(path) == stem(loader)
        }
        _ => false,
    })
}

fn list_new_names(
    loader: &Loader,
    program: &Program,
    item: &DeployMod,
    game: &Game,
) -> Vec<&'static str> {
    if program.is_asi_loader || has_companion(item, &loader.name) {
        return Vec::new();
    }
    let fitting: Vec<&str> = NEW_NAMES
        .into_iter()
        .filter(|name| *name != loader.key() && game.accepts(program, name))
        .collect();
    if fitting.is_empty() {
        return fitting;
    }
    let texts = read_texts(&item.root, TEXT_DEPTH);
    fitting
        .into_iter()
        .filter(|name| texts.contains(name))
        .collect()
}

struct Entry {
    loader: Loader,
    program: Program,
    /// Mods whose copy of the same loader had to give way.
    replaced: Vec<usize>,
}

/// One name, and the loaders that cannot or need not get another.
struct Group {
    name: String,
    /// Another program has the name in the game's folder. It is the player's own.
    is_occupied: bool,
    staying: Vec<Entry>,
}

/// Decides which name each loader gets. `taken` holds the other files that go beside the game.
pub fn settle(
    loaders: Vec<Loader>,
    mods: &[DeployMod],
    bin: &Path,
    taken: &HashSet<String>,
) -> Settled {
    let mut settled = Settled::default();
    let mut names: BTreeMap<String, Vec<Loader>> = BTreeMap::new();
    for loader in loaders {
        names.entry(loader.key()).or_default().push(loader);
    }
    let mut taken: HashSet<String> = taken.iter().chain(names.keys()).cloned().collect();
    let game = Game {
        bin,
        needs: OnceCell::new(),
    };

    let mut groups = Vec::new();
    let mut moving: Vec<(usize, Vec<&'static str>, Entry)> = Vec::new();
    for (name, loaders) in names {
        let is_there = bin.join(&name).is_file();
        if loaders.len() == 1 && !is_there {
            settled.loaders.extend(loaders);
            continue;
        }
        let mut entries: Vec<Entry> = Vec::new();
        for loader in loaders {
            add_entry(&mut entries, loader, mods, &mut settled.notes);
        }
        let own = Program::read(&bin.join(&name)).filter(|_| is_there);
        let is_occupied =
            own.is_some_and(|own| !entries.iter().any(|e| e.program.is_same_as(&own)));

        let mut staying = Vec::new();
        let mut movable = Vec::new();
        if entries.len() == 1 && !is_occupied {
            staying = entries;
        } else {
            for entry in entries {
                let item = &mods[entry.loader.writer];
                let options = list_new_names(&entry.loader, &entry.program, item, &game);
                if options.is_empty() {
                    staying.push(entry);
                } else {
                    movable.push((groups.len(), options, entry));
                }
            }
        }
        if staying.is_empty() && !is_occupied {
            // All of them could go, but one can stay: the one with the fewest other names.
            let fewest = movable.iter().map(|(_, options, _)| options.len()).min();
            let at = movable
                .iter()
                .rposition(|(_, options, _)| Some(options.len()) == fewest);
            staying.extend(at.map(|at| movable.remove(at).2));
        }
        moving.extend(movable);
        groups.push(Group {
            name,
            is_occupied,
            staying,
        });
    }

    // Those with the least choice go first.
    moving.sort_by_key(|(_, options, _)| options.len());
    for (group, options, mut entry) in moving {
        let group = &mut groups[group];
        let is_free = |name: &&str| !taken.contains(*name) && !bin.join(name).exists();
        let Some(name) = options.into_iter().find(is_free) else {
            group.staying.push(entry);
            continue;
        };
        taken.insert(name.to_string());
        let reason = match group.staying.last() {
            Some(other) => format!(
                "{} needs the name {}",
                mods[other.loader.writer].name, group.name
            ),
            None => format!("the game's folder already has another {}", group.name),
        };
        settled.notes.push(format!(
            "The loader of {} is installed as {name}, because {reason}.",
            mods[entry.loader.writer].name
        ));
        entry.loader.name = name.to_string();
        report_replaced(&entry, &mut settled);
        settled.loaders.push(entry.loader);
    }
    for group in groups {
        finish(group, mods, &mut settled);
    }
    settled
}

/// Adds a loader to those that want the same name, unless it is there already.
fn add_entry(
    entries: &mut Vec<Entry>,
    loader: Loader,
    mods: &[DeployMod],
    notes: &mut Vec<String>,
) {
    let program = Program::read(&loader.source).unwrap_or(Program {
        bytes: Vec::new(),
        exports: BTreeSet::new(),
        marks: BTreeSet::new(),
        is_asi_loader: false,
    });
    let same = entries.iter_mut().find(|e| e.program.is_same_as(&program));
    let Some(known) = same else {
        entries.push(Entry {
            loader,
            program,
            replaced: Vec::new(),
        });
        return;
    };
    if known.program.bytes == program.bytes {
        return;
    }
    let (old, new) = (known.loader.writer, loader.writer);
    let is_newer = program.is_newer_than(&known.program);
    let is_older = known.program.is_newer_than(&program);
    if is_newer || is_older {
        notes.push(format!(
            "{} and {} bring the same loader, {}. The newer one, from {}, is used for both.",
            mods[old].name,
            mods[new].name,
            loader.name,
            mods[if is_newer { new } else { old }].name
        ));
    } else {
        known.replaced.push(old);
    }
    if !is_older {
        known.loader = loader;
        known.program = program;
    }
}

fn report_replaced(entry: &Entry, settled: &mut Settled) {
    if !entry.replaced.is_empty() {
        let mut writers = entry.replaced.clone();
        writers.push(entry.loader.writer);
        settled.conflicts.push((entry.loader.name.clone(), writers));
    }
}

/// Gives the name to the last of the loaders that are left, as with any other file.
fn finish(mut group: Group, mods: &[DeployMod], settled: &mut Settled) {
    group.staying.sort_by_key(|e| e.loader.writer);
    let writers: Vec<usize> = group
        .staying
        .iter()
        .flat_map(|e| e.replaced.iter().chain([&e.loader.writer]))
        .copied()
        .collect();
    let Some(winner) = group.staying.pop() else {
        return;
    };
    if group.is_occupied {
        settled.warnings.push(format!(
            "{} replaces another {} in the game's folder while you play. What that file starts will not run. It is put back afterwards.",
            mods[winner.loader.writer].name, group.name
        ));
    }
    if writers.len() > 1 {
        settled
            .conflicts
            .push((winner.loader.name.clone(), writers));
    }
    settled.loaders.push(winner.loader);
}

#[cfg(test)]
#[path = "loaders_tests.rs"]
mod tests;
