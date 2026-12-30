//! The functions of a build configuration that do more than make one text of others:
//! `$(if …)`, `$(or …)` and `$(and …)`, which choose between texts, `$(error …)`, which
//! stops the build, and `$(realpath …)` and `$(abspath …)`, which name files from the
//! root.
//!
//! Which text a choice gives is told by whether another holds anything, and who knows that
//! differs. Plain text is known while the plan is written. Where a run gives the text
//! its value — a parameter — whether it is empty is a case of the parameter, as it is
//! where a conditional asks ([`MakeModel::is_of_the_text`]), and the plan states each.
//! What a command prints or a folder holds is known as a recipe is about to run: the
//! plan states both texts, and what decides between them
//! ([`crate::plan::step::Choice`]).

use super::{hold, holds_command, pieces, Autos, Captures, Held, HeldKind, MakeModel, Piece, CURDIR};
use crate::plan::step::{Capture, CaptureWord, Choice};
use crate::plan::{listing, VERSION_REF};

/// What stands between the three texts of a choice the build makes
/// ([`HeldKind::Chosen`]): the one that decides, and the two there are.
const CHOICE_SEP: char = '\u{5}';

/// Whether a text holds anything, a blank included.
enum Holds {
    Something,
    Nothing,
    /// What this comes to when the build runs says.
    ForTheRun(String),
}

/// The three texts of the choice `command` is.
pub(super) fn texts_of(command: &str) -> [&str; 3] {
    let mut parts = [""; 3];
    let (mut depth, mut from, mut nth) = (0usize, 0, 0);
    for (at, c) in command.char_indices() {
        match c {
            super::HELD_OPEN => depth += 1,
            super::HELD_CLOSE => depth = depth.saturating_sub(1),
            CHOICE_SEP if depth == 0 && nth < 2 => {
                parts[nth] = &command[from..at];
                (from, nth) = (at + c.len_utf8(), nth + 1);
            }
            _ => {}
        }
    }
    parts[nth] = &command[from..];
    parts
}

/// The choice the build makes by `asked` between `then` and `other`, which the
/// configuration writes `$(call)`.
pub(super) fn hold_choice(call: &str, asked: &str, then: &str, other: &str) -> String {
    hold(HeldKind::Chosen, call, &choice_text(asked, then, other))
}

/// The three texts of a choice as one ([`texts_of`]).
pub(super) fn choice_text(asked: &str, then: &str, other: &str) -> String {
    format!("{asked}{CHOICE_SEP}{then}{CHOICE_SEP}{other}")
}

/// What reading a recipe comes to that is for its target alone to say
/// ([`MakeModel::met_by`]).
#[derive(Default)]
pub(in crate::odk) struct Met {
    /// Why no plan can state how the target is made.
    pub unstated: Vec<String>,
    /// What the recipe stops with in place of running.
    pub stops_with: Option<String>,
}

impl MakeModel {
    /// What `read` gives, which reads the recipe of one target or the value of one
    /// variable, and what it comes to that is no more than that recipe's or that value's
    /// to say: the functions it calls that owlmake does not implement, and the
    /// `$(error …)` it comes to.
    pub(in crate::odk) fn met_by<T>(&self, read: impl FnOnce() -> T) -> (T, Met) {
        let before = (self.unknown_functions.take(), self.undecided.take(), self.stops_with.take());
        let value = read();
        let unknown = self.unknown_functions.replace(before.0);
        let undecided = self.undecided.replace(before.1);
        let unknown = unknown.iter().map(|f| format!("it calls `{f}`, a function owlmake does not implement"));
        let unstated = unknown.chain(undecided).collect();
        (value, Met { unstated, stops_with: self.stops_with.replace(before.2) })
    }

    /// Refuse the plan for what a recipe was found to do that no target of the plan says
    /// ([`MakeModel::met_by`]): one of something the build makes otherwise.
    pub(in crate::odk) fn refuse_what_no_target_says(&self) {
        let stops = self.stops_with.take().map(|text| format!("a recipe that no target of the plan runs stops with: {text}"));
        self.undecided.take().into_iter().chain(stops).for_each(|what| self.refuse(what));
    }

    /// What `$(if …)`, `$(or …)` or `$(and …)`, as `name` says, gives for the arguments
    /// `given`, each as it is written: only the ones it comes to are expanded. The
    /// blanks around a text that decides are no part of it, and those around the two
    /// texts of an `if` are part of them.
    pub(super) fn chosen(&self, name: &str, given: &[&str], autos: &Autos, depth: usize) -> String {
        let expanded = |text: &str| self.expand_inner(text, autos, depth + 1);
        let Some((first, rest)) = given.split_first().filter(|_| self.has_its_arguments(name, given.len())) else {
            return String::new();
        };
        // Of a text that decides and is not given, only whether it is empty is read.
        let only_decides = name == "if" || (name == "and" && !rest.is_empty());
        let asked = match only_decides {
            true => self.read_as(true, || expanded(first.trim())),
            false => expanded(first.trim()),
        };
        let or_nothing = |n: usize| rest.get(n).map_or(String::new(), |text| expanded(text));
        let call = format!("$({name} {})", super::shown(&given.join(",")));
        match name {
            "if" => self.choice(&call, &asked, rest, autos, &|| or_nothing(0), &|| or_nothing(1)),
            _ if rest.is_empty() => asked,
            "or" => self.choice(&call, &asked, rest, autos, &|| asked.clone(), &|| self.chosen(name, rest, autos, depth)),
            _ => self.choice(&call, &asked, rest, autos, &|| self.chosen(name, rest, autos, depth), &String::new),
        }
    }

    /// The text `then` gives where `asked` holds anything, and the one `other` gives
    /// where it is empty. `written` are the two as the configuration writes them.
    fn choice(
        &self,
        call: &str,
        asked: &str,
        written: &[&str],
        autos: &Autos,
        then: &dyn Fn() -> String,
        other: &dyn Fn() -> String,
    ) -> String {
        let asked = match self.holds(asked, autos) {
            Holds::Something => return then(),
            Holds::Nothing => return other(),
            Holds::ForTheRun(asked) => asked,
        };
        // What an assignment gives a variable is worked out while the plan is written.
        if written.iter().any(|text| self.holds_an_eval(text)) {
            self.refuse(format!(
                "`{call}`{}: whether its `$(eval …)` is read is known only when the build runs",
                autos.target().map(|t| format!(" in the recipe of `{}`", crate::plan::stems::spelled(t))).unwrap_or_default()
            ));
            return String::new();
        }
        let before = (self.stops_with.take(), self.stopped.take());
        let said = || self.messages.borrow().as_ref().map_or(0, Vec::len);
        let said_before = said();
        let (then, other) = (then(), other());
        if said() > said_before {
            self.refuse(format!("which message `{call}` prints is known only when the build runs"));
        }
        let (recipe_stops, line_stops) = (self.stops_with.replace(before.0), self.stopped.replace(before.1));
        if line_stops.is_some() {
            self.refuse(format!("whether `{call}` stops the build with its `$(error …)`, which is known only when the build runs"));
            return String::new();
        }
        if recipe_stops.is_some() {
            self.undecided.borrow_mut().insert(format!(
                "whether `{call}` stops the build with its `$(error …)` is known only when the build runs"
            ));
            return String::new();
        }
        // The names of a listing are held as such in either text.
        let held = |text: String| match super::unheld_stand_in(&text) {
            true => hold(HeldKind::Computed, call, &text),
            false => text,
        };
        hold_choice(call, &asked, &held(then), &held(other))
    }

    /// Whether `text`, which is expanded, holds anything.
    fn holds(&self, text: &str, autos: &Autos) -> Holds {
        // More than the names of one listing, which may be none, is there whatever
        // files there are, and so is the one name a loop stands at.
        let is_there = |text: &str| {
            !text.is_empty()
                && (!listing::holds_stand_in(text) || text.contains(char::is_whitespace) || autos.names_one(text))
        };
        let mut asked = String::new();
        for piece in pieces(text) {
            let held = match piece {
                // The version is what the run says it is, which may be nothing. One that
                // the configuration names none of is there where the run names one.
                Piece::Text(text) if !text.is_empty() && text.replace(VERSION_REF, "").is_empty() => {
                    match !self.value_of_input("VERSION").is_empty() {
                        true => asked.push_str(VERSION_REF),
                        false if self.is_given_a_value("VERSION") => return Holds::Something,
                        false => {}
                    }
                    continue;
                }
                // What a pattern target computes from its name is nothing for some names.
                Piece::Text(text) if self.may_be_nothing(text) => {
                    self.stem_use("decides whether a text of `$(if …)`, `$(or …)` or `$(and …)` is empty".to_string());
                    return Holds::Something;
                }
                Piece::Text(text) if is_there(text) => return Holds::Something,
                Piece::Text(text) => {
                    asked.push_str(&hold(HeldKind::Computed, text, text));
                    continue;
                }
                Piece::Held(held) => held,
            };
            match held.kind {
                HeldKind::Backticks => return Holds::Something,
                HeldKind::Param if held.key == CURDIR || self.is_given_a_value(&held.key) => return Holds::Something,
                HeldKind::Param => {}
                HeldKind::Given => match self.holds(&self.as_none_has_given_it(&held), autos) {
                    Holds::Something => return Holds::Something,
                    Holds::Nothing => {}
                    Holds::ForTheRun(more) => asked.push_str(&more),
                },
                HeldKind::Computed if pieces(&held.command).iter().any(|p| matches!(p, Piece::Text(t) if is_there(t))) => {
                    return Holds::Something;
                }
                HeldKind::Wildcard if held.command.trim().is_empty() => {}
                _ => asked.push_str(&hold(held.kind, &held.key, &held.command)),
            }
        }
        if asked.is_empty() { Holds::Nothing } else { Holds::ForTheRun(asked) }
    }

    /// Whether the parameter `name` is given a value, by the run or by its default.
    fn is_given_a_value(&self, name: &str) -> bool {
        !self.is_of_the_text(name, "", false)
    }

    /// Whether the function `name` is given as many arguments as it takes, `given` being
    /// how many there are. One given fewer stops whatever reads it, which says so.
    pub(super) fn has_its_arguments(&self, name: &str, given: usize) -> bool {
        let least = match name {
            "subst" | "patsubst" | "foreach" | "wordlist" => 3,
            "addprefix" | "addsuffix" | "filter" | "filter-out" | "word" | "join" | "findstring" | "if" => 2,
            _ => 0,
        };
        if given < least {
            self.undecided.borrow_mut().insert(format!("it calls `{name}` with {given} of the {least} arguments it takes"));
        }
        given >= least
    }

    /// `$(error TEXT)`: the recipe that reads it is not run, and its target fails with
    /// `text`. A line of the configuration that comes to one stops the build, and nothing
    /// below the line is read ([`MakeModel::stops`]). One that a value read for no target
    /// comes to, or a line that is only looked at, stops nothing ([`MakeModel::value_alone`],
    /// [`MakeModel::line_words`]).
    pub(super) fn stop(&self, text: &str, autos: &Autos) -> String {
        let alone = self.stops_alone.borrow_mut().as_mut().map(|stops| drop(stops.get_or_insert_with(|| text.trim().to_string())));
        match autos.target() {
            _ if alone.is_some() => {}
            Some(_) => {
                self.stops_with.borrow_mut().get_or_insert_with(|| super::shown(text).trim().to_string());
            }
            None if self.reads_its_lines.get() => {
                self.stopped.borrow_mut().get_or_insert_with(|| text.trim().to_string());
            }
            None => self.refuse(super::stops_every_build(&super::shown(text))),
        }
        String::new()
    }

    /// `$(realpath NAMES)` and `$(abspath NAMES)`, as `name` says: each of `names` from
    /// the root. The first follows the links there are and leaves out a name no file
    /// has, so the build finds it out; the second is made of the text alone, and only
    /// what the run knows of it is left to the run. The directory the build runs in and
    /// those above it are there, and either gives the one path of each.
    pub(super) fn absolute(&self, name: &str, names: &str) -> String {
        let plain = |piece: &Piece| matches!(piece, Piece::Text(_));
        if name == "abspath" && pieces(names).iter().all(plain) {
            let from_the_root: Option<Vec<String>> = names.split_whitespace().map(|word| from_the_root(word)).collect();
            if let Some(words) = from_the_root {
                return words.join(" ");
            }
        }
        match self.directory_named(names).as_deref() {
            Some("") => return hold(HeldKind::Param, CURDIR, ""),
            Some(above) => return self.substitution(HeldKind::Expanded, &format!("{PATH_OF}{above}")),
            None => {}
        }
        let names: String = pieces(names)
            .into_iter()
            .map(|piece| match piece {
                Piece::Text(text) => quoted(text),
                Piece::Held(h) => hold(h.kind, &h.key, &h.command),
            })
            .collect();
        let command = match name {
            "realpath" => format!("for f in {names}; do [ -e \"$f\" ] && readlink -f \"$f\"; done"),
            _ => format!("for f in {names}; do realpath -ms \"$f\"; done"),
        };
        self.substitution(HeldKind::Expanded, &command)
    }

    /// The directory `held` is the path of, as it is named from the one the build runs in,
    /// where it is that one (nothing) or one above it (`../..`): `$(CURDIR)`, what `pwd`
    /// prints, and what [`MakeModel::absolute`] makes of either. A plan states what stands
    /// under it from there, whatever a run gives the variable it is, so none may.
    fn directory_of(&self, held: &Held) -> Option<String> {
        let command = match held.kind {
            HeldKind::Param => return (held.key == CURDIR).then(String::new),
            HeldKind::Expanded | HeldKind::Stripped => held.command.clone(),
            HeldKind::Named => self.named_command(&held.key),
            _ => return None,
        };
        let directory = match command.trim() {
            "pwd" => "",
            command => command.strip_prefix(PATH_OF).filter(|above| above.split('/').all(|part| part == ".."))?,
        };
        if held.kind == HeldKind::Named {
            self.more_than_a_variable.borrow_mut().insert(held.key.clone());
        }
        Some(directory.to_string())
    }

    /// The directory `names` is one name of, as [`MakeModel::directory_of`] says it: one it
    /// says, with nothing but `.` and `..` under it (`$(CURDIR)/../../`).
    fn directory_named(&self, names: &str) -> Option<String> {
        let read = pieces(names.trim());
        let (held, under) = match &read[..] {
            [Piece::Held(held)] => (held, ""),
            [Piece::Held(held), Piece::Text(under)] if under.starts_with('/') => (held, *under),
            _ => return None,
        };
        let steps_up = under.split('/').filter(|part| !matches!(*part, "" | "."));
        if steps_up.clone().any(|part| part != "..") {
            return None;
        }
        let directory = self.directory_of(held)?;
        let all: Vec<&str> = directory.split('/').filter(|part| !part.is_empty()).chain(steps_up).collect();
        Some(all.join("/"))
    }

    /// The path made of `held` and `under`, what stands after it there, from the directory the
    /// build runs in, where it is one under that directory or under one above it.
    pub(super) fn path_from_here(&self, held: &Held, under: &str) -> Option<String> {
        if !under.is_empty() && !under.starts_with('/') || holds_command(under) {
            return None;
        }
        let directory = self.directory_of(held)?;
        let under = under.trim_start_matches('/');
        Some(match (directory.is_empty(), under.is_empty()) {
            (true, true) => ".".to_string(),
            (true, false) => under.to_string(),
            (false, true) => directory,
            (false, false) => format!("{directory}/{under}"),
        })
    }

    /// The capture that makes the choice `h` in a recipe of `target`. The commands of
    /// the two texts run where the choice takes the text.
    pub(super) fn chosen_capture(&self, h: &Held, captures: &mut Captures, target: Option<&str>) -> Capture {
        let [asked, then, other] = texts_of(&h.command);
        let r#if = self.written(asked, captures, target);
        let before = std::mem::replace(&mut captures.on_demand, true);
        let choice = Choice { r#if, then: self.written(then, captures, target), r#else: self.written(other, captures, target) };
        captures.on_demand = before;
        Capture {
            command: String::new(),
            words: vec![CaptureWord::Choice(choice)],
            on_demand: before,
            requires: Vec::new(),
            as_assignment: self.read_as_assignment.borrow().get(&h.key).copied(),
            expanded: false,
            strip: false,
            word: false,
            single_quoted: false,
            prints_nothing: false,
            given_by_command_line: false,
            message: None,
            under: Default::default(),
            given: Vec::new(),
            environment: Default::default(),
        }
    }

    /// What a function of text, given `args` of which one is a choice the build makes,
    /// gives: the choice between what `function` gives for each of the two texts. `None`
    /// where no argument holds one.
    pub(super) fn of_each_choice(
        &self,
        call: &str,
        args: &[String],
        function: &dyn Fn(&[String]) -> String,
    ) -> Option<String> {
        let is_one = |piece: &Piece| matches!(piece, Piece::Held(h) if h.kind == HeldKind::Chosen);
        let (nth, all, at) = args.iter().enumerate().find_map(|(nth, arg)| {
            let all = pieces(arg);
            let at = all.iter().position(is_one)?;
            Some((nth, all, at))
        })?;
        let Piece::Held(choice) = &all[at] else { return None };
        let [asked, then, other] = texts_of(&choice.command);
        let with = |text: &str| -> String {
            let around = all.iter().enumerate().map(|(n, piece)| match piece {
                _ if n == at => text.to_string(),
                Piece::Text(text) => text.to_string(),
                Piece::Held(h) => hold(h.kind, &h.key, &h.command),
            });
            let mut args = args.to_vec();
            args[nth] = around.collect();
            function(&args)
        };
        Some(hold_choice(&format!("$({call})"), asked, &with(then), &with(other)))
    }
}

/// `$(join FIRST,SECOND)`: the words of the two lists put together in pairs, and the
/// words one list has beyond the other's as they are.
pub(super) fn joined(first: &str, second: &str) -> String {
    let (mut first, mut second) = (first.split_whitespace(), second.split_whitespace());
    let pairs = std::iter::from_fn(|| match (first.next(), second.next()) {
        (None, None) => None,
        (first, second) => Some(format!("{}{}", first.unwrap_or(""), second.unwrap_or(""))),
    });
    pairs.collect::<Vec<_>>().join(" ")
}

/// The extension of the file name `word` ends in, with its `.`: a `.` in the name of its
/// folder begins none.
pub(super) fn extension(word: &str) -> Option<&str> {
    let own = word.rfind('/').map_or(0, |slash| slash + 1);
    word[own..].rfind('.').map(|dot| &word[own + dot..])
}

/// `text` as words a shell reads as they are: a backslash before each character it would
/// read as more than itself.
fn quoted(text: &str) -> String {
    let special = |c: char| "\\'\"`$&|;<>()*?[]#!~".contains(c);
    text.chars().flat_map(|c| special(c).then_some('\\').into_iter().chain([c])).collect()
}

/// The command that prints the path of a directory above the one the build runs in
/// ([`MakeModel::absolute`]).
const PATH_OF: &str = "readlink -f ";

/// `word` from the root, with its `.` and `..` worked out. `None` where it leaves the
/// directory the build runs in, whose own path the run knows.
fn from_the_root(word: &str) -> Option<String> {
    let from_here = !word.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in word.split('/').filter(|part| !part.is_empty() && *part != ".") {
        match part {
            ".." if parts.pop().is_none() && from_here => return None,
            ".." => {}
            _ => parts.push(part),
        }
    }
    let here = if from_here { hold(HeldKind::Param, CURDIR, "") } else { String::new() };
    Some(match parts.is_empty() && !from_here {
        true => "/".to_string(),
        false => std::iter::once(here.as_str()).chain(parts).collect::<Vec<_>>().join("/"),
    })
}

/// What `$(dir …)` and `$(notdir …)`, as `name` says, give for `names` where one of them
/// is a file under the directory the build runs in: that directory's own path, which the
/// run knows, holds neither the last `/` of the name nor what follows it.
pub(super) fn part_of_a_name_here(name: &str, names: &str) -> Option<String> {
    if !matches!(name, "dir" | "notdir") {
        return None;
    }
    let is_here = |piece: &Piece| matches!(piece, Piece::Held(h) if h.kind == HeldKind::Param && h.key == CURDIR);
    let read = pieces(names);
    if !read.iter().any(is_here) || !read.iter().all(|piece| is_here(piece) || matches!(piece, Piece::Text(_))) {
        return None;
    }
    let here = hold(HeldKind::Param, CURDIR, "");
    let parted = names.split_whitespace().map(|word| {
        let after = word.strip_prefix(here.as_str())?.rfind('/')? + here.len() + 1;
        Some(if name == "dir" { &word[..after] } else { &word[after..] })
    });
    parted.collect::<Option<Vec<_>>>().map(|parts| parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(text: &str) -> MakeModel {
        let mut m = MakeModel::default();
        m.ingest(text).unwrap();
        m
    }

    /// The texts of a choice may hold choices of their own, whose separators are theirs.
    #[test]
    fn a_choice_is_told_from_the_ones_its_texts_hold() {
        let inner = hold_choice("$(if b,c,d)", "b", "c", "d");
        let text = choice_text("a", &inner, "e");
        assert_eq!(texts_of(&text), ["a", inner.as_str(), "e"]);
        assert_eq!(texts_of(&choice_text("", "", "")), ["", "", ""]);
    }

    /// The blanks around what an `if` asks are no part of it and those around its texts
    /// are, a comma after the third is text, and only the text taken is expanded.
    #[test]
    fn a_choice_by_plain_text_is_made_as_the_text_is_read() {
        let m = model("E =\nB = $(E) $(E)\nN = a\n");
        for (text, expected) in [
            ("[$(if  $(N) , yes , no )]", "[ yes ]"),
            ("[$(if $(E),yes, no,never )]", "[ no,never ]"),
            ("[$(if $(E),yes)]", "[]"),
            ("[$(if $(B),yes,no)]", "[yes]"),
            ("[$(or $(E), $(N) ,$(guess x))]", "[a]"),
            ("[$(or $(E),$(E))]", "[]"),
            ("[$(and $(N),$(E),$(guess x))]", "[]"),
            ("[$(and $(N), b )]", "[b]"),
            ("[$(call if,$(N),$(N)$(N),$(guess x))]", "[aa]"),
        ] {
            assert_eq!(m.expand(text), expected, "{text}");
        }
        assert!(m.unknown_functions.borrow().is_empty(), "a text no choice takes is not read");
    }

    #[test]
    fn functions_of_words() {
        let m = model("");
        for (text, expected) in [
            ("$(join a b c,1 2)", "a1 b2 c"),
            ("$(join a,1 2 3)", "a1 2 3"),
            ("$(join ,1 2)", "1 2"),
            ("$(suffix a/b.c.d e.f/g .h i.)", ".d .h ."),
            ("[$(findstring b c,a b c d)]", "[b c]"),
            ("[$(findstring x,a b)]", "[]"),
            ("$(abspath /a/./b//../c /..)", "/a/c /"),
        ] {
            assert_eq!(m.expand(text), expected, "{text}");
        }
        assert_eq!(from_the_root("../a"), None);
        assert_eq!(from_the_root("a/../../b"), None);
        assert_eq!(quoted("a b'$c*"), "a b\\'\\$c\\*");
    }

    /// A function owlmake does not implement, one called with too little and a
    /// `$(error …)` are the reader's to say, and no other's.
    #[test]
    fn what_a_recipe_comes_to_is_for_its_target_to_say() {
        let m = model("");
        let mut autos = Autos::default();
        autos.set("@", "x.txt");
        for (text, says) in [("$(origin A)", "`origin`"), ("$(call flavor,A)", "`flavor`"), ("$(join a)", "`join` with 1 of the 2")] {
            let (_, met) = m.met_by(|| m.expand_with(text, &autos));
            assert!(met.unstated.iter().any(|why| why.contains(says)), "{text}: {:?}", met.unstated);
        }
        let (value, met) = m.met_by(|| m.expand_with("a$(error no $@)b$(error again)", &autos));
        assert_eq!((value.as_str(), met.stops_with.as_deref()), ("ab", Some("no x.txt")));
        assert!(m.unknown_functions.borrow().is_empty() && m.undecided.borrow().is_empty() && m.stops_with.borrow().is_none());
        assert!(m.uncarried_reads().is_empty());
        // Outside a recipe it stops every build.
        m.expand("$(error no)");
        assert!(m.uncarried_reads().iter().any(|what| what.ends_with(": no")), "{:?}", m.uncarried_reads());
    }
}
