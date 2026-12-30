//! Works out how a mod must be installed from its files alone, without a person or an AI reading the
//! readme.
//!
//! 1. Drop junk, documents and builds for other platforms.
//! 2. Resolve every remaining file against the index of the game's own paks.
//! 3. Group files by the folder they were rooted at. Folders that write the same targets are
//!    alternatives, folders below another root are optional extras.
//!
//! The rules come from hand-labelling about 440 real manual-install mods; `corpus_score` measures them.

use crate::game_index::{file_name, GameIndex};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Strategy {
    PakOverlay,
    ModioPak,
    WholePak,
    GameDir,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComponentKind {
    Base,
    Addon,
    Variant,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Target {
    /// An entry inside one or more game paks.
    Pak { paks: Vec<String>, entry: String },
    /// A complete game pak; its changed entries are applied to the installed one.
    WholePak { pak: String },
    /// A mod pak the game loads by itself.
    Modio { file: String },
    /// A file beside `SnowRunner.exe`.
    Game { path: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanFile {
    /// Path inside the extracted mod, with forward slashes.
    pub source: String,
    pub target: Target,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub id: String,
    pub label: String,
    pub kind: ComponentKind,
    pub group: String,
    pub strategy: Strategy,
    pub default_on: bool,
    pub file_count: usize,
    pub targets: Vec<String>,
    /// The readme from the option's own folder.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Left out of the copy sent to the UI.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PlanFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPlan {
    pub strategy: Strategy,
    pub components: Vec<Component>,
    pub confidence: f32,
    pub warnings: Vec<String>,
    pub readme: String,
    /// Can do harm, so the mod stays off until the user turns it on.
    #[serde(default)]
    pub opt_in: bool,
}

impl InstallPlan {
    /// The plan without its file lists, which can run to thousands of entries.
    pub fn summary(&self) -> Self {
        let mut copy = self.clone();
        copy.components.iter_mut().for_each(|c| c.files.clear());
        copy
    }

    /// Whether a component is active for a user's selection (`None` means the defaults).
    pub fn is_on(component: &Component, selected: Option<&[String]>) -> bool {
        component.kind == ComponentKind::Base
            || selected.map_or(component.default_on, |ids| ids.contains(&component.id))
    }
}

pub struct SourceFile {
    pub path: String,
    pub size: u64,
}

pub struct Archive<'a> {
    pub title: &'a str,
    pub files: &'a [SourceFile],
    pub readme: &'a str,
    /// Lists the entries of a pak inside the mod, or `None` if it cannot be read.
    pub list_pak: &'a dyn Fn(&str) -> Option<Vec<String>>,
}

/// Bracketed folders at the root of the game's paks, and the pak a new file goes to.
const ROOTS: [(&str, &str); 7] = [
    ("[media]", "initial.pak"),
    ("[strings]", "initial.pak"),
    ("[meshes]", "shared.pak"),
    ("[textures]", "shared_textures.pak"),
    ("[sound]", "shared_sound.pak"),
    ("[scene]", ""),
    ("[prebuild]", ""),
];

/// Generated per game version; a mod's copy would only break the current one.
const NEVER_INSTALL: [&str; 2] = ["pak.load_list", "initial.link_block"];

static JUNK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(^|/)(__macosx|\.git|\.vs|previews?|screenshots?|screens)/|(^|/)\._|(^|/)(\.ds_store|thumbs\.db|desktop\.ini|modio\.json)$|\.(bak|log|tmp|old)$",
    )
    .expect("valid pattern")
});
static BACKUP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)back-?\s?up|\borig(inal)?s?\b|restore|uninstall|备份|原|оригинал|бэкап|бекап")
        .expect("valid pattern")
});
static OPTIONAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)option|optional|altern|extra|add-?ons?\b|опци|дополн").expect("valid pattern")
});
/// Parts that a mod does not work without, although they come in a folder of their own.
static NEEDED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)must[\s_-]*have|mandatory|обязательн").expect("valid pattern")
});
static NOT_NEEDED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(not|non|no)[\s_-]*(a[\s_-]*)?(must|mandatory)|не[\s_-]*обязательн")
        .expect("valid pattern")
});
static README_OFFERS_CHOICE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\boption(s|al)?\b|choose|pick one|install if you|опци|выберите")
        .expect("valid pattern")
});
static CONSOLE_PAK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(^|[_\-. ])(xbox([_ ]?(one|series))?|playstation([_ ]?[45])?|ps[45]|nx64|nx|switch)([_\-. ]|$)")
        .expect("valid pattern")
});

fn extension(path: &str) -> String {
    file_name(path)
        .rsplit_once('.')
        .map_or(String::new(), |(_, ext)| ext.to_lowercase())
}

fn is_document(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "pdf"
            | "url"
            | "rtf"
            | "doc"
            | "docx"
            | "odt"
            | "html"
            | "htm"
            | "nfo"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "mp4"
            | "webm"
            | "avi"
            | "psd"
            | "zip"
            | "rar"
            | "7z"
    )
}

fn is_program(ext: &str) -> bool {
    matches!(
        ext,
        "exe"
            | "bat"
            | "cmd"
            | "ps1"
            | "py"
            | "ahk"
            | "jar"
            | "msi"
            | "application"
            | "dsx"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "hta"
            | "lnk"
            | "scr"
            | "com"
            | "pif"
            | "cpl"
            | "reg"
            | "sh"
    )
}

/// Files that run as part of the game once they lie in its folder.
fn is_program_code(ext: &str) -> bool {
    matches!(
        ext,
        "dll" | "asi" | "addon" | "addon32" | "addon64" | "ocx" | "sys"
    )
}

/// Program code that ReShade loads from the folder of the game, a 64-bit program.
pub fn is_add_on(path: &str) -> bool {
    matches!(extension(path).as_str(), "addon" | "addon64")
}

fn is_editor_source(ext: &str) -> bool {
    matches!(
        ext,
        "fbx" | "blend" | "max" | "obj" | "dae" | "gltf" | "glb" | "tga" | "blend1" | "stl"
    )
}

/// File types that live inside the game's paks. Meshes have no extension.
fn is_game_data(ext: &str) -> bool {
    matches!(
        ext,
        "xml"
            | "str"
            | "pct"
            | "pct_base"
            | "pct_header"
            | "pcm"
            | "cache_block"
            | ""
            | "stg"
            | "bin"
            | "cls"
    )
}

/// DLL names Windows loads from the game's folder ahead of the system's.
pub const LOADER_NAMES: [&str; 11] = [
    "dxgi.dll",
    "d3d11.dll",
    "d3d9.dll",
    "d3d12.dll",
    "dinput8.dll",
    "version.dll",
    "winmm.dll",
    "winhttp.dll",
    "powrprof.dll",
    "opengl32.dll",
    "xinput1_3.dll",
];

pub fn is_loader_dll(name: &str) -> bool {
    LOADER_NAMES.iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// Files that show which folder belongs beside `SnowRunner.exe`.
fn is_loader(name: &str) -> bool {
    is_loader_dll(name) || extension(name) == "asi"
}

/// Folders beside `SnowRunner.exe` from which mod loaders start other DLLs.
fn is_plugin_folder(name: &str) -> bool {
    ["mods", "plugins", "scripts"]
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

fn is_save(name: &str) -> bool {
    let n = name.to_lowercase();
    (n.ends_with(".dat") || n.ends_with(".cfg"))
        && [
            "completesave",
            "commonsslsave",
            "user_profile",
            "user_settings",
            "sts_level",
            "fog_level",
            "level_",
        ]
        .iter()
        .any(|p| n.contains(p))
}

fn unsupported(reason: &str, archive: &Archive, confidence: f32) -> InstallPlan {
    InstallPlan {
        strategy: Strategy::Unsupported,
        components: Vec::new(),
        confidence,
        warnings: vec![reason.to_string()],
        readme: archive.readme.to_string(),
        opt_in: false,
    }
}

/// Splits a path that was flattened with escaped separators, as some archivers do.
fn tidy_path(path: &str) -> String {
    let path = path
        .replace(['\\', '\u{f05c}'], "/")
        .replace("%5C", "/")
        .replace("%5c", "/");
    path.trim_matches('/').to_string()
}

struct Payload<'a> {
    /// As named on disk.
    source: &'a str,
    path: String,
    size: u64,
}

struct Resolved {
    /// Folder in the mod that corresponds to the pak root.
    root: String,
    entry: String,
    paks: Vec<String>,
    /// The game already has this file.
    exists: bool,
}

pub fn analyse(archive: &Archive, index: &GameIndex) -> InstallPlan {
    let mut plan = choose_plan(archive, index);
    if plan.strategy == Strategy::Unsupported {
        return plan;
    }
    // Mod paks and changes to the game's paks are looked for first, without regard to add-ons.
    let left_out: Vec<String> = archive
        .files
        .iter()
        .filter(|f| {
            let mut installed = plan.components.iter().flat_map(|c| &c.files);
            is_add_on(&f.path) && !installed.any(|i| i.source == f.path)
        })
        .map(|f| tidy_path(&f.path))
        .filter(|path| !JUNK.is_match(path) && !plan.warnings.iter().any(|w| w.contains(path)))
        .collect();
    if !left_out.is_empty() {
        plan.warnings.push(format!(
            "The download also holds an add-on for ReShade, which was left out: {}",
            listed(&left_out)
        ));
    }
    plan
}

/// The first few names, as the end of a sentence.
fn listed(names: &[impl AsRef<str>]) -> String {
    let first: Vec<&str> = names.iter().take(3).map(AsRef::as_ref).collect();
    let end = if names.len() > 3 { " and more." } else { "." };
    first.join(", ") + end
}

fn choose_plan(archive: &Archive, index: &GameIndex) -> InstallPlan {
    let payload: Vec<Payload> = archive
        .files
        .iter()
        .map(|f| Payload {
            source: &f.path,
            path: tidy_path(&f.path),
            size: f.size,
        })
        .filter(|f| !JUNK.is_match(&f.path))
        .collect();
    let exts: HashSet<String> = payload.iter().map(|f| extension(&f.path)).collect();
    let has = |ext: &str| exts.contains(ext);

    if has("jbeam") || has("i3d") || payload.iter().any(|f| file_name(&f.path) == "modDesc.xml") {
        return unsupported("This is a mod for a different game.", archive, 0.95);
    }

    let programs = payload.iter().any(|f| is_program(&extension(&f.path)));
    let repository = archive.files.iter().any(|f| f.path.contains(".git/"));
    let (paks, loose): (Vec<&Payload>, Vec<&Payload>) =
        payload.iter().partition(|f| extension(&f.path) == "pak");
    let (game_paks, mod_paks): (Vec<&Payload>, Vec<&Payload>) = paks
        .into_iter()
        .filter(|f| f.size > 0)
        .partition(|f| index.is_game_pak(file_name(&f.path)));

    if repository && programs {
        return tool(archive);
    }
    let overlay = plan_overlay(archive, &loose, index);
    let bracketed = loose
        .iter()
        .any(|f| anchor(&f.path).is_some_and(|at| at <= 3));

    if let Some(mut plan) = plan_mod_paks(archive, &mod_paks) {
        let edits = overlay
            .filter(|o| o.strategy == Strategy::PakOverlay && (bracketed || o.confidence >= 0.8));
        if plan.strategy != Strategy::Unsupported {
            if let Some(edits) = edits {
                add_game_edits(&mut plan, edits);
            } else if loose
                .iter()
                .any(|f| matches!(extension(&f.path).as_str(), "xml" | "str" | "pct"))
            {
                plan.warnings.push(
                    "The download also holds loose files, probably a copy of what is in the pak. They were left out."
                        .into(),
                );
            }
            if !game_paks.is_empty() {
                plan.warnings.push(
                    "The download also holds a copy of a game file, which was left out.".into(),
                );
            }
            return plan;
        }
        return match edits {
            Some(edits) => edits,
            None if game_paks.is_empty() => plan,
            None => plan_game_paks(archive, &game_paks, index),
        };
    }

    if let Some(plan) = overlay {
        let trusted = bracketed || plan.confidence >= 0.8;
        if trusted && (bracketed || !programs) {
            return plan;
        }
        if game_paks.is_empty()
            && !programs
            && !loose.iter().any(|f| is_editor_source(&extension(&f.path)))
        {
            return plan;
        }
    }
    if !game_paks.is_empty() {
        return plan_game_paks(archive, &game_paks, index);
    }
    if let Some(plan) = plan_game_folder(archive, &loose) {
        return plan;
    }
    if programs {
        return tool(archive);
    }
    if payload.iter().any(|f| is_save(file_name(&f.path))) {
        return unsupported(
            "This is a saved game or settings file. SnowMan never overwrites your saves, so install it by hand if you want it.",
            archive,
            0.9,
        );
    }
    if loose.iter().any(|f| is_editor_source(&extension(&f.path)))
        || loose
            .iter()
            .any(|f| f.path.split('/').any(|s| s.eq_ignore_ascii_case("classes")))
    {
        return unsupported(
            "These are source files for the SnowRunner Editor, not a finished mod.",
            archive,
            0.8,
        );
    }
    if loose.iter().any(|f| is_game_data(&extension(&f.path))) {
        return unsupported(
            "None of these files match the installed version of the game, so SnowMan cannot tell where they belong.",
            archive,
            0.5,
        );
    }
    unsupported(
        "There is nothing to install in this download.",
        archive,
        0.9,
    )
}

fn tool(archive: &Archive) -> InstallPlan {
    unsupported(
        "This is a separate program, not a mod. SnowMan does not run downloaded programs. Open the mod's folder to use it yourself.",
        archive,
        0.9,
    )
}

// ---------------------------------------------------------------------------------------------
// Mod paks and complete game paks

fn plan_mod_paks(archive: &Archive, paks: &[&Payload]) -> Option<InstallPlan> {
    // A mod ships one build per platform; only the PC one works here.
    let mut usable: Vec<&&Payload> = paks
        .iter()
        .filter(|f| !CONSOLE_PAK.is_match(file_name(&f.path)))
        .collect();
    if usable.is_empty() {
        if paks.is_empty() {
            return None;
        }
        return Some(unsupported(
            "This mod only contains files for consoles.",
            archive,
            0.9,
        ));
    }
    // Stubs such as an empty pc.pak do not matter, unless they are all there is.
    if usable.iter().any(|f| f.size > 1024) {
        usable.retain(|f| f.size > 22);
    }

    let mut by_folder: BTreeMap<String, Vec<&&Payload>> = BTreeMap::new();
    for pak in &usable {
        let folder = pak.path.rsplit_once('/').map_or("", |(f, _)| f).to_string();
        by_folder.entry(folder).or_default().push(pak);
    }
    // The game loads a flat folder, so equal names in two folders are alternatives.
    let mut names = HashSet::new();
    let clash = usable
        .iter()
        .any(|f| !names.insert(file_name(&f.path).to_lowercase()));
    let make = |files: &[&&Payload]| -> Vec<PlanFile> {
        files
            .iter()
            .map(|f| PlanFile {
                source: f.source.to_string(),
                target: Target::Modio {
                    file: file_name(&f.path).to_string(),
                },
            })
            .collect()
    };
    let components = if clash && by_folder.len() > 1 {
        let folders: Vec<String> = by_folder.keys().cloned().collect();
        let preferred = preferred_variant(&folders);
        by_folder
            .iter()
            .enumerate()
            .map(|(i, (folder, files))| {
                component(
                    folder,
                    &folders,
                    ComponentKind::Variant,
                    "version",
                    Strategy::ModioPak,
                    i == preferred,
                    make(files),
                )
            })
            .collect()
    } else {
        vec![base(Strategy::ModioPak, make(&usable))]
    };

    Some(InstallPlan {
        strategy: Strategy::ModioPak,
        components,
        confidence: 0.95,
        warnings: Vec::new(),
        readme: archive.readme.to_string(),
        opt_in: false,
    })
}

/// The part that holds a pak mod's changes to the game's own files.
pub const GAME_EDITS: &str = "game-files";

/// Some mods come as a pak plus changes to the game's own files, which the pak itself cannot make.
fn add_game_edits(plan: &mut InstallPlan, edits: InstallPlan) {
    // Mostly new files are more likely to be an unpacked copy of the pak.
    let is_copy = edits.confidence < 0.8;
    for mut part in edits.components {
        if part.kind == ComponentKind::Base {
            part.kind = ComponentKind::Addon;
            part.id = GAME_EDITS.into();
            part.label = "Changes to the game's own files".into();
        }
        part.default_on &= !is_copy;
        plan.components.push(part);
    }
    dedupe_ids(&mut plan.components);
    plan.warnings.extend(edits.warnings);
    if is_copy {
        plan.warnings.push(
            "The download also holds loose files, probably a copy of what is in the pak. They are off."
                .into(),
        );
    }
}

fn plan_game_paks(archive: &Archive, paks: &[&Payload], index: &GameIndex) -> InstallPlan {
    let mut by_folder: BTreeMap<String, Vec<&&Payload>> = BTreeMap::new();
    for pak in paks {
        let folder = pak.path.rsplit_once('/').map_or("", |(f, _)| f).to_string();
        by_folder.entry(folder).or_default().push(pak);
    }
    drop_backups(&mut by_folder);

    // A pak with only a few entries is a patch, not a full replacement from an older game version.
    let partial = by_folder.values().flatten().all(|f| {
        (archive.list_pak)(f.source).is_some_and(|entries| {
            let whole = index.pak_size(&file_name(&f.path).to_lowercase());
            entries.len() * 10 < whole && !entries.iter().any(|e| e == "pak.load_list")
        })
    });
    let strategy = if partial {
        Strategy::PakOverlay
    } else {
        Strategy::WholePak
    };
    let make = |files: &[&&Payload]| -> Vec<PlanFile> {
        files
            .iter()
            .map(|f| PlanFile {
                source: f.source.to_string(),
                target: Target::WholePak {
                    pak: file_name(&f.path).to_lowercase(),
                },
            })
            .collect()
    };
    // Folders with the same pak are versions of it. Other paks belong together.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for pak in by_folder.values().flatten() {
        *seen.entry(file_name(&pak.path).to_lowercase()).or_default() += 1;
    }
    let all: Vec<String> = by_folder.keys().cloned().collect();
    let common = common_folder(&all);
    let (versions, shared): (Vec<_>, Vec<_>) = by_folder.into_iter().partition(|(_, files)| {
        files
            .iter()
            .any(|f| seen[&file_name(&f.path).to_lowercase()] > 1)
    });
    let is_extra = |folder: &str| OPTIONAL.is_match(&folder[common.len()..]);
    // Extras need something to be extra to. On their own they are the mod.
    let has_main = !versions.is_empty() || shared.iter().any(|(folder, _)| !is_extra(folder));
    let (extras, main): (Vec<_>, Vec<_>) = shared
        .into_iter()
        .partition(|(folder, _)| has_main && is_extra(folder));
    let mut components = Vec::new();
    if !main.is_empty() {
        let files: Vec<&&Payload> = main.into_iter().flat_map(|(_, files)| files).collect();
        components.push(base(strategy, make(&files)));
    }
    for (folder, files) in &extras {
        components.push(component(
            folder,
            &all,
            ComponentKind::Addon,
            "",
            strategy,
            false,
            make(files),
        ));
    }
    let folders: Vec<String> = versions.iter().map(|(folder, _)| folder.clone()).collect();
    for (i, (folder, files)) in versions.iter().enumerate() {
        components.push(component(
            folder,
            &folders,
            ComponentKind::Variant,
            "version",
            strategy,
            i == preferred_variant(&folders),
            make(files),
        ));
    }
    let warnings = if partial {
        Vec::new()
    } else {
        vec![
            "This mod replaces a complete game file and was made for one particular game version. If the game has been updated since, it can break the game or undo newer content. It is off until you turn it on."
                .to_string(),
        ]
    };
    InstallPlan {
        strategy,
        components,
        confidence: if partial { 0.8 } else { 0.4 },
        warnings,
        readme: archive.readme.to_string(),
        opt_in: !partial,
    }
}

// ---------------------------------------------------------------------------------------------
// ReShade and other files that live beside the executable

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The path within a folder, or `None` if it is somewhere else. The top folder has no name.
fn path_below<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    if folder.is_empty() {
        Some(path)
    } else {
        path.strip_prefix(folder)?.strip_prefix('/')
    }
}

/// A mod that comes with its loader in a folder of its own, for players who have none yet.
struct SeparateLoader {
    /// The folder whose contents belong beside `SnowRunner.exe`.
    home: String,
    /// The folders that hold a loader. Their contents belong there too.
    loaders: Vec<String>,
}

fn find_separate_loader(files: &[&Payload]) -> Option<SeparateLoader> {
    let loaders: BTreeSet<&str> = files
        .iter()
        .filter(|f| is_loader_dll(file_name(&f.path)))
        .map(|f| folder_of(&f.path))
        .collect();
    let is_below_loader = |path: &str| loaders.iter().any(|l| path_below(path, l).is_some());
    let code = || {
        files
            .iter()
            .map(|f| f.path.as_str())
            .filter(|p| is_program_code(&extension(p)))
    };
    let homes: BTreeSet<String> = code()
        .filter(|p| !is_below_loader(p))
        .filter_map(|path| {
            let folders: Vec<&str> = folder_of(path).split('/').collect();
            match folders.iter().position(|s| is_plugin_folder(s)) {
                Some(at) => Some(folders[..at].join("/")),
                None if extension(path) == "asi" => Some(folder_of(path).to_string()),
                None => None,
            }
        })
        .collect();
    let home = homes.first().filter(|_| homes.len() == 1)?;
    // Beside the mod's own folder, one that holds more than a loader is another version of the mod.
    let belongs = |loader: &&str| {
        path_below(loader, home).is_some()
            || code()
                .filter(|p| path_below(p, loader).is_some())
                .all(|p| is_loader_dll(file_name(p)))
    };
    (!loaders.is_empty() && loaders.iter().all(belongs)).then(|| SeparateLoader {
        home: home.clone(),
        loaders: loaders.iter().map(ToString::to_string).collect(),
    })
}

/// The mod itself, and its loader as an option: another mod can already bring one.
fn with_loader_options(
    found: &SeparateLoader,
    make: impl Fn(&str) -> Vec<PlanFile>,
) -> Vec<Component> {
    let mut options = variants(&found.loaders, "loader", Strategy::GameDir, &make);
    let is_only_one = options.len() == 1;
    let in_loader_folder = |f: &PlanFile| {
        let holds = |c: &Component| c.files.iter().any(|other| other.source == f.source);
        options.iter().any(holds)
    };
    let mut own = make(&found.home);
    own.retain(|f| !in_loader_folder(f));
    let place = |f: &PlanFile| match &f.target {
        Target::Game { path } => path.to_lowercase(),
        _ => String::new(),
    };
    let own_places: HashSet<String> = own.iter().map(place).collect();
    for option in &mut options {
        // An older copy of the mod beside the loader must not replace the mod itself.
        option.files.retain(|f| !own_places.contains(&place(f)));
        option.file_count = option.files.len();
        if is_only_one {
            option.kind = ComponentKind::Addon;
            option.group.clear();
        }
        option.label = format!("Mod loader ({})", option.label);
        option.notes = if is_only_one {
            "Starts the mod together with the game. Only switch it off if another loader does this already."
        } else {
            "Starts the mod together with the game. Try another one if the mod does not start."
        }
        .into();
    }
    let mut components = vec![base(Strategy::GameDir, own)];
    components.extend(options);
    components
}

fn plan_game_folder(archive: &Archive, files: &[&Payload]) -> Option<InstallPlan> {
    let loaders: BTreeSet<String> = files
        .iter()
        .filter(|f| is_loader(file_name(&f.path)))
        .map(|f| folder_of(&f.path).to_string())
        .collect();
    let shaders = files
        .iter()
        .any(|f| matches!(extension(&f.path).as_str(), "fx" | "fxh"));
    // The folders that ReShade would find add-ons in, without those inside another one.
    let mut add_ons: Vec<String> = Vec::new();
    for folder in files
        .iter()
        .filter(|f| is_add_on(&f.path))
        .map(|f| folder_of(&f.path))
        .collect::<BTreeSet<&str>>()
    {
        if !add_ons.iter().any(|a| path_below(folder, a).is_some()) {
            add_ons.push(folder.to_string());
        }
    }
    let presets: Vec<&&Payload> = files
        .iter()
        .filter(|f| {
            extension(&f.path) == "ini" && !f.path.to_lowercase().contains("reshade-shaders/")
        })
        .collect();
    let mentions_reshade = shaders
        || format!("{} {}", archive.title, archive.readme)
            .to_lowercase()
            .contains("reshade")
        || files
            .iter()
            .any(|f| f.path.to_lowercase().contains("reshade"));
    if loaders.is_empty() && add_ons.is_empty() {
        if !shaders && files.iter().any(|f| extension(&f.path) == "addon32") {
            return Some(unsupported(
                "This ReShade add-on is made for 32-bit games. SnowRunner is a 64-bit game and cannot load it.",
                archive,
                0.9,
            ));
        }
        if !(mentions_reshade && (shaders || !presets.is_empty())) {
            return None;
        }
    }

    let wanted = |f: &Payload| {
        let ext = extension(&f.path);
        !is_program(&ext)
            && !matches!(
                ext.as_str(),
                "txt" | "md" | "url" | "pdf" | "log" | "html" | "addon32"
            )
    };
    let make = |root: &str| -> Vec<PlanFile> {
        files
            .iter()
            .filter(|f| wanted(f))
            .filter_map(|f| {
                Some(PlanFile {
                    source: f.source.to_string(),
                    target: Target::Game {
                        path: path_below(&f.path, root)?.to_string(),
                    },
                })
            })
            .collect()
    };

    let has_loader = !loaders.is_empty();
    let has_add_on = !add_ons.is_empty();
    let is_placed_by_add_on = has_add_on && !has_loader && !shaders;
    let components = if let Some(found) = find_separate_loader(files) {
        with_loader_options(&found, make)
    } else if has_loader {
        let roots: Vec<String> = loaders.into_iter().collect();
        variants_or_base(&roots, Strategy::GameDir, make)
    } else if is_placed_by_add_on {
        variants_or_base(&add_ons, Strategy::GameDir, make)
    } else {
        if presets.len() > 1 && !shaders {
            let names: Vec<String> = presets.iter().map(|p| p.path.clone()).collect();
            let preferred = preferred_variant(&names);
            presets
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let file = PlanFile {
                        source: p.source.to_string(),
                        target: Target::Game {
                            path: file_name(&p.path).to_string(),
                        },
                    };
                    component(
                        &p.path,
                        &names,
                        ComponentKind::Variant,
                        "preset",
                        Strategy::GameDir,
                        i == preferred,
                        vec![file],
                    )
                })
                .collect()
        } else {
            let root = files
                .iter()
                .find_map(|f| {
                    let parts: Vec<&str> = f.path.split('/').collect();
                    parts
                        .iter()
                        .position(|p| p.eq_ignore_ascii_case("reshade-shaders"))
                        .map(|at| parts[..at].join("/"))
                })
                .or_else(|| presets.first().map(|p| folder_of(&p.path).to_string()))
                .unwrap_or_default();
            vec![base(Strategy::GameDir, make(&root))]
        }
    };
    // Judged by what would be installed: any DLL there can be loaded, whatever it is called.
    let opt_in = components
        .iter()
        .flat_map(|c| &c.files)
        .any(|f| is_program_code(&extension(&f.source)));
    let mut warnings = Vec::new();
    if opt_in {
        warnings.push(
            "This mod adds program code that the game loads (a DLL). Only use it if you trust the author. It is off until you turn it on."
                .to_string(),
        );
    }
    let installed: HashSet<&str> = components
        .iter()
        .flat_map(|c| &c.files)
        .map(|f| f.source.as_str())
        .collect();
    let left_out: Vec<&str> = files
        .iter()
        .filter(|f| {
            let ext = extension(&f.path);
            wanted(f)
                && !installed.contains(f.source)
                && (is_program_code(&ext) || (is_placed_by_add_on && !is_document(&ext)))
        })
        .map(|f| f.path.as_str())
        .collect();
    if !left_out.is_empty() {
        warnings.push(format!(
            "SnowMan could not tell where some files {}, so they were left out: {}",
            if is_placed_by_add_on {
                "belong"
            } else {
                "with program code belong"
            },
            listed(&left_out)
        ));
    }
    let misplaced: BTreeSet<&str> = components
        .iter()
        .flat_map(|c| &c.files)
        .filter_map(|f| match &f.target {
            Target::Game { path } if is_add_on(path) && path.contains('/') => Some(path.as_str()),
            _ => None,
        })
        .collect();
    if !misplaced.is_empty() {
        warnings.push(format!(
            "ReShade will not find add-ons that are not directly beside the game's program: {}",
            listed(&misplaced.into_iter().collect::<Vec<_>>())
        ));
    }
    if has_add_on && !has_loader {
        warnings.push(
            "This is an add-on for ReShade. It needs the ReShade version with full add-on support in the game folder."
                .to_string(),
        );
    } else if !has_loader {
        warnings.push(
            "This is a preset for ReShade. It only has an effect if ReShade is installed in the game folder."
                .to_string(),
        );
    }
    Some(InstallPlan {
        strategy: Strategy::GameDir,
        components,
        confidence: 0.75,
        warnings,
        readme: archive.readme.to_string(),
        opt_in,
    })
}

fn variants_or_base(
    roots: &[String],
    strategy: Strategy,
    make: impl Fn(&str) -> Vec<PlanFile>,
) -> Vec<Component> {
    if let [only] = roots {
        return vec![base(strategy, make(only))];
    }
    variants(roots, "version", strategy, make)
}

/// One option for each folder, of which one is used.
fn variants(
    roots: &[String],
    group: &str,
    strategy: Strategy,
    make: impl Fn(&str) -> Vec<PlanFile>,
) -> Vec<Component> {
    let preferred = preferred_variant(roots);
    roots
        .iter()
        .enumerate()
        .map(|(i, root)| {
            component(
                root,
                roots,
                ComponentKind::Variant,
                group,
                strategy,
                i == preferred,
                make(root),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Loose files that belong inside the game's paks

/// Position of the last path segment that is a bracketed pak root.
fn anchor(path: &str) -> Option<usize> {
    let segments: Vec<&str> = path.split('/').collect();
    segments[..segments.len() - 1].iter().rposition(|s| {
        ROOTS
            .iter()
            .any(|(root, _)| s.trim().eq_ignore_ascii_case(root))
    })
}

/// Common misspellings of the game's folder names.
fn fix_segment(segment: &str) -> String {
    let bare = segment.trim_matches(['[', ']']).trim();
    match bare.to_lowercase().as_str() {
        "class" => "classes".into(),
        "engine" => "engines".into(),
        "gearbox" => "gearboxes".into(),
        "suspension" => "suspensions".into(),
        "wheel" => "wheels".into(),
        "winch" => "winches".into(),
        "truck" => "trucks".into(),
        "-dlc" | "dlc" => "_dlc".into(),
        "templates" => "_templates".into(),
        _ => bare.to_string(),
    }
}

/// Finds a path in the index, first as written, then with the usual mistakes corrected.
fn find_path(index: &GameIndex, path: &str) -> Option<(String, Vec<String>)> {
    let hit = |p: &str| index.find(p).map(|l| (l.name.clone(), l.paks.clone()));
    hit(path).or_else(|| {
        let (root, rest) = path.split_once('/')?;
        let (folders, name) = rest.rsplit_once('/')?;
        let fixed: Vec<String> = folders.split('/').map(fix_segment).collect();
        hit(&format!("{root}/{}/{name}", fixed.join("/")))
    })
}

fn resolve(file: &Payload, index: &GameIndex) -> Option<Resolved> {
    let path = &file.path;
    let segments: Vec<&str> = path.split('/').collect();
    let found = |k: usize, (entry, paks): (String, Vec<String>)| Resolved {
        root: segments[..k].join("/"),
        entry,
        paks,
        exists: true,
    };

    if let Some(k) = anchor(path) {
        let root = segments[k].trim().to_lowercase();
        let rest = segments[k + 1..].join("/");
        let full = format!("{root}/{rest}");
        if let Some(hit) = find_path(index, &full) {
            return Some(found(k, hit));
        }
        let candidates = index.named(file_name(path));
        let folder = |p: &str| p.rsplit('/').nth(1).map(str::to_lowercase);
        // Textures, meshes and sounds are often sorted into folders the game does not have.
        if root != "[media]" && root != "[strings]" {
            if let [only] = candidates {
                return find_path(index, only).map(|hit| found(k, hit));
            }
        } else if let [only] = candidates {
            // Between versions the game moves files from the base set into a DLC folder.
            if only.contains("/_dlc/") && folder(only) == folder(&full) {
                return find_path(index, only).map(|hit| found(k, hit));
            }
        }
        let pak = match (root.as_str(), extension(path).as_str()) {
            ("[textures]", "pct_base") => "shared_textures_base.pak",
            _ => ROOTS
                .iter()
                .find(|(r, _)| *r == root)
                .map_or("", |(_, pak)| pak),
        };
        if pak.is_empty() || (is_document(&extension(path)) || !is_game_data(&extension(path))) {
            return None;
        }
        return Some(Resolved {
            root: segments[..k].join("/"),
            entry: index.respell(&full),
            paks: vec![pak.to_string()],
            exists: false,
        });
    }

    let ext = extension(path);
    if !is_game_data(&ext) {
        return None;
    }
    let last = segments.len() - 1;
    if segments[last].eq_ignore_ascii_case("initial.cache_block") {
        return index
            .find("initial.cache_block")
            .map(|l| found(last, (l.name.clone(), l.paks.clone())));
    }
    for k in 0..last {
        let rest = segments[k..].join("/");
        let first = fix_segment(segments[k]).to_lowercase();
        let mut tries = vec![
            format!("[media]/classes/{rest}"),
            format!("[media]/{rest}"),
            format!("[media]/_dlc/{rest}"),
            format!("[media]/classes/trucks/{rest}"),
        ];
        let after = segments[k + 1..].join("/");
        if ROOTS
            .iter()
            .any(|(r, _)| r.trim_matches(['[', ']']) == first)
        {
            tries.push(format!("[{first}]/{after}"));
        }
        if first == "sounds" {
            tries.push(format!("[sound]/{after}"));
        }
        if first.starts_with("dlc_") || first.starts_with("us_") || first.starts_with("ru_") {
            tries.push(format!("[media]/_dlc/{first}/classes/{after}"));
        }
        if let Some(hit) = tries.iter().find_map(|t| find_path(index, t)) {
            return Some(found(k, hit));
        }
    }
    None
}

/// Folder names in the mod that only say which pak the content is for.
fn strip_pak_folders(root: &str, index: &GameIndex) -> String {
    let mut segments: Vec<&str> = root.split('/').filter(|s| !s.is_empty()).collect();
    while let Some(last) = segments.last() {
        let lower = last.to_lowercase();
        let names_pak = lower.contains(".pak")
            || ["shared_textures", "shared_sound", "initial", "intitial"]
                .iter()
                .any(|p| lower.contains(p))
            || index.is_game_pak(&format!("{lower}.pak"))
            || ROOTS
                .iter()
                .any(|(r, _)| r.trim_matches(['[', ']']) == lower.trim_matches(['[', ']']));
        if !names_pak || OPTIONAL.is_match(last) || BACKUP.is_match(last) {
            break;
        }
        segments.pop();
    }
    segments.join("/")
}

/// Joins folders that only differ in the pak they are for, unless they hold versions of one file:
/// `initial.pak x2 fuel` and `initial.pak x3 fuel` are a choice.
fn join_pak_folders(
    roots: BTreeMap<String, Vec<Row>>,
    index: &GameIndex,
) -> BTreeMap<String, Vec<Row>> {
    let mut groups: BTreeMap<String, Vec<(String, Vec<Row>)>> = BTreeMap::new();
    for (root, rows) in roots {
        groups
            .entry(strip_pak_folders(&root, index))
            .or_default()
            .push((root, rows));
    }
    let mut out: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    for (stripped, members) in groups {
        let mut seen = HashSet::new();
        // Each folder counts an entry once: two versions inside one folder are another matter.
        let is_choice = members.iter().any(|(_, rows)| {
            let entries: HashSet<String> = rows
                .iter()
                .map(|r| r.resolved.entry.to_lowercase())
                .collect();
            entries.into_iter().any(|entry| !seen.insert(entry))
        });
        for (root, rows) in members {
            let name = if is_choice { root } else { stripped.clone() };
            out.entry(name).or_default().extend(rows);
        }
    }
    out
}

fn plan_overlay(archive: &Archive, files: &[&Payload], index: &GameIndex) -> Option<InstallPlan> {
    let files: Vec<&&Payload> = files
        .iter()
        .filter(|f| {
            let name = file_name(&f.path).to_lowercase();
            !NEVER_INSTALL.contains(&name.as_str())
                && !f.path.to_lowercase().contains("[ssl_cache]/")
                && !is_document(&extension(&f.path))
        })
        .collect();
    let mut resolved: Vec<Option<Resolved>> = files.iter().map(|f| resolve(f, index)).collect();
    resolve_by_name(archive, &files, &mut resolved, index);
    resolve_like_siblings(&files, &mut resolved, index);

    let data_files = files
        .iter()
        .filter(|f| is_game_data(&extension(&f.path)))
        .count();
    let known = resolved.iter().flatten().filter(|r| r.exists).count();
    if known == 0 {
        // Entirely new files are fine when the archive spells out where they go.
        let anchored = resolved.iter().flatten().count();
        if anchored == 0 || !files.iter().any(|f| anchor(&f.path).is_some()) {
            return None;
        }
    }
    let rate = known as f32 / data_files.max(1) as f32;
    let anchored = files.iter().filter(|f| anchor(&f.path).is_some()).count() * 2 > data_files;
    if rate < 0.5 && !(anchored && rate >= 0.2) {
        return None;
    }

    let mut warnings = Vec::new();
    let mut roots: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    let mut unresolved = 0;
    for (file, resolved) in files.iter().zip(resolved) {
        match resolved {
            Some(r) => roots.entry(r.root.clone()).or_default().push(Row {
                source: file.source.to_string(),
                size: file.size,
                depth: file.path.matches('/').count(),
                resolved: r,
            }),
            None if is_game_data(&extension(&file.path)) => unresolved += 1,
            None => {}
        }
    }
    if unresolved > 0 {
        warnings.push(format!(
            "{unresolved} file(s) were left out because the game has nothing that matches them."
        ));
    }
    let mut roots = join_pak_folders(roots, index);
    drop_backups(&mut roots);
    drop_stale(&mut roots, index, &mut warnings);
    drop_duplicate_targets(&mut roots, &mut warnings);
    roots.retain(|_, rows| !rows.is_empty());
    if roots.is_empty() {
        let mut plan = unsupported(
            "This mod was made for a different version of the game and would break the installed one.",
            archive,
            0.7,
        );
        plan.warnings.extend(warnings);
        return Some(plan);
    }

    let dump = files
        .iter()
        .any(|f| file_name(&f.path).eq_ignore_ascii_case("pak.load_list"))
        || archive.files.iter().any(|f| {
            f.path
                .to_lowercase()
                .replace('\\', "/")
                .contains("[ssl_cache]/")
        });
    let total: usize = roots.values().map(Vec::len).max().unwrap_or(0);
    let strategy = if dump {
        Strategy::WholePak
    } else {
        Strategy::PakOverlay
    };
    if dump {
        warnings.insert(0, "This is an unpacked copy of a complete game file from one particular game version. It can undo newer content, so it is off until you turn it on.".into());
    } else if total > 1000 && rate < 0.99 {
        warnings.push(format!("This mod replaces {total} game files, some of which no longer exist. It is probably older than your game and may undo newer content."));
    }

    let choice_in_readme = README_OFFERS_CHOICE.is_match(archive.readme);
    let components = group_roots(roots, strategy, choice_in_readme);
    Some(InstallPlan {
        strategy,
        components,
        confidence: if dump {
            0.4
        } else {
            (0.3 + 0.7 * rate).min(0.98)
        },
        warnings,
        readme: archive.readme.to_string(),
        opt_in: dump,
    })
}

struct Row {
    source: String,
    size: u64,
    depth: usize,
    resolved: Resolved,
}

/// Places files whose folder says nothing by looking their name up in the game.
fn resolve_by_name(
    archive: &Archive,
    files: &[&&Payload],
    resolved: &mut [Option<Resolved>],
    index: &GameIndex,
) {
    let folder_of = |p: &str| {
        p.rsplit_once('/')
            .map_or(String::new(), |(f, _)| f.to_string())
    };
    let mut by_folder: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, file) in files.iter().enumerate() {
        if resolved[i].is_none()
            && is_game_data(&extension(&file.path))
            && anchor(&file.path).is_none()
        {
            by_folder.entry(folder_of(&file.path)).or_default().push(i);
        }
    }
    let title = archive.title.to_lowercase();
    for (folder, members) in by_folder {
        // The game folder that explains the most files here breaks ties between equal names.
        let mut votes: HashMap<String, usize> = HashMap::new();
        for &i in &members {
            for candidate in index.named(file_name(&files[i].path)) {
                *votes.entry(folder_of(candidate)).or_default() += 1;
            }
        }
        for &i in &members {
            let candidates = index.named(file_name(&files[i].path));
            let score = |c: &String| {
                let target = folder_of(c);
                let leaf = file_name(&target).trim_end_matches('s').to_string();
                let shared_names = folder
                    .to_lowercase()
                    .split('/')
                    .filter(|s| !s.is_empty() && target.split('/').any(|t| t == *s))
                    .count();
                let in_title = leaf.len() > 2 && title.contains(&leaf);
                (
                    votes.get(&target).copied().unwrap_or(0),
                    shared_names,
                    usize::from(in_title),
                )
            };
            let mut ranked: Vec<_> = candidates.iter().map(|c| (score(c), c)).collect();
            ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
            let clear = match ranked.as_slice() {
                [] => false,
                [_] => true,
                [first, second, ..] => first.0 > second.0,
            };
            if !clear {
                continue;
            }
            if let Some((entry, paks)) = find_path(index, ranked[0].1) {
                resolved[i] = Some(Resolved {
                    root: folder.clone(),
                    entry,
                    paks,
                    exists: true,
                });
            }
        }
    }
}

/// New files go where their neighbours went.
fn resolve_like_siblings(
    files: &[&&Payload],
    resolved: &mut [Option<Resolved>],
    index: &GameIndex,
) {
    let split = |p: &str| {
        p.rsplit_once('/')
            .map_or((String::new(), p.to_string()), |(f, n)| {
                (f.to_string(), n.to_string())
            })
    };
    /// Root in the mod, folder in the pak, and the paks.
    type Place = (String, String, Vec<String>);
    let mut votes: HashMap<String, HashMap<Place, usize>> = HashMap::new();
    for (file, found) in files.iter().zip(resolved.iter()) {
        if let Some(r) = found {
            if anchor(&file.path).is_none() {
                let key = (r.root.clone(), split(&r.entry).0, r.paks.clone());
                *votes
                    .entry(split(&file.path).0)
                    .or_default()
                    .entry(key)
                    .or_default() += 1;
            }
        }
    }
    for (i, file) in files.iter().enumerate() {
        // Only text files: a new mesh or texture does nothing unless something refers to it.
        if resolved[i].is_some() || extension(&file.path) != "xml" || anchor(&file.path).is_some() {
            continue;
        }
        let (folder, name) = split(&file.path);
        let Some(best) = votes
            .get(&folder)
            .and_then(|v| v.iter().max_by_key(|(k, n)| (**n, k.1.clone())))
        else {
            continue;
        };
        let ((root, target, paks), _) = best;
        if !target.starts_with("[media]") {
            continue;
        }
        resolved[i] = Some(Resolved {
            root: root.clone(),
            entry: index.respell(&format!("{target}/{name}")),
            paks: paks.clone(),
            exists: false,
        });
    }
}

/// Copies of the original files that authors include for uninstalling.
fn drop_backups<T>(roots: &mut BTreeMap<String, Vec<T>>) {
    let common = common_folder(&roots.keys().cloned().collect::<Vec<_>>());
    let is_backup = |root: &String| {
        root[common.len()..].split('/').any(|segment| {
            // "Original files" is a backup, "original fuel tank capacity" is a choice.
            let words = segment
                .split([' ', '_', '-'])
                .filter(|w| w.len() > 1)
                .count();
            BACKUP.is_match(segment) && (words <= 3 || segment.to_lowercase().contains("backup"))
        })
    };
    if roots.keys().any(|r| !is_backup(r)) {
        roots.retain(|r, _| !is_backup(r));
    }
}

/// Files that hold data for the whole game. An old copy removes everything added since.
fn drop_stale(
    roots: &mut BTreeMap<String, Vec<Row>>,
    index: &GameIndex,
    warnings: &mut Vec<String>,
) {
    let mut dropped = BTreeSet::new();
    for rows in roots.values_mut() {
        rows.retain(|row| {
            let entry = row.resolved.entry.to_lowercase();
            let limit = if entry.ends_with(".cache_block") {
                0.8
            } else if entry.contains("/_templates/") || entry.ends_with("customization_preset.xml")
            {
                0.6
            } else {
                return true;
            };
            let current = index.find(&entry).map_or(0, |l| l.size) as f64;
            let ratio = row.size as f64 / current.max(1.0);
            // Later versions only ever grow these files; the cache is also tied to one version.
            let stale = current > 0.0
                && (ratio < limit || (entry.ends_with(".cache_block") && ratio > 1.25));
            if stale {
                dropped.insert(file_name(&row.resolved.entry).to_string());
            }
            !stale
        });
    }
    if !dropped.is_empty() {
        let names: Vec<String> = dropped.into_iter().collect();
        warnings.push(format!(
            "Left out {}: this copy is from an older game version and would remove newer content.",
            names.join(", ")
        ));
    }
}

/// One root can hold two files for the same target, for example an alternative in a subfolder.
fn drop_duplicate_targets(roots: &mut BTreeMap<String, Vec<Row>>, warnings: &mut Vec<String>) {
    let mut skipped = 0;
    for rows in roots.values_mut() {
        let before = rows.len();
        rows.sort_by_key(|r| (r.depth, !r.resolved.exists));
        let mut seen = HashSet::new();
        rows.retain(|r| seen.insert(r.resolved.entry.to_lowercase()));
        // `…/trailers/spare version/trailer.xml` beside `…/trailers/trailer.xml`.
        let present: HashSet<String> = rows
            .iter()
            .map(|r| r.resolved.entry.to_lowercase())
            .collect();
        rows.retain(|r| {
            if r.resolved.exists {
                return true;
            }
            let entry = r.resolved.entry.to_lowercase();
            let mut parts: Vec<&str> = entry.split('/').collect();
            if parts.len() < 3 {
                return true;
            }
            parts.remove(parts.len() - 2);
            !present.contains(&parts.join("/"))
        });
        skipped += before - rows.len();
    }
    if skipped > 0 {
        warnings.push(format!(
            "{skipped} alternative file(s) inside the mod's folders were left out."
        ));
    }
}

pub fn common_folder(paths: &[String]) -> String {
    let Some(first) = paths.first() else {
        return String::new();
    };
    let mut common: Vec<&str> = first.split('/').collect();
    for path in &paths[1..] {
        let same = common
            .iter()
            .zip(path.split('/'))
            .take_while(|(a, b)| *a == b)
            .count();
        common.truncate(same);
    }
    common.join("/")
}

fn is_needed(folder: &str) -> bool {
    NEEDED.is_match(folder) && !NOT_NEEDED.is_match(folder)
}

fn overlap(a: &HashSet<String>, b: &HashSet<String>) -> usize {
    a.intersection(b).count()
}

fn group_roots(
    roots: BTreeMap<String, Vec<Row>>,
    strategy: Strategy,
    readme_offers_choice: bool,
) -> Vec<Component> {
    let names: Vec<String> = roots.keys().cloned().collect();
    let targets: Vec<HashSet<String>> = roots
        .values()
        .map(|rows| {
            rows.iter()
                .map(|r| r.resolved.entry.to_lowercase())
                .collect()
        })
        .collect();
    let mut files: Vec<Vec<PlanFile>> = roots
        .into_values()
        .map(|rows| {
            rows.into_iter()
                .map(|r| PlanFile {
                    source: r.source,
                    target: Target::Pak {
                        paks: r.resolved.paks,
                        entry: r.resolved.entry,
                    },
                })
                .collect()
        })
        .collect();
    let within = |child: &str, parent: &str| {
        child != parent && (parent.is_empty() || child.starts_with(&format!("{parent}/")))
    };

    // The base is the root that contains all others, or one that dwarfs the rest.
    let common = common_folder(&names);
    let base_at = names
        .iter()
        .position(|n| names.iter().all(|o| o == n || within(o, n)))
        .or_else(|| {
            let largest = (0..names.len()).max_by_key(|&i| targets[i].len())?;
            let dwarfs = (0..names.len()).all(|i| {
                i == largest
                    || (targets[i].len() * 3 <= targets[largest].len()
                        && overlap(&targets[i], &targets[largest]) * 2 >= targets[i].len())
            });
            (names.len() > 1 && dwarfs && !OPTIONAL.is_match(&names[largest][common.len()..]))
                .then_some(largest)
        });

    let needed: Vec<bool> = names
        .iter()
        .map(|n| is_needed(&n[common.len()..]))
        .collect();

    // Roots with nearly the same file set are versions of one thing.
    let mut group = (0..names.len()).collect::<Vec<_>>();
    for i in 0..names.len() {
        for j in i + 1..names.len() {
            if Some(i) == base_at || Some(j) == base_at || needed[i] || needed[j] {
                continue;
            }
            let larger = targets[i].len().max(targets[j].len());
            if overlap(&targets[i], &targets[j]) * 2 >= larger {
                let (from, to) = (group[j], group[i]);
                group
                    .iter_mut()
                    .filter(|g| **g == from)
                    .for_each(|g| *g = to);
            }
        }
    }

    let mut merged_into_base = Vec::new();
    let mut parts = Vec::new();
    for i in 0..names.len() {
        if Some(i) == base_at {
            continue;
        }
        let members: Vec<usize> = (0..names.len())
            .filter(|&j| group[j] == group[i] && Some(j) != base_at)
            .collect();
        let own_files = std::mem::take(&mut files[i]);
        let optional = OPTIONAL.is_match(names[i][common.len()..].trim_matches('/'));
        if members.len() > 1 {
            let member_names: Vec<String> = members.iter().map(|&m| names[m].clone()).collect();
            let replaces_base = base_at.is_some_and(|b| overlap(&targets[i], &targets[b]) > 0);
            let position = members.iter().position(|&m| m == i).unwrap_or(0);
            let on = !replaces_base && !optional && position == preferred_variant(&member_names);
            let id = format!("choice-{}", slug(&names[members[0]]));
            parts.push(component(
                &names[i],
                &names,
                ComponentKind::Variant,
                &id,
                strategy,
                on,
                own_files,
            ));
            continue;
        }
        let touches_other =
            (0..names.len()).any(|j| j != i && overlap(&targets[i], &targets[j]) > 0);
        let game_folder = names[i].split('/').any(|s| {
            s.eq_ignore_ascii_case("classes")
                || ROOTS.iter().any(|(r, _)| s.eq_ignore_ascii_case(r))
        });
        if base_at.is_some() {
            if !touches_other && !optional && (game_folder || !readme_offers_choice) {
                merged_into_base.extend(own_files);
                continue;
            }
            parts.push(component(
                &names[i],
                &names,
                ComponentKind::Addon,
                "",
                strategy,
                needed[i],
                own_files,
            ));
        } else {
            parts.push(component(
                &names[i],
                &names,
                ComponentKind::Addon,
                "",
                strategy,
                needed[i] || !optional,
                own_files,
            ));
        }
    }

    let mut out = Vec::new();
    if let Some(b) = base_at {
        let mut own = std::mem::take(&mut files[b]);
        own.extend(merged_into_base);
        out.push(base(strategy, own));
    }
    out.extend(parts);
    // A lone optional folder is the mod itself.
    if out.iter().all(|c| !c.default_on) {
        if let Some(first) = out.first_mut() {
            first.default_on = true;
        }
    }
    dedupe_ids(&mut out);
    out
}

fn dedupe_ids(components: &mut [Component]) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for c in components {
        let n = seen.entry(c.id.clone()).or_default();
        *n += 1;
        if *n > 1 {
            c.id = format!("{}-{n}", c.id);
        }
    }
}

/// Picks the alternative an author most likely means as the normal one.
fn preferred_variant(names: &[String]) -> usize {
    static GOOD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)recommend|default|standard|normal|\bmain\b|\bbase\b")
            .expect("valid pattern")
    });
    static BAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\bold\b|outdated|legacy|backup|\btest\b|option").expect("valid pattern")
    });
    let common = common_folder(names);
    let score = |name: &String| {
        let own = &name[common.len().min(name.len())..];
        // The plain version is often the name the others extend.
        let stem = names
            .iter()
            .filter(|o| *o != name && o.starts_with(name.as_str()))
            .count();
        (i32::from(GOOD.is_match(own)) * 4 - i32::from(BAD.is_match(own)) * 4) + stem.min(3) as i32
    };
    let mut best = 0;
    for i in 1..names.len() {
        if score(&names[i]) > score(&names[best]) {
            best = i;
        }
    }
    best
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "main".into()
    } else {
        out
    }
}

fn label_for(name: &str, all: &[String]) -> String {
    let common = common_folder(all);
    let own = name[common.len().min(name.len())..].trim_matches('/');
    let own = if own.is_empty() { file_name(name) } else { own };
    let text = own
        .split('/')
        .map(|s| {
            s.replace(['_', '[', ']'], " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" › ");
    if text.is_empty() {
        "Main files".into()
    } else {
        text
    }
}

fn describe_targets(files: &[PlanFile]) -> Vec<String> {
    let mut out = BTreeSet::new();
    for file in files {
        match &file.target {
            Target::Pak { paks, .. } => out.extend(paks.iter().cloned()),
            Target::WholePak { pak } => {
                out.insert(pak.clone());
            }
            Target::Modio { file } => {
                out.insert(file.clone());
            }
            Target::Game { .. } => {
                out.insert("Game folder".to_string());
            }
        }
    }
    out.into_iter().collect()
}

fn base(strategy: Strategy, files: Vec<PlanFile>) -> Component {
    Component {
        id: "base".into(),
        label: "Main files".into(),
        kind: ComponentKind::Base,
        group: String::new(),
        strategy,
        default_on: true,
        file_count: files.len(),
        targets: describe_targets(&files),
        notes: String::new(),
        files,
    }
}

fn component(
    name: &str,
    all: &[String],
    kind: ComponentKind,
    group: &str,
    strategy: Strategy,
    default_on: bool,
    files: Vec<PlanFile>,
) -> Component {
    Component {
        id: slug(name),
        label: label_for(name, all),
        kind,
        group: group.to_string(),
        strategy,
        default_on,
        file_count: files.len(),
        targets: describe_targets(&files),
        notes: String::new(),
        files,
    }
}

#[cfg(test)]
#[path = "analyse_tests.rs"]
mod tests;
