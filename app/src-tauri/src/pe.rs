//! Reads which functions a 64-bit Windows program offers and needs. Nothing is loaded or run.
//!
//! The files come from strangers, so every offset is checked and every list has an end.

use std::collections::{BTreeMap, BTreeSet};

const X64: u16 = 0x8664;
const PE32_PLUS: u16 = 0x20b;
const EXPORTS: usize = 0;
const IMPORTS: usize = 1;
/// More than any real library has.
const MAX_ITEMS: usize = 20_000;
const MAX_NAME: usize = 1024;
/// Of all libraries together. The game needs a few thousand.
const MAX_NEEDS: usize = 100_000;

/// The functions that are needed from each library.
pub type Needs = BTreeMap<String, Option<BTreeSet<String>>>;

struct Section {
    address: usize,
    size: usize,
    offset: usize,
}

struct Image<'a> {
    bytes: &'a [u8],
    sections: Vec<Section>,
    /// Address of the data directories within the file, and how many there are.
    directories: (usize, usize),
}

impl<'a> Image<'a> {
    fn parse(bytes: &'a [u8]) -> Option<Self> {
        let mut image = Self {
            bytes,
            sections: Vec::new(),
            directories: (0, 0),
        };
        let header = image.u32(0x3c)?;
        if bytes.get(..2)? != b"MZ" || bytes.get(header..header.checked_add(4)?)? != b"PE\0\0" {
            return None;
        }
        let optional = header.checked_add(24)?;
        if image.u16(header + 4)? != X64 || image.u16(optional)? != PE32_PLUS {
            return None;
        }
        image.directories = (optional + 112, image.u32(optional + 108)?.min(16));
        let table = optional + usize::from(image.u16(header + 20)?);
        for at in 0..usize::from(image.u16(header + 6)?) {
            let entry = table + at * 40;
            image.sections.push(Section {
                address: image.u32(entry + 12)?,
                size: image.u32(entry + 16)?,
                offset: image.u32(entry + 20)?,
            });
        }
        Some(image)
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let bytes = self.bytes.get(at..at.checked_add(2)?)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    }

    fn u32(&self, at: usize) -> Option<usize> {
        let bytes = self.bytes.get(at..at.checked_add(4)?)?;
        usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
    }

    fn u64(&self, at: usize) -> Option<u64> {
        let bytes = self.bytes.get(at..at.checked_add(8)?)?;
        Some(u64::from_le_bytes(bytes.try_into().ok()?))
    }

    /// Where something is in the file that goes to `address` in memory.
    fn offset(&self, address: usize) -> Option<usize> {
        let section = self
            .sections
            .iter()
            .find(|s| address >= s.address && address - s.address < s.size)?;
        section.offset.checked_add(address - section.address)
    }

    fn text(&self, address: usize) -> Option<String> {
        let rest = self.bytes.get(self.offset(address)?..)?;
        let end = rest.iter().take(MAX_NAME).position(|b| *b == 0)?;
        String::from_utf8(rest[..end].to_vec()).ok()
    }

    /// The position of a table in the file. `None` if there is no such table.
    fn directory(&self, number: usize) -> Option<usize> {
        let (start, count) = self.directories;
        let address = self.u32(start + number * 8).filter(|_| number < count)?;
        self.offset(address).filter(|_| address > 0)
    }
}

/// The names of the functions that a library offers. Empty if it cannot be read.
pub fn exports(bytes: &[u8]) -> BTreeSet<String> {
    let read = || -> Option<BTreeSet<String>> {
        let image = Image::parse(bytes)?;
        let table = image.directory(EXPORTS)?;
        let count = image.u32(table + 24)?.min(MAX_ITEMS);
        let names = image.offset(image.u32(table + 32)?)?;
        (0..count)
            .map(|at| image.text(image.u32(names + at * 4)?))
            .collect()
    };
    read().unwrap_or_default()
}

/// What a program needs from each library, by lower-case name of the library. `None` in place of the
/// functions means that some are only known by number. `None` if a 64-bit program is damaged; a file of
/// another kind needs nothing.
pub fn imports(bytes: &[u8]) -> Option<Needs> {
    let Some(image) = Image::parse(bytes) else {
        return Some(Needs::new());
    };
    let (start, count) = image.directories;
    if count <= IMPORTS || image.u32(start + IMPORTS * 8)? == 0 {
        return Some(Needs::new());
    }
    let table = image.directory(IMPORTS)?;
    {
        let mut libraries = BTreeMap::new();
        let mut budget = MAX_NEEDS;
        for at in 0..MAX_ITEMS {
            let entry = table + at * 20;
            let name = image.u32(entry + 12)?;
            if name == 0 {
                break;
            }
            let list = Some(image.u32(entry)?)
                .filter(|a| *a > 0)
                .or_else(|| image.u32(entry + 16))?;
            let functions = read_functions(&image, image.offset(list)?, &mut budget);
            if budget == 0 {
                return None;
            }
            let library = libraries
                .entry(image.text(name)?.to_lowercase())
                .or_insert_with(|| Some(BTreeSet::new()));
            match (library.as_mut(), functions) {
                (Some(known), Some(more)) => known.extend(more),
                _ => *library = None,
            }
        }
        Some(libraries)
    }
}

fn read_functions(image: &Image, list: usize, budget: &mut usize) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for at in 0..MAX_ITEMS {
        let item = image.u64(list + at * 8)?;
        if item == 0 {
            return Some(names);
        }
        *budget = budget.checked_sub(1)?;
        // The top bit marks a number. Otherwise it is the address of a hint and a name.
        let address = usize::try_from(item).ok().filter(|_| item >> 63 == 0)?;
        names.insert(image.text(address.checked_add(2)?)?);
    }
    None
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const BASE: usize = 0x1000;

    /// A library with nothing in it but its two tables, and `extra` at the end.
    pub fn write_library(exports: &[&str], imports: &[(&str, &[&str])], extra: &[u8]) -> Vec<u8> {
        fn put(data: &mut Vec<u8>, bytes: &[u8]) -> u32 {
            let at = data.len();
            data.extend(bytes);
            u32::try_from(BASE + at).unwrap()
        }
        fn name(data: &mut Vec<u8>, text: &str) -> u32 {
            put(data, &[text.as_bytes(), b"\0"].concat())
        }
        let mut data = vec![0; 8];
        let names: Vec<u8> = exports
            .iter()
            .flat_map(|e| name(&mut data, e).to_le_bytes())
            .collect();
        let names = put(&mut data, &names);
        let mut table = [0u8; 40];
        table[24..28].copy_from_slice(&u32::try_from(exports.len()).unwrap().to_le_bytes());
        table[32..36].copy_from_slice(&names.to_le_bytes());
        let export_table = put(&mut data, &table);

        let mut entries = Vec::new();
        for (library, functions) in imports {
            let mut list = Vec::new();
            for function in *functions {
                let item = match function.strip_prefix('#') {
                    Some(number) => (1 << 63) | number.parse::<u64>().unwrap(),
                    None => {
                        let hint = put(&mut data, &[0, 0]);
                        name(&mut data, function);
                        u64::from(hint)
                    }
                };
                list.extend(item.to_le_bytes());
            }
            list.extend([0; 8]);
            let list = put(&mut data, &list);
            let library = name(&mut data, library);
            for value in [list, 0, 0, library, list] {
                entries.extend(value.to_le_bytes());
            }
        }
        entries.extend([0; 20]);
        let import_table = put(&mut data, &entries);
        data.extend(extra);

        let mut file = vec![0u8; 0x200];
        let mut set = |at: usize, bytes: &[u8]| file[at..at + bytes.len()].copy_from_slice(bytes);
        let size = u32::try_from(data.len()).unwrap().to_le_bytes();
        set(0, b"MZ");
        set(0x3c, &0x40u32.to_le_bytes());
        set(0x40, b"PE\0\0");
        set(0x44, &X64.to_le_bytes());
        set(0x46, &1u16.to_le_bytes());
        set(0x54, &240u16.to_le_bytes());
        set(0x58, &PE32_PLUS.to_le_bytes());
        set(0x58 + 108, &16u32.to_le_bytes());
        set(0x58 + 112, &export_table.to_le_bytes());
        set(0x58 + 120, &import_table.to_le_bytes());
        let section = 0x58 + 240;
        set(section + 8, &size);
        set(section + 12, &u32::try_from(BASE).unwrap().to_le_bytes());
        set(section + 16, &size);
        set(section + 20, &0x200u32.to_le_bytes());
        file.extend(data);
        file
    }

    #[test]
    fn lists_what_a_library_offers_and_needs() {
        let file = write_library(
            &["B", "A"],
            &[
                ("VERSION.dll", &["GetFileVersionInfoW", "VerQueryValueW"]),
                ("ws2_32.dll", &["send", "#23"]),
            ],
            b"",
        );
        assert_eq!(exports(&file).into_iter().collect::<Vec<_>>(), ["A", "B"]);
        let needs = imports(&file).unwrap();
        assert_eq!(needs["version.dll"].as_ref().unwrap().len(), 2);
        assert_eq!(needs["ws2_32.dll"], None, "a number says too little");
    }

    #[test]
    fn reads_a_library_of_windows() {
        let system = std::env::var("SystemRoot").unwrap();
        let file = std::fs::read(format!("{system}/System32/version.dll")).unwrap();
        assert!(exports(&file).contains("GetFileVersionInfoW"));
        assert!(!imports(&file).unwrap().is_empty());
    }

    #[test]
    fn a_file_made_to_waste_time_is_given_up() {
        // Every entry points to the same long list.
        let list: Vec<String> = (0..2_000).map(|at| format!("{at:0>900}")).collect();
        let list: Vec<&str> = list.iter().map(String::as_str).collect();
        let mut file = write_library(&[], &[("a.dll", &list)], b"");
        let image = Image::parse(&file).unwrap();
        let table = image.directory(IMPORTS).unwrap();
        let entry = file[table..table + 20].to_vec();
        file.truncate(table);
        file.extend(entry.repeat(2_000));
        file.extend([0; 20]);
        let size = u32::try_from(file.len() - 0x200).unwrap().to_le_bytes();
        file[0x58 + 240 + 16..][..4].copy_from_slice(&size);
        let started = std::time::Instant::now();
        assert_eq!(imports(&file), None);
        assert!(started.elapsed().as_secs() < 10);
    }

    #[test]
    fn damaged_files_are_empty_and_never_a_crash() {
        let file = write_library(&["A"], &[("version.dll", &["B"])], b"");
        for length in 0..file.len() {
            exports(&file[..length]);
            imports(&file[..length]);
        }
        for at in 0..file.len() {
            for value in [0, 0x7f, 0xff] {
                let mut broken = file.clone();
                broken[at] = value;
                exports(&broken);
                imports(&broken);
            }
        }
        assert!(exports(b"MZ").is_empty());
        assert_eq!(imports(b"not a program"), Some(BTreeMap::new()));
        // A program whose needs cannot be told is not one without needs.
        let end = file.len() - 60;
        assert_eq!(imports(&file[..end]), None);
    }
}
