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

    /// `word`, by which a line of the configuration names a file one of its rules needs and
    /// which holds parameters, as this resolution states it. In a run that names one of them
    /// the file is the run's to name, and the word holds what stands for the parameter; in one
    /// that does not it has the text the configuration makes there
    /// ([`MakeModel::told_by_name`]). `None` where the word holds none, or one that no run may
    /// name so.
    fn named_by_a_run(&self, word: &str) -> Option<String> {
        let pieces = pieces(word);
        let of_a_run = |piece: &Piece| match piece {
            Piece::Text(text) => !text.contains(['$', ':', ';', '|', '&', '*', '?', '[', '\\', HELD_WORD]),
            Piece::Held(held) => held.kind == HeldKind::Param && self.may_name_a_file(&held.key),
        };
        let holds_one = pieces.iter().any(|piece| matches!(piece, Piece::Held(_)));
        (holds_one && pieces.iter().all(of_a_run)).then(|| {
            let stated = |piece: Piece| match piece {
                Piece::Text(text) => text.to_string(),
                Piece::Held(held) => {
                    // What stands for the parameter in a run that names it shows no blank.
                    let default = match self.is_assumed_named(&held.key) {
                        true => self.default_of(&held.key),
                        false => self.with_its_blanks(&held.key, || self.default_of(&held.key)),
                    };
                    self.named_in_needs.borrow_mut().insert(held.key.clone());
                    self.tests.borrow_mut().entry(held.key.clone()).or_default();
                    match self.is_assumed_named(&held.key) {
                        true => hold(HeldKind::Param, &held.key, ""),
                        false => {
                            self.taken_in_these_runs.borrow_mut().insert(held.key.clone());
                            held.as_read(default)
                        }
                    }
                }
            };
            pieces.into_iter().map(stated).collect()
        })
    }

    /// Note that a run that names the parameter `name` names a file a rule needs by it, where
    /// what the configuration makes its default of stands there in a run that does not.
    pub(super) fn name_a_file_by(&self, name: &str) {
        if self.may_name_a_file(name) {
            self.named_in_needs.borrow_mut().insert(name.to_string());
        }
    }

    /// Whether a run that names the parameter `name` may name a file by it: the configuration
    /// gives it a default, or no value, and reads it as that and as nothing else.
    fn may_name_a_file(&self, name: &str) -> bool {
        (self.defaulted.contains(name) || !self.vars.contains_key(name))
            && crate::plan::is_parameter_name(name)
            && !Self::is_run_input(name)
            && !matches!(name, CURDIR | crate::plan::LAUNCHER | crate::plan::MAKELEVEL | "MAKE" | "SHELL")
            && !self.overriding.contains(name)
            && !self.private.contains(name)
            && self.named_in_needs_there.as_ref().is_none_or(|there| there.contains(name))
            && !self.run_switches.contains_key(name)
            && !self.replaced_by_command_line(name)
            && !self.holds_to_its_default(name)
    }

    /// Hold to its default each parameter a run would name a file by, above the line where the
    /// configuration assigns the variable: a command line gives the value of both. Asked once
    /// every line is read.
    pub(in crate::odk) fn hold_what_is_assigned_after_a_rule_needs_it(&self) {
        let named = self.named_in_needs.take();
        let (assigned, named): (Vec<String>, Vec<String>) = named.into_iter().partition(|name| self.assigns(name));
        self.named_in_needs.borrow_mut().extend(named);
        assigned.iter().for_each(|name| self.fix_parameter(name));
    }

    /// Whether this resolution is of a run that names the parameter `name`.
    pub(super) fn is_assumed_named(&self, name: &str) -> bool {
        use crate::plan::Case;
        matches!(self.assumed_case(name), Some(Case::Is(_) | Case::Other | Case::Replaced(_)))
    }

    /// `text`, a path that the parked words of `parked` stand in, as a plan states it, where
    /// a rule needs the file and a run names it ([`MakeModel::named_by_a_run`]).
    pub(super) fn needed_path_stated(&self, parked: &Parked, text: &str) -> Option<String> {
        let mut stated = text.to_string();
        for (n, (held, _)) in parked.held.iter().enumerate().filter(|(_, (held, _))| held.kind == HeldKind::Param) {
            stated = stated.replace(&parked_word(n), &crate::plan::param_ref(&held.key));
        }
        self.is_a_file_needed(&stated).then_some(stated)
    }

    /// What the function `name` makes of `args`, where they hold the names of files the target
    /// being read for needs and a run names ([`MakeModel::named_by_a_run`]), and it makes the
    /// same of them whatever a run gives: `$(notdir $<)` is `terms.txt` where `$<` is
    /// `$(RESOURCES)/terms.txt`. `None` where what it makes depends on the value, or takes more
    /// than the text of the names.
    ///
    /// A value that is no part of one name is no value of such a target, which then says so
    /// ([`crate::spec::bind_parameters`]). So each of these names is one word here.
    pub(super) fn made_of_names(&self, name: &str, args: &[String], autos: &Autos) -> Option<String> {
        let of_the_target = |key: &str| {
            let named = ["@", "+", "|"].into_iter().filter_map(|names| autos.get(names));
            named.flat_map(pieces).any(|piece| matches!(piece, Piece::Held(held) if held.kind == HeldKind::Param && held.key == key))
        };
        // What stands for the `%` of a pattern target that is in no folder is part of one name,
        // which any text is that has no `/`.
        use crate::plan::stems::MARK;
        let is_part_of_a_name = autos.target().is_some_and(|target| target.contains(MARK) && !target.contains('/'));
        let args: Vec<String> = args.iter().map(|arg| if is_part_of_a_name { arg.replace(MARK, NO_FOLDER) } else { arg.clone() }).collect();
        // What else a name of a pattern target holds, and the names of a listing, are told
        // elsewhere.
        let is_told = |arg: &String| crate::plan::stem_values::holds_mark(arg) || crate::plan::listing::holds_stand_in(arg);
        if args.iter().any(is_told) {
            return None;
        }
        // One character stands for each parameter, as no text of a configuration is written
        // with one.
        let mut keys: Vec<String> = Vec::new();
        // Those of which one at least opens a name the recipe has from the build.
        let mut open_a_path: std::collections::BTreeSet<String> = Default::default();
        let mut texts: Vec<String> = Vec::new();
        for arg in &args {
            let mut text = String::new();
            for piece in pieces(arg) {
                match piece {
                    Piece::Text(plain) => text.push_str(plain),
                    Piece::Held(held) if held.kind == HeldKind::Param && of_the_target(&held.key) => {
                        if held.command == OPENS_A_PATH {
                            open_a_path.insert(held.key.clone());
                        }
                        let at = keys.iter().position(|key| *key == held.key).unwrap_or_else(|| {
                            keys.push(held.key.clone());
                            keys.len() - 1
                        });
                        text.push(any_text(at));
                    }
                    Piece::Held(_) => return None,
                }
            }
            texts.push(text);
        }
        if keys.is_empty() {
            return None;
        }
        let files = self.files_told_apart(autos, &keys);
        let made = function_of_names(name, &texts, &files)?;
        let back = |c: char| (0..keys.len()).find(|at| any_text(*at) == c);
        let read = |key: &String| hold(HeldKind::Param, key, if open_a_path.contains(key) { OPENS_A_PATH } else { "" });
        let made: String = made.chars().map(|c| back(c).map_or(c.to_string(), |at| read(&keys[at]))).collect();
        self.tells_the_value_from_a_name(name, &args, &made, &keys, &files).then(|| made.replace(NO_FOLDER, MARK))
    }

    /// The names of each file that the target being read for needs, with a character for each of
    /// the parameters `keys` in them ([`any_text`]): one, or those that are one file in the runs
    /// the recipe is read for ([`crate::plan::one_file`]). No two of the files are one there.
    fn files_told_apart(&self, autos: &Autos, keys: &[String]) -> Vec<Vec<String>> {
        let way = self.of_one_file.borrow();
        let mut files: Vec<(Vec<String>, Vec<String>)> = Vec::new();
        for word in ["+", "|"].into_iter().filter_map(|names| autos.get(names)).flat_map(words_with_blanks).map(|(word, _)| word) {
            let (mut name, mut text) = (String::new(), String::new());
            let is_told = pieces(word).into_iter().all(|piece| match piece {
                Piece::Text(plain) => {
                    name.push_str(plain);
                    text.push_str(plain);
                    true
                }
                Piece::Held(held) => {
                    let at = keys.iter().position(|key| *key == held.key).filter(|_| held.kind == HeldKind::Param);
                    name.push_str(&crate::plan::param_ref(&held.key));
                    text.extend(at.map(any_text));
                    at.is_some()
                }
            });
            if !is_told || text.is_empty() {
                continue;
            }
            let is_one = |(names, _): &&mut (Vec<String>, Vec<String>)| crate::plan::one_file::are_one(names, &name, &way);
            match files.iter_mut().find(is_one) {
                Some((names, texts)) => {
                    names.push(name);
                    texts.push(text);
                }
                None => files.push((vec![name], vec![text])),
            }
        }
        files.into_iter().map(|(_, texts)| texts).collect()
    }

    /// Note, of the recipe being read, each way to write the value of one of the parameters
    /// `keys` for which the function `name` makes another text of `args` than `made`, what the
    /// steps hold of it: the names in `args` that the value opens go by their names without a
    /// `./`, and a value read by itself has it ([`crate::plan::ArtefactPlan::not_written_as`]).
    /// Whether a plan says so: there is none, or it is the recipe of a target.
    fn tells_the_value_from_a_name(&self, name: &str, args: &[String], made: &str, keys: &[String], files: &[Vec<String>]) -> bool {
        use crate::plan::{bind_params, param_path_ref, param_ref, HERE, UNDER_HERE};
        for (at, key) in keys.iter().enumerate() {
            let under_here = format!("{UNDER_HERE}{}", any_text(at));
            for (way, value) in [(HERE, HERE), (HERE, UNDER_HERE), (UNDER_HERE, &under_here)] {
                let given = |text: &str| -> Option<String> {
                    let stated = |piece: Piece| match piece {
                        Piece::Text(text) => text.to_string(),
                        Piece::Held(held) if held.command == OPENS_A_PATH => param_path_ref(&held.key),
                        Piece::Held(held) => param_ref(&held.key),
                    };
                    let stated: String = pieces(text).into_iter().map(stated).collect();
                    let value = |other: &str| {
                        let at = keys.iter().position(|key| key == other).unwrap_or_default();
                        Ok(if other == key { value.to_string() } else { any_text(at).to_string() })
                    };
                    bind_params(&stated, &value).ok()
                };
                let of_the_value = args.iter().map(|arg| given(arg)).collect::<Option<Vec<_>>>();
                if of_the_value.and_then(|args| function_of_names(name, &args, files)) != given(made) {
                    let mut taking = self.taking.borrow_mut();
                    let Some(noted) = taking.not_written_as.as_mut() else { return false };
                    let ways = noted.entry(key.clone()).or_default();
                    if !ways.iter().any(|said| said == way) {
                        ways.push(way.to_string());
                    }
                }
            }
        }
        true
    }

    /// Whether `path`, which refers to parameters, is one a rule states among what it needs.
    pub(super) fn is_a_file_needed(&self, path: &str) -> bool {
        let is_it = |needed: &String| crate::plan::plain_name(needed) == crate::plan::plain_name(path);
        self.files_needed.borrow().iter().any(is_it)
    }

    /// `text`, a recipe line, with each parameter in it at its default, but for the one that is
    /// the folder of a file a rule needs ([`MakeModel::in_a_folder_of_the_run`]) and those of
    /// which `stay` says so, in the order the line has them.
    pub(super) fn settled_but_for_folders(
        &self,
        text: &str,
        stay: &[bool],
        why: &dyn Fn() -> crate::odk::gate::Structural,
    ) -> String {
        let is_a_folder = |word: &str| self.in_a_folder_of_the_run(word).is_some() && self.is_a_file_needed(&self.path_stated(word));
        let mut stay = stay.iter();
        let mut out = String::with_capacity(text.len());
        for (word, blank) in words_with_blanks(text) {
            let whole = is_a_folder(word);
            for piece in pieces(word) {
                match piece {
                    Piece::Text(text) => out.push_str(text),
                    Piece::Held(held) => {
                        let stays = held.kind == HeldKind::Param && stay.next() == Some(&true);
                        let held = hold(held.kind, &held.key, &held.command);
                        out.push_str(&if whole || stays { held } else { self.settle_parameters(&held, why) });
                    }
                }
            }
            out.push_str(blank);
        }
        out
    }

    /// Note each of `names`, what a target needs as a plan states it, that a run names.
    pub(in crate::odk) fn note_files_needed<'a>(&self, names: impl Iterator<Item = &'a String>) {
        let of_a_run = names.filter(|name| name.contains(crate::plan::PARAM_REF_OPEN));
        self.files_needed.borrow_mut().extend(of_a_run.cloned());
    }

    /// Whether `held`, which opens a path a step names, and `rest`, what stands after it
    /// there, are a file of a folder of the run.
    pub(super) fn is_a_path_stated(&self, held: &Held, rest: &str) -> bool {
        self.in_a_folder_of_the_run(&format!("{}{rest}", hold(held.kind, &held.key, &held.command))).is_some()
    }

    /// `file`, which the parked line `parked` opens with, as a plan states it: from the
    /// directory the build runs in, or in a folder of the run.
    pub(in crate::odk) fn input_stated(&self, parked: &Parked, file: String) -> String {
        if let Some(stated) = self.needed_path_stated(parked, &file).filter(|_| file.contains(HELD_OPEN)) {
            return stated;
        }
        let from_here = parked.held.iter().enumerate().find_map(|(n, (held, _))| self.path_from_here(held, file.strip_prefix(&parked_word(n))?));
        let file = from_here.unwrap_or(file);
        let opens = parked.held.iter().enumerate().find_map(|(n, (held, _))| {
            file.strip_prefix(&parked_word(n)).filter(|rest| self.is_a_path_stated(held, rest)).map(|rest| (held, rest.to_string()))
        });
        match opens {
            Some((folder, rest)) => self.carried_parameter(&folder.key, Quoting::Quoted) + &rest,
            None => file,
        }
    }

    /// `named`, a path, as a plan states it: a file that a run names with the references to its
    /// parameters, and any other as it is.
    pub(in crate::odk) fn path_stated(&self, named: &str) -> String {
        let pieces = pieces(named);
        let of_a_run = |piece: &Piece| matches!(piece, Piece::Held(held) if held.kind == HeldKind::Param);
        let is_one = pieces.iter().any(of_a_run) && pieces.iter().all(|piece| of_a_run(piece) || matches!(piece, Piece::Text(_)));
        if !is_one {
            return named.to_string();
        }
        let stated = |piece: Piece| match piece {
            Piece::Text(text) => text.to_string(),
            Piece::Held(held) => self.carried_parameter(&held.key, Quoting::Quoted),
        };
        pieces.into_iter().map(stated).collect()
    }

    /// As [`MakeModel::expand_words_for`], for the words that name what a rule needs: a
    /// file of a folder of the run stays held, for [`MakeModel::path_stated`], and where `of_a_run`
    /// so does one that a run names in any other way ([`MakeModel::named_by_a_run`]). What
    /// declares something about targets (`.PHONY: $(X)`) names them as their rules do
    /// ([`MakeModel::expand_targets_for`]).
    pub(in crate::odk) fn expand_needs_for(&self, s: &str, of_a_run: bool, why: &dyn Fn() -> crate::odk::gate::Structural) -> String {
        let before = self.in_needs.replace(of_a_run);
        let expanded = self.expand_names(s, why);
        self.in_needs.set(before);
        if !holds_command(&expanded) {
            return expanded;
        }
        // What is settled is each stretch between the words that stay as they are.
        let (mut out, mut open) = (String::new(), String::new());
        for (word, blank) in words_with_blanks(&expanded) {
            let stays = match self.in_a_folder_of_the_run(word).is_some() {
                true => Some(word.to_string()),
                false => Some(word).filter(|word| of_a_run || self.is_of_every_run(word)).and_then(|word| self.named_by_a_run(word)),
            };
            match stays {
                Some(word) => {
                    out.push_str(&self.settle(&std::mem::take(&mut open), why));
                    out.push_str(&word);
                }
                None => open.push_str(word),
            }
            open.push_str(blank);
        }
        if !of_a_run {
            self.note_who_names_a_target(&open);
        }
        out + &self.settle(&open, why)
    }

    /// Note the parameters in `names`, those of targets as a line names them, that a run may name
    /// ([`MakeModel::names_a_target`]).
    fn note_who_names_a_target(&self, names: &str) {
        let held = pieces(names).into_iter().filter_map(|piece| match piece {
            Piece::Held(held) if held.kind == HeldKind::Param && self.may_name_a_file(&held.key) => Some(held.key),
            _ => None,
        });
        self.names_a_target.borrow_mut().extend(held);
    }

    /// What `targets`, those a line of the configuration names, expand to. A name that is made
    /// of the parameters every run the build does not stop gives a value is stated with the
    /// references to them (`$(X).out` as `{param:X}.out`, with `X ?= $(error set X)`), and a run
    /// puts its values in place ([`crate::spec::name_targets`]). Any other parameter in a name is
    /// held to its default.
    pub(super) fn expand_targets_for(&self, targets: &str) -> String {
        let why = || crate::odk::gate::Structural::target_names(targets);
        let expanded = self.read_as(true, || self.expand_inner(targets, &Autos::default(), 0));
        let settled = |text: &str| {
            self.note_who_names_a_target(text);
            self.settle(text, &why)
        };
        // What is settled is each stretch between those names, and each part of one of them that
        // is another parameter.
        let (mut out, mut open) = (String::new(), String::new());
        for (word, blank) in words_with_blanks(&expanded) {
            let its_own = |piece: Piece| match piece {
                Piece::Text(text) => text.to_string(),
                Piece::Held(held) if self.is_every_runs(&held) => hold(held.kind, &held.key, &held.command),
                Piece::Held(held) => settled(&hold(held.kind, &held.key, &held.command)),
            };
            let word = match pieces(word).iter().any(|piece| matches!(piece, Piece::Held(held) if self.is_every_runs(held))) {
                true => pieces(word).into_iter().map(its_own).collect(),
                false => word.to_string(),
            };
            match Some(&word).filter(|word| holds_command(word) && self.is_of_every_run(word)).and_then(|word| self.named_by_a_run(word)) {
                Some(stated) => {
                    out.push_str(&settled(&std::mem::take(&mut open)));
                    out.push_str(&self.path_stated(&stated));
                }
                None => open.push_str(&word),
            }
            open.push_str(blank);
        }
        out + &settled(&open)
    }

    /// Whether each parameter in `word`, a name, is one every run the build does not stop gives a
    /// value, and the name no pattern.
    fn is_of_every_run(&self, word: &str) -> bool {
        let is_one = |piece: Piece| match piece {
            Piece::Text(text) => !text.contains('%'),
            Piece::Held(held) => self.is_every_runs(&held),
        };
        pieces(word).into_iter().all(is_one)
    }

    /// Whether `held` is a parameter that every run the build does not stop gives a value.
    fn is_every_runs(&self, held: &Held) -> bool {
        held.kind == HeldKind::Param && self.named_by_every_run.contains(&held.key)
    }

    /// Hold to its default each parameter a target is named by where the name decides which
    /// other lines of the configuration are about the target: a pattern rule makes one whose
    /// rule has no recipe, and a line for a pattern gives one a variable. Asked once every line
    /// is read.
    pub(in crate::odk) fn hold_what_decides_the_rule_of_a_target(&self) {
        let a_line_for_a_pattern = self.target_variables.iter().any(|line| is_pattern(&line.of));
        let depends = |rule: &Rule| a_line_for_a_pattern || (rule.recipe.is_empty() && !self.pattern_rules.is_empty());
        let of_a_run = self.rules.iter().filter(|(_, rule)| depends(rule)).flat_map(|(target, _)| crate::plan::param_refs(target));
        of_a_run.for_each(|name| self.fix_parameter(name));
    }
}

/// The character that stands for the text of the `n`th parameter in the name of a file
/// ([`function_of_names`]).
fn any_text(n: usize) -> char {
    char::from_u32(0xF800 + n as u32).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// What stands for a text that has no `/` in it.
const NO_FOLDER: &str = "\u{F8FF}";

/// Whether `c` stands for any text at all, that of a parameter.
fn is_any_text(c: char) -> bool {
    ('\u{F800}'..='\u{F8FF}').contains(&c)
}

/// What the function `name` makes of `args`, whose words hold characters that each stand for
/// some text without a blank ([`any_text`]), where that is the same whatever they stand for.
/// `files` are names that are told apart, each with those that are one file with it.
fn function_of_names(name: &str, args: &[String], files: &[Vec<String>]) -> Option<String> {
    let fits_whatever = |pattern: &str, word: &str| -> Option<Option<String>> {
        let file_of = |name: &str| files.iter().position(|names| names.iter().any(|known| known == name));
        match (file_of(pattern), file_of(word)) {
            (Some(pattern), Some(word)) => Some((pattern == word).then(String::new)),
            _ => fits_whatever(pattern, word),
        }
    };
    let each = |list: &str, made: &dyn Fn(&str) -> Option<String>| -> Option<String> {
        let made: Option<Vec<String>> = list.split_whitespace().map(made).collect();
        Some(made?.join(" "))
    };
    // The part of a word after the last character that stands for any text, with the word
    // before it: what the word ends with, whatever that is.
    let ending = |word: &str| -> (usize, bool) {
        let at = word.char_indices().filter(|(_, c)| is_any_text(*c)).last();
        at.map_or((0, false), |(at, c)| (at + c.len_utf8(), true))
    };
    // Where the last part of the path `word` opens, and where its suffix does.
    let last_part = |word: &str| -> Option<usize> {
        let known = word.replace(NO_FOLDER, "_".repeat(NO_FOLDER.len()).as_str());
        let (from, holds_any) = ending(&known);
        match known[from..].rfind('/') {
            Some(at) => Some(from + at + 1),
            None => (!holds_any).then_some(0),
        }
    };
    let suffix_at = |word: &str| -> Option<usize> {
        let (from, _) = ending(word);
        match (word[from..].rfind('.'), last_part(word)) {
            (Some(at), part) if part.is_none_or(|part| from + at >= part) => Some(from + at),
            (_, Some(part)) if !word[part..].contains(is_any_text) => Some(word.len()),
            _ => None,
        }
    };
    let [first, ..] = args else { return None };
    let without_any = |text: &String| !text.contains(is_any_text);
    match (name, args) {
        ("notdir", [_]) => each(first, &|word| Some(word[last_part(word)?..].to_string())),
        ("dir", [_]) => each(first, &|word| Some(if last_part(word)? == 0 { "./" } else { &word[..last_part(word)?] }.to_string())),
        ("suffix", [_]) => each(first, &|word| Some(word[suffix_at(word)?..].to_string())).map(|made| words_of(&made)),
        ("basename", [_]) => each(first, &|word| Some(word[..suffix_at(word)?].to_string())),
        ("strip" | "firstword" | "lastword", [_]) => {
            let mut words = first.split_whitespace();
            Some(match name {
                "strip" => words_of(first),
                "firstword" => words.next().unwrap_or_default().to_string(),
                _ => words.next_back().unwrap_or_default().to_string(),
            })
        }
        ("word", [n, list]) => {
            let at: usize = n.trim().parse().ok()?;
            Some(list.split_whitespace().nth(at.checked_sub(1)?).unwrap_or_default().to_string())
        }
        ("wordlist", [from, to, list]) => {
            let (from, to): (usize, usize) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
            let words = list.split_whitespace().take(to).skip(from.checked_sub(1)?);
            Some(words.collect::<Vec<_>>().join(" "))
        }
        ("words", [_]) => Some(first.split_whitespace().count().to_string()),
        ("addprefix", [put, list]) if without_any(put) => each(list, &|word| Some(format!("{put}{word}"))),
        ("addsuffix", [put, list]) if without_any(put) => each(list, &|word| Some(format!("{word}{put}"))),
        ("filter" | "filter-out", [patterns, list]) => {
            let mut kept = Vec::new();
            for word in list.split_whitespace() {
                let fits: Option<Vec<bool>> = patterns.split_whitespace().map(|p| Some(fits_whatever(p, word)?.is_some())).collect();
                if fits?.contains(&true) == (name == "filter") {
                    kept.push(word);
                }
            }
            Some(kept.join(" "))
        }
        ("patsubst", [pattern, to, list]) if !pattern.contains('\\') && !to.contains('\\') => each(list, &|word| {
            Some(match fits_whatever(pattern.trim(), word)? {
                Some(stem) if pattern.contains('%') => to.replacen('%', &stem, 1),
                Some(_) => to.clone(),
                None => word.to_string(),
            })
        }),
        _ => None,
    }
}

/// The words of `text`, a blank between each two.
fn words_of(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the `%` of `pattern` stands for in `word`, or nothing where the word does not fit it,
/// where that is so whatever the characters of either that stand for any text do
/// ([`any_text`]). `None` where it depends on that.
fn fits_whatever(pattern: &str, word: &str) -> Option<Option<String>> {
    // Whether `text` opens with `part`, character by character from one end.
    fn opens(text: &mut dyn Iterator<Item = char>, part: &mut dyn Iterator<Item = char>) -> Option<bool> {
        for wanted in part {
            match text.next() {
                Some(c) if c == wanted => {}
                Some(c) if is_any_text(c) || is_any_text(wanted) => return None,
                None if is_any_text(wanted) => return None,
                _ => return Some(false),
            }
        }
        Some(true)
    }
    let Some((before, after)) = pattern.split_once('%') else {
        return match opens(&mut word.chars(), &mut pattern.chars())? {
            true if word.len() == pattern.len() => Some(Some(String::new())),
            true if word[pattern.len()..].contains(|c| !is_any_text(c)) => Some(None),
            true => None,
            false => Some(None),
        };
    };
    if !opens(&mut word.chars(), &mut before.chars())? || !opens(&mut word.chars().rev(), &mut after.chars().rev())? {
        return Some(None);
    }
    let stem = word.get(before.len()..word.len().checked_sub(after.len())?)?;
    Some(Some(stem.to_string()))
}

/// The words of `text`, each with the blanks after it. A blank within what is held
/// ([`hold`]) parts no words.
pub(super) fn words_with_blanks(text: &str) -> Vec<(&str, &str)> {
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
/// them: each reference is the value of its parameter, held as any other reading of it is, and
/// one that opens a name is read as that ([`OPENS_A_PATH`]).
pub(super) fn as_a_recipe_reads(names: &str) -> String {
    let mut read = String::with_capacity(names.len());
    let mut rest = names;
    while let Some(at) = rest.find(crate::plan::PARAM_REF_OPEN) {
        let Some(close) = rest[at..].find('}') else { break };
        read.push_str(&rest[..at]);
        let opens_a_name = read.is_empty() || read.ends_with(char::is_whitespace);
        let held = |name: &str| Ok(hold(HeldKind::Param, name, if opens_a_name { OPENS_A_PATH } else { "" }));
        let (reference, after) = rest[at..].split_at(close + 1);
        read.push_str(&crate::plan::bind_params(reference, &held).unwrap_or_else(|_| reference.to_string()));
        rest = after;
    }
    read + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `X` stands for any text in what follows, and `N` for any that has no `/`.
    #[test]
    fn a_function_of_names_gives_what_it_does_for_every_text() {
        let made = |name: &str, args: &[&str]| -> Option<String> {
            let any = any_text(0).to_string();
            let args: Vec<String> = args.iter().map(|arg| arg.replace('X', &any).replace('N', NO_FOLDER)).collect();
            function_of_names(name, &args, &[]).map(|made| made.replace(&any, "X").replace(NO_FOLDER, "N"))
        };
        for (name, args, gives) in [
            ("notdir", &["X/a.txt b/c.txt"][..], Some("a.txt c.txt")),
            ("notdir", &["Xa.txt"], None),
            ("notdir", &["X/d/"], Some("")),
            ("notdir", &["X/N.txt N"], Some("N.txt N")),
            ("dir", &["X/N.txt"], Some("X/")),
            ("suffix", &["X/N.txt"], Some(".txt")),
            ("suffix", &["X/N"], None),
            ("dir", &["X/a.txt c.txt"], Some("X/ ./")),
            ("dir", &["X.txt"], None),
            ("suffix", &["X/a.txt X/b"], Some(".txt")),
            ("suffix", &["X.tsv"], Some(".tsv")),
            ("suffix", &["X"], None),
            ("basename", &["X/a.b.txt X.tsv X/c"], Some("X/a.b X X/c")),
            ("patsubst", &["%.txt", "%.owl", "X/a.txt X/b.tsv"], Some("X/a.owl X/b.tsv")),
            ("patsubst", &["X/%", "%", "X/a.txt"], Some("a.txt")),
            ("patsubst", &["other/%", "%", "X/a.txt"], None),
            ("patsubst", &["%.txt", "%", "Xt"], None),
            ("patsubst", &["d/%", "%", "e/X"], Some("e/X")),
            ("filter", &["%.txt", "X/a.txt X/b.tsv"], Some("X/a.txt")),
            ("filter-out", &["X/a.txt", "X/a.txt X/b.tsv"], Some("X/b.tsv")),
            ("filter", &["k.txt", "X/a.txt"], None),
            ("subst", &[".txt", "", "X/a.txt"], None),
            ("sort", &["X/b X/a"], None),
        ] {
            assert_eq!(made(name, args).as_deref(), gives, "$({name} {})", args.join(","));
        }
    }

    #[test]
    fn a_blank_within_a_held_command_parts_no_words() {
        let held = hold(HeldKind::Wildcard, "1", "a b");
        let text = format!(" x  {held}/c\ty");
        let words = words_with_blanks(&text);
        assert_eq!(words, [("", " "), ("x", "  "), (&format!("{held}/c")[..], "\t"), ("y", "")]);
        assert_eq!(words.iter().map(|(word, blank)| format!("{word}{blank}")).collect::<String>(), text);
    }
}
