//! The files a configuration includes: `include FILE…`, and `-include` or `sinclude`
//! for ones that need not be there.
//!
//! An included file is part of the configuration, so ingest reads it where the line
//! stands and the plan states what it says, as it states what the rest says. Which
//! file that is has to be told from the configuration alone. A line that names its
//! files by a pattern over file names, or by what a command prints, is refused by
//! name, as is a file the build makes, whose text is known only once it is made.

use anyhow::{bail, Result};

use super::super::gate::Structural;
use super::*;

/// How many files may each include the next. A file that includes itself with no
/// end is one that has no reading.
const DEEPEST: usize = 100;

/// A file a line of the configuration includes.
#[derive(Clone, Debug)]
pub(super) struct Included {
    /// The line, for a message.
    line: String,
    name: String,
    /// The build goes on without it (`-include`).
    optional: bool,
    found: bool,
}

/// What `line` includes, with whether each file has to be there. `include = a` assigns a
/// variable of that name.
pub(super) fn included(line: &str) -> Option<(bool, &str)> {
    let (word, names) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let optional = match word {
        "include" => false,
        "-include" | "sinclude" => true,
        _ => return None,
    };
    parse_assignment(line).is_none().then(|| (optional, names.trim()))
}

/// The first line of the configuration's `text` that includes a file.
pub(in crate::odk) fn including_line(text: &str) -> Option<String> {
    join_continuations(text)
        .iter()
        .filter(|line| !line.starts_with('\t'))
        .map(|line| strip_comment(line).trim().to_string())
        .find(|line| included(line).is_some_and(|(_, names)| !names.is_empty()))
}

/// Whether `text` is a pattern over file names.
fn is_wild(text: &str) -> bool {
    text.contains(['*', '?', '['])
}

impl MakeModel {
    /// Read the files `line` includes, `names` as it writes them, inside the
    /// conditionals `within`. Where one of those takes its other half, the files are
    /// read as the lines of that half are: for what stands in them, and no more.
    pub(super) fn include(&mut self, line: &str, optional: bool, names: &str, within: &[CondFrame]) -> Result<()> {
        let active = within.iter().all(|frame| frame.active);
        let files = match active {
            true => self.files_included(line, names),
            false => match self.written_out(names, 0) {
                Some(names) => names.split_whitespace().map(|name| crate::plan::plain_name(name).to_string()).collect(),
                None => {
                    self.leaves_a_file_unread = true;
                    return Ok(());
                }
            },
        };
        let mut flags: Vec<String> = Vec::new();
        for flag in within.iter().flat_map(|frame| &frame.flags) {
            if !flags.contains(flag) {
                flags.push(flag.clone());
            }
        }
        for name in files {
            // The lines of a file being read are noted already.
            if self.read_apart.as_ref() == Some(&name) || (!active && self.reading.contains(&name)) {
                continue;
            }
            let text = match std::fs::read_to_string(self.base_dir.as_deref().unwrap_or(Path::new("")).join(&name)) {
                Ok(text) => Some(text),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) if !active => None,
                Err(e) => {
                    self.refuse(format!("the file `{name}`, which it includes (`{line}`) and which cannot be read: {e}"));
                    continue;
                }
            };
            if active {
                let found = text.is_some();
                self.included.push(Included { line: line.to_string(), name: name.clone(), optional, found });
            }
            let Some(text) = text else { continue };
            if self.reading.len() >= DEEPEST {
                bail!("`{line}`: the files the build configuration includes include one another without end");
            }
            self.reading.push(name.clone());
            if active {
                self.reads_a_build_file(&name);
            }
            let half = super::half_of(within);
            let around = CondFrame { active, taken: true, flags: flags.clone(), at_its_last_half: true, half };
            let balanced = self.reading_text(&text, |make| make.ingest_within(&super::as_a_plan_states_it(&text), Some(around)))?;
            self.reading.pop();
            if !balanced && active {
                self.refuse(format!(
                    "the file `{name}`, which it includes (`{line}`) and which opens a conditional it does not \
                     close, or closes one it does not open"
                ));
            }
        }
        Ok(())
    }

    /// The names of the files `line` includes, from `names`, what it writes after the
    /// word: each as the build names it from its own directory. One that no reading of
    /// the configuration tells is refused.
    fn files_included(&self, line: &str, names: &str) -> Vec<String> {
        let why = || Structural::included(line);
        let read = self.read_as(true, || self.expand_inner(names, &Autos::default(), 0));
        let read = build_files::as_plain_names(&read);
        let mut text = String::new();
        for piece in pieces(&read) {
            match piece {
                Piece::Text(plain) => text.push_str(plain),
                // The directory the build runs in is the one its configuration is in.
                Piece::Held(held) if held.kind == HeldKind::Param && held.key == CURDIR => text.push('.'),
                // One that names a file outright gives the name where the file is there.
                Piece::Held(held) if held.kind == HeldKind::Wildcard && !is_wild(&held.command) => {
                    let named = self.settle(&held.command, &why);
                    let dir = self.base_dir.as_deref().unwrap_or(Path::new(""));
                    let there: Vec<&str> = named.split_whitespace().filter(|name| dir.join(name).is_file()).collect();
                    text.push_str(&there.join(" "));
                }
                Piece::Held(held) => text.push_str(&self.settle(&hold(held.kind, &held.key, &held.command), &why)),
            }
        }
        let mut files = Vec::new();
        for name in self.under_the_release(text).split_whitespace() {
            if is_wild(name) {
                self.refuse_tested(name, &why());
            } else if name.starts_with('~') {
                self.refuse(format!("the file `{name}`, which it includes (`{line}`): it is one of whoever writes the plan"));
            } else if self.stated_value(name).is_none() {
                self.refuse(format!(
                    "a file it includes (`{line}`) whose name is known only when the build runs"
                ));
            } else {
                files.push(crate::plan::plain_name(name).to_string());
            }
        }
        files
    }

    /// `text` with the value of each variable it refers to, where those are ones the
    /// configuration has assigned plain text so far; `None` where it takes more to tell.
    fn written_out(&self, text: &str, depth: usize) -> Option<String> {
        let Some((before, after)) = text.split_once('$') else { return Some(text.to_string()) };
        let close = match after.chars().next()? {
            '(' => ')',
            '{' => '}',
            _ => return None,
        };
        let (name, rest) = after[1..].split_once(close)?;
        let value = &self.vars.get(name).filter(|_| depth < DEEPEST)?.value;
        Some(format!("{before}{}{}", self.written_out(value, depth + 1)?, self.written_out(rest, depth)?))
    }

    /// Refuse each file the configuration includes that a rule of it makes, and each that
    /// is not there and has to be, asked once every rule is read.
    ///
    /// One that is there, by a rule that needs nothing, is made by no build. Nor is one that
    /// is of the shape of a pattern rule alone where what the rule would make it from is
    /// neither there nor made: `%: %.gen` is a rule for `site.mk` only beside a `site.mk.gen`.
    pub(in crate::odk) fn refuse_files_not_read(&self) {
        for file in &self.included {
            let (name, line) = (&file.name, &file.line);
            let makes = |rule: &Rule| {
                rule.recipe.iter().any(|line| !line.trim().is_empty())
                    && (!file.found || !rule.prereqs.is_empty() || self.phony.contains(name))
            };
            let ways = self.made_by_patterns(name);
            let is_made = match ways.is_empty() {
                true => self.rules.get(name).is_some_and(makes),
                false => ways.iter().any(|(pattern, rule, stem)| makes(rule) && self.is_used_for(pattern, stem, &[])),
            };
            if is_made {
                self.refuse(format!(
                    "the file `{name}`, which it includes (`{line}`) and a rule of it makes: what the file says is \
                     known only once it is made"
                ));
            } else if !file.found && !file.optional {
                self.refuse(format!("the file `{name}`, which it includes (`{line}`) and which is not there"));
            }
        }
    }

    /// Whether the pattern rule `rule` is used for a file its `%` stands for `stem` in the
    /// name of: each file it needs is there, is one the configuration names, or is made by
    /// another pattern rule in its turn. Asked of the files of the configuration itself, which
    /// are read as they are when the plan is written. One known only when it is expanded once
    /// more may be any.
    fn is_used_for(&self, rule: &Rule, stem: &Stem, using: &[&Rule]) -> bool {
        let using: Vec<&Rule> = using.iter().copied().chain([rule]).collect();
        let is_there = |name: &str| self.base_dir.as_deref().unwrap_or(Path::new("")).join(name).exists();
        rule.prereqs.iter().chain(&rule.order_only).all(|need| {
            if need.contains('$') || holds_command(need) {
                return true;
            }
            let need = if is_pattern(need) { stem.names(need, "%") } else { need.clone() };
            let made = || self.made_by_patterns_beneath(&need, &using);
            is_there(&need) || self.is_named(&need) || made().iter().any(|(rule, _, stem)| self.is_used_for(rule, stem, &using))
        })
    }

    /// Whether the configuration includes the file `name`.
    pub(in crate::odk) fn includes(&self, name: &str) -> bool {
        self.included.iter().any(|file| file.name == name)
    }

    /// Whether the configuration includes a file whose name has `text` in it.
    pub(in crate::odk) fn includes_one_whose_name_has(&self, text: &str) -> bool {
        self.included.iter().any(|file| file.name.contains(text))
    }
}
