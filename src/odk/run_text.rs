//! What a function of the build configuration gives for a text that only a run knows.
//!
//! A plan refers to the version a run stamps, to its day and to its clock
//! ([`crate::plan::VERSION_REF`] and those beside it), and a function computes on the
//! text there is while the plan is written. [`computed`] is given the function and its
//! arguments, and gives its answer with the references in it: what the function makes
//! of the text of each run, wherever that is one text around what the run gives.
//!
//! A date a command prints in numbers is known better than that: which characters of
//! it are digits and which stand between them. It is taken as its numbers, each a
//! reference of its own, so `$(subst -,,$(shell date +%Y-%m-%d))` is the date in the
//! format `%Y%m%d`.

use crate::plan::{clock_ref, clock_refs, VERSION_CLOCK, VERSION_REF, VERSION_TODAY};

/// Something of a run that stands in a text.
#[derive(Clone, PartialEq)]
struct Unknown {
    /// How the plan refers to it.
    reference: String,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Digits a command prints of the time, by one directive of its format (`%Y`).
    Number,
    /// A version or the day a run names: a word of letters, digits, `.`, `-` and `_`,
    /// and no name of a file (`.owl` is no part of one).
    Version,
    /// Any other text a command prints of the time, the name of a month among them.
    Text,
}

/// The directives of `date` that print digits and nothing else.
const NUMBERS: &str = "CGHIMSUVWYdgjmsuwy";

/// Those that print what several others do.
const TOGETHER: [(char, &str); 4] = [('F', "%Y-%m-%d"), ('T', "%H:%M:%S"), ('R', "%H:%M"), ('D', "%m/%d/%y")];

/// What may stand between two numbers of one date.
const BETWEEN: [char; 4] = ['-', ':', '.', '_'];

/// One of these characters, counted from it, stands for the first of the unknowns: no
/// text of a build configuration is written with one.
const STANDS: u32 = 0xF400;

/// Put before it, it sorts what it stands for before every name.
const FIRST: char = '\u{e}';

/// Whether `text` holds what [`computed`] is for.
pub(super) fn holds(text: &str) -> bool {
    text.contains(VERSION_REF) || text.contains(VERSION_TODAY) || !clock_refs(text).is_empty()
}

/// What `function` gives for `args`, with the references they hold, or what only the
/// run knows and the answer depends on.
pub(super) fn computed(args: &[String], function: &dyn Fn(&[String]) -> String) -> Result<String, Vec<String>> {
    let mut unknowns: Vec<Unknown> = Vec::new();
    let parked: Vec<String> = args.iter().map(|arg| park(arg, &mut unknowns)).collect();
    if unknowns.is_empty() {
        return Ok(function(args));
    }
    let given = values(&parked, &unknowns);
    for first in ["", "\u{e}"] {
        let standing = |text: &String| filled(text, &|i| format!("{first}{}", stands(i)));
        let answer = function(&parked.iter().map(standing).collect::<Vec<_>>()).replace(FIRST, "");
        let holds_for = |values: &Vec<String>| {
            let value = |i: usize| values[i].clone();
            function(&parked.iter().map(|text| filled(text, &value)).collect::<Vec<_>>()) == filled(&answer, &value)
        };
        if given.iter().all(holds_for) {
            return Ok(referring(&answer, &unknowns));
        }
    }
    let mut references: Vec<String> = args.iter().flat_map(|arg| references(arg)).collect();
    references.sort();
    references.dedup();
    Err(references)
}

/// `text` with each date in it that holds a blank as one reference for each word.
pub(super) fn a_reference_a_word(text: &str) -> String {
    if !clock_refs(text).iter().any(|(_, format)| format.contains(char::is_whitespace)) {
        return text.to_string();
    }
    let mut unknowns = Vec::new();
    let parked = park(text, &mut unknowns);
    referring(&parked, &unknowns)
}

fn stands(i: usize) -> char {
    char::from_u32(STANDS + i as u32).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// Which of the unknowns `c` stands for.
fn stood_for(c: char) -> Option<usize> {
    (STANDS..STANDS + 0x400).contains(&(c as u32)).then(|| (c as u32 - STANDS) as usize)
}

/// `text` with what `with` gives in place of each unknown.
fn filled(text: &str, with: &dyn Fn(usize) -> String) -> String {
    text.chars().fold(String::with_capacity(text.len()), |mut out, c| {
        match stood_for(c) {
            Some(i) => out.push_str(&with(i)),
            None => out.push(c),
        }
        out
    })
}

/// The references `text` holds, as it writes them.
fn references(text: &str) -> Vec<String> {
    let named = [VERSION_REF, VERSION_TODAY].into_iter().filter(|reference| text.contains(reference));
    named.map(str::to_string).chain(clock_refs(text).into_iter().map(|(reference, _)| reference)).collect()
}

/// `text` with one character for each unknown it holds, each added to `unknowns`
/// where it is no other's.
fn park(text: &str, unknowns: &mut Vec<Unknown>) -> String {
    let mut stand_in = |reference: String, kind: Kind| -> String {
        let unknown = Unknown { reference, kind };
        let i = unknowns.iter().position(|u| *u == unknown).unwrap_or_else(|| {
            unknowns.push(unknown);
            unknowns.len() - 1
        });
        stands(i).to_string()
    };
    let mut out = text.to_string();
    for reference in [VERSION_REF, VERSION_TODAY] {
        if out.contains(reference) {
            out = out.replace(reference, &stand_in(reference.to_string(), Kind::Version));
        }
    }
    for (reference, format) in clock_refs(text) {
        let parked = match numbers(&format) {
            Some(pieces) => pieces
                .into_iter()
                .map(|piece| match piece {
                    Ok(directive) => stand_in(clock_ref(&format!("%{directive}")), Kind::Number),
                    Err(between) => between.to_string(),
                })
                .collect(),
            None => stand_in(reference.clone(), Kind::Text),
        };
        out = out.replace(&reference, &parked);
    }
    out
}

/// The directives of `format` and the characters between them, where each directive
/// prints digits alone.
fn numbers(format: &str) -> Option<Vec<Result<char, char>>> {
    let mut out = Vec::new();
    let mut rest = format.chars();
    while let Some(c) = rest.next() {
        if c != '%' {
            out.push(Err(c));
            continue;
        }
        match rest.next()? {
            '%' => out.push(Err('%')),
            number if NUMBERS.contains(number) => out.push(Ok(number)),
            other => {
                let (_, together) = TOGETHER.iter().find(|(name, _)| *name == other)?;
                out.extend(numbers(together)?);
            }
        }
    }
    Some(out)
}

/// `text`, an answer, with the references in place of what stands for them: numbers
/// with nothing but [`BETWEEN`] between them as the one date they make.
fn referring(text: &str, unknowns: &[Unknown]) -> String {
    let mut out = String::with_capacity(text.len());
    // The date that is being put together: where it begins in `out`, its format, and
    // what stands after it so far.
    let mut date: Option<(usize, String, String)> = None;
    for c in text.chars() {
        let unknown = stood_for(c).map(|i| &unknowns[i]);
        match unknown {
            Some(Unknown { reference, kind: Kind::Number }) => {
                let directive = clock_refs(reference).pop().map(|(_, format)| format).unwrap_or_default();
                let (at, format) = match date.take() {
                    Some((at, format, between)) => (at, format + &between + &directive),
                    None => (out.len(), directive),
                };
                out.truncate(at);
                out.push_str(&clock_ref(&format));
                date = Some((at, format, String::new()));
            }
            Some(Unknown { reference, .. }) => {
                out.push_str(reference);
                date = None;
            }
            None => {
                out.push(c);
                match &mut date {
                    Some((_, _, between)) if BETWEEN.contains(&c) => between.push(c),
                    _ => date = None,
                }
            }
        }
    }
    out
}

/// Texts to try for `unknowns`, one list for each time the function is asked: enough
/// that an answer that depends on what they are is another one for some of them. What
/// `args` hold beside them is among these, since a function compares the two.
fn values(args: &[String], unknowns: &[Unknown]) -> Vec<Vec<String>> {
    let beside = |of: &dyn Fn(char) -> bool| -> Vec<String> {
        let mut found: Vec<String> = args
            .iter()
            .flat_map(|arg| arg.split(|c: char| !of(c)))
            .filter(|run| run.contains(|c: char| c.is_ascii_digit()))
            .map(str::to_string)
            .collect();
        found.sort();
        found.dedup();
        found
    };
    let of_numbers = beside(&|c| c.is_ascii_digit());
    let of_versions = beside(&|c| c.is_ascii_digit() || matches!(c, '.' | '-'));
    let own = |kind: Kind| -> &[&str] {
        match kind {
            Kind::Number => &["2026", "0", "07", "1999", "31", "9", "45", "86"],
            Kind::Version => &[
                "2026-10-07",
                "1999-12-31",
                "1.2.3",
                "0",
                "9.8-7",
                "45.6",
                "v1.2",
                "v2026-10-07-rc.1_b",
                "abcdefghijklmnopqrstuvwxyz",
                "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
            ],
            Kind::Text => &["Oct", "Wed Oct 7", "x.y/z", "0"],
        }
    };
    let all: Vec<Vec<String>> = unknowns
        .iter()
        .map(|unknown| {
            let beside = match unknown.kind {
                Kind::Number => &of_numbers[..],
                Kind::Version => &of_versions[..],
                Kind::Text => &[],
            };
            own(unknown.kind).iter().map(|value| value.to_string()).chain(beside.iter().cloned()).collect()
        })
        .collect();
    let times = all.iter().map(Vec::len).max().unwrap_or(0);
    // Each value for all of them, and each beside another.
    let at = |time: usize, apart: usize| -> Vec<String> {
        all.iter().enumerate().map(|(i, values)| values[(time + i * apart) % values.len()].clone()).collect()
    };
    (0..times).flat_map(|time| [at(time, 0), at(time, 1)]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(function: fn(&[String]) -> String, args: &[&str]) -> Result<String, Vec<String>> {
        computed(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), &function)
    }

    /// A function of a date is that date in another format, where the answer is the same
    /// around any day; and where it is not, the date it depends on is named.
    #[test]
    fn a_function_of_a_date_is_a_date_in_another_format() {
        let replaced = |a: &[String]| a[2].replace(&a[0], &a[1]);
        let same = |text: &str| Ok(text.to_string());
        assert_eq!(of(replaced, &["-", "", "{clock}"]), same("{clock:%Y%m%d}"));
        assert_eq!(of(replaced, &["-", "/", "r/{clock:%F}.owl"]), same("r/{clock:%Y}/{clock:%m}/{clock:%d}.owl"));
        assert_eq!(of(replaced, &[" ", "T", "{clock:%F %R}"]), same("{clock}T{clock:%H:%M}"));
        assert_eq!(of(replaced, &[".owl", ".obo", "r/{version}/x.owl"]), same("r/{version}/x.obo"));
        assert_eq!(of(replaced, &["c", "x", "{clock}c"]), same("{clock}x"));
        for args in [["2", "3", "{clock}"], ["v", "", "{version}"], ["-", "", "{today}"], ["-0", "", "{clock}"], ["O", "o", "{clock:%b}"]] {
            assert_eq!(of(replaced, &args), Err(vec![args[2].to_string()]), "{args:?}");
        }
    }

    /// Words are told apart by what stands around a reference, never by what it is.
    #[test]
    fn a_function_of_words_takes_a_reference_as_a_word() {
        let sorted = |a: &[String]| {
            let mut words: Vec<&str> = a[0].split_whitespace().collect();
            words.sort();
            words.join(" ")
        };
        let first = |a: &[String]| a[0].split_whitespace().next().unwrap_or_default().to_string();
        assert_eq!(of(sorted, &["y-{version} x-{version}"]).as_deref(), Ok("x-{version} y-{version}"));
        assert_eq!(of(sorted, &["x-base x-{clock}"]).as_deref(), Ok("x-{clock} x-base"));
        for words in ["x-2020 x-{clock}", "x-base x-{version}"] {
            assert!(of(sorted, &[words]).is_err(), "{words}");
        }
        assert_eq!(of(first, &["{clock:%F %T}"]).as_deref(), Ok("{clock}"));
        assert_eq!(of(first, &["{today} x"]).as_deref(), Ok("{today}"));
        assert!(of(first, &["{clock:%c}"]).is_err());
        assert_eq!(a_reference_a_word("a {clock:%F %T}"), "a {clock} {clock:%H:%M:%S}");
    }
}
