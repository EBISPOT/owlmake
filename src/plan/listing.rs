//! Which files there are of a pattern's names, and what a plan makes of each.
//!
//! A build may depend on the directory: on which files there are of a
//! pattern's names. A plan file states such a pattern and, once, what is made
//! from each name — an [`Each`] — and never the names. While a plan is being
//! worked out, one STAND-IN name takes the place of all the names a pattern
//! will give: the pattern's own literal text around a [`Mark`] that says which
//! pattern it stands for. A prerequisite, a path of a step or a target made
//! from a listed name holds the stand-in where the name would be.
//!
//! A pattern may be read in several places of one configuration, and each
//! READING is told from the others by a number in its mark. A target made
//! from one reading and a prerequisite made from the same reading go
//! together, name for name; a prerequisite made from another reading of the
//! same pattern is all its names, whichever name the target has.
//!
//! [`expand`] is the one place a stand-in becomes names: it reads the
//! directory ([`Each::names`], the one reader) and repeats, for each name,
//! the element of the plan that holds the stand-in. It runs when a plan is
//! resolved for an invocation, so a plan that is shown, listed or built names
//! every path, and a file added under a pattern is in the next invocation's
//! plan with no change to the plan file. [`state`] writes the elements that
//! hold a stand-in as the plan file states them (`each: PATTERN`, `as:` the
//! element with `{each:path}`, `{each:file}`, `{each:stem}` for the name, or
//! `{each:match}` for what the pattern's `*` stands for in it),
//! and [`read`] is its inverse.
//!
//! A list may also be the words a file holds ([`Each::of_words`]). What is made of those in
//! a step is made as the recipe is about to run ([`expand_words`]), since what the target
//! needs may be what writes the file; everywhere else they are read with the rest.

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use serde_json::Value;

/// A pattern whose names something is made from, and the names left out.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Each {
    /// A path from the build directory whose last part may hold `*`, `?` and
    /// `[…]`; a path with none of them names the one file, when it is there.
    ///
    /// Or a reference to a parameter (`{param:TSV}`) and nothing else, for a
    /// list of files a run gives: its names are the words of the run's value, in
    /// their order, whether or not the files are there.
    ///
    /// Or a file whose words are the names (`{words:names.txt}`), in their order.
    pub pattern: String,
    /// Texts a name must not hold: a name whose path holds one of them is
    /// left out. A `.` in a text stands for any one character.
    pub excluding: Vec<String>,
    /// Names left out as they are written. One that holds a `*` leaves out each name that has
    /// any text there.
    pub except: Vec<String>,
    /// Where there are any, the names that are one of these as they are written, and no
    /// others (`$(filter %.txt,$(TSV))`). One that holds a `*` takes each name that has any
    /// text there.
    pub matching: Vec<String>,
    /// A name that a run gives a parameter twice is there twice (`$+`).
    pub repeated: bool,
    /// The pattern is a prerequisite as a rule writes it (`out: src/*.txt`): it
    /// names folders as well as files, and where it names nothing it is a file
    /// of its own name, which is not there.
    pub required: bool,
    /// Its first name alone, or its last, once the ones left out are: a list of one name, or of
    /// none (`$(firstword $(wildcard *.in))`).
    pub only: Option<Only>,
}

/// Which one of a pattern's names is taken ([`Each::only`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Only {
    First,
    Last,
}

impl Only {
    /// The word a plan file writes for it.
    fn word(self) -> &'static str {
        match self {
            Only::First => "first",
            Only::Last => "last",
        }
    }

    fn read(word: &str) -> Option<Only> {
        [Only::First, Only::Last].into_iter().find(|only| only.word() == word)
    }

    /// `names` with nothing but the one it takes.
    fn of(only: Option<Only>, names: Vec<String>) -> Vec<String> {
        match only {
            None => names,
            Some(Only::First) => names.into_iter().take(1).collect(),
            Some(Only::Last) => names.into_iter().next_back().into_iter().collect(),
        }
    }
}

/// What stands in a text for the names of a pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub each: Each,
    /// Which reading of the pattern this is.
    pub reading: usize,
    /// It stands for the first of the names alone, where one name is taken
    /// of a list: one text, where there is such a name.
    pub first: bool,
    /// The words made for one name, where they are more than the word that
    /// holds this mark: how many stand before that word and how many after.
    pub before: usize,
    pub after: usize,
    /// Those words in their order, this one among them; a word that holds
    /// the stand-in is written [`HELD_WORD`]. A step that keeps them together
    /// is given them all for each name; one that took the name by itself, as
    /// the value of the option before it, is given the name.
    pub with: Vec<String>,
}

/// What [`Mark::with`] writes for a word that holds the stand-in.
const HELD_WORD: &str = "\u{0}";

/// What opens and closes a mark, parts its fields and the entries of a field,
/// and where the characters of a field are written: nothing a path, a pattern
/// or a command is made of, so that no reader of a name takes part of a mark
/// for a separator, an extension or a wildcard.
const OPEN: char = '\u{E000}';
const CLOSE: char = '\u{E001}';
const FIELD: char = '\u{E002}';
const ENTRY: char = '\u{E003}';
const WRITTEN_FROM: u32 = 0xE100;

/// The word a plan file writes for a listed name, for its last part, and for its last
/// part without the extension the pattern ends in.
pub const PATH: &str = "{each:path}";
pub const FILE: &str = "{each:file}";
pub const STEM: &str = "{each:stem}";
/// The word for what the pattern's wildcards stand for in the name: `fr`, where the pattern
/// is `tables/hp-*.babelon.tsv` and the name `tables/hp-fr.babelon.tsv`.
pub const MATCH: &str = "{each:match}";

/// The words of [`PATH`] and the others, each of which a text may hold for a name.
const WORDS: [&str; 4] = [PATH, FILE, STEM, MATCH];

/// What a file name may stand straight after in a text, besides whitespace.
const OPENS_A_WORD: [char; 10] = ['\'', '"', '(', ')', ';', ',', '<', '>', '|', '`'];

fn written(text: &str) -> String {
    text.chars().map(|c| char::from_u32(WRITTEN_FROM + c as u32).unwrap_or(c)).collect()
}

fn unwritten(text: &str) -> String {
    text.chars().map(|c| char::from_u32((c as u32).wrapping_sub(WRITTEN_FROM)).unwrap_or(c)).collect()
}

/// How a pattern that is a parameter's value is written once a run has given
/// it ([`give`]): this, each name on a line of its own, and `}`.
const GIVEN: &str = "{names:";

/// How a pattern that is the words of a file is written: this, the file and `}`.
const WORDS_OPEN: &str = "{words:";

impl Each {
    pub fn of(pattern: &str, excluding: &[String]) -> Each {
        Each { pattern: pattern.to_string(), excluding: excluding.to_vec(), except: Vec::new(), matching: Vec::new(), repeated: false, required: false, only: None }
    }

    /// The pattern `pattern` as a prerequisite of a rule.
    pub fn required(pattern: &str) -> Each {
        Each { required: true, ..Each::of(pattern, &[]) }
    }

    /// The names a run gives the parameter `name`.
    pub fn of_parameter(name: &str) -> Each {
        Each::of(&super::param_ref(name), &[])
    }

    /// The parameter whose value the names are.
    pub fn parameter(&self) -> Option<&str> {
        let name = self.pattern.strip_prefix(super::PARAM_REF_OPEN)?.strip_suffix('}')?;
        super::is_parameter_name(name).then_some(name)
    }

    /// The words of `file`, a path from the build directory, none where it is not there.
    pub fn of_words(file: &str) -> Each {
        Each::of(&format!("{WORDS_OPEN}{file}}}"), &[])
    }

    /// The file whose words the names are.
    pub fn words_of(&self) -> Option<&str> {
        self.pattern.strip_prefix(WORDS_OPEN)?.strip_suffix('}')
    }

    /// Whether the names are the words of something, so that no text of one is known.
    pub fn is_a_list_of_words(&self) -> bool {
        self.parameter().or(self.given()).or(self.words_of()).is_some()
    }

    /// The names a run gave that parameter ([`give`]).
    fn given(&self) -> Option<&str> {
        self.pattern.strip_prefix(GIVEN)?.strip_suffix('}')
    }

    /// The pattern's directory as it writes it, and the text of its last
    /// part that every name opens with and closes with. A pattern that is one
    /// plain path closes with that path's extension.
    fn literal_parts(&self) -> (&str, &str, &str) {
        // A name a run or a file gives opens and closes with no text known before.
        if self.is_a_list_of_words() {
            return ("", "", "");
        }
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

    /// The name that stands for every name of this pattern while a plan is
    /// worked out, as the `reading`-th reading of a pattern.
    pub fn stand_in(&self, reading: usize) -> String {
        let (within, opens, closes) = self.literal_parts();
        let mark = Mark { each: self.clone(), reading, first: false, before: 0, after: 0, with: Vec::new() };
        format!("{within}{opens}{}{closes}", mark.text())
    }

    /// The text that stands for the first of the pattern's names where one is taken of them:
    /// the `reading`-th reading of the pattern.
    pub fn first_name(&self, reading: usize) -> String {
        remarked(&self.stand_in(reading), &mut |mark| mark.first = true)
    }

    /// The files there are of the pattern's names under `dir`, in byte order,
    /// without the ones left out. A pattern gives a build files: a directory
    /// among its names is refused, but for a [`Each::required`] one.
    pub fn names_under(&self, dir: Option<&Path>) -> Result<Vec<String>> {
        Ok(Only::of(self.only, self.all_names_under(dir)?))
    }

    /// [`Each::names_under`], of every name whichever it takes.
    fn all_names_under(&self, dir: Option<&Path>) -> Result<Vec<String>> {
        let is_left = |name: &String| {
            let like = |out: &String| is_like(out, name);
            !self.excluding.iter().any(|text| holds(name, text))
                && !self.except.iter().any(like)
                && (self.matching.is_empty() || self.matching.iter().any(like))
        };
        if let Some(names) = self.given() {
            return Ok(names.lines().map(str::to_string).filter(is_left).collect());
        }
        if let Some(name) = self.parameter() {
            bail!("internal: the names `{name}` gives were asked for before a run gave them");
        }
        if let Some(file) = self.words_of() {
            let path = dir.map_or_else(|| PathBuf::from(file), |dir| dir.join(file));
            return match std::fs::read(&path) {
                Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).split_whitespace().map(str::to_string).filter(is_left).collect()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
                Err(e) => Err(anyhow::Error::new(e).context(format!("reading the names in {}", path.display()))),
            };
        }
        let mut names = matching(&self.pattern, dir);
        if self.required && names.is_empty() {
            return Ok(vec![self.pattern.clone()]);
        }
        names.retain(is_left);
        if self.required {
            return Ok(names);
        }
        let is_dir = |name: &String| dir.map_or_else(|| Path::new(name).is_dir(), |d| d.join(name).is_dir());
        if let Some(directory) = names.iter().find(|name| is_dir(name)) {
            bail!(
                "`{directory}` is a directory, and {} gives a build the files it names: a step is given \
                 a file for each of them",
                self.shown()
            );
        }
        Ok(names)
    }

    /// Whether a file at `path` would be one of this pattern's names: the
    /// pattern stands for it and it is not left out.
    ///
    /// Which names a run gives is not known before it does, and which a file holds not
    /// before it is read.
    pub fn would_name(&self, path: &str) -> bool {
        if self.is_a_list_of_words() {
            return false;
        }
        let plain = |p: &str| p.strip_prefix("./").unwrap_or(p).to_string();
        let (path, pattern) = (plain(path), plain(&self.pattern));
        let split = |p: &str| match p.rfind('/') {
            Some(i) => (p[..=i].to_string(), p[i + 1..].to_string()),
            None => (String::new(), p.to_string()),
        };
        let ((within, last), (dir, name)) = (split(&pattern), split(&path));
        let hidden = name.starts_with('.') && !last.starts_with('.');
        let like = |n: &String| plain(n) == path || (n.contains('*') && glob_matches(plain(n).as_bytes(), path.as_bytes()));
        within == dir
            && !hidden
            && glob_matches(last.as_bytes(), name.as_bytes())
            && !self.excluding.iter().any(|text| holds(&path, text))
            && !self.except.iter().any(like)
            && (self.matching.is_empty() || self.matching.iter().any(like))
    }

    /// What stands between the opening and the closing text in `name`, one
    /// of this pattern's names.
    fn between<'n>(&self, name: &'n str) -> &'n str {
        let (within, opens, closes) = self.literal_parts();
        let from = (within.len() + opens.len()).min(name.len());
        let to = name.len().saturating_sub(closes.len()).max(from);
        &name[from..to]
    }

    /// The name of this pattern that holds `between` where the pattern is
    /// wild: the pattern's directory and the text every name opens and closes
    /// with, around it.
    pub fn name_holding(&self, between: &str) -> String {
        let (within, opens, closes) = self.literal_parts();
        format!("{within}{opens}{between}{closes}")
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
        let mut out = self.words_of().map_or_else(|| format!("`{}`", self.pattern), |file| format!("the words of `{file}`"));
        if !self.excluding.is_empty() {
            out.push_str(&format!(" without the names holding `{}`", self.excluding.join("`, `")));
        }
        if !self.except.is_empty() {
            out.push_str(&format!(" except `{}`", self.except.join("`, `")));
        }
        if !self.matching.is_empty() {
            out.push_str(&format!(" that are `{}`", self.matching.join("`, `")));
        }
        if let Some(only) = self.only {
            out = format!("the {} of {out}", only.word());
        }
        out
    }
}

impl Mark {
    fn text(&self) -> String {
        let entries = |texts: &[String]| texts.iter().map(|t| written(t)).collect::<Vec<_>>().join(&ENTRY.to_string());
        let fields = [
            written(&self.each.pattern),
            entries(&self.each.excluding),
            entries(&self.each.except),
            written(&self.reading.to_string()),
            written(if self.first { "first" } else { "" }),
            written(&self.before.to_string()),
            written(&self.after.to_string()),
            entries(&self.with),
            written(if self.each.required { "required" } else { "" }),
            written(self.each.only.map_or("", Only::word)),
            entries(&self.each.matching),
            written(if self.each.repeated { "repeated" } else { "" }),
        ];
        format!("{OPEN}{}{CLOSE}", fields.join(&FIELD.to_string()))
    }

    /// Whether `other` is the same reading of the same pattern.
    fn same_reading(&self, other: &Mark) -> bool {
        self.reading == other.reading && self.each == other.each && self.first == other.first
    }
}

/// Whether `text` holds a stand-in.
pub fn holds_stand_in(text: &str) -> bool {
    text.contains(OPEN)
}

/// The text before the first mark in `text`, the mark, and the text after it.
fn next_mark(text: &str) -> Option<(&str, Mark, &str)> {
    let open = text.find(OPEN)?;
    let close = open + text[open..].find(CLOSE)?;
    let body = &text[open + OPEN.len_utf8()..close];
    let mut fields = body.split(FIELD);
    let list = |field: Option<&str>| -> Vec<String> {
        field.unwrap_or("").split(ENTRY).filter(|e| !e.is_empty()).map(unwritten).collect()
    };
    let pattern = unwritten(fields.next().unwrap_or(""));
    let mut each = Each { excluding: list(fields.next()), except: list(fields.next()), ..Each::of(&pattern, &[]) };
    let number = |field: Option<&str>| unwritten(field.unwrap_or("")).parse::<usize>().unwrap_or(0);
    let reading = number(fields.next());
    let first = unwritten(fields.next().unwrap_or("")) == "first";
    let (before, after) = (number(fields.next()), number(fields.next()));
    let with = list(fields.next());
    each.required = unwritten(fields.next().unwrap_or("")) == "required";
    each.only = Only::read(&unwritten(fields.next().unwrap_or("")));
    each.matching = list(fields.next());
    each.repeated = unwritten(fields.next().unwrap_or("")) == "repeated";
    Some((&text[..open], Mark { each, reading, first, before, after, with }, &text[close + CLOSE.len_utf8()..]))
}

/// The marks `text` holds, in the order it holds them.
pub fn marks(text: &str) -> Vec<Mark> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((_, mark, after)) = next_mark(rest) {
        out.push(mark);
        rest = after;
    }
    out
}

/// `text` with each mark it holds as `change` leaves it.
pub fn remarked(text: &str, change: &mut dyn FnMut(&mut Mark)) -> String {
    if !holds_stand_in(text) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, mut mark, after)) = next_mark(rest) {
        out.push_str(before);
        change(&mut mark);
        out.push_str(&mark.text());
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `text` with each reading it holds given a number `fresh` makes, one for
/// each reading: the text as another place of a configuration takes it, where
/// what it lists is listed again.
pub fn read_again(text: &str, fresh: &mut dyn FnMut() -> usize) -> String {
    read_again_but(text, &[], fresh)
}

/// [`read_again`], but for the readings `kept`, which stay the ones they are.
pub fn read_again_but(text: &str, kept: &[usize], fresh: &mut dyn FnMut() -> usize) -> String {
    let mut given: Vec<(usize, usize)> = Vec::new();
    remarked(text, &mut |mark| {
        if kept.contains(&mark.reading) {
            return;
        }
        let new = match given.iter().find(|(old, _)| *old == mark.reading) {
            Some((_, new)) => *new,
            None => {
                let new = fresh();
                given.push((mark.reading, new));
                new
            }
        };
        mark.reading = new;
    })
}

/// `text` with nothing in it to say which readings of its patterns it holds:
/// the same for two texts that stand for the same names.
pub fn of_any_reading(text: &str) -> String {
    remarked(text, &mut |mark| mark.reading = 0)
}

/// Whether `a` and `b`, a prerequisite each of two lists gives one target, are
/// one prerequisite: the same text, or one made from the names of the same
/// pattern. Each list numbers its own readings of a pattern, and leaves out of
/// it the names that stand before it in that list, so neither says which it is.
pub fn same_prerequisite(a: &str, b: &str) -> bool {
    in_any_list(a) == in_any_list(b)
}

/// `text`, a prerequisite, with nothing in it to say which list it stands in
/// ([`same_prerequisite`]).
pub fn in_any_list(text: &str) -> String {
    remarked(text, &mut |mark| {
        mark.reading = 0;
        mark.each.except.clear();
        mark.each.matching.clear();
        mark.each.repeated = false;
    })
}

/// `text` with every stand-in standing for the first of its names alone.
pub fn first_of(text: &str) -> String {
    remarked(text, &mut |mark| {
        mark.first = true;
        mark.before = 0;
        mark.after = 0;
        mark.with.clear();
    })
}

/// Whether `text` holds a stand-in for each name of a listing that is no part
/// of the name of `target`: one a rule of `target` takes all the names of.
pub fn names_a_listing_for(text: &str, target: &str) -> bool {
    let own = marks(target);
    marks(text).iter().any(|m| !m.first && !own.iter().any(|o| o.reading == m.reading && o.each == m.each))
}

/// `word`, which stands for something made of each name of a pattern, for the one name of it
/// that `only` takes. `None` where it is no such word, is made of several names at once, or
/// goes with other words for each.
pub fn one_of(word: &str, only: Only) -> Option<String> {
    let mut held = marks(word).into_iter();
    let (mark, None) = (held.next()?, held.next()) else { return None };
    let of_a_file = mark.each.words_of().is_some();
    let is_one = mark.first || mark.each.required || of_a_file || !mark.with.is_empty();
    let is_it = mark.each.only.is_none() && !is_one;
    is_it.then(|| remarked(word, &mut |mark| mark.each.only = Some(only)))
}

/// The first prerequisite of `target` as a step names it: where it stands
/// for the names of a listing, the first of them alone.
pub fn first_prerequisite(first: &str, target: &str) -> String {
    match names_a_listing_for(first, target) {
        true => first_of(first),
        false => first.to_string(),
    }
}

/// `text` with the stand-ins that could name `name` leaving it out.
pub fn leaving_out(text: &str, name: &str) -> String {
    remarked(text, &mut |mark| {
        if mark.each.would_name(name) {
            mark.each = mark.each.without(name);
        }
    })
}

/// `word`, which stands for something made of each name of a listing, for the names alone that
/// make another word than one `pre%suf` fits, or than `pre` where there is no `suf`. `None`
/// where a name does not say so by the text it holds itself.
pub fn made_of_others(word: &str, pre: &str, suf: Option<&str>) -> Option<String> {
    let (opens, of, closes) = around(word)?;
    // Which name is taken of a list is so before any is left out here.
    if of.each.only.is_some() {
        return None;
    }
    let holds = match suf {
        None => pre.strip_prefix(opens)?.strip_suffix(closes)?.to_string(),
        Some(suf) => {
            let from = if opens.starts_with(pre) { "" } else { pre.strip_prefix(opens)? };
            let to = if closes.ends_with(suf) { "" } else { suf.strip_suffix(closes)? };
            // Text that may reach from the name into what stands beside it says nothing of the
            // name alone.
            let ends = |k: &usize| closes.is_char_boundary(*k) && from.ends_with(&closes[..*k]);
            let starts = |k: &usize| opens.is_char_boundary(opens.len() - k) && to.starts_with(&opens[opens.len() - k..]);
            if (1..=closes.len()).any(|k| ends(&k)) || (1..=opens.len()).any(|k| starts(&k)) {
                return None;
            }
            format!("{from}*{to}")
        }
    };
    let one_text = |text: &str| !text.contains(['?', '[']) && text.matches('*').count() == usize::from(suf.is_some());
    if of.first || !one_text(&holds) {
        return None;
    }
    let out = of.each.name_holding(&holds);
    Some(remarked(word, &mut |mark| {
        if mark.same_reading(&of) {
            mark.each = mark.each.without(&out);
        }
    }))
}

/// `text` with the words of a file taken as one name, which is what the file holds
/// ([`crate::plan::file_ref`]). What stands for the first of them, or for some, stays.
pub fn words_as_one_name(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, mark, after)) = next_mark(rest) {
        out.push_str(before);
        match mark.each.words_of().filter(|_| !mark.first && mark.each.except.is_empty() && mark.each.matching.is_empty()) {
            Some(file) => out.push_str(&crate::plan::file_ref(file)),
            None => out.push_str(&rest[before.len()..rest.len() - after.len()]),
        }
        rest = after;
    }
    out + rest
}

/// The words made for one name, each stand-in among them saying how many of
/// the words stand before its own and how many after. An error where the
/// words hold more than one reading, or a stand-in that already says so of
/// other words.
pub fn as_one_unit(words: &[&str]) -> Result<Vec<String>> {
    let held: Vec<Mark> = words.iter().flat_map(|w| marks(w)).filter(|m| !m.first).collect();
    let Some(one) = held.first() else { return Ok(words.iter().map(|w| w.to_string()).collect()) };
    if held.iter().any(|m| !m.same_reading(one)) {
        bail!("the words made for one name hold the names of another listing too: `{}`", shown(&words.join(" ")));
    }
    if held.iter().any(|m| m.before + m.after > 0) {
        bail!("words made for one name are made again into several: `{}`", shown(&words.join(" ")));
    }
    let with: Vec<String> = words
        .iter()
        .map(|word| if marks(word).iter().any(|m| !m.first) { HELD_WORD.to_string() } else { word.to_string() })
        .collect();
    Ok(words
        .iter()
        .enumerate()
        .map(|(n, word)| {
            remarked(word, &mut |mark| {
                if !mark.first {
                    mark.before = n;
                    mark.after = words.len() - 1 - n;
                    mark.with = with.clone();
                }
            })
        })
        .collect())
}

/// Whether two words, one of which holds a stand-in or both, could be one name: neither
/// opens nor closes with text the other does not.
pub fn could_name_one(a: &str, b: &str) -> bool {
    let plain = |p: &str| p.strip_prefix("./").unwrap_or(p).to_string();
    // A word that holds no stand-in is the one name it has.
    let ends = |p: &str| {
        let (opens, closes) = literal_ends(p);
        let is_a_name = !holds_stand_in(p);
        (plain(opens), if is_a_name { plain(p) } else { closes.to_string() }, is_a_name)
    };
    let ((a_opens, a_closes, a_is_a_name), (b_opens, b_closes, b_is_a_name)) = (ends(a), ends(b));
    let holds = |name: &str, opens: &str, closes: &str| name.len() >= opens.len() + closes.len();
    (a_opens.starts_with(&b_opens) || b_opens.starts_with(&a_opens))
        && (a_closes.ends_with(&b_closes) || b_closes.ends_with(&a_closes))
        && (!a_is_a_name || b_is_a_name || holds(&a_opens, &b_opens, &b_closes))
        && (!b_is_a_name || a_is_a_name || holds(&b_opens, &a_opens, &a_closes))
}

/// The prerequisites `words` of `target` as a build takes them: each file
/// once, at the place it is first named, and never the target itself.
///
/// A stand-in leaves out the target and every file named before it, and a
/// reading of a pattern already read is dropped. An error where which of two
/// places names a file first depends on the files there are: a file named
/// after a pattern that may name it, or two patterns that may name one file.
pub fn prerequisites(words: &[String], target: &str) -> Result<Vec<String>> {
    let own = marks(target);
    let listed = |word: &str| -> Option<Mark> {
        marks(word).into_iter().find(|m| !m.first && !own.iter().any(|o| o.same_reading(m)))
    };
    // Whether the word `made` is the names of `mark`'s pattern as they are,
    // and whether some file of the pattern could make it the name `name`.
    let names_of_pattern = |made: &str, mark: &Mark| unread(made) == mark.each.stand_in(0);
    let could_be = |made: &str, mark: &Mark, name: &str| -> bool {
        let plain = |p: &str| p.strip_prefix("./").unwrap_or(p).to_string();
        let (opens, closes) = literal_ends(made);
        let (opens, name) = (plain(opens), plain(name));
        name.len() >= opens.len() + closes.len()
            && name.starts_with(&opens)
            && name.ends_with(closes)
            && (!names_of_pattern(made, mark) || mark.each.would_name(&name))
    };
    let mut out: Vec<String> = Vec::new();
    for word in words {
        let Some(mark) = listed(word) else {
            if out.contains(word) {
                continue;
            }
            // The one name a run gives a parameter is no list, and a target may need a file twice.
            let is_a_list = |mark: &Mark| mark.each.parameter().is_none();
            if let Some(before) = out.iter().find(|w| listed(w).is_some_and(|m| is_a_list(&m) && could_be(w, &m, word))) {
                bail!(
                    "`{}` is named after `{}`, which names it too when the file is there: where it stands \
                     among the prerequisites of `{}` would depend on the files there are",
                    shown(word),
                    shown(before),
                    shown(target)
                );
            }
            out.push(word.clone());
            continue;
        };
        // The target is no prerequisite of itself, and a name the list holds
        // already stands where it stood: the pattern leaves each of them out.
        let (mut word, mut mark) = (word.clone(), mark);
        let named_before: Vec<&str> = out.iter().filter(|w| listed(w).is_none()).map(String::as_str).collect();
        for name in std::iter::once(target).chain(named_before) {
            if !could_be(&word, &mark, name) {
                continue;
            }
            if !names_of_pattern(&word, &mark) || holds_stand_in(name) {
                bail!(
                    "`{}` among the prerequisites of `{}` may be `{}`, which is {}: whether it is would \
                     depend on the files there are",
                    shown(&word),
                    shown(target),
                    shown(name),
                    if name == target { "the target" } else { "named before it" }
                );
            }
            word = leaving_out(&word, name);
            mark = listed(&word).unwrap_or(mark);
        }
        let mut repeated = false;
        for before in &out {
            if listed(before).is_none() {
                continue;
            }
            let same = unread(before) == unread(&word);
            repeated |= same;
            if !same && could_name_one(before, &word) {
                bail!(
                    "`{}` and `{}` may name one file, and which names it first among the prerequisites \
                     of `{}` would depend on the files there are",
                    shown(before),
                    shown(&word),
                    shown(target)
                );
            }
        }
        if !repeated {
            out.push(word);
        }
    }
    Ok(out)
}

/// The text of `word` before its stand-in and after it, with the stand-in's
/// mark, where `word` holds exactly one: what every name it stands for opens
/// with and closes with.
pub fn around(word: &str) -> Option<(&str, Mark, &str)> {
    let (before, mark, after) = next_mark(word)?;
    (!holds_stand_in(after)).then_some((before, mark, after))
}

/// The text of `word` before its first stand-in and after its last: what
/// every name it stands for opens with and closes with.
pub fn literal_ends(word: &str) -> (&str, &str) {
    match (word.find(OPEN), word.rfind(CLOSE)) {
        (Some(open), Some(close)) => (&word[..open], &word[close + CLOSE.len_utf8()..]),
        _ => (word, ""),
    }
}

/// Whether `word` holds a stand-in for each name of a pattern, as against
/// one for the first of its names alone.
pub fn stands_for_each(word: &str) -> bool {
    marks(word).iter().any(|m| !m.first)
}

/// Whether the words `word` stands for are in the order of the names each is made of: the text
/// behind what the pattern's wildcards stand for is the text the pattern closes with. Behind
/// another, `a-x` and `a` are made of `a-x.tsv` and `a.tsv`, in the order of those.
pub fn is_in_the_order_of_its_names(word: &str) -> bool {
    let marks = marks(word);
    let behind = literal_ends(word).1;
    marks.iter().all(|mark| mark.first || (marks.len() == 1 && mark.each.literal_parts().2 == behind))
}

/// `text` as it reads where every pattern it holds a stand-in of names a
/// file: each stand-in as the pattern, which is one word that is not empty.
pub fn where_named(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, mark, after)) = next_mark(rest) {
        out.push_str(before);
        out.push_str(&mark.each.pattern);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `text` as a message shows it: each stand-in as its pattern.
pub fn shown(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, mark, after)) = next_mark(rest) {
        out.push_str(before);
        out.push_str(&format!("<{} of {}>", if mark.first { "the first" } else { "each" }, mark.each.pattern));
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `text` with the stand-ins of the reading `of` given the name `name`.
fn named(text: &str, of: &Mark, name: &str) -> String {
    if !holds_stand_in(text) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, mark, after)) = next_mark(rest) {
        out.push_str(before);
        if mark.same_reading(of) {
            out.push_str(of.each.between(name));
        } else {
            out.push_str(&mark.text());
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// What a target's steps take for the first of a pattern's names where the
/// pattern names no file. The first of the names a prerequisite is made from
/// is the target's first prerequisite, so with none of them it is the first
/// prerequisite there is.
#[derive(Default)]
struct Prerequisites {
    /// Each prerequisite made from the names of a pattern that names no
    /// file, written as the first of them is, its readings aside.
    of_no_name: Vec<String>,
    /// The first prerequisite there is with every pattern read, the
    /// order-only ones aside.
    first: Option<String>,
}

impl Prerequisites {
    /// The prerequisites of the target or branch `fields` states.
    fn of(fields: &serde_json::Map<String, Value>, dir: Option<&Path>) -> Result<Prerequisites> {
        let listed = |key: &str| -> Result<Vec<String>> {
            let Some(mut list) = fields.get(key).cloned() else { return Ok(Vec::new()) };
            expand_among(&mut list, dir, &Prerequisites::default(), When::Resolved)?;
            let names = list.as_array().into_iter().flatten().filter_map(|n| n.as_str().map(str::to_string));
            Ok(names.collect())
        };
        let order_only = listed("order_only")?;
        let first = listed("needs")?.into_iter().find(|n| !order_only.contains(n));
        let mut of_no_name = Vec::new();
        for need in fields.get("needs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            let each: Vec<Mark> = marks(need).into_iter().filter(|m| !m.first).collect();
            let mut none = !each.is_empty();
            for mark in &each {
                none = none && mark.each.names_under(dir)?.is_empty();
            }
            if none {
                of_no_name.push(unread(&first_of(need)));
            }
        }
        Ok(Prerequisites { of_no_name, first })
    }

    /// `text` where it holds, for `mark`, the first of the names of a
    /// prerequisite made from none: that prerequisite as the text spells it.
    fn made_of_no_name(&self, text: &str, mark: &Mark) -> Option<String> {
        self.of_no_name
            .iter()
            .map(|made| remarked(made, &mut |m| m.reading = mark.reading))
            .find(|made| text.contains(made.as_str()))
    }
}

/// `text` with every reading it holds numbered alike.
fn unread(text: &str) -> String {
    remarked(text, &mut |mark| mark.reading = 0)
}

/// `text` with each stand-in for the first of a pattern's names given that
/// name, and where the pattern names no file the first prerequisite `among`
/// gives in place of the one made from it, or nothing where the target has
/// no prerequisite left, as its first prerequisite is then nothing. An error
/// where the text is made from the first name of another listing that names
/// none.
fn first_named(text: &str, dir: Option<&Path>, among: &Prerequisites, when: When) -> Result<String> {
    let mut out = text.to_string();
    while let Some(mark) = marks(&out).into_iter().find(|m| m.first && !when.leaves(m)) {
        if let Some(name) = mark.each.names_under(dir)?.into_iter().next() {
            out = named(&out, &mark, &name);
            continue;
        }
        match (among.made_of_no_name(&out, &mark), &among.first) {
            (Some(made), Some(first)) => out = out.replace(&made, first),
            (Some(made), None) => out = out.replace(&made, ""),
            _ => bail!(
                "`{}` is made from the first of the files {} names, and there is none",
                shown(text),
                mark.each.shown()
            ),
        }
    }
    Ok(out)
}

/// Whether `text` is made from the first of the names of a pattern that names
/// no file, and `among` gives no prerequisite in place of the one made from it.
fn names_nothing(text: &str, dir: Option<&Path>, among: &Prerequisites) -> Result<bool> {
    let Some(mark) = marks(text).into_iter().find(|m| m.first) else { return Ok(false) };
    Ok(mark.each.names_under(dir)?.is_empty()
        && (among.first.is_none() || among.made_of_no_name(text, &mark).is_none()))
}

/// `text` with the stand-ins of the reading `of` written as the plan file
/// writes a listed name: its path, its last part, or its last part without
/// the extension the pattern ends in — whichever the text around it spells —
/// and what the pattern's wildcards stand for in it where that text spells none
/// of them. An error where the text holds one of those words already.
fn placeheld(text: &str, of: &Mark) -> Result<String> {
    if !marks(text).iter().any(|m| m.same_reading(of)) {
        return Ok(text.to_string());
    }
    if WORDS.iter().any(|word| text.contains(word)) {
        bail!("`{}` holds a word a plan file writes for a listed name", shown(text));
    }
    let each = &of.each;
    let (within, opens, closes) = each.literal_parts();
    let whole = format!("{within}{opens}");
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, mark, after)) = next_mark(rest) {
        if !mark.same_reading(of) {
            out.push_str(before);
            out.push_str(&mark.text());
            rest = after;
            continue;
        }
        // The whole name where it opens a word; where more of a path stands
        // before it, the directory as it is written and the name's last part,
        // so that the word is one path wherever the plan file is read from.
        let opens_a_word = |at: usize| {
            before[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || OPENS_A_WORD.contains(&c))
        };
        // The word a run or a file gives is no path until then, and stands as it is given.
        let (cut, word, skip) = if each.is_a_list_of_words() {
            (0, PATH, 0)
        } else if before.ends_with(&whole)
            && after.starts_with(closes)
            && opens_a_word(before.len() - whole.len())
        {
            (whole.len(), PATH, closes.len())
        } else if before.ends_with(opens) && after.starts_with(closes) {
            (opens.len(), FILE, closes.len())
        } else if let Some(stem) = each.closing_stem().filter(|stem| before.ends_with(opens) && after.starts_with(stem)) {
            (opens.len(), STEM, stem.len())
        } else {
            (0, MATCH, 0)
        };
        out.push_str(&before[..before.len() - cut]);
        out.push_str(word);
        rest = &after[skip..];
    }
    out.push_str(rest);
    Ok(out)
}

/// `text` as a plan file wrote it under `of`, with the stand-in for each of
/// the words for a name.
fn stood_in(text: &str, of: &Mark) -> String {
    let (within, opens, closes) = of.each.literal_parts();
    let mark = of.text();
    let stem = of.each.closing_stem().unwrap_or(closes);
    text.replace(PATH, &format!("{within}{opens}{mark}{closes}"))
        .replace(FILE, &format!("{opens}{mark}{closes}"))
        .replace(STEM, &format!("{opens}{mark}{stem}"))
        .replace(MATCH, &mark)
}

/// `text`, a word a plan file writes for each name of `each`, with a stand-in
/// of the `reading`-th reading of the pattern for the name: the word as a
/// plan that is being worked out holds it, for every name at once.
pub fn standing_in(text: &str, each: &Each, reading: usize) -> String {
    let of = Mark { each: each.clone(), reading, first: false, before: 0, after: 0, with: Vec::new() };
    stood_in(text, &of)
}

/// `text` without the marks it holds: what it is made of besides the names
/// the marks stand for.
pub fn unmarked(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, _, after)) = next_mark(rest) {
        out.push_str(before);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// One of a pattern's names as a text of a plan file writes it: `text` with
/// the words for one given `name`.
pub fn written_for(text: &str, each: &Each, name: &str) -> String {
    let of = Mark { each: each.clone(), reading: 0, first: false, before: 0, after: 0, with: Vec::new() };
    named(&stood_in(text, &of), &of, name)
}

/// The words `words` as a plan file states them where they are what a build
/// lists when a recipe runs: a word that holds no stand-in as it is, and the
/// words made for each name of a pattern as that pattern and those words,
/// with the words for the name.
///
/// A stand-in of one of the readings `own` is no listing of the recipe's: it
/// is part of the name of the target the recipe makes, and stays in the word.
pub fn stated_words(words: &[String], own: &[Mark]) -> Result<Vec<(Option<Each>, Vec<String>)>> {
    let items: Vec<Value> = words.iter().map(|w| Value::String(w.clone())).collect();
    let spans: Vec<Option<Span>> = spans(&items)?
        .into_iter()
        .map(|span| span.filter(|span| !own.iter().any(|o| o.same_reading(&span.mark))))
        .collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < items.len() {
        match &spans[at] {
            Some(span) => {
                let unit = words[span.start..=span.end]
                    .iter()
                    .map(|w| placeheld(w, &span.mark))
                    .collect::<Result<Vec<String>>>()?;
                out.push((Some(span.mark.each.clone()), unit));
                at = span.end + 1;
            }
            None => {
                if let Some(mark) = marks(&words[at]).iter().find(|m| !own.iter().any(|o| o.same_reading(m))) {
                    bail!(
                        "`{}` takes the first of the names of {}, which a build cannot list for a recipe",
                        shown(&words[at]),
                        mark.each.shown()
                    );
                }
                out.push((None, vec![words[at].clone()]));
                at += 1;
            }
        }
    }
    Ok(out)
}

/// The sequences of a plan document whose elements are what a build lists
/// when a recipe runs: an `each` there is read then, and is none of the
/// elements [`expand`], [`state`] and [`read`] work on.
pub fn holds_capture_sources(key: &str) -> bool {
    matches!(key, "commands" | "captures")
}

/// The marks `value` holds outside any sequence within it, other than those
/// for the first of a pattern's names: the ones the value itself is made
/// from, as against an element of a list it holds.
fn own(value: &Value, out: &mut Vec<Mark>) {
    match value {
        Value::String(s) => out.extend(marks(s).into_iter().filter(|m| !m.first)),
        Value::Object(fields) => {
            for (key, v) in fields {
                if !holds_capture_sources(key) {
                    own(v, out)
                }
            }
        }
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

/// [`each_string`], leaving alone what an `each` within `value` states: the
/// words written there for a name are that pattern's.
fn each_string_of_its_own(value: &mut Value, change: &mut dyn FnMut(&str) -> Result<String>) -> Result<()> {
    if stated(value).is_some() {
        return Ok(());
    }
    match value {
        Value::String(s) => *s = change(s)?,
        Value::Array(items) => items.iter_mut().try_for_each(|v| each_string_of_its_own(v, change))?,
        Value::Object(fields) => fields.values_mut().try_for_each(|v| each_string_of_its_own(v, change))?,
        _ => {}
    }
    Ok(())
}

/// Whether `value` holds a stand-in of the reading `of` within an `each` it
/// states.
fn holds_within_a_stated_each(value: &Value, of: &Mark, within: bool) -> bool {
    let within = within || stated(value).is_some();
    match value {
        Value::String(s) => within && marks(s).iter().any(|m| m.same_reading(of)),
        Value::Array(items) => items.iter().any(|v| holds_within_a_stated_each(v, of, within)),
        Value::Object(fields) => fields.values().any(|v| holds_within_a_stated_each(v, of, within)),
        _ => false,
    }
}

/// The elements of a sequence that are made for each name of one reading:
/// the element that holds its stand-in, and the words before and after it
/// that the stand-in says are made with it.
#[derive(Clone)]
struct Span {
    start: usize,
    end: usize,
    mark: Mark,
}

/// For each element of `items`, the span it is part of, when it is part of
/// one. An error where an element is made from two readings, or where the
/// words a stand-in says are made with it are not there or are another
/// reading's too.
fn spans(items: &[Value]) -> Result<Vec<Option<Span>>> {
    let mut out: Vec<Option<Span>> = vec![None; items.len()];
    for (at, item) in items.iter().enumerate() {
        let mut held = Vec::new();
        own(item, &mut held);
        let Some(mark) = held.first().cloned() else { continue };
        if let Some(other) = held.iter().find(|m| !m.same_reading(&mark)) {
            bail!(
                "one element is made from the names of two listings, {} and {}: `{}`",
                mark.each.shown(),
                other.each.shown(),
                shown(&item.to_string())
            );
        }
        let (mut before, mut after) = match item {
            Value::String(_) => (mark.before, mark.after),
            _ => (0, 0),
        };
        if before + after > 0 {
            // The words made with it stand around it as they were made, or
            // none of them does: the step took the name by itself.
            let there = |offset: usize| -> bool {
                let Some(Value::String(word)) = (at + offset).checked_sub(before).and_then(|n| items.get(n)) else {
                    return false;
                };
                match mark.with.get(offset).map(String::as_str) {
                    Some(HELD_WORD) | None => marks(word).iter().any(|m| m.same_reading(&mark)),
                    Some(made) => word == made,
                }
            };
            let others: Vec<usize> = (0..=before + after).filter(|offset| *offset != before).collect();
            match others.iter().filter(|offset| there(**offset)).count() {
                0 => (before, after) = (0, 0),
                n if n == others.len() => {}
                _ => bail!(
                    "the words made for each name of {} do not stand together where a step takes them: `{}`",
                    mark.each.shown(),
                    shown(&item.to_string())
                ),
            }
        }
        let span = Span { start: at - before, end: at + after, mark };
        for covered in span.start..=span.end {
            match &out[covered] {
                Some(there) if there.start == span.start && there.end == span.end && there.mark.same_reading(&span.mark) => {}
                Some(there) => bail!(
                    "the words made for each name of {} and of {} run into one another: `{}`",
                    there.mark.each.shown(),
                    span.mark.each.shown(),
                    shown(&items[covered].to_string())
                ),
                None => out[covered] = Some(span.clone()),
            }
        }
    }
    Ok(out)
}

/// A stand-in for each name of a pattern that is no part of an element of a
/// sequence: nothing can be repeated for the pattern's names there.
fn refuse_outside_a_sequence(key: &str, value: &Value) -> Result<()> {
    if let Value::String(s) = value {
        if let Some(mark) = marks(s).iter().find(|m| !m.first) {
            bail!(
                "`{key}` is made from the names of {}, and is one value: a plan repeats an element of a list \
                 for each name, and this is none (`{}`)",
                mark.each.shown(),
                shown(s)
            );
        }
    }
    Ok(())
}

/// Give each pattern of `plan` that is a parameter's value the names it stands for in this
/// run ([`names_given`]): in every stand-in, and in the words a capture lists when a
/// recipe runs. `value` is what the run gives the parameter of a name.
///
/// A target that is among its own names is made without it, and what it needs still says
/// so.
pub fn give(plan: &mut Value, dir: Option<&Path>, value: &dyn Fn(&str) -> Result<String>) -> Result<()> {
    type Read = std::collections::BTreeMap<(String, Taken), Vec<String>>;
    let read: std::cell::RefCell<Read> = Default::default();
    let names = |name: &str, taken: &Taken| -> Result<Vec<String>> {
        let of = (name.to_string(), taken.clone());
        if let Some(names) = read.borrow().get(&of) {
            return Ok(names.clone());
        }
        let names = names_given(name, &value(name)?, taken, dir)?;
        read.borrow_mut().insert(of, names.clone());
        Ok(names)
    };
    give_for(plan, None, &names)
}

/// `text` with each list of names that a run gives as the run gives it, one it names twice
/// twice ([`Each::repeated`]).
pub fn as_given(text: &str) -> String {
    remarked(text, &mut |mark| mark.each.repeated = mark.each.parameter().is_some())
}

/// Which of the words a run gives are names of a list: [`Each::except`],
/// [`Each::matching`] and [`Each::repeated`].
type Taken = (Vec<String>, Vec<String>, bool);

/// [`give`], in what is said of the target `made`.
fn give_for(
    plan: &mut Value,
    made: Option<&str>,
    names: &dyn Fn(&str, &Taken) -> Result<Vec<String>>,
) -> Result<()> {
    // The names of a list without those it leaves out, which are words of what the run gives.
    let given = |pattern: &str, taken: &Taken| -> Result<Option<String>> {
        let each = Each::of(pattern, &[]);
        let Some(name) = each.parameter() else { return Ok(None) };
        let names: Vec<String> = names(name, taken)?.into_iter().filter(|name| Some(name.as_str()) != made).collect();
        Ok(Some(format!("{GIVEN}{}}}", names.join("\n"))))
    };
    match plan {
        Value::String(text) if holds_stand_in(text) => {
            let mut failed = None;
            *text = remarked(text, &mut |mark| match given(&mark.each.pattern, &(mark.each.except.clone(), mark.each.matching.clone(), mark.each.repeated)) {
                Ok(Some(names)) => (mark.each.pattern, mark.each.except, mark.each.matching) = (names, Vec::new(), Vec::new()),
                Ok(None) => {}
                Err(e) => failed = Some(e),
            });
            failed.map_or(Ok(()), Err)
        }
        Value::Array(items) => items.iter_mut().try_for_each(|item| give_for(item, made, names)),
        Value::Object(fields) => {
            let target = fields.get("target").and_then(Value::as_str).map(str::to_string);
            let made = target.as_deref().or(made);
            let texts = |field: &Value| field.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
            let of_the_field = |key: &str| -> Vec<String> { fields.get(key).map(texts).unwrap_or_default() };
            let is_repeated = fields.get("repeated").and_then(Value::as_bool).unwrap_or(false);
            let taken = (of_the_field("except"), of_the_field("matching"), is_repeated);
            let mut is_given = false;
            for (key, field) in fields.iter_mut() {
                let made = made.filter(|_| key != "needs");
                match field {
                    Value::String(pattern) if key == "each" => {
                        if let Some(names) = given(pattern, &taken)? {
                            (*pattern, is_given) = (names, true);
                        }
                    }
                    _ => give_for(field, made, names)?,
                }
            }
            if is_given {
                fields.remove("except");
                fields.remove("matching");
                fields.remove("repeated");
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Whether `name` is the one `like` says, one of [`Each::except`] or [`Each::matching`], or one
/// of those.
fn is_like(like: &str, name: &str) -> bool {
    like == name || (like.contains('*') && glob_matches(like.as_bytes(), name.as_bytes()))
}

/// The names a run gives the parameter `name` by the value `value`: its words but for those
/// left out ([`Taken`]), each once but where it is asked for as often as it is given, and without the `./` it opens with. A word that is a pattern,
/// in any part of its path, gives the files there are of it, and itself where there are none.
///
/// A rule's list of what it needs says more than names: where the order-only ones start
/// (`|`), where a recipe does (`;`), what a target is one of (`:`), what a variable holds.
/// A value that would say any of it is refused.
fn names_given(name: &str, value: &str, (except, matching, repeated): &Taken, dir: Option<&Path>) -> Result<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    let is_one_of = |these: &[String], word: &str| these.iter().any(|like| is_like(like, word));
    let is_left_out = |word: &str| is_one_of(except, word) || !(matching.is_empty() || is_one_of(matching, word));
    for word in value.split_whitespace().filter(|word| !is_left_out(word)) {
        if let Some(sign) = word.find(['$', '\\', '|', ';', ':', '(', ')']).or(word.starts_with('~').then_some(0)) {
            bail!(
                "`{name}={value}` gives the names of the files a target is made from, and the `{}` of `{word}` is read \
                 there as more than part of a name: a run names each file as it is, or by a pattern (`data/*.tsv`)",
                &word[sign..=sign]
            );
        }
        let word = match word.strip_prefix("./").map(|rest| rest.trim_start_matches('/')) {
            Some(rest) if !rest.is_empty() => rest,
            _ => word,
        };
        let mut files = files_of(word, dir);
        files.sort();
        if files.is_empty() {
            files.push(word.to_string());
        }
        for file in files {
            if *repeated || !names.contains(&file) {
                names.push(file);
            }
        }
    }
    Ok(names)
}

/// The files there are of `path` under `dir`, any part of which may be a pattern.
fn files_of(path: &str, dir: Option<&Path>) -> Vec<String> {
    let folder = path.find(['*', '?', '[']).and_then(|at| Some(at + path[at..].find('/')?));
    match folder {
        None => matching(path, dir),
        Some(end) => matching(&path[..end], dir)
            .iter()
            .flat_map(|folder| files_of(&format!("{folder}{}", &path[end..]), dir))
            .collect(),
    }
}

/// Replace every element of `plan` that holds a stand-in by one element for
/// each name its pattern gives under `dir`, in byte order of the names, and
/// every stand-in for the first of a pattern's names by that name. What a step is made of
/// for the words of a file stays as it is ([`expand_words`]).
pub fn expand(plan: &mut Value, dir: Option<&Path>) -> Result<()> {
    expand_among(plan, dir, &Prerequisites::default(), When::Resolved)
}

/// [`expand`], for what `steps` are made of for the words of a file: as their recipe is
/// about to run. Each word is to stand in a step as the plain text of it, and `is_plain` says why
/// one is none.
pub fn expand_words(steps: &mut Value, dir: &Path, is_plain: &dyn Fn(&str) -> Option<String>) -> Result<()> {
    let mut files: Vec<Each> = Vec::new();
    each_text(steps, &mut |text| {
        files.extend(marks(text).into_iter().map(|mark| mark.each).filter(|each| each.words_of().is_some()))
    });
    for each in files {
        for word in each.names_under(Some(dir))? {
            if let Some(why) = is_plain(&word) {
                bail!("{} {why}, and a step is given each of them as one plain word", each.shown());
            }
        }
    }
    expand_among(steps, Some(dir), &Prerequisites::default(), When::TheRecipeRuns)
}

/// Have `read` read every string `value` holds.
fn each_text(value: &Value, read: &mut dyn FnMut(&str)) {
    match value {
        Value::String(text) => read(text),
        Value::Array(items) => items.iter().for_each(|item| each_text(item, read)),
        Value::Object(fields) => fields.values().for_each(|field| each_text(field, read)),
        _ => {}
    }
}

/// When the names of a listing are read.
#[derive(Clone, Copy, PartialEq)]
enum When {
    /// The plan is resolved.
    Resolved,
    /// The plan is resolved, and this is part of a step: the words of a file are not read yet.
    ResolvedInAStep,
    /// The recipe the steps are of is about to run.
    TheRecipeRuns,
}

impl When {
    /// Whether `mark` stands until a recipe is about to run.
    fn leaves(self, mark: &Mark) -> bool {
        self == When::ResolvedInAStep && mark.each.words_of().is_some()
    }

    /// The names `each` gives then: to a plan's shape each once, and none that a rule reads as
    /// more than a name, as of those a run gives ([`names_given`]).
    fn names(self, each: &Each, dir: Option<&Path>) -> Result<Vec<String>> {
        let mut names = each.names_under(dir)?;
        let Some(file) = each.words_of().filter(|_| self != When::TheRecipeRuns) else { return Ok(names) };
        let is_more = |word: &&String| word.contains(['$', '\\', '|', ';', ':', '%', '#', '*', '?', '[']) || word.starts_with('~');
        if let Some(word) = names.iter().find(is_more) {
            bail!("`{word}`, one of the words of `{file}`, is read as more than part of a name where the names of files are made of it");
        }
        let mut had = std::collections::HashSet::new();
        names.retain(|name| had.insert(name.clone()));
        Ok(names)
    }
}

/// Whether `text` holds a stand-in for the words of a file.
pub fn holds_words(text: &str) -> bool {
    holds_stand_in(text) && marks(text).iter().any(|mark| mark.each.words_of().is_some())
}

/// The fields of a plan that hold steps.
fn holds_steps(key: &str) -> bool {
    key == "steps" || key.ends_with("_steps")
}

/// [`expand`] within a target whose prerequisites are `among`.
fn expand_among(plan: &mut Value, dir: Option<&Path>, among: &Prerequisites, when: When) -> Result<()> {
    match plan {
        Value::String(s) => *s = first_named(s, dir, among, when)?,
        Value::Array(items) => {
            let taken = std::mem::take(items);
            let spans = spans(&taken)?;
            let mut out = Vec::with_capacity(taken.len());
            let mut at = 0;
            // The steps after a `rule` are of a rule with prerequisites of its own.
            let mut of_a_rule = None;
            while at < taken.len() {
                if let Some(rule) = taken[at].as_object().filter(|step| step.get("op").is_some_and(|op| op == "rule")) {
                    of_a_rule = Some(Prerequisites::of(rule, dir)?);
                }
                let among = of_a_rule.as_ref().unwrap_or(among);
                match &spans[at] {
                    Some(span) if when.leaves(&span.mark) => {
                        for item in &mut taken[span.start..=span.end].to_vec() {
                            each_string(item, &mut |s| first_named(s, dir, among, when))?;
                            out.push(item.clone());
                        }
                        at = span.end + 1;
                    }
                    Some(span) => {
                        for name in when.names(&span.mark.each, dir)? {
                            for item in &taken[span.start..=span.end] {
                                let mut instance = item.clone();
                                each_string(&mut instance, &mut |s| Ok(named(s, &span.mark, &name)))?;
                                expand_among(&mut instance, dir, among, when)?;
                                out.push(instance);
                            }
                        }
                        at = span.end + 1;
                    }
                    None => {
                        let mut item = taken[at].clone();
                        expand_among(&mut item, dir, among, when)?;
                        out.push(item);
                        at += 1;
                    }
                }
            }
            *items = out;
        }
        Value::Object(fields) => {
            // A target, each of its branches and each of several rules has prerequisites
            // of its own.
            let is_a_rule = fields.get("op").is_some_and(|op| op == "rule");
            let own = match fields.contains_key("target") || fields.contains_key("needs") || is_a_rule {
                true => Some(Prerequisites::of(fields, dir)?),
                false => None,
            };
            let among = own.as_ref().unwrap_or(among);
            // Where the file a target or a command opens is the first of a
            // listing that names none, it opens none.
            if own.is_some() || fields.get("op").is_some_and(|op| op == "boundary") {
                if let Some(input) = fields.get("input").and_then(Value::as_str) {
                    if names_nothing(input, dir, among)? {
                        fields.remove("input");
                    }
                }
            }
            for (key, value) in fields.iter_mut() {
                if holds_capture_sources(key) {
                    continue;
                }
                refuse_outside_a_sequence(key, value)?;
                let when = match when {
                    When::Resolved if holds_steps(key) => When::ResolvedInAStep,
                    when => when,
                };
                match key == "branches" {
                    true => expand_among(value, dir, &Prerequisites::default(), when)?,
                    false => expand_among(value, dir, among, when)?,
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// The fields of an `each` a plan file states for `mark`'s pattern.
fn stated_each(mark: &Mark) -> serde_json::Map<String, Value> {
    let mut stated = serde_json::Map::new();
    stated.insert("each".into(), mark.each.pattern.clone().into());
    if !mark.each.excluding.is_empty() {
        stated.insert("excluding".into(), mark.each.excluding.clone().into());
    }
    if !mark.each.except.is_empty() {
        stated.insert("except".into(), mark.each.except.clone().into());
    }
    if !mark.each.matching.is_empty() {
        stated.insert("matching".into(), mark.each.matching.clone().into());
    }
    if mark.each.repeated {
        stated.insert("repeated".into(), true.into());
    }
    if mark.each.required {
        stated.insert("required".into(), true.into());
    }
    if let Some(only) = mark.each.only {
        stated.insert("only".into(), only.word().into());
    }
    if mark.first {
        stated.insert("first".into(), true.into());
    }
    stated
}

/// A text made from the first of a pattern's names, as a plan file states
/// it: the pattern, and the text with the words for that name.
fn state_first(text: &str) -> Result<Option<Value>> {
    let Some(mark) = marks(text).into_iter().find(|m| m.first) else { return Ok(None) };
    if marks(text).iter().any(|m| !m.same_reading(&mark)) {
        bail!("one text is made from the names of two listings: `{}`", shown(text));
    }
    let mut stated = stated_each(&mark);
    stated.insert("as".into(), placeheld(text, &mark)?.into());
    Ok(Some(Value::Object(stated)))
}

/// Write every element of `plan` that holds a stand-in as a plan file states
/// it: `each:` the pattern, what it leaves out, and `as:` the element with
/// the words for the name — a sequence of words where several are made
/// for one name.
pub fn state(plan: &mut Value) -> Result<()> {
    match plan {
        Value::Array(items) => {
            let taken = std::mem::take(items);
            let spans = spans(&taken)?;
            let mut out = Vec::with_capacity(taken.len());
            let mut at = 0;
            while at < taken.len() {
                match &spans[at] {
                    Some(span) => {
                        let mut unit: Vec<Value> = taken[span.start..=span.end].to_vec();
                        for element in unit.iter_mut() {
                            if holds_within_a_stated_each(element, &span.mark, false) {
                                bail!(
                                    "what a recipe lists when it runs is made from a name of {} too: a plan \
                                     file writes a listed name for one pattern at a time",
                                    span.mark.each.shown()
                                );
                            }
                            each_string_of_its_own(element, &mut |s| placeheld(s, &span.mark))?;
                            state(element)?;
                        }
                        let mut stated = stated_each(&span.mark);
                        let made = if unit.len() == 1 { unit.remove(0) } else { Value::Array(unit) };
                        stated.insert("as".into(), made);
                        out.push(Value::Object(stated));
                        at = span.end + 1;
                    }
                    None => {
                        let mut item = taken[at].clone();
                        match &item {
                            Value::String(s) => {
                                if let Some(first) = state_first(s)? {
                                    item = first;
                                }
                            }
                            _ => state(&mut item)?,
                        }
                        out.push(item);
                        at += 1;
                    }
                }
            }
            *items = out;
        }
        Value::Object(fields) => {
            for (key, value) in fields.iter_mut() {
                if holds_capture_sources(key) {
                    continue;
                }
                refuse_outside_a_sequence(key, value)?;
                match value {
                    Value::String(s) => {
                        if let Some(first) = state_first(s)? {
                            *value = first;
                        }
                    }
                    _ => state(value)?,
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// The pattern an element of a plan file states, when the element is an
/// `each`, and whether it states the first of the pattern's names alone.
pub fn stated(item: &Value) -> Option<(Each, bool)> {
    const KEYS: [&str; 9] = ["each", "excluding", "except", "matching", "repeated", "required", "only", "first", "as"];
    let fields = item.as_object()?;
    let pattern = fields.get("each")?.as_str()?;
    if !fields.contains_key("as")
        || fields.keys().any(|k| !KEYS.contains(&k.as_str()))
    {
        return None;
    }
    let list = |key: &str| -> Vec<String> {
        fields
            .get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    let is = |key: &str| fields.get(key).and_then(Value::as_bool).unwrap_or(false);
    let (excluding, except, matching, required) = (list("excluding"), list("except"), list("matching"), is("required"));
    let only = match fields.get("only") {
        None => None,
        Some(word) => Some(word.as_str().and_then(Only::read)?),
    };
    Some((Each { pattern: pattern.to_string(), excluding, except, matching, repeated: is("repeated"), required, only }, is("first")))
}

/// The inverse of [`state`]: every `each` of a plan file as the element it
/// states, holding the stand-in of its pattern where the file writes a word
/// for the name.
pub fn read(plan: &mut Value) {
    let mut readings = 0;
    read_from(plan, &mut readings);
    canonical(plan);
}

fn read_from(plan: &mut Value, readings: &mut usize) {
    // The element or text an `each` states, with its stand-ins.
    let made = |item: &mut Value, each: Each, first: bool, readings: &mut usize| -> Vec<Value> {
        *readings += 1;
        let mut mark = Mark { each, reading: *readings, first, before: 0, after: 0, with: Vec::new() };
        let mut element = item.get_mut("as").map(Value::take).unwrap_or(Value::Null);
        read_from(&mut element, readings);
        match element {
            Value::Array(mut words) if !first => {
                let count = words.len();
                if count > 1 {
                    mark.with = words
                        .iter()
                        .map(|word| match word {
                            Value::String(text) if !WORDS.iter().any(|held| text.contains(held)) => {
                                text.clone()
                            }
                            _ => HELD_WORD.to_string(),
                        })
                        .collect();
                }
                for (n, word) in words.iter_mut().enumerate() {
                    mark.before = n;
                    mark.after = count - 1 - n;
                    let _ = each_string_of_its_own(word, &mut |s| Ok(stood_in(s, &mark)));
                }
                words
            }
            mut element => {
                let _ = each_string_of_its_own(&mut element, &mut |s| Ok(stood_in(s, &mark)));
                vec![element]
            }
        }
    };
    match plan {
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for mut item in std::mem::take(items) {
                match stated(&item) {
                    Some((each, first)) => out.extend(made(&mut item, each, first, readings)),
                    None => {
                        read_from(&mut item, readings);
                        out.push(item);
                    }
                }
            }
            *items = out;
        }
        Value::Object(fields) => {
            for (key, value) in fields.iter_mut() {
                if holds_capture_sources(key) {
                    continue;
                }
                match stated(value) {
                    Some((each, true)) => {
                        *value = made(value, each, true, readings).pop().unwrap_or(Value::Null);
                    }
                    _ => read_from(value, readings),
                }
            }
        }
        _ => {}
    }
}

/// Number the readings of `plan` in the order it holds them, anew within
/// each element of each of its top-level sequences: two plans that make the
/// same thing of a pattern then write it alike, however many patterns were
/// read before it.
pub fn canonical(plan: &mut Value) {
    fn renumber(value: &mut Value) {
        // The readings a target's own name holds come first, so that a target
        // has one name whatever else is stated of it.
        let named: Vec<usize> = match value.get("target") {
            Some(Value::String(target)) => marks(target).into_iter().map(|mark| mark.reading).collect(),
            _ => Vec::new(),
        };
        let mut given: Vec<(usize, usize)> = Vec::new();
        for reading in named {
            if !given.iter().any(|(old, _)| *old == reading) {
                given.push((reading, given.len() + 1));
            }
        }
        let _ = each_string(value, &mut |s| {
            Ok(remarked(s, &mut |mark| {
                let new = match given.iter().find(|(old, _)| *old == mark.reading) {
                    Some((_, new)) => *new,
                    None => {
                        given.push((mark.reading, given.len() + 1));
                        given.len()
                    }
                };
                mark.reading = new;
            }))
        });
    }
    match plan {
        Value::Object(fields) => {
            for value in fields.values_mut() {
                match value {
                    Value::Array(items) => items.iter_mut().for_each(renumber),
                    other => renumber(other),
                }
            }
        }
        other => renumber(other),
    }
}

/// Fail when `plan` holds a stand-in anywhere: a plan that is shown, listed
/// or built names every path. The words of a file that a step is made of are read as its
/// recipe is about to run.
pub fn holds_none(plan: &Value) -> Result<()> {
    fn look(plan: &Value, in_a_step: bool) -> Result<()> {
        let is_left = |text: &str| marks(text).iter().any(|mark| !(in_a_step && mark.each.words_of().is_some()));
        match plan {
            Value::String(s) if is_left(s) => {
                bail!("internal: a name was left standing for the names of a pattern: `{}`", shown(s))
            }
            Value::Array(items) => items.iter().try_for_each(|item| look(item, in_a_step)),
            Value::Object(fields) => fields.iter().try_for_each(|(key, value)| look(value, in_a_step || holds_steps(key))),
            _ => Ok(()),
        }
    }
    look(plan, false)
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
        let dir = crate::scratch::dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        for file in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        dir
    }

    /// The words of a file are in the plan once it is resolved, and in a step as its recipe is
    /// about to run: the target may need the file they are in.
    #[test]
    fn the_words_of_a_file_are_read_with_the_plan_and_a_steps_as_it_runs() {
        let dir = scratch("words", &[]);
        std::fs::create_dir_all(&dir).unwrap();
        let hold = |text: &str| std::fs::write(dir.join("names.txt"), text).unwrap();
        hold("b a\n  c\nb\n");
        let word = Each::of_words("names.txt").stand_in(1);
        let resolved = |plan: &Value| -> Result<Value> {
            let mut plan = plan.clone();
            expand(&mut plan, Some(&dir))?;
            Ok(plan)
        };
        let step = json!({"op": "x", "names": [format!("--of {word}")]});
        let plan = json!({"needs": [format!("{word}.txt")], "steps": [step]});
        let made = resolved(&plan).unwrap();
        assert_eq!(made["needs"], json!(["b.txt", "a.txt", "c.txt"]));
        assert_eq!(made["steps"], json!([step]));
        hold("d a;b d");
        let mut steps = made["steps"].clone();
        expand_words(&mut steps, &dir, &|_| None).unwrap();
        assert_eq!(steps[0]["names"], json!(["--of d", "--of a;b", "--of d"]));
        let why = |word: &str| word.contains(';').then(|| "holds a `;`".to_string());
        let refused = expand_words(&mut made["steps"].clone(), &dir, &why).unwrap_err().to_string();
        assert!(refused.contains("names.txt") && refused.contains("holds a `;`"), "{refused}");
        // No name of a file is made of a word that says more than a name.
        let refused = resolved(&plan).unwrap_err().to_string();
        assert!(refused.contains("`a;b`") && refused.contains("`names.txt`"), "{refused}");
    }

    /// What takes one word of a file has the one name the file holds.
    #[test]
    fn the_words_of_a_file_may_be_one_name() {
        let word = Each::of_words("v.txt").stand_in(1);
        assert_eq!(words_as_one_name(&format!("a x{word}.b {word} c")), "a x{file:v.txt}.b {file:v.txt} c");
        let others = [first_of(&word), made_of_others(&word, "b", None).unwrap(), Each::of("in/*.tsv", &[]).stand_in(1), "a".to_string()];
        others.iter().for_each(|other| assert_eq!(&words_as_one_name(other), other));
    }

    /// A name left out by a pattern is left out of the listing's own names, and where the pattern
    /// speaks of more than the name nothing is said of it.
    #[test]
    fn a_pattern_leaves_names_out_of_a_listing() {
        let dir = scratch("others", &["in/a.tsv", "in/b-old.tsv", "in/c.tsv"]);
        let word = |pre: &str, suf: &str| {
            let name = Each::of("in/*.tsv", &[]).stand_in(1);
            let (_, _, closes) = around(&name).unwrap();
            format!("{pre}{}{suf}", name.strip_prefix("in/").unwrap().strip_suffix(closes).unwrap())
        };
        let names = |word: &str| {
            let mut plan = json!([word]);
            expand(&mut plan, Some(&dir)).unwrap();
            plan
        };
        let made = word("out/", ".txt");
        assert_eq!(names(&made), json!(["out/a.txt", "out/b-old.txt", "out/c.txt"]));
        assert_eq!(names(&made_of_others(&made, "out/a.txt", None).unwrap()), json!(["out/b-old.txt", "out/c.txt"]));
        assert_eq!(names(&made_of_others(&made, "out/", Some("-old.txt")).unwrap()), json!(["out/a.txt", "out/c.txt"]));
        assert_eq!(made_of_others(&made, "elsewhere/", Some(".txt")), None);
    }

    /// A list a run fills is the words of the run's value in their order: a
    /// pattern among them is the files there are of it.
    #[test]
    fn the_names_a_run_gives_are_the_words_of_its_value() {
        let dir = scratch("given", &["data/a.tsv", "data/b.tsv", "more/c d.tsv"]);
        let of = |each: Each, value: &str| {
            let mut plan = json!([each.stand_in(1)]);
            give(&mut plan, Some(&dir), &|name| {
                assert_eq!(name, "TSV");
                Ok(value.to_string())
            })
            .unwrap();
            expand(&mut plan, Some(&dir)).unwrap();
            plan
        };
        let names = |value: &str| of(Each::of_parameter("TSV"), value);
        assert_eq!(names("data/b.tsv  data/a.tsv data/b.tsv"), json!(["data/b.tsv", "data/a.tsv"]));
        assert_eq!(names("./data/b.tsv data/*.tsv"), json!(["data/b.tsv", "data/a.tsv"]));
        assert_eq!(names("d?ta/[!a].tsv */a.tsv"), json!(["data/b.tsv", "data/a.tsv"]));
        assert_eq!(names("more/*.tsv data/a.tsv"), json!(["more/c d.tsv", "data/a.tsv"]));
        assert_eq!(names("none.tsv data/*.csv"), json!(["none.tsv", "data/*.csv"]));
        assert_eq!(names(""), json!([]));
        // Some of them alone, and each as often as it is given.
        let texts = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let all = "b.tsv a.csv c.tsv b.tsv";
        let list = || Each::of_parameter("TSV");
        assert_eq!(of(Each { except: texts(&["a.csv", "c*"]), ..list() }, all), json!(["b.tsv"]));
        assert_eq!(of(Each { matching: texts(&["*.csv", "c.tsv"]), ..list() }, all), json!(["a.csv", "c.tsv"]));
        assert_eq!(of(Each { matching: texts(&["*.tsv"]), except: texts(&["c.tsv"]), ..list() }, all), json!(["b.tsv"]));
        assert_eq!(of(Each { repeated: true, ..list() }, all), json!(["b.tsv", "a.csv", "c.tsv", "b.tsv"]));
        assert_eq!(of(Each { only: Some(Only::Last), ..list() }, all), json!(["c.tsv"]));
        for value in ["a.tsv | b.tsv", "$(ALL)", "q\\ x.tsv", "~/a.tsv", "a.tsv;rm"] {
            let refused = names_given("TSV", value, &Taken::default(), Some(&dir)).unwrap_err().to_string();
            assert!(refused.contains(&format!("`TSV={value}`")), "{refused}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A prerequisite two lists give one target is one, though each list reads
    /// its pattern for itself and leaves out what stands before it there. The
    /// names of another pattern, or the first of them alone, are another.
    #[test]
    fn a_listing_two_lists_give_is_one_prerequisite() {
        let parts = Each::of("parts/*.txt", &[]);
        let one = parts.stand_in(1);
        assert!(same_prerequisite(&one, &parts.stand_in(2)));
        assert!(same_prerequisite(&one, &leaving_out(&parts.stand_in(2), "parts/a.txt")));
        assert!(!same_prerequisite(&one, &first_of(&one)));
        assert!(!same_prerequisite(&one, &Each::of("parts/*.tsv", &[]).stand_in(1)));
        assert!(!same_prerequisite(&one, &Each::of("parts/*.txt", &["b".to_string()]).stand_in(1)));
        assert!(same_prerequisite("a.txt", "a.txt") && !same_prerequisite("a.txt", "b.txt"));
    }

    #[test]
    fn a_pattern_names_the_files_there_are_in_byte_order() {
        let dir = scratch("names", &["parts/b.txt", "parts/a.txt", "parts/.hidden.txt", "parts/skip-me.txt", "parts/c.md", "top.txt"]);
        let names = |pattern: &str, excluding: &[&str], except: &[&str]| {
            let texts = |t: &[&str]| t.iter().map(|t| t.to_string()).collect::<Vec<String>>();
            Each { except: texts(except), ..Each::of(pattern, &texts(excluding)) }.names_under(Some(&dir)).unwrap()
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
        let each = Each::of("parts/*.txt", &["skip".to_string()]);
        assert!(each.would_name("parts/new.txt") && each.would_name("./parts/new.txt"));
        assert!(!each.would_name("parts/skip.txt") && !each.would_name("other/new.txt") && !each.would_name("parts/x.md"));
        assert!(!each.without("parts/new.txt").would_name("parts/new.txt"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A stand-in is a name like any other to what works on names: it keeps
    /// the pattern's directory and the text every name opens and closes with.
    #[test]
    fn a_stand_in_is_written_as_the_word_its_surroundings_spell() {
        let each = Each::of("../sparql/qc/qc-*.sparql", &[]);
        let name = each.stand_in(1);
        let of = marks(&name).remove(0);
        assert!(name.starts_with("../sparql/qc/qc-") && name.ends_with(".sparql"));
        assert_eq!(placeheld(&name, &of).unwrap(), "{each:path}");
        let file = name.rsplit('/').next().unwrap();
        assert_eq!(placeheld(&format!("-s {file}"), &of).unwrap(), "-s {each:file}");
        let stem = file.strip_suffix(".sparql").unwrap();
        assert_eq!(placeheld(&format!("reports/x-{stem}.tsv"), &of).unwrap(), "reports/x-{each:stem}.tsv");
        // What the wildcard matched, without the text the pattern opens with.
        let matched = stem.strip_prefix("qc-").unwrap();
        assert_eq!(placeheld(&format!("check-{matched}"), &of).unwrap(), "check-{each:match}");
        assert!(placeheld(&format!("{name} {{each:file}}"), &of).is_err());
        // Another reading of the same pattern is left as it stands.
        let other = each.stand_in(2);
        assert_eq!(placeheld(&format!("{name} {other}"), &of).unwrap(), format!("{{each:path}} {other}"));
        // And each word reads back as the same text.
        for text in [name.clone(), format!("-s {file}"), format!("reports/x-{stem}.tsv {name}"), format!("check-{matched} {file}")] {
            assert_eq!(stood_in(&placeheld(&text, &of).unwrap(), &of), text);
        }
        assert_eq!(written_for("-d ../m/{each:file} {each:stem}", &each, "../sparql/qc/qc-a.b.sparql"), "-d ../m/qc-a.b.sparql qc-a.b");
        assert_eq!(written_for("check-{each:match}", &each, "../sparql/qc/qc-a.b.sparql"), "check-a.b");
        assert_eq!(shown(&name), "../sparql/qc/qc-<each of ../sparql/qc/qc-*.sparql>.sparql");
    }

    /// An element that holds a stand-in is repeated for each name; one whose
    /// own text holds it is repeated whole, and its lists with it. A list
    /// made from another reading of the same pattern is all the names,
    /// whichever name the element has.
    #[test]
    fn an_element_is_repeated_for_each_name_and_stated_once() {
        let dir = scratch("expand", &["t/a.tsv", "t/b.tsv", "b/to-x.owl", "b/to-emap.owl"]);
        let tsv = Each::of("t/*.tsv", &[]);
        let bridges = Each::of("b/to-*.owl", &["emap.owl".to_string()]);
        let none = Each::of("none/*.txt", &[]);
        let stem = |reading| tsv.stand_in(reading).replace("t/", "").replace(".tsv", "");
        let mut symbolic = json!({
            "targets": [
                {
                    "target": format!("t/{}.owl", stem(1)),
                    "needs": [tsv.stand_in(1), "edit.owl", tsv.stand_in(2)],
                    "steps": [{ "op": "merge", "inputs": [bridges.stand_in(3)] }],
                },
                { "target": "all", "needs": ["edit.owl", format!("t/{}.owl", stem(4)), none.stand_in(5)] },
            ]
        });
        canonical(&mut symbolic);
        let mut resolved = symbolic.clone();
        expand(&mut resolved, Some(&dir)).unwrap();
        holds_none(&resolved).unwrap();
        assert_eq!(
            resolved,
            json!({
                "targets": [
                    { "target": "t/a.owl", "needs": ["t/a.tsv", "edit.owl", "t/a.tsv", "t/b.tsv"], "steps": [{ "op": "merge", "inputs": ["b/to-x.owl"] }] },
                    { "target": "t/b.owl", "needs": ["t/b.tsv", "edit.owl", "t/a.tsv", "t/b.tsv"], "steps": [{ "op": "merge", "inputs": ["b/to-x.owl"] }] },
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
                        "needs": ["{each:path}", "edit.owl", { "each": "t/*.tsv", "as": "{each:path}" }],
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
        let mut alone = json!({ "edit_file": tsv.stand_in(1) });
        assert!(expand(&mut alone.clone(), Some(&dir)).is_err());
        assert!(state(&mut alone).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Several words made for one name are repeated together, and the first
    /// of a pattern's names is one text wherever it stands.
    #[test]
    fn words_made_for_one_name_stay_together_and_a_first_name_is_one_text() {
        let dir = scratch("units", &["q/a.sparql", "q/b.sparql"]);
        let queries = Each::of("q/*.sparql", &[]);
        let unit = as_one_unit(&["-s", &queries.stand_in(1)]).unwrap();
        assert!(as_one_unit(&[&unit[0], &unit[1], "x"]).is_err());
        let mut symbolic = json!({
            "targets": [{
                "target": "report",
                "input": first_of(&queries.stand_in(2)),
                "steps": [{ "op": "sssom", "args": ["run", unit[0], unit[1], "-o", "out"] }],
            }]
        });
        canonical(&mut symbolic);
        let mut resolved = symbolic.clone();
        expand(&mut resolved, Some(&dir)).unwrap();
        assert_eq!(
            resolved,
            json!({ "targets": [{
                "target": "report",
                "input": "q/a.sparql",
                "steps": [{ "op": "sssom", "args": ["run", "-s", "q/a.sparql", "-s", "q/b.sparql", "-o", "out"] }],
            }] })
        );
        let mut file = symbolic.clone();
        state(&mut file).unwrap();
        assert_eq!(
            file,
            json!({ "targets": [{
                "target": "report",
                "input": { "each": "q/*.sparql", "first": true, "as": "{each:path}" },
                "steps": [{ "op": "sssom", "args": ["run", { "each": "q/*.sparql", "as": ["-s", "{each:path}"] }, "-o", "out"] }],
            }] })
        );
        read(&mut file);
        assert_eq!(file, symbolic);
        // The words a build lists for a recipe are stated the same way.
        let words: Vec<String> = ["-d", "fixed.tsv"].iter().map(|w| w.to_string()).chain(unit.iter().cloned()).collect();
        assert_eq!(
            stated_words(&words, &[]).unwrap(),
            vec![
                (None, vec!["-d".to_string()]),
                (None, vec!["fixed.tsv".to_string()]),
                (Some(queries.clone()), vec!["-s".to_string(), "{each:path}".to_string()]),
            ]
        );
        // A pattern that names no file has no first name to give.
        let mut none = json!({ "input": first_of(&Each::of("none/*.x", &[]).stand_in(1)) });
        assert!(expand(&mut none, Some(&dir)).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A target's prerequisites name each file once, where it is first
    /// named, and a list whose order would depend on the files there are is
    /// refused.
    #[test]
    fn prerequisites_name_each_file_once_or_are_refused() {
        let tables = Each::of("data/*.tsv", &[]);
        let words = |words: &[&str]| -> Vec<String> { words.iter().map(|w| w.to_string()).collect() };
        let terms = |reading: usize| tables.stand_in(reading).replace(".tsv", ".txt");
        // A file named before a pattern is left out of it, the target too,
        // and a second reading of one pattern is the first.
        assert_eq!(
            prerequisites(&words(&["data/a.tsv", &tables.stand_in(1), &tables.stand_in(2), "seed.txt"]), "data/b.tsv").unwrap(),
            words(&["data/a.tsv", &tables.without("data/b.tsv").without("data/a.tsv").stand_in(1), "seed.txt"])
        );
        // Words made from the names are other files than the names.
        assert_eq!(
            prerequisites(&words(&[&tables.stand_in(1), &terms(2)]), "all.txt").unwrap(),
            words(&[&tables.stand_in(1), &terms(2)])
        );
        // A file named after a pattern that may name it.
        assert!(prerequisites(&words(&[&tables.stand_in(1), "data/a.tsv"]), "all.txt").is_err());
        assert!(prerequisites(&words(&[&tables.stand_in(1), "data/a.txt"]), "all.txt").is_ok());
        // A word made from the names that may be the target, or a file named
        // before it, has no name to leave out.
        assert!(prerequisites(&words(&[&terms(1)]), "data/all.txt").is_err());
        assert!(prerequisites(&words(&["data/a.txt", &terms(1)]), "all.txt").is_err());
        // Two patterns that may name one file.
        let all = Each::of("data/*", &[]);
        assert!(prerequisites(&words(&[&tables.stand_in(1), &all.stand_in(2)]), "all.txt").is_err());
        // A target made for each name takes its own name as one file.
        let made = terms(1);
        assert_eq!(
            prerequisites(&words(&[&tables.stand_in(1), "seed.txt"]), &made).unwrap(),
            words(&[&tables.stand_in(1), "seed.txt"])
        );
    }

    /// The words made for one name stand together where a step is given
    /// them, and a step given the name alone is given one word for it.
    #[test]
    fn a_step_is_given_the_words_of_a_name_or_the_name() {
        let dir = scratch("with", &["q/a.sparql", "q/b.sparql"]);
        let queries = Each::of("q/*.sparql", &[]);
        let unit = as_one_unit(&["-s", &queries.stand_in(1), "--strict"]).unwrap();
        let mut together = json!({ "args": ["run", unit[0], unit[1], unit[2], "-o", "out"] });
        expand(&mut together, Some(&dir)).unwrap();
        assert_eq!(
            together,
            json!({ "args": ["run", "-s", "q/a.sparql", "--strict", "-s", "q/b.sparql", "--strict", "-o", "out"] })
        );
        // The step took the name as the value of the option before it.
        let mut alone = json!({ "queries": [unit[1]] });
        expand(&mut alone, Some(&dir)).unwrap();
        assert_eq!(alone, json!({ "queries": ["q/a.sparql", "q/b.sparql"] }));
        // Some of the words and not the others is neither.
        let mut apart = json!({ "args": [unit[0], unit[1], "-o", "out"] });
        assert!(expand(&mut apart, Some(&dir)).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Where a target's first prerequisite is made from the names of a
    /// pattern that names no file, the next prerequisite is the first.
    #[test]
    fn the_first_of_no_names_is_the_next_prerequisite() {
        let dir = scratch("next", &["seed.txt"]);
        let tables = Each::of("data/*.tsv", &[]);
        let terms = |reading: usize| tables.stand_in(reading).replace(".tsv", ".txt");
        let target = |needs: Value| {
            json!({ "targets": [{
                "target": "all.txt",
                "input": first_of(&terms(1)),
                "needs": needs,
                "order_only": ["tmp"],
                "steps": [{ "op": "shell", "command": format!("sort {} > all.txt", first_of(&terms(2))) }],
            }] })
        };
        let resolved = |first: &str, needs: Value| {
            json!({ "targets": [{
                "target": "all.txt",
                "input": first,
                "needs": needs,
                "order_only": ["tmp"],
                "steps": [{ "op": "shell", "command": format!("sort {first} > all.txt") }],
            }] })
        };
        let mut plan = target(json!([terms(3), "seed.txt", "tmp"]));
        expand(&mut plan, Some(&dir)).unwrap();
        assert_eq!(plan, resolved("seed.txt", json!(["seed.txt", "tmp"])));
        // With a file there, the first of its names is.
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/a.tsv"), "").unwrap();
        let mut plan = target(json!([terms(3), "seed.txt", "tmp"]));
        expand(&mut plan, Some(&dir)).unwrap();
        assert_eq!(plan, resolved("data/a.txt", json!(["data/a.txt", "seed.txt", "tmp"])));
        std::fs::remove_file(dir.join("data/a.tsv")).unwrap();
        // An order-only prerequisite is no input: the target has none, and a
        // step's text made from one is made from nothing.
        let mut alone = json!({ "targets": [{
            "target": "all.txt",
            "input": first_of(&terms(1)),
            "needs": [terms(3), "tmp"],
            "order_only": ["tmp"],
        }] });
        expand(&mut alone, Some(&dir)).unwrap();
        assert_eq!(alone, json!({ "targets": [{ "target": "all.txt", "needs": ["tmp"], "order_only": ["tmp"] }] }));
        let mut nothing = target(json!([terms(3), "tmp"]));
        expand(&mut nothing, Some(&dir)).unwrap();
        assert_eq!(
            nothing,
            json!({ "targets": [{
                "target": "all.txt",
                "needs": ["tmp"],
                "order_only": ["tmp"],
                "steps": [{ "op": "shell", "command": "sort  > all.txt" }],
            }] })
        );
        // A branch has prerequisites of its own, and none of its target's.
        let mut branched = json!({ "targets": [{
            "target": "all.txt",
            "needs": [terms(3), "seed.txt"],
            "branches": [
                { "input": first_of(&terms(1)), "needs": [terms(4), "other.txt"] },
                { "steps": [{ "op": "shell", "command": first_of(&terms(2)) }] },
            ],
        }] });
        let mut first = branched.clone();
        first["targets"][0]["branches"].as_array_mut().unwrap().truncate(1);
        expand(&mut first, Some(&dir)).unwrap();
        assert_eq!(first["targets"][0]["branches"][0], json!({ "input": "other.txt", "needs": ["other.txt"] }));
        assert!(expand(&mut branched, Some(&dir)).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A text taken to another place lists again there, and readings are
    /// numbered the same way in two plans that make the same of a pattern.
    #[test]
    fn a_reading_taken_elsewhere_is_another_reading() {
        let each = Each::of("d/*.txt", &[]);
        let text = format!("{} {}", each.stand_in(7), each.stand_in(7));
        let mut next = 40;
        let again = read_again(&text, &mut || {
            next += 1;
            next
        });
        let readings: Vec<usize> = marks(&again).iter().map(|m| m.reading).collect();
        assert_eq!(readings, [41, 41]);
        let mut a = json!({ "targets": [{ "needs": [each.stand_in(9)] }, { "needs": [each.stand_in(12), each.stand_in(3)] }] });
        let mut b = json!({ "targets": [{ "needs": [each.stand_in(1)] }, { "needs": [each.stand_in(5), each.stand_in(6)] }] });
        canonical(&mut a);
        canonical(&mut b);
        assert_eq!(a, b);
        assert_eq!(leaving_out(&each.stand_in(1), "d/b.txt"), each.without("d/b.txt").stand_in(1));
        assert_eq!(leaving_out(&each.stand_in(1), "e/b.txt"), each.stand_in(1));
    }
}
