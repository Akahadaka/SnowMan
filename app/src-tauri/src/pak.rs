//! Reads and patches the game's `.pak` files (zip archives with backslash paths, some over 20 GB).
//!
//! Patching never touches an original byte: new entries and a new central directory are appended after
//! the original end of the file. Restoring is therefore a truncate back to the original length, which is
//! instant and leaves the file byte-identical, whatever its size.

use crate::error::{Context, Result};
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;
const EOCD64_SIG: u32 = 0x0606_4b50;
const EOCD64_LOCATOR_SIG: u32 = 0x0706_4b50;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
/// 2024-01-01 12:00. The game's own entries all carry a date in 1980. Entries changed with an archive
/// tool, which is how players install mods by hand, carry a recent one, so ours do too: the game must be
/// able to see that its cached copy of the file is out of date.
const DOS_TIME: u16 = 12 << 11;
const DOS_DATE: u16 = (44 << 9) | (1 << 5) | 1;
/// How much of the original tail is hashed to recognise our own patch later.
const TAIL_SAMPLE: u64 = 1024 * 1024;

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
}

/// Case-insensitive, forward-slash form used for every comparison.
pub fn normalise(name: &str) -> String {
    name.replace('\\', "/").to_lowercase()
}

#[derive(Clone, Debug)]
pub struct PakEntry {
    /// The name exactly as stored, normally with backslashes.
    pub name: String,
    pub method: u16,
    pub crc: u32,
    pub compressed_size: u64,
    pub size: u64,
    offset: u64,
    /// The raw central directory record, reused verbatim when a pak is patched.
    record: std::ops::Range<usize>,
}

pub struct Pak {
    path: PathBuf,
    len: u64,
    directory: Vec<u8>,
    pub entries: Vec<PakEntry>,
}

impl Pak {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).context(|| format!("Cannot open {}", path.display()))?;
        Self::read_from(file, path)
    }

    /// Reads the directory of a pak that is open already.
    pub fn read_from(mut file: File, path: &Path) -> Result<Self> {
        let len = file.metadata().context(|| "Cannot read pak size")?.len();
        let (offset, size, count) = find_directory(&mut file, len)
            .context(|| format!("{} is not a valid pak file", path.display()))?;

        let mut directory = vec![0; usize::try_from(size).map_err(|_| "Pak directory too large")?];
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(&mut directory))
            .context(|| format!("Cannot read the directory of {}", path.display()))?;

        let mut entries = Vec::with_capacity(count.min(1 << 20) as usize);
        let mut at = 0;
        while at + 46 <= directory.len() && u32_at(&directory, at) == CENTRAL_SIG {
            let name_len = u16_at(&directory, at + 28) as usize;
            let extra_len = u16_at(&directory, at + 30) as usize;
            let comment_len = u16_at(&directory, at + 32) as usize;
            let end = at + 46 + name_len + extra_len + comment_len;
            if end > directory.len() {
                return Err(format!("{} has a damaged directory", path.display()));
            }
            let mut entry = PakEntry {
                name: String::from_utf8_lossy(&directory[at + 46..at + 46 + name_len]).into_owned(),
                method: u16_at(&directory, at + 10),
                crc: u32_at(&directory, at + 16),
                compressed_size: u32_at(&directory, at + 20).into(),
                size: u32_at(&directory, at + 24).into(),
                offset: u32_at(&directory, at + 42).into(),
                record: at..end,
            };
            let extra = &directory[at + 46 + name_len..at + 46 + name_len + extra_len];
            apply_zip64_extra(&mut entry, extra);
            entries.push(entry);
            at = end;
        }
        if entries.len() as u64 != count {
            return Err(format!(
                "{} lists {count} files but {} were readable",
                path.display(),
                entries.len()
            ));
        }
        Ok(Self {
            path: path.to_path_buf(),
            len,
            directory,
            entries,
        })
    }

    pub fn read(&self, entry: &PakEntry) -> Result<Vec<u8>> {
        let mut file =
            File::open(&self.path).context(|| format!("Cannot open {}", self.path.display()))?;
        let mut header = [0; 30];
        file.seek(SeekFrom::Start(entry.offset))
            .and_then(|_| file.read_exact(&mut header))
            .context(|| format!("Cannot read {}", entry.name))?;
        if u32_at(&header, 0) != LOCAL_SIG {
            return Err(format!("{} is damaged inside the pak", entry.name));
        }
        let skip = i64::from(u16_at(&header, 26)) + i64::from(u16_at(&header, 28));
        file.seek(SeekFrom::Current(skip))
            .context(|| format!("Cannot read {}", entry.name))?;
        let mut body = file.take(entry.compressed_size);
        // One byte more than promised is enough to see that an entry lies about its size.
        let limit = entry.size.saturating_add(1);
        let mut out = Vec::with_capacity(entry.size.min(1 << 28) as usize);
        match entry.method {
            STORED => body.by_ref().take(limit).read_to_end(&mut out),
            DEFLATED => DeflateDecoder::new(body).take(limit).read_to_end(&mut out),
            other => return Err(format!("{} uses unknown compression {other}", entry.name)),
        }
        .context(|| format!("Cannot unpack {}", entry.name))?;
        if out.len() as u64 != entry.size {
            return Err(format!("{} has the wrong size inside the pak", entry.name));
        }
        Ok(out)
    }

    /// Maps the normalised name of every entry to its position.
    pub fn lookup(&self) -> HashMap<String, usize> {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, entry)| (normalise(&entry.name), i))
            .collect()
    }
}

/// Returns (directory offset, directory size, entry count).
fn find_directory(file: &mut File, len: u64) -> Result<(u64, u64, u64)> {
    // The game pads paks to 4 KB after the end record, so search back past the padding.
    let window = len.min(22 + 65_535 + 4096);
    let start = len - window;
    let mut tail = vec![0; window as usize];
    file.seek(SeekFrom::Start(start))
        .and_then(|_| file.read_exact(&mut tail))
        .context(|| "Cannot read the end of the file")?;
    let at = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| u32_at(&tail, i) == EOCD_SIG)
        .ok_or("No end-of-archive record found")?;

    let mut count = u64::from(u16_at(&tail, at + 10));
    let mut size = u64::from(u32_at(&tail, at + 12));
    let mut offset = u64::from(u32_at(&tail, at + 16));
    let overflowed = count == 0xffff || size == 0xffff_ffff || offset == 0xffff_ffff;
    if overflowed && at >= 20 && u32_at(&tail, at - 20) == EOCD64_LOCATOR_SIG {
        let mut record = [0; 56];
        file.seek(SeekFrom::Start(u64_at(&tail, at - 12)))
            .and_then(|_| file.read_exact(&mut record))
            .context(|| "Cannot read the zip64 record")?;
        if u32_at(&record, 0) != EOCD64_SIG {
            return Err("Damaged zip64 record".into());
        }
        count = u64_at(&record, 32);
        size = u64_at(&record, 40);
        offset = u64_at(&record, 48);
    }
    if offset.checked_add(size).is_none_or(|end| end > len) {
        return Err("The archive directory lies outside the file".into());
    }
    Ok((offset, size, count))
}

fn apply_zip64_extra(entry: &mut PakEntry, mut extra: &[u8]) {
    while extra.len() >= 4 {
        let id = u16_at(extra, 0);
        let len = u16_at(extra, 2) as usize;
        if extra.len() < 4 + len {
            return;
        }
        if id == 1 {
            let mut fields = extra[4..4 + len]
                .as_chunks::<8>()
                .0
                .iter()
                .map(|c| u64::from_le_bytes(*c));
            // Only the fields that overflowed are present, always in this order.
            for field in [
                &mut entry.size,
                &mut entry.compressed_size,
                &mut entry.offset,
            ] {
                if *field == 0xffff_ffff {
                    if let Some(value) = fields.next() {
                        *field = value;
                    }
                }
            }
        }
        extra = &extra[4 + len..];
    }
}

/// What is needed to undo a patch.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PakSnapshot {
    pub path: PathBuf,
    pub original_len: u64,
    tail_hash: String,
    modified_ms: u64,
}

impl PakSnapshot {
    pub fn take(path: &Path) -> Result<Self> {
        let mut file = File::open(path).context(|| format!("Cannot open {}", path.display()))?;
        let meta = file.metadata().context(|| "Cannot read pak details")?;
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64);
        Ok(Self {
            path: path.to_path_buf(),
            original_len: meta.len(),
            tail_hash: hash_tail(&mut file, meta.len())?,
            modified_ms,
        })
    }

    /// Undoes a patch. Returns false when the file is no longer the one that was patched, for example
    /// because Steam updated or repaired it; it is then left alone.
    pub fn restore(&self) -> Result<bool> {
        // Reading first: an unchanged pak must not fail because it cannot be written to.
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(format!("Cannot open {}: {e}", self.path.display())),
        };
        let meta = file.metadata().context(|| "Cannot read pak details")?;
        if meta.len() < self.original_len
            || hash_tail(&mut file, self.original_len)? != self.tail_hash
        {
            return Ok(false);
        }
        drop(file);
        let modified = UNIX_EPOCH + Duration::from_millis(self.modified_ms);
        if meta.len() == self.original_len {
            // Cosmetic: keeps the original modified date.
            let _ = OpenOptions::new()
                .write(true)
                .open(&self.path)
                .and_then(|f| f.set_modified(modified));
            return Ok(true);
        }
        let file = OpenOptions::new()
            .write(true)
            .open(&self.path)
            .context(|| format!("Cannot open {}", self.path.display()))?;
        file.set_len(self.original_len)
            .and_then(|()| file.sync_all())
            .context(|| format!("Cannot restore {}", self.path.display()))?;
        let _ = file.set_modified(modified);
        Ok(true)
    }
}

fn hash_tail(file: &mut File, end: u64) -> Result<String> {
    let start = end.saturating_sub(TAIL_SAMPLE);
    let mut sample = vec![0; (end - start) as usize];
    file.seek(SeekFrom::Start(start))
        .and_then(|_| file.read_exact(&mut sample))
        .context(|| "Cannot read the end of the pak")?;
    Ok(format!("{:x}", Sha256::digest(&sample)))
}

pub enum Content {
    Bytes(Vec<u8>),
    File(PathBuf),
}

pub struct Replacement {
    /// Forward slashes or backslashes; matched to an existing entry without regard to case.
    pub name: String,
    pub content: Content,
}

/// Replaces or adds entries. Take a [`PakSnapshot`] first: it is the only way back.
pub fn patch(path: &Path, replacements: &[Replacement]) -> Result<()> {
    let pak = Pak::open(path)?;
    let lookup = pak.lookup();
    let backslashes = pak.entries.iter().any(|e| e.name.contains('\\'))
        || !pak.entries.iter().any(|e| e.name.contains('/'));

    let mut file = OpenOptions::new()
        .write(true)
        .open(path)
        .context(|| format!("Cannot write to {}. Is the game running?", path.display()))?;
    file.seek(SeekFrom::Start(pak.len))
        .context(|| "Cannot reach the end of the pak")?;
    let mut out = std::io::BufWriter::with_capacity(1 << 20, file);
    let mut at = pak.len;

    let mut replaced: HashMap<usize, Vec<u8>> = HashMap::new();
    let mut added: Vec<Vec<u8>> = Vec::new();
    for item in replacements {
        let existing = lookup.get(&normalise(&item.name)).copied();
        let name = match existing {
            Some(i) => pak.entries[i].name.clone(),
            None if backslashes => item.name.replace('/', "\\"),
            None => item.name.replace('\\', "/"),
        };
        let owned;
        let data: &[u8] = match &item.content {
            Content::Bytes(bytes) => bytes,
            Content::File(source) => {
                owned = std::fs::read(source)
                    .context(|| format!("Cannot read mod file {}", source.display()))?;
                &owned
            }
        };
        let method = existing.map_or_else(
            || usual_method(&pak.entries, &name),
            |i| pak.entries[i].method,
        );
        let (method, body) = compress(method, data)?;
        let size = u32::try_from(data.len()).map_err(|_| format!("{name} is over 4 GB"))?;
        let compressed = u32::try_from(body.len()).map_err(|_| format!("{name} is over 4 GB"))?;
        let meta = EntryMeta {
            name: name.as_bytes(),
            method,
            crc: crc32fast::hash(data),
            compressed,
            size,
            offset: at,
        };
        let header = meta.local_header()?;
        out.write_all(&header)
            .and_then(|()| out.write_all(&body))
            .context(|| format!("Cannot write {name} (is the disk full?)"))?;
        at += (header.len() + body.len()) as u64;
        match existing {
            Some(i) => {
                replaced.insert(i, meta.central_record()?);
            }
            None => added.push(meta.central_record()?),
        }
    }

    let directory_offset = at;
    let mut directory = Vec::with_capacity(pak.directory.len() + 4096);
    for (i, entry) in pak.entries.iter().enumerate() {
        match replaced.get(&i) {
            Some(record) => directory.extend_from_slice(record),
            None => directory.extend_from_slice(&pak.directory[entry.record.clone()]),
        }
    }
    for record in &added {
        directory.extend_from_slice(record);
    }
    let count = (pak.entries.len() + added.len()) as u64;
    out.write_all(&directory)
        .and_then(|()| {
            out.write_all(&end_records(
                count,
                directory.len() as u64,
                directory_offset,
            ))
        })
        .and_then(|()| out.flush())
        .context(|| format!("Cannot finish writing {}", path.display()))?;
    out.get_ref()
        .sync_all()
        .context(|| format!("Cannot save {}", path.display()))
}

struct EntryMeta<'a> {
    name: &'a [u8],
    method: u16,
    crc: u32,
    compressed: u32,
    size: u32,
    offset: u64,
}

impl EntryMeta<'_> {
    fn name_len(&self) -> Result<u16> {
        u16::try_from(self.name.len()).map_err(|_| "File name too long".into())
    }

    /// Bit 11 marks a UTF-8 name; plain ASCII names keep the zero flags the game uses.
    fn flags(&self) -> u16 {
        if self.name.is_ascii() {
            0
        } else {
            1 << 11
        }
    }

    fn local_header(&self) -> Result<Vec<u8>> {
        let mut h = Vec::with_capacity(30 + self.name.len());
        h.extend(LOCAL_SIG.to_le_bytes());
        for v in [20, self.flags(), self.method, DOS_TIME, DOS_DATE] {
            h.extend(v.to_le_bytes());
        }
        for v in [self.crc, self.compressed, self.size] {
            h.extend(v.to_le_bytes());
        }
        h.extend(self.name_len()?.to_le_bytes());
        h.extend(0u16.to_le_bytes());
        h.extend(self.name);
        Ok(h)
    }

    fn central_record(&self) -> Result<Vec<u8>> {
        let wide = self.offset >= 0xffff_ffff;
        let mut r = Vec::with_capacity(46 + self.name.len() + 12);
        r.extend(CENTRAL_SIG.to_le_bytes());
        let needed: u16 = if wide { 45 } else { 20 };
        for v in [
            needed,
            needed,
            self.flags(),
            self.method,
            DOS_TIME,
            DOS_DATE,
        ] {
            r.extend(v.to_le_bytes());
        }
        for v in [self.crc, self.compressed, self.size] {
            r.extend(v.to_le_bytes());
        }
        r.extend(self.name_len()?.to_le_bytes());
        r.extend((if wide { 12u16 } else { 0 }).to_le_bytes());
        // Comment length, disk number, internal attributes, then external attributes.
        r.extend([0; 10]);
        let offset = if wide {
            0xffff_ffff
        } else {
            self.offset as u32
        };
        r.extend(offset.to_le_bytes());
        r.extend(self.name);
        if wide {
            r.extend(1u16.to_le_bytes());
            r.extend(8u16.to_le_bytes());
            r.extend(self.offset.to_le_bytes());
        }
        Ok(r)
    }
}

fn end_records(count: u64, size: u64, offset: u64) -> Vec<u8> {
    let mut out = Vec::new();
    if count >= 0xffff || size >= 0xffff_ffff || offset >= 0xffff_ffff {
        out.extend(EOCD64_SIG.to_le_bytes());
        out.extend(44u64.to_le_bytes());
        out.extend([45, 0, 45, 0]);
        out.extend([0; 8]);
        for v in [count, count, size, offset] {
            out.extend(v.to_le_bytes());
        }
        out.extend(EOCD64_LOCATOR_SIG.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend((offset + size).to_le_bytes());
        out.extend(1u32.to_le_bytes());
    }
    out.extend(EOCD_SIG.to_le_bytes());
    out.extend([0; 4]);
    let short = count.min(0xffff) as u16;
    out.extend(short.to_le_bytes());
    out.extend(short.to_le_bytes());
    out.extend((size.min(0xffff_ffff) as u32).to_le_bytes());
    out.extend((offset.min(0xffff_ffff) as u32).to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

fn extension(name: &str) -> &str {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    file.rsplit_once('.').map_or("", |(_, ext)| ext)
}

/// New files are compressed the way the pak stores most files of the same type.
fn usual_method(entries: &[PakEntry], name: &str) -> u16 {
    let ext = extension(name);
    let (mut stored, mut deflated) = (0, 0);
    for entry in entries {
        if extension(&entry.name).eq_ignore_ascii_case(ext) {
            // Empty files are always stored, so they say nothing.
            match entry.method {
                STORED if entry.size > 0 => stored += 1,
                DEFLATED => deflated += 1,
                _ => {}
            }
        }
    }
    if stored > deflated {
        STORED
    } else {
        DEFLATED
    }
}

fn compress(method: u16, data: &[u8]) -> Result<(u16, Vec<u8>)> {
    if method == STORED || data.is_empty() {
        return Ok((STORED, data.to_vec()));
    }
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    let body = encoder
        .write_all(data)
        .and_then(|()| encoder.finish())
        .context(|| "Cannot compress a mod file")?;
    if body.len() >= data.len() {
        return Ok((STORED, data.to_vec()));
    }
    Ok((DEFLATED, body))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Writes a pak the way the game does: backslash names and zero padding to 4 KB.
    pub fn write_pak(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in files {
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zip.start_file(*name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        let file = zip.finish().unwrap();
        let len = file.metadata().unwrap().len();
        file.set_len(len.div_ceil(4096) * 4096).unwrap();
    }

    fn read_all(path: &Path) -> HashMap<String, Vec<u8>> {
        let pak = Pak::open(path).unwrap();
        pak.entries
            .iter()
            .map(|e| (e.name.clone(), pak.read(e).unwrap()))
            .collect()
    }

    fn bytes(name: &str, data: &[u8]) -> Replacement {
        Replacement {
            name: name.into(),
            content: Content::Bytes(data.to_vec()),
        }
    }

    #[test]
    fn patches_and_restores_byte_for_byte() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("initial.pak");
        write_pak(
            &path,
            &[
                ("[media]\\classes\\a.xml", b"<A old/>"),
                ("[media]\\b.xml", b"<B/>"),
            ],
        );
        let before = std::fs::read(&path).unwrap();
        let snapshot = PakSnapshot::take(&path).unwrap();

        patch(
            &path,
            &[
                bytes("[Media]/Classes/A.xml", b"<A new/>"),
                bytes("[media]/c.xml", b"<C/>"),
            ],
        )
        .unwrap();

        let files = read_all(&path);
        assert_eq!(files.len(), 3);
        assert_eq!(files["[media]\\classes\\a.xml"], b"<A new/>");
        assert_eq!(files["[media]\\b.xml"], b"<B/>");
        assert_eq!(files["[media]\\c.xml"], b"<C/>");
        // An independent zip reader agrees.
        let mut other = zip::ZipArchive::new(File::open(&path).unwrap()).unwrap();
        assert_eq!(other.len(), 3);
        for i in 0..3 {
            std::io::copy(&mut other.by_index(i).unwrap(), &mut std::io::sink()).unwrap();
        }

        assert!(snapshot.restore().unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(snapshot.restore().unwrap(), "restoring twice is harmless");
    }

    #[test]
    fn restores_a_patch_that_was_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("initial.pak");
        write_pak(&path, &[("a.xml", b"<A/>")]);
        let before = std::fs::read(&path).unwrap();
        let snapshot = PakSnapshot::take(&path).unwrap();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"half-written junk").unwrap();
        drop(file);
        assert!(snapshot.restore().unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn leaves_a_pak_alone_after_a_game_update() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("initial.pak");
        write_pak(&path, &[("a.xml", b"<A/>")]);
        let snapshot = PakSnapshot::take(&path).unwrap();
        write_pak(&path, &[("a.xml", b"<A version=2/>"), ("b.xml", b"<B/>")]);
        let updated = std::fs::read(&path).unwrap();
        assert!(!snapshot.restore().unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), updated);
    }

    #[test]
    fn an_entry_cannot_unpack_to_more_than_it_promises() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bomb.pak");
        write_pak(&path, &[("a.xml", &[0; 100_000])]);
        let mut pak = Pak::open(&path).unwrap();
        pak.entries[0].size = 10;
        assert!(pak
            .read(&pak.entries[0])
            .unwrap_err()
            .contains("wrong size"));
    }

    #[test]
    fn writes_zip64_records_when_offsets_overflow() {
        let far = 5_000_000_000;
        let meta = EntryMeta {
            name: b"x",
            method: STORED,
            crc: 0,
            compressed: 1,
            size: 1,
            offset: far,
        };
        let record = meta.central_record().unwrap();
        assert_eq!(u32_at(&record, 42), 0xffff_ffff);
        assert_eq!(u64_at(&record, record.len() - 8), far);
        let end = end_records(1, 60, far);
        assert_eq!(u32_at(&end, 0), EOCD64_SIG);
        assert_eq!(u64_at(&end, 48), far);
    }

    #[test]
    fn rejects_files_that_are_not_paks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.pak");
        std::fs::write(&path, vec![1; 5000]).unwrap();
        assert!(Pak::open(&path).is_err());
    }
}
