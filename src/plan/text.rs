//! Text a build writes that reads as a reference of a plan's and is none.
//!
//! A plan refers to what a run gives it by a name in braces: `{version}`, `{param:NAME}`.
//! A recipe may hold the same characters for its own shell or for the program it starts:
//! `$${version}` is a variable of the shell, and `jq '{version}'` a program. A plan states
//! such a text with a `!` after the brace, `${!version}`, which nothing takes for a
//! reference, and a run leaves the `!` out where the text comes to be used. One that has a
//! `!` there of its own is stated with one more.

use std::borrow::Cow;

/// What stands after the brace of each kind of reference.
const OPENS: [&str; 13] = [
    "version}", "today}", "clock}", "clock:", "file:", "param:", "given:", "curdir}", "capture:", "each:", "names:", "stem}", "stem:",
];

/// Whether `after`, what stands after a brace, opens a reference, behind any number of `!`.
fn opens(after: &str) -> bool {
    let after = after.trim_start_matches('!');
    OPENS.iter().any(|opens| after.starts_with(opens))
}

/// `text`, which refers to nothing, as a plan states it. `is_text` says of the place of
/// each brace whether what it opens is text.
pub fn stated_where<'t>(text: &'t str, is_text: &dyn Fn(usize) -> bool) -> Cow<'t, str> {
    let is_one = |at: &usize| opens(&text[at + 1..]) && is_text(*at);
    let braces: Vec<usize> = text.match_indices('{').map(|(at, _)| at).filter(is_one).collect();
    if braces.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + braces.len());
    let mut from = 0;
    for at in braces {
        out.push_str(&text[from..=at]);
        out.push('!');
        from = at + 1;
    }
    out.push_str(&text[from..]);
    Cow::Owned(out)
}

/// `text`, which refers to nothing, as a plan states it.
pub fn stated(text: &str) -> Cow<'_, str> {
    stated_where(text, &|_| true)
}

/// The text that `text` of a plan is, once a run has put what it gives in the place of each
/// reference.
pub fn read(text: &str) -> Cow<'_, str> {
    if !text.contains("{!") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("{!") {
        let after = &rest[at + 1..];
        out.push_str(&rest[..=at]);
        rest = if opens(after) { &after[1..] } else { after };
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_read_as_it_was_before_it_was_stated() {
        for (text, as_stated) in [
            ("echo ${version} {today}", "echo ${!version} {!today}"),
            ("jq '{version}' {param:Y} {clock:%H}", "jq '{!version}' {!param:Y} {!clock:%H}"),
            ("${!version} {!!stem}", "${!!version} {!!!stem}"),
            ("{!other} {versions} {{version}}", "{!other} {versions} {{!version}}"),
            ("{!", "{!"),
        ] {
            assert_eq!(stated(text), as_stated);
            assert_eq!(read(as_stated), text);
        }
        // Text that a plan states nothing of is as it stands.
        assert_eq!(read("{!other} {version}"), "{!other} {version}");
    }

    /// Every way a plan refers to something opens one of the texts this knows.
    #[test]
    fn every_reference_is_known() {
        use crate::plan::{self, listing, names, step};
        let references = [
            plan::VERSION_REF.to_string(),
            plan::VERSION_TODAY.to_string(),
            plan::VERSION_CLOCK.to_string(),
            plan::clock_ref("%H"),
            plan::file_ref("a.txt"),
            plan::param_ref("X"),
            plan::given_ref("X", false),
            plan::BUILD_DIR_REF.to_string(),
            step::capture_ref("1"),
            listing::PATH.to_string(),
            names::NAME.to_string(),
            plan::stems::STEM.to_string(),
        ];
        for reference in references {
            assert_ne!(stated(&reference), reference);
        }
    }
}
