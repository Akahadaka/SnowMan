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
use crate::game_starter::is_starter;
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
const COMMON_EXPORTS: [&str; 12] = [
    "DllMain",
    "DllEntryPoint",
    "_fltused",
    "memcmp",
    "memcpy",
    "memmove",
    "memset",
    "NvOptimusEnablement",
    "AmdPowerXpressRequestHighPerformance",
    "DotNetRuntimeDebugHeader",
    "_cgo_dummy_export",
    "DetourFinishHelperProcess",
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
    /// Libraries that it needs itself. Under one of these names it would get itself.
    needs: BTreeSet<String>,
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
        let needs = pe::imports(&bytes).unwrap_or_default();
        let needs = needs.into_keys().collect();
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
            needs,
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
    /// The libraries of the mods. They get the same files as the game.
    mod_libraries: Vec<PathBuf>,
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
        // All other libraries then get the same file.
        let mut libraries = self.mod_libraries.clone();
        for entry in fs::read_dir(self.bin).ok()? {
            let path = entry.ok()?.path();
            let extension = path.extension();
            if extension.is_some_and(|e| e.eq_ignore_ascii_case("dll")) {
                libraries.push(path);
            }
        }
        for path in libraries {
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
        let fits = |f: &BTreeSet<String>| !f.is_empty() && f.is_subset(&program.exports);
        !program.needs.contains(name) && functions.is_some_and(fits)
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
    /// The copy that is used.
    loader: Loader,
    program: Program,
    /// The versions that are not used.
    others: Vec<Program>,
    writers: Vec<usize>,
    /// The names it can get, best first.
    new_names: Vec<&'static str>,
}

impl Entry {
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

    /// The place in the load order: that of the last mod that needs it.
    fn rank(&self) -> usize {
        self.writers.iter().copied().max().unwrap_or_default()
    }

    /// The mods that bring it, the one whose copy is used last.
    fn list_writers(&self) -> Vec<usize> {
        let used = self.loader.writer;
        let others = self.writers.iter().copied().filter(|w| *w != used);
        others.chain([used]).collect()
    }

    /// Whether nothing but the load order says which version to use.
    fn is_disputed(&self) -> bool {
        self.others
            .iter()
            .any(|other| !self.program.is_newer_than(other))
    }
}

/// One name, and the different loaders that want it.
struct Group {
    name: String,
    entries: Vec<Entry>,
    /// The file that has the name in the game's folder. It is the player's own.
    own: Option<Program>,
}

impl Group {
    /// Which of the entries is the player's own loader, perhaps in another version.
    fn find_own(&self) -> Option<usize> {
        let own = self.own.as_ref()?;
        self.entries.iter().position(|e| e.program.is_same_as(own))
    }
}

/// Which entry gets each of `NEW_NAMES`, as positions of its group and in the group.
type Moves = [Option<(usize, usize)>; NEW_NAMES.len()];

/// How bad a choice is, the worst first. The smallest one is the best.
type Cost = (usize, Vec<usize>, usize, usize, usize, Vec<String>);

fn find_cost(groups: &[Group], moves: &Moves, mods: &[DeployMod]) -> Cost {
    let is_moved = |at: (usize, usize)| moves.contains(&Some(at));
    let mut lost = Vec::new();
    let mut replaced = 0;
    let mut own_moved = 0;
    for (g, group) in groups.iter().enumerate() {
        let staying = (0..group.entries.len()).filter(|&e| !is_moved((g, e)));
        let mut ranks: Vec<usize> = staying.map(|e| group.entries[e].rank()).collect();
        ranks.sort_unstable();
        let is_replaced = ranks.pop().is_some();
        lost.extend(ranks);
        match group.find_own() {
            Some(own) => own_moved += usize::from(is_moved((g, own))),
            None => replaced += usize::from(group.own.is_some() && is_replaced),
        }
    }
    // Rather an early mod than a late one, as everywhere.
    lost.sort_unstable_by(|a, b| b.cmp(a));
    let used = moves.iter().enumerate().filter(|(_, m)| m.is_some());
    // The load order must not decide between choices that are equally good.
    let moved = moves.iter().flatten();
    let folders = moved.map(|&(g, e)| mods[groups[g].entries[e].loader.writer].folder.clone());
    (
        lost.len() + replaced,
        lost,
        used.clone().count(),
        own_moved,
        used.map(|(at, _)| at).sum(),
        folders.collect(),
    )
}

/// Tries every way to give the new names away. There are few, as there are only three names.
fn choose_moves(groups: &[Group], mods: &[DeployMod]) -> Moves {
    let options = |name: &'static str| {
        let mut list = vec![None];
        for (g, group) in groups.iter().enumerate() {
            let fitting = |e: &&(usize, &Entry)| e.1.new_names.contains(&name);
            let entries = group.entries.iter().enumerate().collect::<Vec<_>>();
            list.extend(entries.iter().filter(fitting).map(|(e, _)| Some((g, *e))));
        }
        list
    };
    let [first, second, third] = NEW_NAMES.map(options);
    let mut best = ([None; NEW_NAMES.len()], None);
    for &a in &first {
        for &b in &second {
            for &c in &third {
                let is_twice = |x: Option<_>, y: Option<_>| x.is_some() && x == y;
                if is_twice(a, b) || is_twice(a, c) || is_twice(b, c) {
                    continue;
                }
                let cost = find_cost(groups, &[a, b, c], mods);
                if best.1.as_ref().is_none_or(|known| cost < *known) {
                    best = ([a, b, c], Some(cost));
                }
            }
        }
    }
    best.0
}

/// Decides which name each loader gets. `taken` holds the other files that go beside the game, and
/// `libraries` the DLLs among them.
pub fn settle(
    loaders: Vec<Loader>,
    mods: &[DeployMod],
    bin: &Path,
    taken: &HashSet<String>,
    libraries: &[PathBuf],
) -> Settled {
    let mut settled = Settled::default();
    let sources = loaders.iter().map(|l| l.source.clone());
    let game = Game {
        bin,
        mod_libraries: sources.chain(libraries.iter().cloned()).collect(),
        needs: OnceCell::new(),
    };
    let mut names: BTreeMap<String, Vec<Loader>> = BTreeMap::new();
    for loader in loaders {
        names.entry(loader.key()).or_default().push(loader);
    }
    let taken: HashSet<String> = taken.iter().chain(names.keys()).cloned().collect();
    // SnowMan's own starter makes way for a mod, as SnowMan runs during the session anyway.
    let is_there = |path: &Path| path.exists() && !is_starter(path);
    let is_free = |name: &str| !taken.contains(name) && !is_there(&bin.join(name));

    let mut groups = Vec::new();
    for (name, loaders) in names {
        let own_path = bin.join(&name);
        let has_own = own_path.is_file() && is_there(&own_path);
        if loaders.len() == 1 && !has_own {
            settled.loaders.extend(loaders);
            continue;
        }
        let mut entries: Vec<Entry> = Vec::new();
        for loader in loaders {
            add_entry(&mut entries, loader);
        }
        let mut group = Group {
            name,
            entries,
            own: Program::read(&own_path).filter(|_| has_own),
        };
        let is_occupied = group.own.is_some() && group.find_own().is_none();
        if group.entries.len() > 1 || is_occupied {
            for entry in &mut group.entries {
                entry.new_names = entry.list_new_names(mods, &game, is_free);
            }
        }
        groups.push(group);
    }
    let moves = choose_moves(&groups, mods);
    for (at, group) in groups.into_iter().enumerate() {
        install_group(at, group, &moves, mods, &mut settled);
    }
    settled
}

/// Adds a loader to those that want the same name. Of the same loader, the newest version is used.
fn add_entry(entries: &mut Vec<Entry>, loader: Loader) {
    let program = Program::read(&loader.source).unwrap_or_default();
    let same = entries.iter_mut().find(|e| {
        let mut versions = e.others.iter().chain([&e.program]);
        versions.any(|version| version.is_same_as(&program))
    });
    let Some(known) = same else {
        entries.push(Entry {
            writers: vec![loader.writer],
            loader,
            program,
            others: Vec::new(),
            new_names: Vec::new(),
        });
        return;
    };
    known.writers.push(loader.writer);
    if known.program.is_newer_than(&program) {
        known.others.push(program);
        return;
    }
    known.loader = loader;
    if known.program.bytes != program.bytes {
        let other = std::mem::replace(&mut known.program, program);
        known.others.push(other);
    }
}

/// Installs the loaders that want one name: some under a new one, and the last of the rest under its
/// own, as with any other file.
fn install_group(
    at: usize,
    group: Group,
    moves: &Moves,
    mods: &[DeployMod],
    settled: &mut Settled,
) {
    let own_at = group.find_own();
    let mut moved = Vec::new();
    let mut staying = Vec::new();
    for (e, entry) in group.entries.into_iter().enumerate() {
        match moves.iter().position(|m| *m == Some((at, e))) {
            Some(name) => moved.push((NEW_NAMES[name], entry, own_at == Some(e))),
            None => staying.push(entry),
        }
    }
    staying.sort_by_key(Entry::rank);
    let winner = staying.pop();
    let winner_name = winner.as_ref().map(|w| &mods[w.loader.writer].name);

    let mut is_own_running = false;
    for (name, mut entry, is_own) in moved {
        let mod_name = &mods[entry.loader.writer].name;
        let reason = match winner_name {
            Some(other) => format!("{other} needs the name {}", group.name),
            None => format!("the game's folder already has another {}", group.name),
        };
        settled.notes.push(format!(
            "The loader of {mod_name} is installed as {name}, because {reason}."
        ));
        if is_own {
            is_own_running = true;
            let own = group.own.as_ref();
            if own.is_some_and(|own| own.is_newer_than(&entry.program)) {
                settled.warnings.push(format!(
                    "The {} in the game's folder is replaced while you play. It is a newer version of the loader of {mod_name}, whose older version is used instead. It is put back afterwards.",
                    group.name
                ));
            }
        }
        entry.loader.name = name.to_string();
        use_entry(entry, Vec::new(), mods, settled);
    }

    let Some(winner) = winner else {
        return;
    };
    let mut beaten: Vec<usize> = staying.iter().flat_map(Entry::list_writers).collect();
    beaten.sort_unstable();
    let name = &mods[winner.loader.writer].name;
    if let Some(own) = &group.own {
        if own.is_same_as(&winner.program) {
            if own.is_newer_than(&winner.program) {
                settled.notes.push(format!(
                    "The game's folder already has a newer version of the loader of {name}, {}. That one is used.",
                    group.name
                ));
                if !beaten.is_empty() {
                    beaten.extend(winner.list_writers());
                    settled.conflicts.push((group.name, beaten));
                }
                return;
            }
        } else if !is_own_running {
            settled.warnings.push(format!(
                "{name} replaces another {} in the game's folder while you play. What that file starts will not run. It is put back afterwards.",
                group.name
            ));
        }
    }
    use_entry(winner, beaten, mods, settled);
}

/// Installs a loader under the name it has now. `beaten` are the mods whose loaders wanted it too.
fn use_entry(entry: Entry, mut beaten: Vec<usize>, mods: &[DeployMod], settled: &mut Settled) {
    let writers = entry.list_writers();
    let is_disputed = entry.is_disputed();
    if !entry.others.is_empty() && !is_disputed {
        let names: Vec<&str> = writers.iter().map(|&w| mods[w].name.as_str()).collect();
        settled.notes.push(format!(
            "{} bring the same loader. The newest one, from {}, is used for all of them.",
            names.join(" and "),
            mods[entry.loader.writer].name
        ));
    }
    if is_disputed || !beaten.is_empty() {
        beaten.extend(writers);
        settled.conflicts.push((entry.loader.name.clone(), beaten));
    }
    settled.loaders.push(entry.loader);
}

#[cfg(test)]
#[path = "proxy_loaders_tests.rs"]
mod tests;
