//! What the command lines of `grep` and `sed` have in common.

use std::io;

/// A long option: its name, the letter that does the same or a name of its own, and
/// whether it takes a value.
pub type Long = (&'static str, &'static str, Takes);

#[derive(Clone, Copy, PartialEq)]
pub enum Takes {
    Nothing,
    Value,
    MaybeValue,
}

/// The long option `name` names, in full or by an opening that names no other.
pub fn long_option(options: &'static [Long], name: &str) -> Result<Long, String> {
    if let Some(option) = options.iter().find(|(full, ..)| *full == name) {
        return Ok(*option);
    }
    let fit: Vec<_> = options.iter().filter(|(full, ..)| full.starts_with(name)).collect();
    match fit.as_slice() {
        [] => Err(format!("unrecognized option '--{name}'")),
        [first, rest @ ..] if rest.iter().all(|other| other.1 == first.1) => Ok(**first),
        _ => {
            let could_be: Vec<String> = fit.iter().map(|(full, ..)| format!("'--{full}'")).collect();
            Err(format!("option '--{name}' is ambiguous; possibilities: {}", could_be.join(" ")))
        }
    }
}

/// What the system says of `e`, without its number.
pub fn said(e: &io::Error) -> String {
    let text = e.to_string();
    match text.rfind(" (os error") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}
