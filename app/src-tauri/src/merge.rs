//! Combines several mods' versions of one text file, using the game's own version as the reference.

use imara_diff::intern::InternedInput;
use imara_diff::{diff, Algorithm};
use std::collections::HashMap;
use std::ops::Range;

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
    // Some authors' own files have faults the game accepts; merging must not add any.
    let checks: Vec<fn(&str) -> bool> = [is_balanced as fn(&str) -> bool, has_unique_attributes]
        .into_iter()
        .filter(|check| check(&original) && versions.iter().all(|v| check(v)))
        .collect();
    for next in rest {
        let (mut candidate, without_conflict) = merge_lines(&original, &merged, next);
        clean &= without_conflict;
        if !checks.iter().all(|check| check(&candidate)) {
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

/// A run of lines in the original and what one version has in its place.
struct Hunk<'a> {
    old: Range<usize>,
    new: &'a [&'a str],
}

fn hunks<'a>(old: &[&str], new: &'a [&'a str]) -> Vec<Hunk<'a>> {
    let mut input = InternedInput::default();
    input.update_before(old.iter().copied());
    input.update_after(new.iter().copied());
    let mut found = Vec::new();
    // Histogram stays fast when almost every line differs, as in regenerated files.
    diff(
        Algorithm::Histogram,
        &input,
        |old: Range<u32>, new_range: Range<u32>| {
            found.push(Hunk {
                old: old.start as usize..old.end as usize,
                new: &new[new_range.start as usize..new_range.end as usize],
            });
        },
    );
    found
}

fn collide(a: &Range<usize>, b: &Range<usize>) -> bool {
    if a.is_empty() || b.is_empty() {
        // Two insertions at one place, or one at the edge of a change, have no clear order.
        a.start <= b.end && b.start <= a.end
    } else {
        a.start < b.end && b.start < a.end
    }
}

/// Three-way merge. Where both sides changed the same lines differently, `theirs` is used and the
/// second result is false.
fn merge_lines(original: &str, ours: &str, theirs: &str) -> (String, bool) {
    fn lines(text: &str) -> Vec<&str> {
        text.split_inclusive('\n').collect()
    }
    let (old, ours, theirs) = (lines(original), lines(ours), lines(theirs));
    let (ours, theirs) = (hunks(&old, &ours), hunks(&old, &theirs));
    // One side's version of a stretch of the original.
    let render = |span: &Range<usize>, side: &[Hunk]| -> String {
        let mut at = span.start;
        let mut out = String::new();
        for hunk in side {
            out.extend(old[at..hunk.old.start].iter().copied());
            out.extend(hunk.new.iter().copied());
            at = hunk.old.end;
        }
        out.extend(old[at..span.end].iter().copied());
        out
    };

    let (mut i, mut j, mut at) = (0, 0, 0);
    let mut out = String::with_capacity(original.len());
    let mut clean = true;
    while i < ours.len() || j < theirs.len() {
        let (from_i, from_j) = (i, j);
        let starts = |h: Option<&Hunk>| h.map_or(usize::MAX, |h| h.old.start);
        let mut span = if starts(ours.get(i)) <= starts(theirs.get(j)) {
            i += 1;
            ours[i - 1].old.clone()
        } else {
            j += 1;
            theirs[j - 1].old.clone()
        };
        // Take in everything that touches the stretch, from either side.
        loop {
            if ours.get(i).is_some_and(|h| collide(&span, &h.old)) {
                span.end = span.end.max(ours[i].old.end);
                i += 1;
            } else if theirs.get(j).is_some_and(|h| collide(&span, &h.old)) {
                span.end = span.end.max(theirs[j].old.end);
                j += 1;
            } else {
                break;
            }
        }
        out.extend(old[at..span.start].iter().copied());
        at = span.end;
        let (mine, other) = (&ours[from_i..i], &theirs[from_j..j]);
        if other.is_empty() {
            out.push_str(&render(&span, mine));
        } else {
            let text = render(&span, other);
            clean &= mine.is_empty() || render(&span, mine) == text;
            out.push_str(&text);
        }
    }
    out.extend(old[at..].iter().copied());
    (out, clean)
}

/// The text of every tag, without brackets. Comments and declarations are skipped. The last item is an
/// error if the markup ends in the middle of something.
fn tags(text: &str) -> impl Iterator<Item = std::result::Result<&str, ()>> {
    let mut rest = text;
    std::iter::from_fn(move || loop {
        rest = &rest[rest.find('<')?..];
        let skip = [
            ("<!--", "-->"),
            ("<![CDATA[", "]]>"),
            ("<?", "?>"),
            ("<!", ">"),
        ]
        .iter()
        .find(|(start, _)| rest.starts_with(start));
        if let Some((_, end)) = skip {
            let Some(close) = rest.find(end) else {
                rest = "";
                return Some(Err(()));
            };
            rest = &rest[close + end.len()..];
            continue;
        }
        let mut quote = None;
        let end = rest.char_indices().skip(1).find(|&(_, c)| {
            match quote {
                Some(q) if q == c => quote = None,
                None if c == '"' || c == '\'' => quote = Some(c),
                None => return c == '>',
                Some(_) => {}
            }
            false
        });
        let Some((end, _)) = end else {
            rest = "";
            return Some(Err(()));
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        return Some(Ok(tag));
    })
}

fn is_balanced(text: &str) -> bool {
    let mut open: Vec<&str> = Vec::new();
    for tag in tags(text) {
        let Ok(tag) = tag else { return false };
        if let Some(closing) = tag.strip_prefix('/') {
            if open.pop() != Some(closing.trim()) {
                return false;
            }
        } else if !tag.ends_with('/') {
            open.push(tag.split_whitespace().next().unwrap_or_default());
        }
    }
    open.is_empty()
}

fn has_unique_attributes(text: &str) -> bool {
    tags(text).flatten().all(|tag| !repeats_an_attribute(tag))
}

fn repeats_an_attribute(tag: &str) -> bool {
    let mut names = Vec::new();
    let mut rest = tag;
    while let Some((before, after)) = rest.split_once('=') {
        let name = before.split_whitespace().last().unwrap_or_default();
        if names.contains(&name) {
            return true;
        }
        names.push(name);
        let value = after.trim_start();
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            return false;
        };
        let Some((_, next)) = value[1..].split_once(quote) else {
            return false;
        };
        rest = next;
    }
    false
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
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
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
    fn neighbouring_lines_and_equal_changes_merge_cleanly() {
        let (text, clean) = merge_lines("a\nb\nc\n", "A\nb\nc\n", "a\nB\nc\n");
        assert_eq!((text.as_str(), clean), ("A\nB\nc\n", true));
        let (text, clean) = merge_lines("a\nb\n", "a\nx\nb\n", "a\nx\nb\nc\n");
        assert_eq!((text.as_str(), clean), ("a\nx\nb\nc\n", true));
        // Deleting what the other changed is a real conflict.
        let (text, clean) = merge_lines("a\nb\nc\n", "a\nc\n", "a\nB\nc\n");
        assert_eq!((text.as_str(), clean), ("a\nB\nc\n", false));
        assert_eq!(merge_lines("a", "a", "b"), ("b".to_string(), true));
    }

    #[test]
    fn files_that_differ_everywhere_do_not_take_long() {
        let version = |n: usize| -> Vec<u8> {
            (0..12_000)
                .map(|i| format!("<A v=\"{n}-{}\"/>\n", i * n))
                .collect::<String>()
                .into()
        };
        let started = std::time::Instant::now();
        assert!(merge_versions(&version(1), &[version(2), version(3)]).is_some());
        assert!(started.elapsed().as_secs() < 5);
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
        assert!(has_unique_attributes("<A x=\"x=1 y=2\" y='1'/>"));
        assert!(!has_unique_attributes("<A x=\"1\"\n y=\"1\"\n x = \"2\"/>"));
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
