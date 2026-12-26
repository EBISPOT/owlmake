//! Where a pattern of `sed` matches: at the first place it can, as far as it can from
//! there.

use std::cell::RefCell;

use regex_automata::hybrid::dfa;
use regex_automata::nfa::thompson::{self, pikevm};
use regex_automata::util::syntax;
use regex_automata::{meta, Anchored, Input, MatchKind};

use crate::util::pattern::{self, Syntax};

/// What a match and each group of the pattern matched, from where to where: the match
/// first, then the groups in the order they open. A group that took no part is `None`.
pub type Groups = Vec<Option<(usize, usize)>>;

/// How a pattern is read.
#[derive(Clone, Copy, Default)]
pub struct As {
    /// It is an extended regular expression (`-E`).
    pub extended: bool,
    /// Letters match in either case (`I`).
    pub either_case: bool,
    /// `.` matches no newline, and `^` and `$` are the ends of each line of the text (`M`).
    pub lines: bool,
    /// What the input is parted by is no newline (`-z`), and neither is the end of a line.
    pub null_data: bool,
}

pub struct Pattern {
    pub groups: usize,
    how: How,
}

enum How {
    Engine(Box<Engine>),
    /// The pattern refers to what a group matched. A match goes as far as the first way
    /// found to make it.
    Referring(fancy_regex::Regex),
}

struct Engine {
    /// Finds where a match begins, and all of it where every match is of one length.
    first: meta::Regex,
    one_length: bool,
    /// Finds how far the longest match goes from there.
    longest: RefCell<Option<(dfa::DFA, dfa::Cache)>>,
    /// The same, and which groups matched what. It reads what `longest` does not.
    through: RefCell<(pikevm::PikeVM, pikevm::Cache)>,
}

impl Pattern {
    pub fn new(text: &str, as_: As) -> Result<Pattern, String> {
        let As { extended, either_case, lines, null_data } = as_;
        let ends_of_lines = lines && !null_data;
        let syntax = if extended { Syntax::Extended } else { Syntax::Basic };
        let read = pattern::read(text, syntax, pattern::Command::Sed { lines }, &mut Vec::new())?;
        let refused = |e: String| {
            let last = e.lines().last().unwrap_or_default().trim_start_matches("error: ").to_string();
            format!("owlmake's sed does not read this pattern: {last}")
        };
        if read.refers {
            let mut flags = String::from(if lines { "(?-s" } else { "(?s" });
            flags.insert_str(2, if ends_of_lines { "m" } else { "" });
            flags.insert_str(2, if either_case { "i" } else { "" });
            flags.push(')');
            let engine = fancy_regex::Regex::new(&format!("{flags}{}", read.text)).map_err(|e| refused(e.to_string()))?;
            return Ok(Pattern { groups: read.groups, how: How::Referring(engine) });
        }
        let config = syntax::Config::new()
            .utf8(false)
            .dot_matches_new_line(!lines)
            .case_insensitive(either_case)
            .multi_line(ends_of_lines);
        let parsed = syntax::parse_with(&read.text, &config).map_err(|e| refused(e.to_string()))?;
        let one_length = parsed.properties().minimum_len().is_some()
            && parsed.properties().minimum_len() == parsed.properties().maximum_len();
        let first = meta::Regex::builder()
            .configure(meta::Config::new().utf8_empty(false))
            .build_from_hir(&parsed)
            .map_err(|e| refused(e.to_string()))?;
        let nfa = thompson::Compiler::new()
            .configure(thompson::Config::new().utf8(false))
            .build_from_hir(&parsed)
            .map_err(|e| refused(e.to_string()))?;
        let through = pikevm::PikeVM::builder()
            .configure(pikevm::PikeVM::config().match_kind(MatchKind::All))
            .build_from_nfa(nfa.clone())
            .map_err(|e| refused(e.to_string()))?;
        let longest = dfa::DFA::builder()
            .configure(
                dfa::DFA::config()
                    .match_kind(MatchKind::All)
                    .unicode_word_boundary(true)
                    .skip_cache_capacity_check(true),
            )
            .build_from_nfa(nfa)
            .ok()
            .map(|dfa| (dfa.create_cache(), dfa))
            .map(|(cache, dfa)| (dfa, cache));
        let through = (through.create_cache(), through);
        Ok(Pattern {
            groups: read.groups,
            how: How::Engine(Box::new(Engine {
                first,
                one_length,
                longest: RefCell::new(longest),
                through: RefCell::new((through.1, through.0)),
            })),
        })
    }

    pub fn is_match(&self, text: &[u8]) -> Result<bool, String> {
        match &self.how {
            How::Engine(engine) => Ok(engine.first.is_match(text)),
            How::Referring(_) => Ok(self.find(text, 0, false)?.is_some()),
        }
    }

    /// The first match in `text` that begins at `from` or after it, with what each group
    /// matched where `groups` asks for it.
    pub fn find(&self, text: &[u8], from: usize, groups: bool) -> Result<Option<Groups>, String> {
        match &self.how {
            How::Engine(engine) => Ok(engine.find(text, from, groups.then_some(self.groups).filter(|n| *n > 0))),
            How::Referring(engine) => find_referring(engine, text, from),
        }
    }
}

impl Engine {
    fn find(&self, text: &[u8], from: usize, groups: Option<usize>) -> Option<Groups> {
        let found = self.first.find(Input::new(text).range(from..))?;
        let from_there = Input::new(text).range(found.start()..).anchored(Anchored::Yes);
        let longest = if self.one_length { None } else { self.end_of_the_longest(&from_there) };
        let end = longest.unwrap_or(found.end());
        let Some(groups) = groups else { return Some(vec![Some((found.start(), end))]) };
        let read = |captures: &regex_automata::util::captures::Captures| -> Groups {
            (0..=groups).map(|n| captures.get_group(n).map(|span| (span.start, span.end))).collect()
        };
        if end == found.end() {
            let mut captures = self.first.create_captures();
            self.first.captures(from_there, &mut captures);
            return Some(read(&captures));
        }
        let (through, cache) = &mut *self.through.borrow_mut();
        let mut captures = through.create_captures();
        through.captures(cache, from_there.range(found.start()..end), &mut captures);
        Some(read(&captures))
    }

    fn end_of_the_longest(&self, from_there: &Input) -> Option<usize> {
        if let Some((longest, cache)) = &mut *self.longest.borrow_mut() {
            // It gives up where a word may end at a character that is not ASCII.
            if let Ok(found) = longest.try_search_fwd(cache, from_there) {
                return found.map(|half| half.offset());
            }
        }
        let (through, cache) = &mut *self.through.borrow_mut();
        through.find(cache, from_there.clone()).map(|found| found.end())
    }
}

/// [`Pattern::find`] by an engine that reads characters and no bytes: a byte of `text` that
/// belongs to none stands as one that no pattern names.
fn find_referring(engine: &fancy_regex::Regex, text: &[u8], from: usize) -> Result<Option<Groups>, String> {
    // Where each character of the text the engine is given begins in `text`.
    let mut held = String::with_capacity(text.len());
    let mut places: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    for chunk in text.utf8_chunks() {
        for c in chunk.valid().chars() {
            places.push((held.len(), at));
            held.push(c);
            at += c.len_utf8();
        }
        for _ in chunk.invalid() {
            places.push((held.len(), at));
            held.push(char::REPLACEMENT_CHARACTER);
            at += 1;
        }
    }
    places.push((held.len(), at));
    let there = |held: usize| places[places.partition_point(|(h, _)| *h < held)].1;
    let start = places[places.partition_point(|(_, t)| *t < from)].0;
    let found = engine.captures_from_pos(&held, start).map_err(|e| format!("owlmake's sed gave up on a pattern: {e}"))?;
    Ok(found.map(|found| {
        (0..found.len()).map(|n| found.get(n).map(|group| (there(group.start()), there(group.end())))).collect()
    }))
}
