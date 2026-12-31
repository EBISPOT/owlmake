//! What a pattern target computes from the text its name holds.
//!
//! A pattern target holds [`STEM`] wherever the text of the name stands as it is.
//! A rule may do more with that text: put a `:` where it has a `_`, take the folder
//! of the name, look up what the repository says of `human` and of `mouse`. Each such
//! text is a [`StemValue`] of the target, stated once and numbered from 1 in the
//! order they are stated, and the target holds `{stem:1}` wherever the first of them
//! stands ([`reference`]). They are worked out for a name when the target for it is
//! made ([`crate::plan::stems::made_for`]), each from the name's text and the values
//! before it.
//!
//! An element of a list that is a value and nothing else is each word of the value: a
//! target may need the files the repository lists for `human`. In any other text the
//! value stands as it is.

use std::collections::BTreeMap;

use super::stems::{Stem, MARK, STEM};

/// One text a pattern target computes. Every text of it may hold [`STEM`] and the
/// values stated before it, and is as the commands of the build write it: a path is
/// one from the directory the build runs in.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum StemValue {
    /// `of` as it is. A name the target has or needs that holds `{stem}` is one in the
    /// folder of the name it is made for. One that a recipe spells itself, with that text
    /// in it, is none of those, and holds this in the text's place: `note-{stem:1}.txt`,
    /// beside the target `note-{stem}.txt`, is `note-sub/x.txt` for `sub/note-x.txt`.
    AsItIs { of: String },
    /// `of`, with `with` wherever it holds `text`.
    Replace { of: String, text: String, with: String },
    /// The folder of each path of `of`, without the `/` after it: `.` for one that
    /// names none.
    Folder { of: String },
    /// The last part of each path of `of`.
    FileName { of: String },
    /// Each path of `of` without its extension: what stands from the last `.` of its
    /// last part.
    WithoutExtension { of: String },
    /// The words of `of` from the `from`-th to the `to`-th, counted from 1.
    Words { of: String, from: usize, to: usize },
    /// Each word of `of` once, where it stands first: the files a target needs, one of
    /// which is among what is looked up for its name too.
    Once { of: String },
    /// Each word of `of` that fits `pattern`, made into `to`, with what stands at the
    /// `%` of `pattern` where the first `%` of `to` is; any other word as it is. A
    /// `pattern` with no `%` is the one word it fits.
    Rename { of: String, pattern: String, to: String },
    /// The words of `of` that fit one of `patterns`, in which a `%` stands for any
    /// text.
    Keep { of: String, patterns: Vec<String> },
    /// The words of `of` that fit none of `patterns`.
    Drop { of: String, patterns: Vec<String> },
    /// What `values` says of `of`; nothing where it says nothing of it.
    LookUp {
        of: String,
        values: BTreeMap<String, String>,
        /// The name under which a run gives the value for a text `values` does not
        /// name, on its command line or in its environment, with [`KEY`] where that
        /// text stands.
        variable: String,
    },
}

/// What stands for the text looked up in the name of the variable a run gives its
/// value by ([`StemValue::LookUp`]).
pub const KEY: &str = "{of}";

/// The text the variable `name` is named after, where it is one of those `variable`
/// names ([`StemValue::LookUp`]).
pub fn named_after<'n>(variable: &str, name: &'n str) -> Option<&'n str> {
    let (before, after) = variable.split_once(KEY)?;
    name.strip_prefix(before)?.strip_suffix(after)
}

/// What a plan writes where the `n`-th value of a pattern target stands, counted
/// from 1.
pub fn reference(n: usize) -> String {
    format!("{}:{n}}}", STEM.trim_end_matches('}'))
}

/// How many values one pattern target may have.
pub const MOST: usize = 64;

/// The first of the characters that stand for the values while the build
/// configuration is planned, as [`MARK`] stands for the text itself.
const MARKS_FROM: u32 = 0xF8A0;

/// What stands for the `n`-th value while the configuration is planned.
pub fn mark(n: usize) -> char {
    char::from_u32(MARKS_FROM + n as u32 - 1).expect("a character of the private use area")
}

/// Which value `c` stands for, where it stands for one.
fn marked(c: char) -> Option<usize> {
    let n = (c as u32).checked_sub(MARKS_FROM)? as usize + 1;
    (n <= MOST).then_some(n)
}

/// The values that reading a pattern rule for `target`, planned once for every name of its
/// shape, starts from: the text itself ([`given_by_the_stem`]) where the pattern has no
/// folder, and its names may be in one.
pub(crate) fn of_the_stem(target: &str) -> Vec<StemValue> {
    match target.contains(MARK) && !target.contains('/') {
        true => vec![StemValue::AsItIs { of: MARK.to_string() }],
        false => Vec::new(),
    }
}

/// What `$*` gives for `target`, whose pattern `stem` fits. Where the target is planned
/// once for every name of its shape it is the first value of those ([`of_the_stem`]): what
/// a recipe spells with it is told from a name the rule has ([`told_from_names`]).
pub(crate) fn given_by_the_stem(stem: &Stem, target: &str) -> String {
    match stem.text == MARK && !of_the_stem(target).is_empty() {
        true => mark(1).to_string(),
        false => stem.whole(),
    }
}

/// `text`, of a pattern target the planner read from [`of_the_stem`], with [`MARK`] in
/// place of the first value but where a recipe spells one of `names`, which the target
/// has or needs, by hand: what is made of `text` for a name takes that for the name, in
/// its folder. `names` stand in the order they are looked for, the longest first.
pub(crate) fn told_from_names(text: &str, names: &[String]) -> String {
    let given = mark(1);
    if !text.contains(given) {
        return text.to_string();
    }
    let plain = text.replace(given, MARK);
    let mut out = String::with_capacity(text.len());
    let (mut rest, mut read) = (text, plain.as_str());
    while let Some(c) = rest.chars().next() {
        // The two are one character each, and of one length.
        let named = names.iter().find(|name| read.starts_with(name.as_str())).map_or(c.len_utf8(), String::len);
        let in_a_name = named > c.len_utf8();
        out.push_str(&if in_a_name { rest[..named].to_string() } else { rest[..named].replace(given, MARK) });
        (rest, read) = (&rest[named..], &read[named..]);
    }
    out
}

/// Whether `c` stands for the text of a pattern target's name or for a value computed
/// from it while the configuration is planned.
pub fn is_mark(c: char) -> bool {
    MARK.starts_with(c) || marked(c).is_some()
}

/// Whether `text`, of the planner, holds the text of a pattern target's name or
/// something computed from it.
pub fn holds_mark(text: &str) -> bool {
    text.contains(is_mark)
}

/// Whether `text`, of the planner, holds a computed value.
pub fn holds_value(text: &str) -> bool {
    text.chars().any(|c| marked(c).is_some())
}

/// The values `text`, of the planner, holds.
pub fn values_in(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.chars().filter_map(marked)
}

/// `text` as a plan writes it, each value as `as_what` says of its number.
pub fn spelled_values(text: &str, as_what: &dyn Fn(usize) -> String) -> String {
    text.chars().fold(String::with_capacity(text.len()), |mut out, c| {
        match marked(c) {
            Some(n) => out.push_str(&as_what(n)),
            None => out.push(c),
        }
        out
    })
}

/// `text`, of a plan, with one character for each value it refers to ([`mark`]).
pub fn held(text: &str) -> String {
    if references(text).is_empty() {
        return text.to_string();
    }
    let marks: Vec<String> = (1..=MOST).map(|n| mark(n).to_string()).collect();
    put_in(text, &marks)
}

/// The number of the value `text`, of a plan, is a reference to and nothing else.
pub fn sole_reference(text: &str) -> Option<usize> {
    text.strip_prefix(STEM.trim_end_matches('}'))?.strip_prefix(':')?.strip_suffix('}')?.parse().ok()
}

/// The numbers of the values `text`, of a plan, refers to.
pub fn references(text: &str) -> Vec<usize> {
    let opens = format!("{}:", STEM.trim_end_matches('}'));
    text.match_indices(&opens)
        .filter_map(|(at, _)| {
            let rest = &text[at + opens.len()..];
            rest[..rest.find('}')?].parse().ok()
        })
        .collect()
}

/// `text`, of a plan, with each value of `values` where it is referred to.
pub fn put_in(text: &str, values: &[String]) -> String {
    let opens = format!("{}:", STEM.trim_end_matches('}'));
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(&opens) {
        let after = &rest[at + opens.len()..];
        let value = after.find('}').and_then(|end| Some((end, values.get(after[..end].parse::<usize>().ok()?.checked_sub(1)?)?)));
        match value {
            Some((end, value)) => {
                out.push_str(&rest[..at]);
                out.push_str(value);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[..at + opens.len()]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

impl StemValue {
    /// Every text of it, each as `read` makes it.
    pub fn read(&self, read: &dyn Fn(&str) -> String) -> StemValue {
        use StemValue::*;
        let each = |texts: &[String]| texts.iter().map(|t| read(t)).collect();
        match self {
            AsItIs { of } => AsItIs { of: read(of) },
            Replace { of, text, with } => Replace { of: read(of), text: read(text), with: read(with) },
            Folder { of } => Folder { of: read(of) },
            FileName { of } => FileName { of: read(of) },
            WithoutExtension { of } => WithoutExtension { of: read(of) },
            Words { of, from, to } => Words { of: read(of), from: *from, to: *to },
            Once { of } => Once { of: read(of) },
            Rename { of, pattern, to } => Rename { of: read(of), pattern: read(pattern), to: read(to) },
            Keep { of, patterns } => Keep { of: read(of), patterns: each(patterns) },
            Drop { of, patterns } => Drop { of: read(of), patterns: each(patterns) },
            LookUp { of, values, variable } => LookUp {
                of: read(of),
                values: values.iter().map(|(key, value)| (key.clone(), read(value))).collect(),
                variable: variable.clone(),
            },
        }
    }

    /// Every text of it.
    pub fn texts(&self) -> Vec<String> {
        let found = std::cell::RefCell::new(Vec::new());
        self.read(&|text| {
            found.borrow_mut().push(text.to_string());
            String::new()
        });
        found.into_inner()
    }

    /// Whether the value is one word whatever word it is of. `one` says it of the
    /// values before it.
    pub fn is_one_word(&self, one: &dyn Fn(usize) -> bool) -> bool {
        use StemValue::*;
        let word = |text: &str| !text.contains(char::is_whitespace) && values_in(text).all(one);
        match self {
            // A text taken out whole may leave nothing.
            Replace { of, text, with } => word(of) && !text.is_empty() && word(with) && !with.is_empty(),
            AsItIs { of } | Folder { of } | FileName { of } | WithoutExtension { of } | Once { of } => word(of),
            Rename { of, to, .. } => word(of) && word(to) && !to.is_empty() && to != "%",
            Words { .. } | Keep { .. } | Drop { .. } | LookUp { .. } => false,
        }
    }

    /// The value, its texts being those of a name.
    pub fn worked_out(&self) -> String {
        use StemValue::*;
        let words = |of: &str, each: &dyn Fn(&str) -> Option<String>| {
            of.split_whitespace().filter_map(each).collect::<Vec<_>>().join(" ")
        };
        match self {
            AsItIs { of } => of.clone(),
            Replace { of, text, with } if text.is_empty() => format!("{of}{with}"),
            Replace { of, text, with } => of.replace(text.as_str(), with),
            Folder { of } => words(of, &|w| {
                Some(w.rfind('/').map_or(".", |at| &w[..at]).to_string())
            }),
            FileName { of } => words(of, &|w| Some(w[w.rfind('/').map_or(0, |at| at + 1)..].to_string())),
            WithoutExtension { of } => words(of, &|w| {
                let last = w.rfind('/').map_or(0, |at| at + 1);
                Some(w[..w[last..].rfind('.').map_or(w.len(), |dot| last + dot)].to_string())
            }),
            Words { of, from, to } => {
                let count = (to + 1).saturating_sub(*from);
                of.split_whitespace().skip(from.saturating_sub(1)).take(count).collect::<Vec<_>>().join(" ")
            }
            Once { of } => {
                let seen = std::cell::RefCell::new(std::collections::HashSet::new());
                words(of, &|w| seen.borrow_mut().insert(w.to_string()).then(|| w.to_string()))
            }
            Rename { of, pattern, to } => words(of, &|w| {
                let made = match fits(pattern, w) {
                    Some(text) if pattern.contains('%') => to.replacen('%', text, 1),
                    Some(_) => to.clone(),
                    None => w.to_string(),
                };
                (!made.is_empty()).then_some(made)
            }),
            Keep { of, patterns } => words(of, &|w| patterns.iter().any(|p| fits(p, w).is_some()).then(|| w.to_string())),
            Drop { of, patterns } => words(of, &|w| patterns.iter().all(|p| fits(p, w).is_none()).then(|| w.to_string())),
            LookUp { of, values, .. } => values.get(of).cloned().unwrap_or_default(),
        }
    }

    /// Texts a name may hold for which this value is worth looking at: each it says
    /// something of, and one with what it looks for in it and one without.
    pub fn telling_texts(&self) -> Vec<String> {
        use StemValue::*;
        match self {
            Replace { text, .. } if is_told(text) && !text.contains(char::is_whitespace) => {
                vec![format!("a{text}b"), format!("{text}a{text}b"), format!("ab{text}")]
            }
            Folder { .. } | FileName { .. } => vec!["a/b".into(), "a/b/c".into()],
            WithoutExtension { .. } => vec!["a.b".into(), "a/b.c.d".into(), "a.b/c".into()],
            Rename { pattern: p, .. } => named_by(p).into_iter().collect(),
            Keep { patterns, .. } | Drop { patterns, .. } => patterns.iter().filter_map(|p| named_by(p)).collect(),
            LookUp { values, .. } => values.keys().cloned().collect(),
            _ => Vec::new(),
        }
    }
}

/// Whether `text` is something that holds nothing of a name.
fn is_told(text: &str) -> bool {
    !text.is_empty() && !holds_mark(text) && !text.contains(['{', '}'])
}

/// A word that fits `pattern`, where it holds nothing of a name.
fn named_by(pattern: &str) -> Option<String> {
    is_told(pattern).then(|| pattern.replacen('%', "a", 1))
}

/// What stands at the `%` of `pattern` in `word`, where the two fit; a pattern with
/// none fits itself.
pub(super) fn fits<'w>(pattern: &str, word: &'w str) -> Option<&'w str> {
    match pattern.split_once('%') {
        Some((opens, closes)) => {
            let long = word.len() >= opens.len() + closes.len();
            (long && word.starts_with(opens) && word.ends_with(closes)).then(|| &word[opens.len()..word.len() - closes.len()])
        }
        None => (pattern == word).then_some(""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What each value is of the texts given, as the function of GNU Make 4.3 that a
    /// Makefile writes for it gives: `subst`, `dir`, `notdir`, `basename`, `wordlist`,
    /// `patsubst`, `filter` and `filter-out`, and as `$^` gives the names of a rule.
    #[test]
    fn each_value_is_worked_out_of_its_texts() {
        use StemValue::*;
        let s = |t: &str| t.to_string();
        let cases = [
            (Replace { of: s("UBERON_0000475"), text: s("_"), with: s(":") }, "UBERON:0000475"),
            (Replace { of: s("a_b_c"), text: s("_"), with: s(" ") }, "a b c"),
            (Replace { of: s("ab"), text: s(""), with: s("!") }, "ab!"),
            (AsItIs { of: s("sub/x") }, "sub/x"),
            (Folder { of: s("tmp/a/x.owl x.owl") }, "tmp/a ."),
            (FileName { of: s("tmp/a/x.owl x.owl") }, "x.owl x.owl"),
            (WithoutExtension { of: s("tmp/a.b/x x.tar.gz .x a/.y") }, "tmp/a.b/x x.tar  a/"),
            (Words { of: s("a b c d"), from: 2, to: 3 }, "b c"),
            (Words { of: s("a b"), from: 3, to: 3 }, ""),
            (Once { of: s("b a  b c a") }, "b a c"),
            (Rename { of: s("a.owl b.obo"), pattern: s("%.owl"), to: s("x/%.ofn") }, "x/a.ofn b.obo"),
            (Rename { of: s("a.c"), pattern: s("%.c"), to: s("%/%.o") }, "a/%.o"),
            (Rename { of: s("a b"), pattern: s("a"), to: s("c%") }, "c% b"),
            (Rename { of: s("a.c b"), pattern: s("%.c"), to: s("") }, "b"),
            (Keep { of: s("a.owl b.obo c"), patterns: vec![s("%.owl"), s("c")] }, "a.owl c"),
            (Drop { of: s("a.owl b.obo c"), patterns: vec![s("%.owl"), s("c")] }, "b.obo"),
            (LookUp { of: s("human"), values: [(s("human"), s("9606"))].into(), variable: s("ID_{of}") }, "9606"),
            (LookUp { of: s("rat"), values: [(s("human"), s("9606"))].into(), variable: s("ID_{of}") }, ""),
        ];
        for (value, expected) in cases {
            assert_eq!(value.worked_out(), expected, "{value:?}");
        }
    }

    #[test]
    fn a_reference_is_put_in_wherever_it_stands() {
        let values = ["one".to_string(), "a b".to_string()];
        assert_eq!(reference(2), "{stem:2}");
        assert_eq!(put_in("{stem} {stem:1}/{stem:2}{stem:3}", &values), "{stem} one/a b{stem:3}");
        assert_eq!((sole_reference("{stem:2}"), sole_reference("{stem:2}x"), sole_reference("{stem}")), (Some(2), None, None));
        assert_eq!(references("{stem:1} {stem} {stem:12}"), [1, 12]);
        assert_eq!(spelled_values(&format!("a{}b{}", mark(1), mark(2)), &reference), "a{stem:1}b{stem:2}");
    }
}
