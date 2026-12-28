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
use crate::pe::{self, Needs};
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Names a loader can get, best first. `dinput8.dll` is not among them: the game from the Epic Games
/// Store does not start with some loaders of that name. Neither are those of the graphics libraries,
/// where the order in which wrappers call each other matters.
const NEW_NAMES: [&str; 3] = ["version.dll", "winmm.dll", "powrprof.dll"];

/// A setting that the Ultimate ASI Loader reads, in lower case. Its spelling has changed. The loader may have the functions of
/// `version.dll`, but under that name the game from Steam crashes at its start.
const ASI_LOADER: &str = "dontloadfromdllmain";

const MAX_TEXT: u64 = 1024 * 1024;
/// How many texts of a mod are read. Real mods have a handful.
const MAX_TEXTS: usize = 200;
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

#[derive(Default)]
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
        let lower = bytes.to_ascii_lowercase();
        let wide: Vec<u8> = ASI_LOADER
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let is_asi_loader = !exports.is_empty()
            && (contains(&lower, ASI_LOADER.as_bytes()) || contains(&lower, &wide));
        Some(Self {
            bytes,
            exports,
            marks,
            is_asi_loader,
        })
    }

    /// Whether both are the same loader, perhaps in different versions: one has all the functions of its
    /// own that the other has. One of them is then enough.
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
    needs: OnceCell<Needs>,
}

impl Game<'_> {
    /// Empty if anything is unclear, so that no name is given then.
    fn needs(&self) -> &Needs {
        self.needs
            .get_or_init(|| self.read_needs().unwrap_or_default())
    }

    fn read_needs(&self) -> Option<Needs> {
        let read = |path: &Path| pe::imports(&fs::read(path).ok()?);
        // Only what the program itself asks for is loaded for certain, and in time.
        let mut needs = read(&self.bin.join(PROCESS_NAME))?;
        needs.retain(|name, _| NEW_NAMES.contains(&name.as_str()));
        // The game's other libraries then get the same file.
        for entry in fs::read_dir(self.bin).ok()? {
            let path = entry.ok()?.path();
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("dll"))
            {
                continue;
            }
            for (name, functions) in read(&path)? {
                if let Some(known) = needs.get_mut(&name) {
                    *known = match (known.take(), functions) {
                        (Some(a), Some(b)) => Some(a.into_iter().chain(b).collect()),
                        _ => None,
                    };
                }
            }
        }
        Some(needs)
    }

    fn accepts(&self, program: &Program, name: &str) -> bool {
        let functions = self.needs().get(name).and_then(Option::as_ref);
        functions.is_some_and(|f| !f.is_empty() && f.is_subset(&program.exports))
    }
}

/// Which of the names the author of a mod mentions in its texts.
struct Search<'a> {
    names: &'a [&'static str],
    found: HashSet<&'static str>,
    texts_left: usize,
}

impl Search<'_> {
    fn look_in(&mut self, folder: &Path, depth: usize) {
        let mut folders = Vec::new();
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let file = entry.file_name().to_string_lossy().to_lowercase();
            let is_text = [".txt", ".md", ".json"].iter().any(|e| file.ends_with(e));
            if !is_text || !entry.metadata().is_ok_and(|m| m.len() <= MAX_TEXT) {
                continue;
            }
            if self.texts_left == 0 {
                return;
            }
            self.texts_left -= 1;
            let text = fs::read(&path).map_or_else(|_| String::new(), |b| decode_text(&b));
            let text = text.to_lowercase();
            self.found
                .extend(self.names.iter().filter(|n| text.contains(**n)));
        }
        if depth > 1 {
            for folder in folders {
                self.look_in(&folder, depth - 1);
            }
        }
    }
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

/// A loader, and every mod that brings it, in whatever version.
struct Entry {
    loader: Loader,
    program: Program,
    writers: Vec<usize>,
    /// The versions differ, and one of them is known to be the newest.
    has_older: bool,
    /// The versions differ, and only the load order says which one to use.
    is_disputed: bool,
}

impl Entry {
    /// The names it can get, best first. `is_free` says which ones are still to be had.
    fn list_new_names(
        &self,
        mods: &[DeployMod],
        game: &Game,
        is_free: impl Fn(&str) -> bool,
    ) -> Vec<&'static str> {
        let items = || self.writers.iter().map(|&w| &mods[w]);
        if self.program.is_asi_loader || items().any(|m| has_companion(m, &self.loader.name)) {
            return Vec::new();
        }
        let mut names: Vec<&str> = NEW_NAMES
            .into_iter()
            .filter(|name| is_free(name) && game.accepts(&self.program, name))
            .collect();
        if names.is_empty() {
            return names;
        }
        let mut search = Search {
            names: &names,
            found: HashSet::new(),
            texts_left: 0,
        };
        for item in items() {
            search.texts_left = MAX_TEXTS;
            search.look_in(&item.root, TEXT_DEPTH);
        }
        let found = search.found;
        names.retain(|name| found.contains(name));
        names
    }

    /// The mods that bring it, the one whose copy is used last.
    fn list_writers(&self) -> Vec<usize> {
        let used = self.loader.writer;
        let others = self.writers.iter().copied().filter(|w| *w != used);
        others.chain([used]).collect()
    }
}

/// One name, and the loaders that cannot or need not get another.
struct Group {
    name: String,
    /// The file that has the name in the game's folder. It is the player's own.
    own: Option<Program>,
    /// The player's own loader is among the mods' and runs under another name.
    is_own_moved: bool,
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
        let own_path = bin.join(&name);
        let is_there = own_path.is_file();
        if loaders.len() == 1 && !is_there {
            settled.loaders.extend(loaders);
            continue;
        }
        let mut entries: Vec<Entry> = Vec::new();
        for loader in loaders {
            add_entry(&mut entries, loader);
        }
        let own = Program::read(&own_path).filter(|_| is_there);
        let is_foreign = |own: &Program| !entries.iter().any(|e| e.program.is_same_as(own));
        let is_occupied = own.as_ref().is_some_and(is_foreign);

        let mut staying = Vec::new();
        let mut movable = Vec::new();
        if entries.len() == 1 && !is_occupied {
            staying = entries;
        } else {
            let is_free = |name: &str| !taken.contains(name) && !bin.join(name).exists();
            for entry in entries {
                let options = entry.list_new_names(mods, &game, is_free);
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
            own,
            is_own_moved: false,
            staying,
        });
    }

    // Those with the least choice go first.
    moving.sort_by_key(|(_, options, _)| options.len());
    for (group, options, mut entry) in moving {
        let group = &mut groups[group];
        let Some(name) = options.into_iter().find(|name| !taken.contains(*name)) else {
            group.staying.push(entry);
            continue;
        };
        taken.insert(name.to_string());
        let own = group.own.as_ref();
        group.is_own_moved |= own.is_some_and(|own| entry.program.is_same_as(own));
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
        use_entry(entry, Vec::new(), mods, &mut settled);
    }
    for group in groups {
        finish(group, mods, &mut settled);
    }
    settled
}

/// Adds a loader to those that want the same name. Of the same loader, the newest version is kept.
fn add_entry(entries: &mut Vec<Entry>, loader: Loader) {
    let program = Program::read(&loader.source).unwrap_or_default();
    let same = entries.iter_mut().find(|e| e.program.is_same_as(&program));
    let Some(known) = same else {
        entries.push(Entry {
            writers: vec![loader.writer],
            loader,
            program,
            has_older: false,
            is_disputed: false,
        });
        return;
    };
    known.writers.push(loader.writer);
    if known.program.bytes == program.bytes {
        return;
    }
    if known.program.is_newer_than(&program) {
        known.has_older = true;
        return;
    }
    if program.is_newer_than(&known.program) {
        known.has_older = true;
    } else {
        known.is_disputed = true;
    }
    known.loader = loader;
    known.program = program;
}

/// Installs a loader under the name it has now. `beaten` are the mods whose loaders wanted it too.
fn use_entry(entry: Entry, mut beaten: Vec<usize>, mods: &[DeployMod], settled: &mut Settled) {
    let writers = entry.list_writers();
    if entry.has_older && !entry.is_disputed {
        let names: Vec<&str> = writers.iter().map(|&w| mods[w].name.as_str()).collect();
        settled.notes.push(format!(
            "{} bring the same loader. The newest one, from {}, is used for all of them.",
            names.join(" and "),
            mods[entry.loader.writer].name
        ));
    }
    if entry.is_disputed || !beaten.is_empty() {
        beaten.extend(writers);
        settled.conflicts.push((entry.loader.name.clone(), beaten));
    }
    settled.loaders.push(entry.loader);
}

/// Gives the name to the last of the loaders that are left, as with any other file.
fn finish(mut group: Group, mods: &[DeployMod], settled: &mut Settled) {
    group.staying.sort_by_key(|e| e.loader.writer);
    let Some(winner) = group.staying.pop() else {
        return;
    };
    let mut beaten: Vec<usize> = group.staying.iter().flat_map(Entry::list_writers).collect();
    beaten.sort_unstable();
    let name = &mods[winner.loader.writer].name;
    if let Some(own) = &group.own {
        if !own.is_same_as(&winner.program) {
            if !group.is_own_moved {
                settled.warnings.push(format!(
                    "{name} replaces another {} in the game's folder while you play. What that file starts will not run. It is put back afterwards.",
                    group.name
                ));
            }
        } else if beaten.is_empty() && own.is_newer_than(&winner.program) {
            settled.notes.push(format!(
                "The game's folder already has a newer version of the loader of {name}, {}. That one is used.",
                group.name
            ));
            return;
        }
    }
    use_entry(winner, beaten, mods, settled);
}

#[cfg(test)]
#[path = "loaders_tests.rs"]
mod tests;
