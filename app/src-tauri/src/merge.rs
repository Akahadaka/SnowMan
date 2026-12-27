//! Combines several mods' versions of one text file, using the game's own version as the reference.

use diffy::{ConflictStyle, MergeOptions};
use std::collections::HashMap;

const MAX_TEXT: usize = 8 << 20;

pub struct Merged {
    pub bytes: Vec<u8>,
    /// False when edits overlapped and the later mod's version was used for them.
    pub clean: bool,
}

/// Compares text without regard to line endings, which editors change on their own.
pub fn same_content(a: &[u8], b: &[u8]) -> bool {
    a == b
        || (a.len().abs_diff(b.len()) < a.len() / 10 + 64
            && match (as_text(a), as_text(b)) {
                (Some(a), Some(b)) => a.trim_end() == b.trim_end(),
                _ => false,
            })
}

fn as_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_TEXT || bytes.contains(&0) {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    Some(text.trim_start_matches('\u{feff}').replace("\r\n", "\n"))
}

/// Applies each version's edits to `original` in load order. Returns `None` if the files are not text.
pub fn merge_versions(original: &[u8], versions: &[Vec<u8>]) -> Option<Merged> {
    let original = as_text(original)?;
    let versions: Vec<String> = versions.iter().map(|v| as_text(v)).collect::<Option<_>>()?;
    let (first, rest) = versions.split_first()?;
    let mut merged = first.clone();
    let mut clean = true;
    let checkable = is_balanced(&original) && versions.iter().all(|v| is_balanced(v));
    for next in rest {
        let mut options = MergeOptions::new();
        options.set_conflict_style(ConflictStyle::Merge);
        let mut candidate = match options.merge(&original, &merged, next) {
            Ok(text) => text,
            Err(conflicted) => {
                clean = false;
                keep_theirs(&conflicted)
            }
        };
        if checkable && !is_balanced(&candidate) {
            // Line-based merging broke the XML; the later mod wins outright.
            clean = false;
            candidate.clone_from(next);
        }
        merged = candidate;
    }
    Some(Merged {
        bytes: merged.replace('\n', "\r\n").into_bytes(),
        clean,
    })
}

/// Resolves conflict markers in favour of the second side.
fn keep_theirs(text: &str) -> String {
    #[derive(PartialEq)]
    enum Side {
        Both,
        Ours,
        Theirs,
    }
    let mut side = Side::Both;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        match side {
            Side::Both if line.starts_with("<<<<<<< ") => side = Side::Ours,
            Side::Ours if line.starts_with("=======") => side = Side::Theirs,
            Side::Theirs if line.starts_with(">>>>>>> ") => side = Side::Both,
            Side::Ours => {}
            Side::Both | Side::Theirs => out.push_str(line),
        }
    }
    out
}

/// Checks that tags open and close in order. The game's files are not strict XML, so nothing else is
/// checked.
fn is_balanced(text: &str) -> bool {
    let mut open: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        let skip = [
            ("<!--", "-->"),
            ("<![CDATA[", "]]>"),
            ("<?", "?>"),
            ("<!", ">"),
        ]
        .iter()
        .find(|(start, _)| rest.starts_with(start));
        if let Some((_, end)) = skip {
            match rest.find(end) {
                Some(close) => rest = &rest[close + end.len()..],
                None => return false,
            }
            continue;
        }
        let mut quote = None;
        let end = rest
            .char_indices()
            .skip(1)
            .find(|&(_, c)| match (quote, c) {
                (Some(q), c) if q == c => {
                    quote = None;
                    false
                }
                (None, '"' | '\'') => {
                    quote = Some(c);
                    false
                }
                (None, '>') => true,
                _ => false,
            });
        let Some((end, _)) = end else { return false };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let name = |t: &'_ str| {
            t.find(|c: char| c.is_whitespace() || c == '/')
                .unwrap_or(t.len())
        };
        if let Some(closing) = tag.strip_prefix('/') {
            if open.pop() != Some(closing.trim()) {
                return false;
            }
        } else if !tag.ends_with('/') {
            open.push(&tag[..name(tag)]);
        }
    }
    open.is_empty()
}

/// The game's language files: one `KEY<tabs>"text"` per line, in UTF-16 or UTF-8.
/// Only the texts a mod really changes are taken, so that an old copy cannot remove newer texts.
pub fn merge_strings(original: &[u8], versions: &[Vec<u8>]) -> Vec<u8> {
    let (text, wide) = decode_strings(original);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut at: HashMap<String, usize> = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        if let Some((key, _)) = split_string(line) {
            at.insert(key.to_string(), i);
        }
    }
    let vanilla = lines.clone();
    for version in versions {
        for line in decode_strings(version).0.lines() {
            let Some((key, value)) = split_string(line) else {
                continue;
            };
            match at.get(key) {
                Some(&i) if i < vanilla.len() => {
                    if split_string(&vanilla[i]).is_none_or(|(_, old)| old != value) {
                        lines[i] = line.to_string();
                    }
                }
                Some(&i) => lines[i] = line.to_string(),
                None => {
                    at.insert(key.to_string(), lines.len());
                    lines.push(line.to_string());
                }
            }
        }
    }
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    if wide {
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(out.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    } else {
        out.into_bytes()
    }
}

fn split_string(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.trim().split_once(char::is_whitespace)?;
    let value = value.trim();
    value.starts_with('"').then_some((key, value))
}

/// Returns the text and whether it was UTF-16.
fn decode_strings(bytes: &[u8]) -> (String, bool) {
    if let [0xff, 0xfe, rest @ ..] = bytes {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return (String::from_utf16_lossy(&units), true);
    }
    let text = String::from_utf8_lossy(bytes);
    (text.trim_start_matches('\u{feff}').to_string(), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL: &str = "<T>\n\t<A x=\"1\"/>\n\t<Gap/>\n\t<Gap2/>\n\t<B y=\"1\"/>\n</T>\n";

    fn merge(versions: &[String]) -> (String, bool) {
        let versions: Vec<Vec<u8>> = versions.iter().map(|v| v.clone().into_bytes()).collect();
        let m = merge_versions(ORIGINAL.as_bytes(), &versions).unwrap();
        (
            String::from_utf8(m.bytes).unwrap().replace("\r\n", "\n"),
            m.clean,
        )
    }

    #[test]
    fn keeps_edits_of_both_mods() {
        let a = ORIGINAL.replace("x=\"1\"", "x=\"2\"");
        let b = ORIGINAL.replace("y=\"1\"", "y=\"3\"").replace('\n', "\r\n");
        let (text, clean) = merge(&[a, b]);
        assert!(clean);
        assert!(text.contains("x=\"2\"") && text.contains("y=\"3\""));
    }

    #[test]
    fn the_later_mod_wins_only_where_edits_overlap() {
        let a = ORIGINAL
            .replace("x=\"1\"", "x=\"2\"")
            .replace("y=\"1\"", "y=\"2\"");
        let b = ORIGINAL.replace("x=\"1\"", "x=\"9\"");
        let (text, clean) = merge(&[a, b]);
        assert!(!clean);
        assert!(text.contains("x=\"9\"") && text.contains("y=\"2\""));
        assert!(!text.contains("<<<<") && !text.contains("===="));
    }

    #[test]
    fn a_merge_that_breaks_the_markup_is_not_used() {
        let a = ORIGINAL
            .replace("<A x=\"1\"/>", "<A x=\"1\">")
            .replace("<Gap2/>", "<Gap2/></A>");
        let b = ORIGINAL.replace("\t<Gap2/>\n", "");
        let (text, clean) = merge(&[a, b.clone()]);
        assert!(!clean);
        assert_eq!(text, b);
    }

    #[test]
    fn binary_files_are_not_merged() {
        assert!(merge_versions(b"\0\x01", &[b"\0\x02".to_vec(), b"\0\x03".to_vec()]).is_none());
    }

    #[test]
    fn checks_nesting_past_comments_and_quotes() {
        assert!(is_balanced("<?xml?><!-- <x> --><A b=\"a>b\"><C/></A>"));
        assert!(!is_balanced("<A><B></A></B>"));
        assert!(!is_balanced("<A>"));
    }

    #[test]
    fn language_files_keep_new_texts_and_take_changed_ones() {
        let wide = |t: &str| {
            let mut b = vec![0xff, 0xfe];
            b.extend(t.encode_utf16().flat_map(u16::to_le_bytes));
            b
        };
        let original = wide("A\t\t\"one\"\r\nB\t\t\"two\"\r\nNEW\t\t\"newer\"\r\n");
        let old_copy = wide("A\t\t\"mine\"\r\nB\t\t\"two\"\r\nMOD\t\t\"added\"\r\n");
        let other = wide("A\t\t\"one\"\r\nB\t\t\"other\"\r\n");
        let (text, was_wide) = decode_strings(&merge_strings(&original, &[old_copy, other]));
        assert!(was_wide);
        assert_eq!(
            text,
            "A\t\t\"mine\"\r\nB\t\t\"other\"\r\nNEW\t\t\"newer\"\r\nMOD\t\t\"added\"\r\n"
        );
    }

    #[test]
    fn line_endings_do_not_count_as_a_change() {
        assert!(same_content(b"<A/>\r\n<B/>", b"<A/>\n<B/>\n"));
        assert!(!same_content(b"<A/>", b"<B/>"));
    }
}
