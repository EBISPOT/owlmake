//! Which files there are of a pattern's names, and what a plan makes of each.
//!
//! A build may depend on the directory: on which files there are of a
//! pattern's names. A plan file states such a pattern and, once, what is made
//! from each name — an [`Each`] — and never the names. While a plan is being
//! worked out, one STAND-IN name takes the place of all the names a pattern
//! will give: the pattern's own literal text around a mark that says which
//! pattern it stands for. A prerequisite, a path of a step or a target made
//! from a listed name holds the stand-in where the name would be.
//!
//! [`expand`] is the one place a stand-in becomes names: it reads the
//! directory ([`Each::names`], the one reader) and repeats, for each name,
//! the element of the plan that holds the stand-in. It runs when a plan is
//! resolved for an invocation, so a plan that is shown, listed or built names
//! every path, and a file added under a pattern is in the next invocation's
//! plan with no change to the plan file. [`state`] writes the elements that
//! hold a stand-in as the plan file states them (`each: PATTERN`, `as:` the
//! element with `{each:path}`, `{each:file}`, `{each:stem}` for the name),
//! and [`read`] is its inverse.

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use serde_json::Value;

/// A pattern whose names something is made from, and the names left out.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Each {
    /// A path from the build directory whose last part may hold `*`, `?` and
    /// `[…]`; a path with none of them names the one file, when it is there.
    pub pattern: String,
    /// Texts a name must not hold: a name whose path holds one of them is
    /// left out. A `.` in a text stands for any one character.
    pub excluding: Vec<String>,
    /// Names left out as they are written.
    pub except: Vec<String>,
}

/// What opens and closes the mark of a stand-in, parts its fields and the
/// entries of a field, and where the characters of a field are written:
/// nothing a path, a pattern or a command is made of, so that no reader of a
/// name takes part of a mark for a separator, an extension or a wildcard.
const OPEN: char = '\u{E000}';
const CLOSE: char = '\u{E001}';
const FIELD: char = '\u{E002}';
const ENTRY: char = '\u{E003}';
const WRITTEN_FROM: u32 = 0xE100;

/// The name a plan file writes for a listed name, its last part, and its last
/// part without the extension the pattern ends in.
pub const PATH: &str = "{each:path}";
pub const FILE: &str = "{each:file}";
pub const STEM: &str = "{each:stem}";

fn written(text: &str) -> String {
    text.chars().map(|c| char::from_u32(WRITTEN_FROM + c as u32).unwrap_or(c)).collect()
}

fn unwritten(text: &str) -> String {
    text.chars().map(|c| char::from_u32((c as u32).wrapping_sub(WRITTEN_FROM)).unwrap_or(c)).collect()
}

impl Each {
    pub fn of(pattern: &str, excluding: &[String]) -> Each {
        Each { pattern: pattern.to_string(), excluding: excluding.to_vec(), except: Vec::new() }
    }

    /// The pattern's directory as it writes it, and the text of its last
    /// part that every name opens with and closes with. A pattern that is one
    /// plain path closes with that path's extension.
    fn literal_parts(&self) -> (&str, &str, &str) {
        let (within, last) = match self.pattern.rfind('/') {
            Some(i) => (&self.pattern[..=i], &self.pattern[i + 1..]),
            None => ("", self.pattern.as_str()),
        };
        let wild = |c: char| matches!(c, '*' | '?' | '[' | ']');
        match (last.find(wild), last.rfind(wild)) {
            (Some(first), Some(end)) => (within, &last[..first], &last[end + 1..]),
            _ => match last.rfind('.') {
                Some(dot) if dot > 0 => (within, &last[..dot], &last[dot..]),
                _ => (within, last, ""),
            },
        }
    }

    /// The part of the closing text that is left when a name loses its
    /// extension, when the closing text holds the extension.
    fn closing_stem(&self) -> Option<&str> {
        let (_, _, closes) = self.literal_parts();
        closes.rfind('.').map(|dot| &closes[..dot])
    }

    fn mark(&self) -> String {
        let fields = [
            written(&self.pattern),
            self.excluding.iter().map(|t| written(t)).collect::<Vec<_>>().join(&ENTRY.to_string()),
            self.except.iter().map(|t| written(t)).collect::<Vec<_>>().join(&ENTRY.to_string()),
        ];
        format!("{OPEN}{}{CLOSE}", fields.join(&FIELD.to_string()))
    }

    /// The name that stands for every name of this pattern while a plan is
    /// worked out.
    pub fn stand_in(&self) -> String {
        let (within, opens, closes) = self.literal_parts();
        format!("{within}{opens}{}{closes}", self.mark())
    }

    /// The files there are of the pattern's names under `dir`, in byte order,
    /// without the ones left out.
    pub fn names(&self, dir: Option<&Path>) -> Vec<String> {
        let mut names = matching(&self.pattern, dir);
        names.retain(|name| !self.excluding.iter().any(|text| holds(name, text)) && !self.except.contains(name));
        names
    }

    /// What stands between the opening and the closing text in `name`, one
    /// of this pattern's names.
    fn between<'n>(&self, name: &'n str) -> &'n str {
        let (within, opens, closes) = self.literal_parts();
        let from = (within.len() + opens.len()).min(name.len());
        let to = name.len().saturating_sub(closes.len()).max(from);
        &name[from..to]
    }

    /// The same names without `name` as well.
    pub fn without(&self, name: &str) -> Each {
        let mut out = self.clone();
        if !out.except.iter().any(|n| n == name) {
            out.except.push(name.to_string());
            out.except.sort();
        }
        out
    }

    /// The pattern as a message names it.
    pub fn shown(&self) -> String {
        let mut out = format!("`{}`", self.pattern);
        if !self.excluding.is_empty() {
            out.push_str(&format!(" without the names holding `{}`", self.excluding.join("`, `")));
        }
        if !self.except.is_empty() {
            out.push_str(&format!(" except `{}`", self.except.join("`, `")));
        }
        out
    }
}

/// Whether `text` holds a stand-in.
pub fn holds_stand_in(text: &str) -> bool {
    text.contains(OPEN)
}

/// `text` as a message shows it: each stand-in as its pattern.
pub fn shown(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, each, after)) = next_mark(rest) {
        out.push_str(before);
        out.push_str(&format!("<each of {}>", each.pattern));
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The text before the first mark in `text`, the pattern the mark is of, and
/// the text after it.
fn next_mark(text: &str) -> Option<(&str, Each, &str)> {
    let open = text.find(OPEN)?;
    let close = open + text[open..].find(CLOSE)?;
    let body = &text[open + OPEN.len_utf8()..close];
    let mut fields = body.split(FIELD);
    let list = |field: Option<&str>| -> Vec<String> {
        field.unwrap_or("").split(ENTRY).filter(|e| !e.is_empty()).map(unwritten).collect()
    };
    let pattern = unwritten(fields.next().unwrap_or(""));
    let each = Each { pattern, excluding: list(fields.next()), except: list(fields.next()) };
    Some((&text[..open], each, &text[close + CLOSE.len_utf8()..]))
}

/// The patterns whose stand-ins `text` holds, each once.
pub fn stand_ins(text: &str) -> Vec<Each> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((_, each, after)) = next_mark(rest) {
        if !out.contains(&each) {
            out.push(each);
        }
        rest = after;
    }
    out
}

/// The text around the first stand-in in `text`, and its pattern: what the
/// name was given before it and after it, the pattern's own opening and
/// closing text included.
pub fn around(text: &str) -> Option<(&str, Each, &str)> {
    next_mark(text)
}

/// `text` with the stand-ins of `each` given the name `name`.
fn named(text: &str, each: &Each, name: &str) -> String {
    text.replace(&each.mark(), each.between(name))
}

/// `text` with each stand-in written as the plan file writes a listed name:
/// its path, its last part, or its last part without the extension the
/// pattern ends in — whichever the text around it spells. An error where the
/// text spells none of them, or holds one of those three words already.
pub fn placeheld(text: &str) -> Result<String> {
    if [PATH, FILE, STEM].iter().any(|word| text.contains(word)) {
        bail!("`{}` holds a word a plan file writes for a listed name", shown(text));
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some((_, each, _)) = next_mark(rest) {
        let mark = each.mark();
        let at = rest.find(&mark).expect("the mark was found");
        let (before, after) = (&rest[..at], &rest[at + mark.len()..]);
        let (within, opens, closes) = each.literal_parts();
        let whole = format!("{within}{opens}");
        let (cut, word, skip) = if before.ends_with(&whole) && after.starts_with(closes) {
            (whole.len(), PATH, closes.len())
        } else if before.ends_with(opens) && after.starts_with(closes) {
            (opens.len(), FILE, closes.len())
        } else if let Some(stem) = each.closing_stem().filter(|stem| before.ends_with(opens) && after.starts_with(stem)) {
            (opens.len(), STEM, stem.len())
        } else {
            bail!(
                "`{}` is made from a name of {} in a way a plan file has no word for: it writes the whole \
                 name, its last part, or its last part without the extension",
                shown(text),
                each.shown()
            );
        };
        out.push_str(&before[..before.len() - cut]);
        out.push_str(word);
        rest = &after[skip..];
    }
    out.push_str(rest);
    Ok(out)
}

/// `text` as a plan file wrote it under `each`, with the stand-in for each of
/// the three words.
fn stood_in(text: &str, each: &Each) -> String {
    let (within, opens, closes) = each.literal_parts();
    let mark = each.mark();
    let stem = each.closing_stem().unwrap_or(closes);
    text.replace(PATH, &format!("{within}{opens}{mark}{closes}"))
        .replace(FILE, &format!("{opens}{mark}{closes}"))
        .replace(STEM, &format!("{opens}{mark}{stem}"))
}

/// One of a pattern's names as a capture's text writes it: `text` with the
/// three words given `name`.
pub fn written_for(text: &str, each: &Each, name: &str) -> String {
    named(&stood_in(text, each), each, name)
}

/// The sequences of a plan document whose elements are the sources of
/// captures: an `each` there is read when the recipe runs, and is none of the
/// elements [`expand`], [`state`] and [`read`] work on.
pub fn holds_capture_sources(key: &str) -> bool {
    matches!(key, "commands" | "captures")
}

/// The patterns whose stand-ins `value` holds outside any sequence within it:
/// the ones the value itself is made from, as against an element of a list
/// it holds.
fn own(value: &Value, out: &mut Vec<Each>) {
    match value {
        Value::String(s) => {
            for each in stand_ins(s) {
                if !out.contains(&each) {
                    out.push(each);
                }
            }
        }
        Value::Object(fields) => fields.values().for_each(|v| own(v, out)),
        _ => {}
    }
}

fn each_string(value: &mut Value, change: &mut dyn FnMut(&str) -> Result<String>) -> Result<()> {
    match value {
        Value::String(s) => *s = change(s)?,
        Value::Array(items) => items.iter_mut().try_for_each(|v| each_string(v, change))?,
        Value::Object(fields) => fields.values_mut().try_for_each(|v| each_string(v, change))?,
        _ => {}
    }
    Ok(())
}

/// The one pattern the element `item` is made from, when it is made from
/// any: an element made from two cannot be repeated for the names of either.
fn made_from(item: &Value) -> Result<Option<Each>> {
    let mut patterns = Vec::new();
    own(item, &mut patterns);
    match patterns.len() {
        0 => Ok(None),
        1 => Ok(patterns.pop()),
        _ => bail!(
            "one element is made from the names of two patterns, {}: `{}`",
            patterns.iter().map(Each::shown).collect::<Vec<_>>().join(" and "),
            shown(&item.to_string())
        ),
    }
}

/// A stand-in that is no part of an element of a sequence: nothing can be
/// repeated for the pattern's names there.
fn refuse_outside_a_sequence(key: &str, value: &Value) -> Result<()> {
    if let Value::String(s) = value {
        if let Some(each) = stand_ins(s).first() {
            bail!(
                "`{key}` is made from the names of {}, and is one value: a plan repeats an element of a list \
                 for each name, and this is none (`{}`)",
                each.shown(),
                shown(s)
            );
        }
    }
    Ok(())
}

/// Replace every element of `plan` that holds a stand-in by one element for
/// each name its pattern gives under `dir`, in byte order of the names.
pub fn expand(plan: &mut Value, dir: Option<&Path>) -> Result<()> {
    match plan {
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for mut item in std::mem::take(items) {
                match made_from(&item)? {
                    None => {
                        expand(&mut item, dir)?;
                        out.push(item);
                    }
                    Some(each) => {
                        for name in each.names(dir) {
                            let mut instance = item.clone();
                            each_string(&mut instance, &mut |s| Ok(named(s, &each, &name)))?;
                            expand(&mut instance, dir)?;
                            out.push(instance);
                        }
                    }
                }
            }
            *items = out;
        }
        Value::Object(fields) => {
            for (key, value) in fields.iter_mut() {
                refuse_outside_a_sequence(key, value)?;
                expand(value, dir)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Write every element of `plan` that holds a stand-in as a plan file states
/// it: `each:` the pattern, what it leaves out, and `as:` the element with
/// the three words for the name.
pub fn state(plan: &mut Value) -> Result<()> {
    match plan {
        Value::Array(items) => {
            for item in items.iter_mut() {
                if let Some(each) = made_from(item)? {
                    let mut element = item.take();
                    let mark = each.mark();
                    each_string(&mut element, &mut |s| if s.contains(&mark) { placeheld(s) } else { Ok(s.to_string()) })?;
                    let mut stated = serde_json::Map::new();
                    stated.insert("each".into(), each.pattern.clone().into());
                    if !each.excluding.is_empty() {
                        stated.insert("excluding".into(), each.excluding.clone().into());
                    }
                    if !each.except.is_empty() {
                        stated.insert("except".into(), each.except.clone().into());
                    }
                    stated.insert("as".into(), element);
                    *item = Value::Object(stated);
                    if let Some(element) = item.get_mut("as") {
                        state(element)?;
                    }
                } else {
                    state(item)?;
                }
            }
        }
        Value::Object(fields) => {
            for (key, value) in fields.iter_mut() {
                refuse_outside_a_sequence(key, value)?;
                if !holds_capture_sources(key) {
                    state(value)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// The pattern an element of a plan file states, when the element is an
/// `each`.
pub fn stated(item: &Value) -> Option<Each> {
    let fields = item.as_object()?;
    let pattern = fields.get("each")?.as_str()?;
    if !fields.contains_key("as") || fields.keys().any(|k| !matches!(k.as_str(), "each" | "excluding" | "except" | "as")) {
        return None;
    }
    let list = |key: &str| -> Vec<String> {
        fields
            .get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    Some(Each { pattern: pattern.to_string(), excluding: list("excluding"), except: list("except") })
}

/// The inverse of [`state`]: every `each` of a plan file as the element it
/// states, holding the stand-in of its pattern where the file writes a word
/// for the name.
pub fn read(plan: &mut Value) {
    match plan {
        Value::Array(items) => {
            for item in items.iter_mut() {
                match stated(item) {
                    Some(each) => {
                        let mut element = item.get_mut("as").map(Value::take).unwrap_or(Value::Null);
                        read(&mut element);
                        let _ = each_string(&mut element, &mut |s| Ok(stood_in(s, &each)));
                        *item = element;
                    }
                    None => read(item),
                }
            }
        }
        Value::Object(fields) => {
            for (key, value) in fields.iter_mut() {
                if !holds_capture_sources(key) {
                    read(value);
                }
            }
        }
        _ => {}
    }
}

/// Fail when `plan` holds a stand-in anywhere: a plan that is shown, listed
/// or built names every path.
pub fn holds_none(plan: &Value) -> Result<()> {
    match plan {
        Value::String(s) if holds_stand_in(s) => {
            bail!("internal: a name was left standing for the names of a pattern: `{}`", shown(s))
        }
        Value::Array(items) => items.iter().try_for_each(holds_none),
        Value::Object(fields) => fields.values().try_for_each(holds_none),
        _ => Ok(()),
    }
}

/// Whether `name` holds `text`, a `.` in `text` standing for any one character.
fn holds(name: &str, text: &str) -> bool {
    let (name, text): (Vec<char>, Vec<char>) = (name.chars().collect(), text.chars().collect());
    text.is_empty() || name.windows(text.len()).any(|w| w.iter().zip(&text).all(|(c, t)| *t == '.' || c == t))
}

/// The files there are of `pattern`'s names under `dir`, in byte order: each
/// as the pattern writes its directory, a name in the build directory itself
/// without one. A name that opens with a dot is given only by a pattern whose
/// last part opens with one.
fn matching(pattern: &str, dir: Option<&Path>) -> Vec<String> {
    let at = |p: &str| match dir {
        Some(d) => d.join(p),
        None => PathBuf::from(p),
    };
    if !pattern.contains(['*', '?', '[']) {
        return if at(pattern).exists() { vec![pattern.to_string()] } else { vec![] };
    }
    let (within, last) = match pattern.rfind('/') {
        Some(i) => (&pattern[..=i], &pattern[i + 1..]),
        None => ("", pattern),
    };
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(at(if within.is_empty() { "." } else { within })) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let hidden = name.starts_with('.') && !last.starts_with('.');
            if !hidden && glob_matches(last.as_bytes(), name.as_bytes()) {
                out.push(format!("{within}{name}"));
            }
        }
    }
    out.sort();
    out
}

/// Whether `name` is one of the names the pattern `pat` stands for: `*` for
/// any run of characters, `?` for any one, `[a-z]` for one of a set (`[!…]`
/// or `[^…]` for one outside it), and any other character for itself.
fn glob_matches(pat: &[u8], name: &[u8]) -> bool {
    match pat.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|skip| glob_matches(rest, &name[skip..])),
        Some((b'?', rest)) => !name.is_empty() && glob_matches(rest, &name[1..]),
        Some((b'[', rest)) => {
            let Some(close) = rest.iter().skip(1).position(|b| *b == b']').map(|p| p + 1) else {
                return name.first() == Some(&b'[') && glob_matches(rest, &name[1..]);
            };
            let Some((c, name_rest)) = name.split_first() else { return false };
            let (negated, set) = match rest[..close].split_first() {
                Some((b'!' | b'^', set)) => (true, set),
                _ => (false, &rest[..close]),
            };
            let mut inside = false;
            let mut i = 0;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == b'-' {
                    inside |= set[i] <= *c && *c <= set[i + 2];
                    i += 3;
                } else {
                    inside |= set[i] == *c;
                    i += 1;
                }
            }
            inside != negated && glob_matches(&rest[close + 1..], name_rest)
        }
        Some((c, rest)) => name.first() == Some(c) && glob_matches(rest, &name[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(name: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("owlmake_each_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        dir
    }

    #[test]
    fn a_pattern_names_the_files_there_are_in_byte_order() {
        let dir = scratch("names", &["parts/b.txt", "parts/a.txt", "parts/.hidden.txt", "parts/skip-me.txt", "parts/c.md", "top.txt"]);
        let names = |pattern: &str, excluding: &[&str], except: &[&str]| {
            let texts = |t: &[&str]| t.iter().map(|t| t.to_string()).collect::<Vec<String>>();
            Each { pattern: pattern.to_string(), excluding: texts(excluding), except: texts(except) }.names(Some(&dir))
        };
        assert_eq!(names("parts/*.txt", &[], &[]), ["parts/a.txt", "parts/b.txt", "parts/skip-me.txt"]);
        assert_eq!(names("parts/*.txt", &["skip"], &[]), ["parts/a.txt", "parts/b.txt"]);
        assert_eq!(names("parts/*.txt", &["s.ip", "/b"], &[]), ["parts/a.txt"]);
        assert_eq!(names("parts/*.txt", &[], &["parts/b.txt"]), ["parts/a.txt", "parts/skip-me.txt"]);
        assert_eq!(names("parts/[ab].*", &[], &[]), ["parts/a.txt", "parts/b.txt"]);
        assert_eq!(names("parts/.*.txt", &[], &[]), ["parts/.hidden.txt"]);
        assert_eq!(names("*.txt", &[], &[]), ["top.txt"]);
        assert_eq!(names("top.txt", &[], &[]), ["top.txt"]);
        assert_eq!(names("none.txt", &[], &[]), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A stand-in is a name like any other to what works on names: it keeps
    /// the pattern's directory and the text every name opens and closes with.
    #[test]
    fn a_stand_in_is_written_as_the_word_its_surroundings_spell() {
        let each = Each::of("../sparql/qc/qc-*.sparql", &[]);
        let name = each.stand_in();
        assert!(name.starts_with("../sparql/qc/qc-") && name.ends_with(".sparql"));
        assert_eq!(placeheld(&name).unwrap(), "{each:path}");
        let file = name.rsplit('/').next().unwrap();
        assert_eq!(placeheld(&format!("-s {file}")).unwrap(), "-s {each:file}");
        let stem = file.strip_suffix(".sparql").unwrap();
        assert_eq!(placeheld(&format!("reports/x-{stem}.tsv")).unwrap(), "reports/x-{each:stem}.tsv");
        // What the wildcard matched, without the text the pattern opens with,
        // is none of the three.
        let matched = stem.strip_prefix("qc-").unwrap();
        assert!(placeheld(matched).is_err());
        assert!(placeheld(&format!("{name} {{each:file}}")).is_err());
        // And each word reads back as the same text.
        for text in [name.clone(), format!("-s {file}"), format!("reports/x-{stem}.tsv {name}")] {
            assert_eq!(stood_in(&placeheld(&text).unwrap(), &each), text);
        }
        assert_eq!(written_for("-d ../m/{each:file} {each:stem}", &each, "../sparql/qc/qc-a.b.sparql"), "-d ../m/qc-a.b.sparql qc-a.b");
    }

    /// An element that holds a stand-in is repeated for each name; one whose
    /// own text holds it is repeated whole, and its lists with it.
    #[test]
    fn an_element_is_repeated_for_each_name_and_stated_once() {
        let dir = scratch("expand", &["t/a.tsv", "t/b.tsv", "b/to-x.owl", "b/to-emap.owl"]);
        let tsv = Each::of("t/*.tsv", &[]);
        let bridges = Each::of("b/to-*.owl", &["emap.owl".to_string()]);
        let none = Each::of("none/*.txt", &[]);
        let stem = tsv.stand_in().replace("t/", "").replace(".tsv", "");
        let symbolic = json!({
            "targets": [
                { "target": format!("t/{stem}.owl"), "needs": [tsv.stand_in(), "edit.owl"], "steps": [{ "op": "merge", "inputs": [bridges.stand_in()] }] },
                { "target": "all", "needs": ["edit.owl", format!("t/{stem}.owl"), none.stand_in()] },
            ]
        });
        let mut resolved = symbolic.clone();
        expand(&mut resolved, Some(&dir)).unwrap();
        holds_none(&resolved).unwrap();
        assert_eq!(
            resolved,
            json!({
                "targets": [
                    { "target": "t/a.owl", "needs": ["t/a.tsv", "edit.owl"], "steps": [{ "op": "merge", "inputs": ["b/to-x.owl"] }] },
                    { "target": "t/b.owl", "needs": ["t/b.tsv", "edit.owl"], "steps": [{ "op": "merge", "inputs": ["b/to-x.owl"] }] },
                    { "target": "all", "needs": ["edit.owl", "t/a.owl", "t/b.owl"] },
                ]
            })
        );
        let mut file = symbolic.clone();
        state(&mut file).unwrap();
        assert_eq!(
            file,
            json!({
                "targets": [
                    { "each": "t/*.tsv", "as": {
                        "target": "t/{each:stem}.owl",
                        "needs": ["{each:path}", "edit.owl"],
                        "steps": [{ "op": "merge", "inputs": [{ "each": "b/to-*.owl", "excluding": ["emap.owl"], "as": "{each:path}" }] }],
                    } },
                    { "target": "all", "needs": [
                        "edit.owl",
                        { "each": "t/*.tsv", "as": "t/{each:stem}.owl" },
                        { "each": "none/*.txt", "as": "{each:path}" },
                    ] },
                ]
            })
        );
        read(&mut file);
        assert_eq!(file, symbolic);
        // A value that is no element of a list cannot be repeated.
        let mut alone = json!({ "edit_file": tsv.stand_in() });
        assert!(expand(&mut alone.clone(), Some(&dir)).is_err());
        assert!(state(&mut alone).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
