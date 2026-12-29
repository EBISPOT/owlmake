//! The files a configuration is read from, as the configuration itself names them
//! (`$(MAKEFILE_LIST)`).
//!
//! A configuration asks for them to find the folder it is in, which a plan states as it
//! states any folder, or to print a help text made of its comments. The second opens the
//! files, and a build from the plan has none of them: the target whose recipe does is
//! refused by name, and the rest of the build is not.

use super::*;

/// The variable that names them.
pub(in crate::odk) const NAMED_BY: &str = "MAKEFILE_LIST";

/// What stands before the name of one of them in expanded text, while a plan is written.
const MARK: char = '\u{f8f1}';

/// Whether `text` names one of them.
pub(in crate::odk) fn names_one(text: &str) -> bool {
    text.contains(MARK)
}

/// `text` with the name of each of them as it is.
pub(in crate::odk) fn as_plain_names(text: &str) -> String {
    text.replace(MARK, "")
}

/// `name`, that of one of them, as expanded text holds it: what `$(dir …)` takes of it
/// names none.
fn marked(name: &str) -> String {
    let own = name.rfind('/').map_or(0, |slash| slash + 1);
    format!("{}{MARK}{}", &name[..own], &name[own..])
}

impl MakeModel {
    /// Take the file `name` for one the configuration is read from.
    pub(in crate::odk) fn reads_a_build_file(&mut self, name: &str) {
        self.build_files.push(name.to_string());
    }

    /// The files the configuration is read from, each as the line that reads it names it.
    pub(in crate::odk) fn files_read(&self) -> &[String] {
        &self.build_files
    }

    /// What `$(MAKEFILE_LIST)` gives where the reading has come to: the files so far.
    pub(super) fn build_files(&self) -> String {
        self.names_its_files.set(true);
        self.build_files.iter().map(|name| marked(name)).collect::<Vec<_>>().join(" ")
    }

    /// Whether anything read so far asks for them.
    pub(in crate::odk) fn has_named_its_files(&self) -> bool {
        self.names_its_files.get()
    }

    /// Whether `other`, the configuration read under other values of its switches, is read
    /// from other files.
    pub(in crate::odk) fn reads_other_files(&self, other: &MakeModel) -> bool {
        self.build_files != other.build_files
    }

    /// `made`, what a function gives for `given`: where that names one of the files, so
    /// does each word that is the name of one.
    pub(super) fn still_naming(&self, given: &[String], made: String) -> String {
        if !self.names_its_files.get() || !given.iter().any(|text| names_one(text)) {
            return made;
        }
        let word = |word: &str| match self.build_files.iter().any(|name| name == word) {
            true => marked(word),
            false => word.to_string(),
        };
        made.split(' ').map(word).collect::<Vec<_>>().join(" ")
    }

    /// Say of the recipe being read that no plan can state it where `text`, which it opens
    /// what it names of, holds the name of one of the files as a name of its own.
    pub(in crate::odk) fn note_an_opened_build_file(&self, text: &str) {
        let goes_on = |c: char| c.is_alphanumeric() || "._-+/".contains(c);
        let opens = text.split(MARK).skip(1).any(|named| {
            let own = |name: &String| name.rsplit('/').next().and_then(|own| named.strip_prefix(own));
            self.build_files.iter().filter_map(own).any(|after| !after.starts_with(goes_on))
        });
        if opens {
            self.undecided.borrow_mut().insert(format!(
                "it opens the files the build configuration is read from (`$({NAMED_BY})`), and a build from the plan has none"
            ));
        }
    }

    /// `steps`, those of the recipe being read, with the name of each of the files as it is
    /// ([`MakeModel::note_an_opened_build_file`]). A message may name one.
    pub(in crate::odk) fn with_plain_names(&self, steps: &[Step]) -> anyhow::Result<Vec<Step>> {
        crate::spec::rewrite_step_strings(steps, &mut |_, field, text| {
            if field != "message" {
                self.note_an_opened_build_file(text);
            }
            Ok(names_one(text).then(|| as_plain_names(text)))
        })
    }
}
