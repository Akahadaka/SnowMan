//! Unpacks downloaded mods. Everything in them is untrusted: names cannot escape the target folder,
//! links are never created and nothing is executed.

use crate::analyse::{analyse, Archive, InstallPlan, SourceFile};
use crate::error::{Context, Result};
use crate::game_index::GameIndex;
use crate::option_notes::add_notes;
use crate::pak::Pak;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 200_000;
/// Far above any real mod; stops a decompression bomb from filling the disk.
const MAX_BYTES: u64 = 40 << 30;
const MAX_NESTING: usize = 2;
/// Paks up to this size are opened to see whether they are really a patch for the game's own files.
const MAX_PATCH_PAK: u64 = 64 << 20;
/// Entries are unpacked in memory, so one that claims to be huge is not trusted.
const MAX_PATCH_ENTRY: u64 = 1 << 30;
const MAX_README: u64 = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Zip,
    Rar,
    SevenZip,
}

fn kind_of(path: &Path) -> Option<Kind> {
    let mut magic = [0; 6];
    let read = File::open(path).ok()?.read(&mut magic).ok()?;
    match &magic[..read] {
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => Some(Kind::Zip),
        [b'R', b'a', b'r', b'!', ..] => Some(Kind::Rar),
        [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c] => Some(Kind::SevenZip),
        _ => None,
    }
}

/// Turns a name from an archive into a safe relative path, or `None` if nothing usable is left.
fn safe_path(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    // Some archivers escape the separators, which would otherwise be decoded after this check.
    let name = name.replace("%5C", "/").replace("%5c", "/");
    for part in name.split(['/', '\\', '\u{f05c}']) {
        let part: String = part
            .chars()
            .map(|c| {
                if c < ' ' || r#"<>:"|?*"#.contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        // Windows drops trailing dots and spaces, which would also turn ".. " into "..".
        let part = part.trim_end_matches(['.', ' ']);
        if !part.is_empty() {
            out.push(part);
        }
    }
    (out.components().count() > 0).then_some(out)
}

/// What one mod may still unpack, shared by all archives inside it.
struct Budget {
    files: usize,
    bytes: u64,
    /// The limit was reached or the disk is full: nothing more can be unpacked.
    is_spent: bool,
}

impl Budget {
    fn new() -> Self {
        Self {
            files: MAX_FILES,
            bytes: MAX_BYTES,
            is_spent: false,
        }
    }
}

struct Writer<'a> {
    root: &'a Path,
    budget: &'a mut Budget,
}

impl Writer<'_> {
    fn write(&mut self, name: &str, source: &mut dyn Read) -> Result<()> {
        let Some(relative) = safe_path(name) else {
            return Ok(());
        };
        if self.budget.files == 0 {
            self.budget.is_spent = true;
            return Err("The archive holds too many files".into());
        }
        self.budget.files -= 1;
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).context(|| format!("Cannot create {}", parent.display()))?;
        }
        let mut out = BufWriter::new(
            File::create(&path).context(|| format!("Cannot create {}", path.display()))?,
        );
        let left = self.budget.bytes;
        let written = std::io::copy(&mut source.take(left + 1), &mut out)
            .and_then(|n| out.flush().map(|()| n))
            .map_err(|e| {
                self.budget.is_spent |= e.kind() == std::io::ErrorKind::StorageFull;
                format!("Cannot unpack {name}: {e}")
            })?;
        if written > left {
            self.budget.is_spent = true;
            return Err("The archive is too large when unpacked".into());
        }
        self.budget.bytes -= written;
        Ok(())
    }
}

fn unpack_one(source: &Path, dest: &Path, budget: &mut Budget) -> Result<()> {
    let kind = kind_of(source).ok_or("This is not a ZIP, RAR or 7z archive")?;
    fs::create_dir_all(dest).context(|| format!("Cannot create {}", dest.display()))?;
    let mut writer = Writer { root: dest, budget };
    match kind {
        Kind::Zip => {
            let file = File::open(source).context(|| "Cannot open the archive")?;
            let mut zip =
                zip::ZipArchive::new(BufReader::new(file)).context(|| "The archive is damaged")?;
            for i in 0..zip.len() {
                let mut entry = zip.by_index(i).context(|| "Cannot read the archive")?;
                if entry.is_dir() || entry.is_symlink() || entry.name().ends_with('\\') {
                    continue;
                }
                let name = entry.name().to_string();
                writer.write(&name, &mut entry)?;
            }
        }
        Kind::Rar => {
            let mut archive = unrar::Archive::new(source)
                .open_for_processing()
                .context(|| "Cannot open the RAR archive")?;
            while let Some(entry) = archive
                .read_header()
                .context(|| "The RAR archive is damaged")?
            {
                archive = if entry.entry().is_file() {
                    let name = entry.entry().filename.to_string_lossy().into_owned();
                    if entry.entry().unpacked_size > 4 << 30 {
                        return Err(format!("{name} is too large"));
                    }
                    let (data, rest) = entry.read().context(|| format!("Cannot unpack {name}"))?;
                    writer.write(&name, &mut data.as_slice())?;
                    rest
                } else {
                    entry.skip().context(|| "The RAR archive is damaged")?
                };
            }
        }
        Kind::SevenZip => {
            let mut failure = None;
            let file = File::open(source).context(|| "Cannot open the archive")?;
            let result =
                sevenz_rust2::decompress_with_extract_fn(file, dest, |entry, reader, _| {
                    if entry.is_directory() || failure.is_some() {
                        return Ok(failure.is_none());
                    }
                    if let Err(e) = writer.write(entry.name(), reader) {
                        failure = Some(e);
                        return Ok(false);
                    }
                    Ok(true)
                });
            if let Some(e) = failure {
                return Err(e);
            }
            result.context(|| "Cannot unpack the 7z archive")?;
        }
    }
    Ok(())
}

/// Unpacks an archive and any archives inside it.
pub fn unpack(source: &Path, dest: &Path) -> Result<()> {
    let mut budget = Budget::new();
    unpack_one(source, dest, &mut budget)?;
    unpack_nested(dest, 1, &mut budget)
}

fn unpack_nested(folder: &Path, depth: usize, budget: &mut Budget) -> Result<()> {
    if depth > MAX_NESTING {
        return Ok(());
    }
    for file in walk(folder)? {
        let ext = file
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "zip" | "rar" | "7z") || kind_of(&file).is_none() {
            continue;
        }
        let inner = file.with_extension("");
        if inner.exists() {
            continue;
        }
        // A damaged inner archive must not spoil the rest of the mod.
        match unpack_one(&file, &inner, budget) {
            Ok(()) => {
                fs::remove_file(&file).context(|| format!("Cannot remove {}", file.display()))?;
                unpack_nested(&inner, depth + 1, budget)?;
            }
            Err(error) if budget.is_spent => return Err(error),
            Err(_) => drop(fs::remove_dir_all(&inner)),
        }
    }
    Ok(())
}

/// Copies a mod folder, a single `.pak` or an archive from disk into the library.
pub fn import(source: &Path, dest: &Path) -> Result<()> {
    if source.is_dir() {
        for file in walk(source)? {
            let relative = file
                .strip_prefix(source)
                .context(|| "Cannot read the folder")?;
            copy_into(&file, &dest.join(relative))?;
        }
        return unpack_nested(dest, 1, &mut Budget::new());
    }
    // A pak is a zip as well, but it must stay whole.
    if has_extension(source, "pak") {
        let name = source.file_name().ok_or("The file has no name")?;
        return copy_into(source, &dest.join(name));
    }
    unpack(source, dest)
}

fn copy_into(source: &Path, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).context(|| format!("Cannot create {}", parent.display()))?;
    }
    fs::copy(source, dest).context(|| format!("Cannot copy {}", source.display()))?;
    crate::deploy::clear_read_only(dest);
    Ok(())
}

pub fn has_extension(path: &Path, wanted: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(wanted))
}

/// Every file below a folder, sorted, without following links.
pub fn walk(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut open = vec![folder.to_path_buf()];
    while let Some(dir) = open.pop() {
        let entries = fs::read_dir(&dir).context(|| format!("Cannot read {}", dir.display()))?;
        for entry in entries {
            let entry = entry.context(|| format!("Cannot read {}", dir.display()))?;
            let kind = entry.file_type().context(|| "Cannot read a file type")?;
            if kind.is_dir() {
                open.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    Ok(files)
}

pub fn folder_size(folder: &Path) -> u64 {
    walk(folder)
        .unwrap_or_default()
        .iter()
        .filter_map(|f| f.metadata().ok())
        .map(|m| m.len())
        .sum()
}

fn relative_name(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Some authors ship their edits to the game's own files as a small pak. The game does not let a mod
/// pak replace its files, so these are unpacked and treated as loose files.
fn unpack_patch_paks(folder: &Path, index: &GameIndex) -> Result<()> {
    let mut budget = Budget::new();
    for file in walk(folder)? {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let small = file.metadata().is_ok_and(|m| m.len() <= MAX_PATCH_PAK);
        if !has_extension(&file, "pak") || !small || index.is_game_pak(&name) {
            continue;
        }
        let Ok(pak) = Pak::open(&file) else { continue };
        let names: Vec<String> = pak
            .entries
            .iter()
            .map(|e| e.name.replace('\\', "/"))
            .filter(|n| !n.ends_with('/'))
            .collect();
        let rooted = names.iter().any(|n| n.starts_with('['));
        let replaces = !names.is_empty()
            && names
                .iter()
                .all(|n| index.find(&format!("[media]/{n}")).is_some());
        if !rooted && !replaces {
            continue;
        }
        let dest = file.with_extension("");
        if dest.exists() {
            continue;
        }
        let root = if rooted {
            dest.clone()
        } else {
            dest.join("[media]")
        };
        if pak.entries.iter().any(|e| e.size > MAX_PATCH_ENTRY) {
            continue;
        }
        let mut writer = Writer {
            root: &root,
            budget: &mut budget,
        };
        for entry in pak
            .entries
            .iter()
            .filter(|e| !e.name.ends_with(['\\', '/']))
        {
            writer.write(&entry.name, &mut pak.read(entry)?.as_slice())?;
        }
        fs::remove_file(&file).context(|| format!("Cannot remove {}", file.display()))?;
    }
    Ok(())
}

pub fn decode_text(bytes: &[u8]) -> String {
    let wide = |chunk: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| chunk(*c))
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => decode_cyrillic(bytes),
        },
    }
}

/// Older Russian readmes use code page 1251. Its letters are one contiguous block.
fn decode_cyrillic(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0..=0x7f => b as char,
            0xc0..=0xff => char::from_u32(0x410 + u32::from(b) - 0xc0).unwrap_or(' '),
            0xa8 => 'Ё',
            0xb8 => 'ё',
            _ => ' ',
        })
        .collect()
}

fn list_texts(files: &[SourceFile]) -> Vec<String> {
    files
        .iter()
        .filter(|f| {
            let lower = f.path.to_lowercase();
            (lower.ends_with(".txt") || lower.ends_with(".md")) && f.size <= MAX_README
        })
        .map(|f| f.path.clone())
        .collect()
}

fn read_text(folder: &Path, path: &str) -> String {
    fs::read(folder.join(path)).map_or(String::new(), |bytes| decode_text(&bytes).trim().into())
}

fn read_readme(folder: &Path, texts: &[String]) -> String {
    let mut texts: Vec<&String> = texts.iter().collect();
    texts.sort_by_key(|path| {
        let lower = path.to_lowercase();
        let named = ["read", "instal", "instr", "how", "прочти", "установ"]
            .iter()
            .any(|w| lower.contains(w));
        (!named, lower.matches('/').count(), lower)
    });
    texts
        .iter()
        .take(3)
        .map(|path| read_text(folder, path))
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n———\n\n")
}

/// Works out how to install the mod unpacked at `folder`.
pub fn plan(folder: &Path, title: &str, index: &GameIndex) -> Result<InstallPlan> {
    unpack_patch_paks(folder, index)?;
    let files: Vec<SourceFile> = walk(folder)?
        .iter()
        .map(|f| SourceFile {
            path: relative_name(folder, f),
            size: f.metadata().map_or(0, |m| m.len()),
        })
        .collect();
    let mut texts = list_texts(&files);
    let readme = read_readme(folder, &texts);
    let mut plan = analyse(
        &Archive {
            title,
            files: &files,
            readme: &readme,
            list_pak: &|path| {
                let pak = Pak::open(&folder.join(path)).ok()?;
                Some(pak.entries.into_iter().map(|e| e.name).collect())
            },
        },
        index,
    );
    let used = add_notes(&mut plan, &texts, |path| read_text(folder, path));
    texts.retain(|t| !used.contains(t));
    if !used.is_empty() {
        plan.readme = read_readme(folder, &texts);
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyse::{Strategy, Target};
    use crate::pak::tests::write_pak;

    fn zip_with(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    fn names(folder: &Path) -> Vec<String> {
        walk(folder)
            .unwrap()
            .iter()
            .map(|f| relative_name(folder, f))
            .collect()
    }

    #[test]
    fn names_cannot_leave_the_target_folder() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("evil.zip");
        zip_with(
            &zip,
            &[
                ("../../up.txt", b"1"),
                ("..\\win.txt", b"2"),
                ("C:\\abs.txt", b"3"),
                (".. /space.txt", b"4"),
                ("..%5C..%5cescaped.txt", b"6"),
                ("ok/a.txt", b"5"),
            ],
        );
        let dest = dir.path().join("out/deep");
        unpack(&zip, &dest).unwrap();
        assert_eq!(names(&dest).len(), 6);
        assert!(names(&dest).contains(&"escaped.txt".to_string()));
        assert_eq!(names(dir.path()).len(), 7, "nothing outside the folder");
    }

    #[test]
    fn unpacks_archives_inside_archives() {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("inner.zip");
        zip_with(&inner, &[("[media]/a.xml", b"<A/>")]);
        let outer = dir.path().join("outer.zip");
        zip_with(
            &outer,
            &[
                ("Option A.zip", &fs::read(&inner).unwrap()),
                ("broken.zip", b"PK\x03\x04nonsense"),
            ],
        );
        let dest = dir.path().join("out");
        unpack(&outer, &dest).unwrap();
        assert_eq!(names(&dest), ["Option A/[media]/a.xml", "broken.zip"]);
    }

    #[test]
    fn inner_archives_share_one_limit() {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("inner.zip");
        zip_with(&inner, &[("a.xml", &[0; 600])]);
        let inner = fs::read(&inner).unwrap();
        let outer = dir.path().join("outer.zip");
        zip_with(&outer, &[("1.zip", &inner), ("2.zip", &inner)]);
        let dest = dir.path().join("out");
        let mut budget = Budget::new();
        unpack_one(&outer, &dest, &mut budget).unwrap();
        budget.bytes = 1000;
        assert!(unpack_nested(&dest, 1, &mut budget).is_err());
    }

    #[test]
    fn unpacks_rar_and_7z() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        for (archive, file) in [
            ("one-file.rar", "VERSION"),
            ("one-truck.7z", "T/[media]/classes/trucks/x.xml"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            unpack(&fixtures.join(archive), dir.path()).unwrap();
            assert_eq!(names(dir.path()), [file]);
            assert!(fs::metadata(dir.path().join(file)).unwrap().len() > 0);
        }
    }

    #[test]
    fn rejects_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("page.zip");
        fs::write(&file, "<html>").unwrap();
        assert!(unpack(&file, &dir.path().join("out")).is_err());
    }

    #[test]
    fn a_small_pak_of_edited_game_files_becomes_loose_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut index = GameIndex::default();
        index.add_pak(
            "initial.pak",
            [("[media]\\classes\\trucks\\a.xml", 5)].into_iter(),
        );
        let folder = dir.path().join("mod");
        fs::create_dir(&folder).unwrap();
        write_pak(
            &folder.join("tweak.pak"),
            &[("classes\\trucks\\a.xml", b"<A/>")],
        );
        write_pak(
            &folder.join("new truck.pak"),
            &[("classes\\trucks\\new.xml", b"<A/>")],
        );
        plan(&folder, "", &index).unwrap();
        assert_eq!(
            names(&folder),
            ["new truck.pak", "tweak/[media]/classes/trucks/a.xml"]
        );

        fs::remove_file(folder.join("new truck.pak")).unwrap();
        let plan = plan(&folder, "", &index).unwrap();
        assert_eq!(plan.strategy, Strategy::PakOverlay);
        assert!(
            matches!(&plan.components[0].files[0].target, Target::Pak { entry, .. } if entry.ends_with("a.xml"))
        );
    }

    #[test]
    fn reads_readmes_in_any_encoding() {
        assert_eq!(decode_text(b"\xff\xfeh\0i\0"), "hi");
        assert_eq!(decode_text(b"\xcf\xf0\xe8\xe2\xe5\xf2"), "Привет");
    }
}
