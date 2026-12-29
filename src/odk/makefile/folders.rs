//! Files of a folder outside the repository that a run may name.
//!
//! `RESOURCES ?= /opt/resources` leaves to each run which folder a rule reads
//! `$(RESOURCES)/terms.txt` from. No rule of the build makes a file outside the
//! repository, so which rules there are does not depend on the folder: the plan states
//! such a file with a reference to the parameter (`{param:RESOURCES}/terms.txt`), among
//! the prerequisites of a target and as a path one of its steps names, and a run puts the
//! folder in place ([`crate::spec::bind_parameters`]).

use super::*;

impl MakeModel {
    /// Whether the variable `name`, with a path from it after it, is a folder outside the
    /// repository that a run may name: the configuration gives it only a default, an
    /// absolute path in plain text that is one for every reading of it, or no value, and
    /// then the path is from the root.
    fn is_a_folder_of_the_run(&self, name: &str) -> bool {
        let is_left = (self.defaulted.contains(name) || !self.vars.contains_key(name))
            && crate::plan::is_parameter_name(name)
            && !Self::is_run_input(name)
            && !self.overriding.contains(name)
            && !self.run_switches.contains_key(name)
            && !self.computed(name)
            && !self.replaced_by_command_line(name);
        is_left && self.defaults.borrow().get(name).is_some_and(|default| crate::plan::is_outside(default))
    }

    /// The parameter that `named`, a path a line of the configuration gives, opens with,
    /// and the rest of the path, where that is a folder of the run
    /// ([`MakeModel::is_a_folder_of_the_run`]).
    pub(in crate::odk) fn in_a_folder_of_the_run(&self, named: &str) -> Option<(String, String)> {
        match &pieces(named)[..] {
            [Piece::Held(folder), Piece::Text(rest)] if folder.kind == HeldKind::Param => {
                let is_a_path = rest.starts_with('/') && !rest.contains(['%', '$', ' ', '\t']);
                (is_a_path && self.is_a_folder_of_the_run(&folder.key)).then(|| (folder.key.clone(), rest.to_string()))
            }
            _ => None,
        }
    }

    /// Whether `held`, which opens a path a step names, and `rest`, what stands after it
    /// there, are a file of a folder of the run.
    pub(super) fn is_a_path_stated(&self, held: &Held, rest: &str) -> bool {
        self.in_a_folder_of_the_run(&format!("{}{rest}", hold(held.kind, &held.key, &held.command))).is_some()
    }

    /// `file`, which the parked line `parked` opens with, as a plan states it: from the
    /// directory the build runs in, or in a folder of the run.
    pub(in crate::odk) fn input_stated(&self, parked: &Parked, file: String) -> String {
        let file = parked.from_the_build_dir(file);
        let opens = parked.held.iter().enumerate().find_map(|(n, (held, _))| {
            file.strip_prefix(&parked_word(n)).filter(|rest| self.is_a_path_stated(held, rest)).map(|rest| (held, rest.to_string()))
        });
        match opens {
            Some((folder, rest)) => self.carried_parameter(&folder.key, Quoting::Quoted) + &rest,
            None => file,
        }
    }

    /// `named`, a path, as a plan states it: a file of a folder of the run with the
    /// reference to its parameter, and any other as it is.
    pub(in crate::odk) fn path_stated(&self, named: &str) -> String {
        match self.in_a_folder_of_the_run(named) {
            Some((folder, rest)) => self.carried_parameter(&folder, Quoting::Quoted) + &rest,
            None => named.to_string(),
        }
    }

    /// As [`MakeModel::expand_words_for`], for the words that name what a rule needs: a
    /// file of a folder of the run stays held, for [`MakeModel::path_stated`].
    pub(in crate::odk) fn expand_needs_for(&self, s: &str, why: &dyn Fn() -> crate::odk::gate::Structural) -> String {
        let expanded = self.read_as(true, || self.expand_inner(s, &Autos::default(), 0));
        if !holds_command(&expanded) {
            return expanded;
        }
        // What is settled is each stretch between the words that stay as they are.
        let (mut out, mut open) = (String::new(), String::new());
        for (word, blank) in words_with_blanks(&expanded) {
            if self.in_a_folder_of_the_run(word).is_some() {
                out.push_str(&self.settle(&std::mem::take(&mut open), why));
                out.push_str(word);
            } else {
                open.push_str(word);
            }
            open.push_str(blank);
        }
        out + &self.settle(&open, why)
    }
}

/// The words of `text`, each with the blanks after it. A blank within what is held
/// ([`hold`]) parts no words.
fn words_with_blanks(text: &str) -> Vec<(&str, &str)> {
    let mut words = Vec::new();
    let (mut start, mut end, mut depth) = (0, None, 0usize);
    for (at, c) in text.char_indices() {
        match c {
            HELD_OPEN => depth += 1,
            HELD_CLOSE => depth = depth.saturating_sub(1),
            _ => {}
        }
        match (depth == 0 && c.is_whitespace(), end) {
            (true, None) => end = Some(at),
            (false, Some(ended)) => {
                words.push((&text[start..ended], &text[ended..at]));
                (start, end) = (at, None);
            }
            _ => {}
        }
    }
    let ended = end.unwrap_or(text.len());
    words.push((&text[start..ended], &text[ended..]));
    words
}

/// `names`, prerequisites as a plan states them, as the recipe that is given them reads
/// them: the reference that opens a file of a folder of the run is the value of its
/// parameter, held as any other reading of it is.
pub(super) fn as_a_recipe_reads(names: &str) -> String {
    let held = |name: &str| Ok(hold(HeldKind::Param, name, ""));
    crate::plan::bind_params(names, &held).unwrap_or_else(|_| names.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_within_a_held_command_parts_no_words() {
        let held = hold(HeldKind::Wildcard, "1", "a b");
        let text = format!(" x  {held}/c\ty");
        let words = words_with_blanks(&text);
        assert_eq!(words, [("", " "), ("x", "  "), (&format!("{held}/c")[..], "\t"), ("y", "")]);
        assert_eq!(words.iter().map(|(word, blank)| format!("{word}{blank}")).collect::<String>(), text);
    }
}
