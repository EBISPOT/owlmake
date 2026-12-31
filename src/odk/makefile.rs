//! A focused reader for the Makefile language: enough of it to resolve ODK
//! release recipes faithfully — variables (`=`, `:=`, `?=`, `+=`), explicit and
//! pattern rules, line continuations, and the handful of functions ODK
//! Makefiles use (`patsubst`, `subst`, `foreach`, `addprefix`, `addsuffix`,
//! `wildcard`, `shell`), and the files it includes, each read where its line stands
//! ([`included`]).

use crate::plan::{around_the_percent, is_pattern, outside_dates, percent_replaced, Compared};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::Result;

mod folders;
mod included;
pub(super) use included::including_line;

use super::robot::before_comment;
use crate::plan::listing::{first_prerequisite, names_a_listing_for};
use crate::plan::shell;
use crate::plan::stems::Stem;
use crate::plan::step::{Assigned, Beside, Message, Step, HELD_CLOSE, HELD_OPEN};

pub(super) mod build_files;
mod functions;
pub(super) mod managed;
mod own_defaults;
mod shared;
use shared::Shared;

/// A variable a text of a configuration refers to ([`references`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reference<'a> {
    /// By its name: `$(NAME)`, `${NAME}`, `$(NAME:a=b)`, `$(call NAME,a)`, or `$N` for a
    /// name of one character.
    Variable(&'a str),
    /// By a name another reference is part of, with what the name opens with before
    /// that: `ID_` for `$(ID_$(KIND))`.
    Computed(&'a str),
}

/// The variables `text` refers to, in the order it writes them, at any depth inside
/// one another and inside function calls. A reference a `$$` leaves to a second
/// expansion is one of them.
pub fn references(text: &str) -> impl Iterator<Item = Reference<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || loop {
        let from = at + text[at..].find('$')? + 1;
        let next = text[from..].chars().next()?;
        at = from;
        if next == '$' {
            // `$$` is a `$`, which a second expansion reads with the `(` after it.
            if !text[from + 1..].starts_with(['(', '{']) {
                at = from + 1;
            }
            continue;
        }
        if !matches!(next, '(' | '{') {
            at = from + next.len_utf8();
            return Some(Reference::Variable(&text[from..at]));
        }
        at = from + 1;
        if let Some(called) = text[at..].strip_prefix("call").filter(|rest| rest.starts_with(char::is_whitespace)) {
            at = text.len() - called.trim_start().len();
        }
        // A comma ends the name of what is called, and is part of any other (`$(a,b)`).
        let ends = |c: char| c.is_whitespace() || "$:=(){}".contains(c) || (c == ',' && at > from + 1);
        let end = text[at..].find(ends).map_or(text.len(), |n| at + n);
        let name = &text[at..end];
        match text[end..].chars().next() {
            Some('$') => return Some(Reference::Computed(name)),
            Some(')' | '}' | ':' | ',') if !name.is_empty() => return Some(Reference::Variable(name)),
            _ => {}
        }
    })
}

/// The variables `text` refers to, by name. One whose name is computed is what the name
/// opens with and a `*`: `ID_*` for `$(ID_$(KIND))`. The stem of a pattern (`$*`) is no
/// variable of the configuration.
pub fn read_in(text: &str) -> Vec<String> {
    let name = |reference: Reference| match reference {
        Reference::Variable("*") => None,
        Reference::Variable(name) => Some(name.to_string()),
        Reference::Computed(opens) => Some(format!("{opens}*")),
    };
    references(text).filter_map(name).collect()
}

/// Whether one of `read`, as [`read_in`] gives them, may be one of the variables `names`.
pub fn may_be_among(read: &std::collections::HashSet<String>, names: &std::collections::HashSet<String>) -> bool {
    read.iter().any(|read| match read.strip_suffix('*') {
        Some(opens) => names.iter().any(|name| name.starts_with(opens)),
        None => names.contains(read),
    })
}

/// The variables that the recipe line `line` names only where a test of the shell compares
/// them with a text (`[ $(IMP) = true ]`), each with the text: a value the test takes for
/// another is as good as that one, and the line holds neither. The third of each is whether
/// the blanks around the value are none of what is compared, as they are where quotes hold
/// it (`[ "$(IMP)" = true ]`).
fn compared_in_tests(line: &str) -> Vec<(String, String, bool)> {
    if !line.contains("$(") && !line.contains("${") || !(line.contains('[') || line.contains("test ")) {
        return Vec::new();
    }
    let mut spaced = String::with_capacity(line.len() + 16);
    for c in line.trim_start_matches(['@', '-', '+', ' ', '\t']).chars() {
        match c {
            ';' | '&' | '|' => spaced.extend([' ', c, ' ']),
            c => spaced.push(c),
        }
    }
    let words: Vec<&str> = spaced.split_whitespace().collect();
    let plain = |word: &str| -> String {
        let quoted = |quote: char| word.strip_prefix(quote).and_then(|w| w.strip_suffix(quote));
        quoted('"').or_else(|| quoted('\'')).unwrap_or(word).to_string()
    };
    let name = |word: &str| -> Option<String> {
        let word = plain(word);
        let inside = |open, close| word.strip_prefix(open)?.strip_suffix(close);
        inside("$(", ")").or_else(|| inside("${", "}")).filter(|n| crate::plan::is_parameter_name(n)).map(str::to_string)
    };
    let mut found: Vec<(String, String, bool)> = Vec::new();
    let mut in_a_test = false;
    for (at, word) in words.iter().enumerate() {
        let opens = at == 0 || matches!(words[at - 1], ";" | "&" | "|" | "if" | "elif" | "while" | "until" | "then" | "else" | "do" | "!" | "{");
        in_a_test = match *word {
            "[" | "[[" | "test" if opens => true,
            "]" | "]]" | ";" | "&" | "|" => false,
            _ => in_a_test,
        };
        if !in_a_test || !matches!(*word, "=" | "==" | "!=") || at == 0 || at + 1 == words.len() {
            continue;
        }
        let text = |word: &str| (!word.contains(['$', '`'])).then(|| plain(word));
        let (before, after) = (words[at - 1], words[at + 1]);
        let compared = |of: &str, with: &str| Some((name(of)?, text(with)?, !of.starts_with(['"', '\''])));
        found.extend(compared(before, after).or_else(|| compared(after, before)));
    }
    let named = |name: &str| references(line).filter(|reference| *reference == Reference::Variable(name)).count();
    let tests: Vec<String> = found.iter().map(|(name, ..)| name.clone()).collect();
    found.retain(|(name, ..)| tests.iter().filter(|n| *n == name).count() == named(name));
    found
}

/// Whether `text` refers to the variable `name` at any depth inside function calls.
pub fn refers_to(text: &str, name: &str) -> bool {
    references(text).any(|reference| reference == Reference::Variable(name))
}

/// Whether what `text` expands to may depend on one of the variables `names`: it refers
/// to one, or to a variable whose name is computed and could be one of them.
pub fn may_refer_to(text: &str, names: &std::collections::HashSet<String>) -> bool {
    references(text).any(|reference| match reference {
        Reference::Variable(name) => names.contains(name),
        Reference::Computed(opens) => names.iter().any(|name| name.starts_with(opens)),
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rule {
    pub targets: Vec<String>,
    /// Normal prerequisites — what `$^` expands to, and whose first element is
    /// `$<`. Excludes anything after the `|` separator.
    pub prereqs: Vec<String>,
    /// Order-only prerequisites: everything after `|` in `target: normal | oo`.
    /// They must still be built before the target, but they are deliberately not
    /// part of `$^`/`$<` — ODK uses them for directory targets (`… | tmp`) and
    /// for `all_robot_plugins`. Splitting them off here also keeps the separator
    /// itself, which is punctuation and never a filename, out of `prereqs`.
    pub order_only: Vec<String>,
    /// How many of `prereqs` stand before each of `order_only`, where a line names more for
    /// the target after it: what `a: b | c` and `a: d` name is made in the order `b`, `c`,
    /// `d`. One this holds no number for stands after them all.
    pub order_only_after: Vec<usize>,
    /// Raw (unexpanded) recipe lines, the one the rule's own line holds after a
    /// `;` first. A rule that gives none has no recipe; one that gives an empty
    /// line (`target: ;`) has a recipe that does nothing.
    pub recipe: Vec<String>,
    /// The variables consulted by the `ifeq`/`ifneq` conditionals enclosing the
    /// rule line that supplied this rule's RECIPE.
    ///
    /// Ingest evaluates those conditionals with every workflow flag bound true,
    /// so a recipe recorded from inside one exists only under that binding —
    /// flipping the flag selects the other branch and this recipe with it. The
    /// refresh groups carry that: a `BRI`-guarded target is pinned by
    /// `BRI=false`, which demands the file exist and rebuilds nothing, exactly as
    /// the branch that is not recorded leaves the committed file alone.
    pub guards: Vec<String>,
    /// The rule's targets are made together (`a b &: c`): its recipe runs once
    /// and writes every one of them.
    pub grouped: bool,
    /// What the `%` of a static pattern rule stands for in the rule's one target
    /// (`b.out: %.out: %.in`), which its recipe's `$*` gives. The prerequisites
    /// are the target's own already, with that text in them.
    pub stem: Option<Stem>,
    /// The rule has a double colon (`x:: y`). One with no prerequisites is run
    /// every time its target is reached, and a target may have several, each a
    /// rule of its own ([`Rule::several`]). A pattern rule with one is used only
    /// for a name whose prerequisites are there without another pattern rule to
    /// make them.
    pub double_colon: bool,
    /// Where a plan file states the pattern rule: which of its targets that is.
    pub stated: Option<Stated>,
    /// Where the target has several double-colon rules, each of them, in the order
    /// they are written: `recipe`, `prereqs` and `order_only` hold those of all of
    /// them. Empty for one rule.
    pub several: Vec<Rule>,
}

/// The suffixes that tell a build what kind of file a name is of.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Suffixes {
    /// Those every build knows ([`KNOWN_SUFFIXES`]).
    #[default]
    Known,
    /// Those there are once the lines for `.SUFFIXES` are read.
    Listed(Vec<String>),
}

/// The suffixes every build knows.
const KNOWN_SUFFIXES: &str = ".out .a .ln .o .c .cc .C .cpp .p .f .F .m .r .y .l .ym .yl .s .S .mod .sym .def .h .info \
                              .dvi .tex .texinfo .texi .txinfo .w .ch .web .sh .elc .el";

impl Suffixes {
    /// Read a line `.SUFFIXES: ADDED…`: it adds those, and where it names none there are
    /// none any more.
    fn take(&mut self, added: &[String]) {
        if added.is_empty() {
            *self = Suffixes::Listed(Vec::new());
            return;
        }
        let mut listed = match std::mem::take(self) {
            Suffixes::Known => KNOWN_SUFFIXES.split(' ').map(str::to_string).collect(),
            Suffixes::Listed(listed) => listed,
        };
        listed.extend(added.iter().cloned());
        *self = Suffixes::Listed(listed);
    }
}

/// The pattern target of a plan file that a rule stands for ([`Rule::stated`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stated {
    /// Its place among the targets the file states.
    pub at: usize,
    /// It has a rule, whatever value a run gives a switch.
    pub has_a_rule: bool,
    /// The one name it is for ([`crate::plan::ArtefactPlan::only_for`]).
    pub only_for: Option<String>,
    /// The patterns it makes no name of ([`crate::plan::ArtefactPlan::not_for`]).
    pub not_for: Vec<String>,
}

impl Rule {
    /// What the rule needs, in the order it is made: each name, and whether it is order-only.
    pub fn in_order(&self) -> Vec<(&String, bool)> {
        let mut out: Vec<(&String, bool)> = Vec::new();
        let mut order_only = self.order_only.iter().enumerate().peekable();
        for (at, name) in self.prereqs.iter().enumerate() {
            while let Some((_, name)) = order_only.next_if(|(n, _)| self.stands_after(*n) <= at) {
                out.push((name, true));
            }
            out.push((name, false));
        }
        out.extend(order_only.map(|(_, name)| (name, true)));
        out
    }

    /// How many of `prereqs` stand before the order-only prerequisite at `at`.
    fn stands_after(&self, at: usize) -> usize {
        self.order_only_after.get(at).map_or(self.prereqs.len(), |n| *n)
    }

    /// Need what `needs` names, in that order, of which `order_only` is order-only.
    pub fn need_in_order(&mut self, needs: &[String], order_only: &[String]) {
        self.prereqs = needs.iter().filter(|need| !order_only.contains(need)).cloned().collect();
        self.order_only = order_only.to_vec();
        let before = |name: &String| {
            let at = needs.iter().position(|need| need == name).unwrap_or(needs.len());
            needs[..at].iter().filter(|need| !order_only.contains(need)).count()
        };
        self.order_only_after = order_only.iter().map(before).collect();
        self.say_only_what_stands_before();
    }

    /// Need what `lead` does and then what `rest` does.
    fn need_both(&mut self, lead: &Rule, rest: &Rule) {
        let after = |rule: &Rule, by: usize| -> Vec<usize> {
            (0..rule.order_only.len()).map(|at| rule.stands_after(at) + by).collect()
        };
        self.order_only_after = [after(lead, 0), after(rest, lead.prereqs.len())].concat();
        self.prereqs = [lead.prereqs.as_slice(), &rest.prereqs].concat();
        self.order_only = [lead.order_only.as_slice(), &rest.order_only].concat();
        self.say_only_what_stands_before();
    }

    /// Hold no number where every order-only prerequisite stands after the others, as in a
    /// rule of one line.
    fn say_only_what_stands_before(&mut self) {
        if self.order_only_after.iter().all(|after| *after == self.prereqs.len()) {
            self.order_only_after.clear();
        }
    }

    /// Take `next`, another double-colon rule of the same target, after what this
    /// holds.
    fn and_then(&mut self, next: &Rule) {
        if self.several.is_empty() {
            self.several.push(self.clone());
        }
        self.several.push(next.clone());
        self.recipe.extend(next.recipe.iter().cloned());
        let add = |into: &mut Vec<String>, from: &[String]| {
            for name in from {
                if !into.contains(name) {
                    into.push(name.clone());
                }
            }
        };
        add(&mut self.prereqs, &next.prereqs);
        add(&mut self.order_only, &next.order_only);
        // No switch that is around one of them takes the others away.
        self.guards.retain(|flag| next.guards.contains(flag));
    }

    /// The rule a static pattern rule with the target pattern `pattern` gives each
    /// of its targets: the text the `%` stands for in the target's name stands for
    /// it in each prerequisite. A target the pattern does not fit is made by the
    /// recipe from nothing, and its whole name is what the recipe's `$*` gives. What a
    /// prerequisite with a `$` gives is read by a second expansion where `expands_again`.
    /// `does_not_fit` is told each target the pattern does not fit.
    fn for_each_target(self, pattern: &str, expands_again: bool, does_not_fit: &mut dyn FnMut(&str)) -> Vec<Rule> {
        let mut rule = |target: &String| {
            let Some(text) = match_pattern(pattern, target) else {
                does_not_fit(target);
                return Rule {
                    targets: vec![target.clone()],
                    prereqs: vec![],
                    order_only: vec![],
                    stem: Some(Stem { folder: String::new(), text: target.clone() }),
                    ..self.clone()
                };
            };
            // The text stands for the first `%` of a name, and for each in what a
            // second expansion reads.
            let one = |name: &String| match expands_again && name.contains('$') {
                true => name.replace('%', &text),
                false => percent_replaced(name, &text),
            };
            let named = |names: &[String]| names.iter().map(one).collect();
            Rule {
                targets: vec![target.clone()],
                prereqs: named(&self.prereqs),
                order_only: named(&self.order_only),
                stem: Some(Stem { folder: String::new(), text: text.clone() }),
                ..self.clone()
            }
        };
        self.targets.iter().map(rule).collect()
    }

    /// Whether the target is made every time it is reached: by a double-colon
    /// rule that needs nothing, not so much as an order-only prerequisite, or several
    /// that all need nothing.
    pub fn runs_always(&self) -> bool {
        self.double_colon && self.prereqs.is_empty() && self.order_only.is_empty() && !self.recipe.is_empty()
    }

    /// This pattern rule for a target with a rule `own` of its own, which gives it more to
    /// need after what the pattern rule does.
    pub(super) fn with_own(&self, own: &Rule) -> Rule {
        let mut rule = self.clone();
        rule.need_both(self, own);
        rule
    }
}

/// A variable of the build configuration: the text it holds, and how a
/// reference to it reads that text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    /// The text the variable holds.
    pub value: String,
    /// Whether the value was expanded once, where it was assigned (`:=`,
    /// `::=`), so that a reference reads it as it stands: `X := a$$b` holds
    /// `a$b`, and `$(X)` is `a$b`. A variable that is not simple is recursive
    /// (`=`, `?=`, a `define` that names no operator): it holds its value as
    /// written, and each reference expands it where it is read.
    pub simple: bool,
    /// The text without the blank it was written with at its end, ahead of a comment, of the
    /// end of the line or of what a later line adds, and without those of the values it was
    /// made of, where it holds one ([`MakeModel::without_blanks`]).
    bare: Option<String>,
}

impl Variable {
    /// A recursive variable holding `value` as written.
    pub fn recursive(value: impl Into<String>) -> Variable {
        let value = value.into();
        let bare = without_its_blank(&value).map(str::to_string);
        Variable { value, simple: false, bare }
    }

    /// A simply expanded variable holding `value`, already expanded.
    pub fn simple(value: impl Into<String>) -> Variable {
        Variable { value: value.into(), simple: true, bare: None }
    }

    /// Add `text` to what the variable holds, a blank between the two where each is
    /// something.
    fn add(&mut self, text: &Variable) {
        if text.value.is_empty() {
            return;
        }
        let parting = if self.value.is_empty() { "" } else { " " };
        if self.bare.is_some() || text.bare.is_some() {
            let [before, after] = [&*self, text].map(|of| of.bare.as_ref().unwrap_or(&of.value));
            self.bare = Some(format!("{before}{parting}{after}"));
        }
        self.value.push_str(parting);
        self.value.push_str(&text.value);
    }
}

/// The special target that names what a build made from a plan file keeps of the files
/// it makes on the way to others, as `.PRECIOUS` does, without a word on what becomes of
/// one whose recipe does not finish.
pub const KEPT: &str = ".KEPT";

/// The special target that names what a build made from a plan file does not keep of those, as
/// `.INTERMEDIATE` does. The file states a target for each the build comes to, so these are no
/// names to plan one for ([`MakeModel::names_said_of`]).
pub const NOT_KEPT: &str = ".NOTKEPT";

/// A variable a line of the configuration gives a value for one target, or for
/// each whose name fits a pattern: `x: V = 1`, `%.txt: V += 1`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TargetVariable {
    /// The target, or the pattern.
    of: String,
    name: String,
    /// The value adds to what the variable holds for the target already (`+=`).
    adds: bool,
    /// The target has the variable already, and the line gives it no value: it only says how
    /// the target has it (`x: V = 1` above `x: export V ?= 2`).
    says_how: bool,
    /// The value as written, or as it was when the line was read (`:=`).
    value: Variable,
    how: Given,
}

/// How a line gives a target a variable ([`TargetVariable`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Given {
    /// What the target needs is not given it (`private`).
    pub private: bool,
    /// No command line gives it another value (`override`).
    pub overriding: bool,
    /// What the line says of the environment of the recipe: it has the variable (`export`), or
    /// does not (`unexport`). None where the line says neither.
    pub export: Option<bool>,
    /// It is the target's only where the run gives the variable none (`?=`).
    pub yields: bool,
}

/// A variable as the lines for a target leave it ([`MakeModel::own_variables`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnVariable {
    /// What the variable holds for every target comes first.
    after_the_builds: bool,
    parts: Vec<Variable>,
    /// A line for a pattern adds to it, and no line of the target's own gives it.
    added_by_a_pattern: bool,
    /// A line for a pattern is the last that gives a part of it.
    of_patterns: bool,
    /// A line that is not marked `override` gives a part of it, which a command line
    /// replaces: where another is marked so, the two come to a value no plan says.
    plain: bool,
    /// A line for a pattern adds to what the command line of the run this is read for gives:
    /// what it comes to depends on how many of the targets above this one the pattern fits,
    /// which no plan says.
    added_to_the_runs: bool,
    /// What lines for patterns give the target where the run gives the variable, and this,
    /// a default of the target's own, gives nothing.
    otherwise: Option<Box<OwnVariable>>,
    /// What lines for patterns export to the target (`ou%.txt: export V = a`), where this is
    /// of its own lines and those do not (`out.txt: V = b`): the recipe reads this one, and
    /// its processes have that one.
    exported_by_patterns: Option<Box<OwnVariable>>,
    /// The same, of lines for patterns that only add to the variable
    /// (`ou%.txt: export V += a`): what they export is the whole of it, this value too.
    exported_whole: bool,
    /// What lines for patterns say of the environment, where the target's own lines say
    /// nothing and leave it to them ([`MakeModel::keeps_what_is_said_of_exports`]).
    left_to_patterns: Option<bool>,
    pub how: Given,
}

impl OwnVariable {
    /// Whether its value may depend on one of `variables`, or holds what one of `commands`
    /// prints.
    pub(super) fn reads_one_of(
        &self,
        variables: &std::collections::HashSet<String>,
        commands: &std::collections::HashSet<String>,
    ) -> bool {
        self.parts.iter().any(|part| may_refer_to(&part.value, variables) || holds_one_of(&part.value, commands))
    }

    /// Whether the recipe has this value in its environment by what a line for the target
    /// says, or one for a pattern.
    fn is_exported(&self) -> bool {
        self.said_of_exports() == Some(true) || self.exported_whole
    }

    /// What the lines for the target say of its recipe's environment, or those for patterns
    /// where they leave it to these.
    fn said_of_exports(&self) -> Option<bool> {
        self.how.export.or(self.left_to_patterns)
    }

    /// Whether a line keeps the variable from the environment of the recipe, whatever is said
    /// of it for every target and whatever a run gives it (`x: unexport V = 1`).
    fn is_withheld(&self) -> bool {
        self.said_of_exports() == Some(false)
    }

    /// Whether a line for the target, or one for a pattern, has the variable in the
    /// environment of the recipe.
    pub(super) fn is_in_its_environment(&self) -> bool {
        self.is_exported() || self.exported_by_patterns.is_some()
    }

    /// Whether one line alone gives it, and only where the run has none (`?=`).
    pub fn yields_alone(&self) -> bool {
        self.how.yields && !self.after_the_builds && self.parts.len() == 1
    }
}

/// While it stands, a variable the lines for its target give a value is read as
/// that ([`MakeModel::reading_for`]).
pub struct ReadingFor<'a> {
    make: &'a MakeModel,
    target: String,
    before: std::collections::BTreeMap<String, OwnVariable>,
}

impl Drop for ReadingFor<'_> {
    fn drop(&mut self) {
        let own = std::mem::take(&mut self.before);
        *self.make.own.borrow_mut() = own;
        let read = self.make.read.take();
        self.make.read_by.borrow_mut().insert(std::mem::take(&mut self.target), read);
    }
}

/// One way a pattern rule makes a target whose own rules give it prerequisites
/// and no recipe ([`MakeModel::join_pattern_rules`]).
#[derive(Clone, Debug)]
pub struct Joined {
    /// The pattern rule, with the prerequisites the target's own rules give it
    /// after its own.
    pub rule: Rule,
    /// What the rule's `%` stands for in the target's name.
    pub stem: Stem,
    /// Which of [`MakeModel::pattern_rules`] it is.
    pub by: usize,
}

/// A variable only recipes read whose value is made of others ([`MakeModel::mark_made`]).
pub(super) struct Made {
    pub name: String,
    /// Its value, with a mark for each of them that is marked.
    pub value: String,
    /// The variables it is made of, those that others of them are made of included.
    pub of: std::collections::BTreeSet<String>,
}

#[derive(Clone, Debug, Default)]
pub struct MakeModel {
    /// The variables, by name.
    pub vars: HashMap<String, Variable>,
    /// Names bound on the COMMAND LINE. A command-line binding overrides every
    /// in-file assignment, so an `IMP=true` line in the Makefile must not undo a
    /// `make IMP=false` on the command line.
    pub command_line_vars: std::collections::HashSet<String>,
    /// Targets declared `.PHONY`: they name no file, so they are always out of
    /// date. Recorded at ingest and carried in the plan, so execution can apply
    /// the up-to-date rule to real file targets without treating a phony
    /// aggregate as satisfied by a same-named file.
    pub phony: std::collections::HashSet<String>,
    /// Those of them that every line which calls them so says it of inside a conditional, each
    /// with the switches of those conditionals ([`MakeModel::is_phony_by_a_switch`]).
    phony_under: std::collections::HashMap<String, Vec<String>>,
    /// Variables this Makefile's CONDITIONALS consult (`ifeq ($(IMP),true)`),
    /// each with the value in force when the first conditional consulted it.
    ///
    /// Setting one of these changes which rules exist at all, so a recursive
    /// `make IMP=true …` that assigns one cannot be flattened into a plain
    /// dependency — the sub-make would be reading a different Makefile. Recorded
    /// during the parse because conditionals are evaluated and discarded there:
    /// nothing downstream can tell that `IMP` ever mattered. The VALUES go into
    /// the plan, which is how a build with no configuration left can still tell a
    /// switch it cannot honour from a name that means nothing.
    pub cond_vars: std::collections::BTreeMap<String, String>,
    /// The subset of [`cond_vars`] a conditional compares against a BOOLEAN word
    /// — `ifeq ($(BRI),true)`. Those are the configuration's switches, and each
    /// one that guards a rule becomes a refresh group a run can pin.
    ///
    /// The distinction is what keeps `ifneq ($(SPARQL_VALIDATION_QUERIES),)` out:
    /// that asks whether a list is EMPTY, and "keep the queries" is not a request
    /// anyone can make. A switch is a question with two answers; a presence test
    /// is a fact about the repository.
    ///
    /// [`cond_vars`]: MakeModel::cond_vars
    pub switch_vars: std::collections::BTreeSet<String>,
    /// The variables a conditional tests in a way that makes them none: `MIR` of
    /// `ifeq ($(MIR),fast)`.
    tested_as_no_switch: std::collections::BTreeSet<String>,
    /// The texts the conditionals compare each variable of [`cond_vars`] with, by its
    /// name: `true` for `ifeq ($(BRI),true)`, `yes` for `ifneq ($(X),yes)`.
    ///
    /// [`cond_vars`]: MakeModel::cond_vars
    compared_with: std::collections::BTreeMap<String, Compared>,
    /// The variables that are all there is to an operand of the conditional being read
    /// ([`MakeModel::operands_alone`]), each with whether the blank its value ends with
    /// is compared too.
    comparing: std::cell::RefCell<Vec<(String, bool)>>,
    /// The variables that stand nowhere in the recipe line being read but where a test
    /// compares them ([`compared_in_tests`]).
    tested: std::cell::RefCell<Vec<String>>,
    /// The texts the tests of recipes compare each of those with, in every resolution of
    /// the one configuration.
    tested_with: Shared<std::collections::BTreeMap<String, crate::plan::Compared>>,
    /// The variables whose value this resolution took as text: anywhere but as an
    /// operand of a conditional, or of a test in a recipe.
    taken: std::cell::RefCell<std::collections::HashSet<String>>,
    /// The values each of them had, in every resolution of the one configuration.
    held: Shared<std::collections::BTreeMap<String, std::collections::BTreeSet<String>>>,
    /// The parameters whose default stands as text in what is built in the runs this resolution
    /// is for, by it or by one under other values of its switches: in a name, say, where a step
    /// refers to the value a run gives.
    taken_in_these_runs: Shared<std::collections::BTreeSet<String>>,
    /// The variables an assignment inside a conditional on a switch gives a
    /// value, in either half, or an `undefine` there takes from it, each as
    /// [`read_in`] names one: the switch may give each another value, so the plan
    /// is written under the one it has ([`MakeModel::recipe_only_candidates`]).
    switched: std::collections::BTreeSet<String>,
    /// The release version this configuration produces when the run says nothing:
    /// either a literal it pins, or [`VERSION_TODAY`] when it is the date of the
    /// build. Set by [`MakeModel::bind_release_version`].
    ///
    /// [`VERSION_TODAY`]: crate::plan::VERSION_TODAY
    pub version_default: String,
    /// The day it is when the run names none ([`VERSION_TODAY`]), by the value it gives
    /// `TODAY`: a literal, the clock ([`VERSION_CLOCK`]) or what a file holds. The clock where
    /// it gives none. The plan states it as the default of the parameter `TODAY`.
    ///
    /// [`VERSION_TODAY`]: crate::plan::VERSION_TODAY
    /// [`VERSION_CLOCK`]: crate::plan::VERSION_CLOCK
    day_default: String,
    /// Whether the release version and the day of a run are bound as references
    /// ([`MakeModel::bind_release_version`]), the configuration being read whole.
    release_is_bound: bool,
    /// What the release version (`VERSION`) and the day (`TODAY`) were in each place the
    /// configuration takes the value of one at once (`F := releases/$(VERSION)`), by the
    /// variable: as a message shows it, and nothing where it had none.
    inputs_read: std::cell::RefCell<std::collections::BTreeMap<String, std::collections::BTreeSet<String>>>,
    /// Whether the configuration takes the value of the release version or of the day so.
    takes_the_release: std::cell::Cell<bool>,
    /// Whether such a place has the value itself ([`Under::release_as_read`]).
    pub(super) release_as_read: bool,
    /// The file the configuration's `VERSION` is read out of, relative to
    /// [`base_dir`](Self::base_dir), when it is one file's contents and nothing
    /// else — `VERSION = $(shell cat version.txt)`. Set by
    /// [`MakeModel::bind_release_version`]. It reaches the plan as
    /// [`Plan::version_file`], so a run reads the version the file holds NOW
    /// rather than the one it held when the plan was written.
    ///
    /// A configuration that names no `VERSION` and stamps a file's contents into
    /// its version IRIs itself leaves this empty: which file that is can only
    /// be told from the steps, so the planner tells it.
    ///
    /// [`Plan::version_file`]: crate::plan::Plan::version_file
    pub version_file: Option<String>,
    /// Explicit rules keyed by (already-expanded) target name; last wins.
    pub rules: HashMap<String, Rule>,
    /// The targets a grouped rule makes beside its first, each with that first
    /// target: the one whose recipe writes it ([`Rule::grouped`]).
    pub made_by: HashMap<String, String>,
    /// Pattern rules in the order they are tried: as they are defined, one defined
    /// again behind those there are.
    pub pattern_rules: Vec<Rule>,
    /// The suffixes that tell what kind of file a name is of ([`MakeModel::names_of_a_kind`]).
    suffixes: Suffixes,
    /// The patterns whose rule took the place of one with the same prerequisites.
    pub(super) defined_again: std::collections::BTreeSet<String>,
    /// The rules another one took the place of, each with the recipe and the conditionals
    /// it had: a build has it where a switch takes the later one away.
    pub(super) replaced: Vec<Rule>,
    /// What there is to say of the lines read, in their order: that one gives a target another
    /// recipe than a line above it did ([`MakeModel::noted`]).
    noted: Vec<String>,
    /// The targets with a rule of their own that gives them prerequisites and no
    /// recipe, and pattern rules that give one: the ways each is made, in the
    /// order they are tried ([`MakeModel::join_pattern_rules`]).
    joined: HashMap<String, Vec<Joined>>,
    /// The targets a plan file states as the whole of how each is made, steps or
    /// none: no pattern rule makes one that has no steps.
    pub stated: std::collections::HashSet<String>,
    /// The variables lines of the configuration give a target, or the targets of
    /// a pattern, in the order they are read.
    target_variables: Vec<TargetVariable>,
    /// The variables of the target being read for ([`MakeModel::reading_for`]).
    own: std::cell::RefCell<std::collections::BTreeMap<String, OwnVariable>>,
    /// Which of them have been read for it.
    own_read: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// The variables of the build read since the target being read for was
    /// taken up, and those read for each target before it.
    read: std::cell::RefCell<std::collections::BTreeSet<String>>,
    read_by: std::cell::RefCell<HashMap<String, std::collections::BTreeSet<String>>>,
    /// Directory the Makefile lives in (`src/ontology`). Its relative paths are
    /// written against this directory, so a `$(wildcard …)` lists from here and
    /// a listing the plan's shape depends on is read from here, wherever
    /// `om` happened to be invoked. `None` falls back to the process cwd
    /// (edit-only / spec repos that have no Makefile recipes).
    pub base_dir: Option<PathBuf>,
    /// `$(name …)` references whose `name` is not a function this parser
    /// implements.
    ///
    /// A `$(…)` holding a space can only be a function call — no real Makefile
    /// names a variable that way — so treating an unimplemented one as a variable
    /// reference would silently yield the empty string and the build would go on
    /// having quietly lost whatever it was meant to compute. A release-artefact
    /// list built through such a call comes out empty, and a release that names no
    /// products succeeds having built none. Collected during expansion and
    /// reported by the caller, which is the only place that can fail.
    pub unknown_functions: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// What the recipe being read stops the build with (`$(error …)`): the text of the
    /// first it comes to.
    stops_with: std::cell::RefCell<Option<String>>,
    /// Whether the lines of the configuration are being read.
    reads_its_lines: std::cell::Cell<bool>,
    /// The messages a line that comes to a rule or to nothing prints (`$(info …)`), each with
    /// its text expanded, while that line is expanded. Anywhere else a message is a function
    /// owlmake has not.
    messages: std::cell::RefCell<Option<Vec<Message>>>,
    /// What a line of it stops the build with (`$(error …)`): the text, with what stands
    /// for each parameter in it ([`MakeModel::stops`]).
    stopped: std::cell::RefCell<Option<String>>,
    /// The variables tested by the conditionals that line stands in, and the parameters whose
    /// value it asks for ([`MakeModel::ways_past_the_stop`]).
    stopped_by: Vec<String>,
    /// Whether a line of the configuration, or a default one reads, may stop a build, and the
    /// variables tested by the conditionals such a line stands in.
    pub(super) may_stop: bool,
    pub(super) may_stop_under: std::collections::BTreeSet<String>,
    /// The parameters whose value the line being read asks for (`$(if $(X),…)`).
    asked_by_the_line: std::cell::RefCell<Vec<String>>,
    /// Why no plan can state what the recipe being read does, where that is for its
    /// target alone to say ([`MakeModel::met_by`]).
    undecided: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// What this configuration asks for that no plan can state, each named:
    /// a part of the plan's shape that depends on what a command prints from
    /// a file the build makes. Collected during expansion and refused by the
    /// caller ([`MakeModel::uncarried_reads`]).
    pub uncarried: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// Where the text a pattern rule's `%` stands for, read as
    /// [`crate::plan::stems::MARK`], decided something no plan computes from it
    /// ([`MakeModel::stem_values`]), each written with the mark where the text
    /// stood. A plan states a rule once for every name only where the target made
    /// for a name is the one stated with the name's text, and what the target
    /// computes from it, in their places, so the planner refuses a rule with any of
    /// these ([`MakeModel::stem_use`]).
    pub stem_uses: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// What the pattern rule being read computes from that text, in the order it was
    /// met: a function of it, or the value of a variable it is part of the name of.
    /// The character of its number stands where each goes
    /// ([`crate::plan::stem_values::mark`]).
    pub stem_values: std::cell::RefCell<Vec<crate::plan::stem_values::StemValue>>,
    /// Whether a list that a value computed from the name is among stands in the rule
    /// being read as the text it is, made for each word it turns out to have
    /// (`python merge.py $^`), and not as the words of a list a step reads, which
    /// are stated one by one (`merge -i {stem:1}`).
    pub(super) lists_as_text: std::cell::Cell<bool>,
    /// Which of the names the rule being read needs are one file, where it is read for a run
    /// in which some are ([`crate::plan::one_file`]).
    pub(super) of_one_file: std::cell::RefCell<Vec<Vec<String>>>,
    /// Whether what is made of one word of such a list, read with [`EACH_WORD`] in its
    /// place, depends on which word it is.
    word_told: std::cell::Cell<bool>,
    /// Set while a rule is read for names of its shape to hold them to the pattern
    /// target stated for all of them: how the variables named after a text are named
    /// ([`crate::plan::stem_values::KEY`]), and what one is that the configuration gives
    /// no value, which a run may.
    pub named_after_a_text: std::cell::RefCell<Option<(Vec<String>, String)>>,
    /// The variables a reading asks for, by name, while they are kept
    /// ([`MakeModel::held_once`]).
    asked: std::cell::RefCell<Option<std::collections::BTreeSet<String>>>,
    /// What holding the pattern targets stated so far to their rules found. Shared by
    /// every resolution of the one configuration.
    pub(super) holdings: Shared<Vec<Holding>>,
    /// How many times a pattern has been read so far: each reading is told
    /// from the others by its number ([`crate::plan::listing`]).
    readings: std::cell::Cell<usize>,
    /// The next number that tells one held command from another.
    held_ids: std::cell::Cell<usize>,
    /// The commands immediate assignments made, each under its name, in the
    /// order they were made ([`MakeModel::name_held`]).
    named: std::cell::RefCell<Vec<NamedCommand>>,
    /// How many of those had been made when the last line ran that is a command alone
    /// ([`MakeModel::run_for_what_it_does`]): what one of them prints may be another thing
    /// below it.
    named_before: std::cell::Cell<usize>,
    /// The captures that stand for more than a value the variable of their name has: what
    /// decides part of the plan's shape, and is stated there, or the value of another
    /// variable that the same command makes.
    more_than_a_variable: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// Where the line being read stands: its number in the text it is part of, below that
    /// of the line which includes that text, and so on up to which of the texts the
    /// configuration is made of it is. It is the same whatever half of a conditional is taken.
    reading_at: Vec<usize>,
    /// How many texts the configuration is made of so far.
    texts_read: usize,
    /// Whether the rules being read stand below `.SECONDEXPANSION`.
    expands_again: bool,
    /// The prerequisites with a `$` in them, each with whether it is the name of a file that
    /// has one ([`MakeModel::read_dollars_in`]).
    with_a_dollar: std::collections::BTreeMap<String, bool>,
    /// The named commands a step takes where a shell would read one unquoted
    /// word.
    bare_named: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// The held commands whose output a recipe's `$(eval …)` reads as the text
    /// of an assignment, by key.
    read_as_assignment: std::cell::RefCell<std::collections::BTreeMap<String, Assigned>>,
    /// The variables a recipe line assigns (`$(eval NAME := …)`), and those a
    /// recipe reads that none of its lines has assigned, each with the targets
    /// whose recipes do. Shared by every resolution of the one configuration.
    by_recipes: Shared<ByRecipes>,
    /// The variables by which one recipe has to do with another, as every recipe
    /// is read under them ([`MakeModel::handed_over`]). None, where that is still
    /// to be told.
    pub(super) handed: HandedOver,
    /// What the recipe being read takes from the recipes run before it, and the
    /// variables whose configured value its steps hold ([`MakeModel::read_a_recipe`]).
    taking: std::cell::RefCell<Taking>,
    /// The captures the plan file states ([`MakeModel::add_capture`]).
    stated_captures: Vec<(String, crate::plan::step::Capture)>,
    /// The variables whose only assignment gives them a value unless they
    /// already have one (`NAME ?= VALUE`): each is a parameter of the build,
    /// and VALUE what it is when a run names none.
    defaulted: std::collections::HashSet<String>,
    /// The default of each of those that a further line assigns or adds to, which is what a
    /// run that names no value has above that line, and what `NAME += TEXT` adds to there.
    replaced_defaults: std::collections::HashMap<String, Variable>,
    /// The inputs of every run ([`MakeModel::is_run_input`]) the configuration assigns,
    /// each with whether it does so only where it has no value (`VERSION ?= 3`), or adds to
    /// the one it has there (`VERSION += rc`). The plan
    /// refers to such a one by a reference of its own, and says among its parameters that a
    /// run's environment gives it a value.
    assigned_inputs: std::collections::BTreeMap<String, bool>,
    /// What it adds to each of those a run's environment gives a value.
    added_to_inputs: std::collections::BTreeMap<String, Variable>,
    /// The text that lines add to each variable with no value of the configuration's but a
    /// default (`FLAGS += -v`), where they add text alone and nothing reads the variable
    /// above them. Those that the plan states so are
    /// [`stated_additions`](Self::stated_additions).
    additions: std::collections::BTreeMap<String, String>,
    /// The text the plan says a run adds to what its environment gives a variable
    /// ([`crate::plan::Parameter::added`]): set by [`MakeModel::state_additions`].
    stated_additions: std::collections::BTreeMap<String, String>,
    /// The variables that the lines inside conditionals name, whichever half they are in and
    /// whether or not this resolution takes it, as [`read_in`] names one. What a recipe there
    /// reads is not among them. A default of the standard build is, which may be another
    /// under another value of a switch.
    in_conditionals: std::collections::BTreeSet<String>,
    /// Those a line inside a conditional is about, in either half: one it assigns.
    assigned_in_conditionals: std::collections::BTreeSet<String>,
    /// The variables that the lines about each variable name in what they make it.
    made_of: std::collections::HashMap<String, std::collections::BTreeSet<String>>,
    /// The variables whose value has been asked for.
    looked_up: std::cell::RefCell<std::collections::HashSet<String>>,
    /// Those the configuration reads above the first line that assigns them, if any does.
    inputs_read_above: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// The release version and the day, where the value of either decides part of the plan's
    /// shape in more than what a conditional comparing it with a text comes to: a name made
    /// of it, or `ifeq (v$(VERSION),v1)`. Shared by the resolutions of one configuration.
    inputs_held: Shared<std::collections::BTreeSet<String>>,
    /// The variables the configuration assigns that only its recipes read,
    /// where a step can be handed a run's value ([`Under::recipe_only`]):
    /// each is a parameter of the build that only a command line gives
    /// another value, and what the configuration assigns it is its default.
    /// The same in every resolution of the one configuration.
    recipe_only: std::collections::BTreeSet<String>,
    /// The targets whose prerequisites are a list the configuration leaves for
    /// a run to fill ([`MakeModel::list_left_to_a_run`]), each with the
    /// variable the list is.
    lists_left: std::collections::BTreeMap<String, String>,
    /// Those of these variables that no line has assigned where the rule stands: the
    /// environment gives the list its value there.
    lists_unassigned: std::collections::BTreeSet<String>,
    /// The one name the configuration gives each of these variables where the rule stands,
    /// if it gives it one: what the list holds in a run that names no other.
    lists_named: std::collections::BTreeMap<String, String>,
    /// Whether every list of the kind is one of them ([`Lists::Every`]).
    every_list: bool,
    /// The only ones there may be ([`Lists::Of`]).
    lists_told: Option<std::collections::BTreeMap<String, String>>,
    /// The variables an assignment marked `override` gives a value: no
    /// command line gives them another.
    overriding: std::collections::HashSet<String>,
    /// Those of them whose whole value such an assignment gives, so that a command line
    /// changes nothing below it. One that adds to what another line assigns
    /// (`override NAME += VALUE`) adds to what a command line gives there.
    settled: std::collections::HashSet<String>,
    /// The release version and the day, where a line marked `override` leaves something of
    /// the value a command line gives: it adds to that (`override VERSION += rc`), or stands
    /// below a line that takes it.
    partly_overriding: std::collections::BTreeSet<String>,
    /// The variables that an assignment marked `override` has given a value so far, in whole
    /// or in part: a line below it changes one only where it is marked so too.
    kept: std::collections::HashSet<String>,
    /// Those that a line marked so gives a default (`override NAME ?= VALUE`) and no line
    /// above it a value. One a run's environment gives a value is changed by a line below
    /// it, and one that has the default is not.
    kept_by_default: std::collections::HashSet<String>,
    /// The variables an `ifdef` finds defined by the text a line assigns them, which comes to
    /// nothing or to what only a build knows ([`MakeModel::is_defined_by_its_text`]). A plan
    /// has no value of one to state: a command line that names it gives it another text.
    defined_by_their_text: std::collections::BTreeSet<String>,
    /// The variables a line marks `private`: the lines of the configuration read the value
    /// each has, and what is read for a target, its recipe above all, finds none
    /// ([`MakeModel::is_kept_from`]).
    pub(super) private: std::collections::HashSet<String>,
    /// Whether what is read now is a variable a line gives one target.
    reads_for_a_target: std::cell::Cell<bool>,
    /// The variables that hold nothing because a line says `undefine NAME`, until one
    /// assigns them again.
    undefined: std::collections::HashSet<String>,
    /// Every variable a line undefines, whatever a line below it says.
    taken_away: std::collections::BTreeSet<String>,
    /// See [`MakeModel::read_under`].
    read_under: std::collections::BTreeMap<String, String>,
    /// See [`MakeModel::held_by_its_steps`]. `None` where what a step holds to its
    /// default is held for the whole build.
    held_by_its_steps: Option<std::cell::RefCell<std::collections::BTreeMap<String, String>>>,
    /// The variables a reading found no assignment of: one the configuration
    /// assigns further on is left to the run where it was read first, and has the
    /// assigned value after.
    read_unassigned: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// How many lines `.SECONDARY:` there are that name nothing.
    pub(super) keeps_every_file: i64,
    /// The names `mirror-<id>` whose mirror a plan file states as made from them, and, in a
    /// reading under other values of the switches, those that are targets of the plan.
    pub mirrors_made_of: std::collections::HashSet<String>,
    /// The names `mirror-<id>` that are a part of the mirror's own steps in the plan, in a
    /// reading under other values of the switches.
    pub(super) parts_of_mirrors: std::collections::HashSet<String>,
    /// The names `mirror-<id>` other rules need ([`MakeModel::mirrors_others_need`]),
    /// found when they are first asked for.
    mirrors_others_need: std::cell::OnceCell<std::collections::HashSet<String>>,
    /// The names `mirror-<id>` whose recipe writes that mirror itself, found when they are
    /// first asked for.
    pub(super) names_that_write_mirrors: std::cell::OnceCell<std::collections::HashSet<String>>,
    /// What the configuration says of the variables it names in an `export` or
    /// an `unexport`: whether each is exported ([`MakeModel::exported`]).
    exports: std::collections::BTreeMap<String, bool>,
    /// Whether it exports every variable it says nothing of: a bare `export`.
    exports_all: bool,
    /// What stands inside the conditionals that test each variable, in either half
    /// of one: the variables a line there names or assigns, and those a conditional
    /// there tests ([`MakeModel::note_what_conditionals_hold`]).
    pub(super) inside_conditionals: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    /// The variables an `unexport` of it names.
    withheld: std::collections::BTreeSet<String>,
    /// The variables whose value is being read, the outermost first, and those each held
    /// command stands in the value of, by its key ([`MakeModel::made_by`]).
    expanding: std::cell::RefCell<Vec<String>>,
    held_within: std::cell::RefCell<HashMap<String, Vec<String>>>,
    /// [`MakeModel::may_follow_odk_1_7`], found when it is first asked for.
    may_follow_odk_1_7: std::cell::OnceCell<bool>,
    /// The variables it exports with a value made of the target being built, once
    /// asked for ([`MakeModel::exports_of_the_target`]).
    exports_of_the_target: std::cell::OnceCell<std::collections::BTreeSet<String>>,
    /// The variables a process is known to read from its environment, once asked for
    /// ([`MakeModel::read_from_environments`]).
    environment_reads: std::cell::OnceCell<std::collections::HashSet<String>>,
    /// Whether a recipe of the configuration may start a make, whichever half of a
    /// conditional it stands in.
    pub(super) starts_a_make: bool,
    /// Whether a line of the configuration asks how many makes a run is under
    /// (`$(MAKELEVEL)`, or `$$MAKELEVEL` in a recipe), whichever half of a conditional it
    /// stands in.
    pub(super) asks_its_level: bool,
    /// The files its lines include, those of the half of a conditional this resolution
    /// does not take left out ([`MakeModel::include`]).
    included: Vec<included::Included>,
    /// The files read so far, as `$(MAKEFILE_LIST)` names them.
    build_files: Vec<String>,
    /// Whether anything read so far asks for `$(MAKEFILE_LIST)`.
    names_its_files: std::cell::Cell<bool>,
    /// The files being read, each included by the one before it.
    reading: Vec<String>,
    /// The file it includes that is read by itself, and is left out where the line stands.
    read_apart: Option<String>,
    /// Whether a half of a conditional this resolution does not take includes a file whose
    /// name only the other resolution tells: what it assigns is not known here.
    leaves_a_file_unread: bool,
    /// The variables a line in a half of a conditional this resolution does not take
    /// assigns, other than as a default or to stand whatever a run gives them.
    assigned_in_another_half: std::collections::BTreeSet<String>,
    /// The variables a conditional in such a half compares with a boolean word, below such
    /// a line, and nothing here assigns: each with the texts it is compared with.
    switches_in_another_half: std::collections::BTreeMap<String, Compared>,
    /// The variables a line of the configuration that is no conditional refers to,
    /// whichever half of a conditional it stands in.
    read_by_lines: std::collections::HashSet<String>,
    /// The variables a conditional this resolution comes to tests.
    pub(super) comes_to_test: std::collections::BTreeSet<String>,
    /// Whether a line of the configuration assigns `.DEFAULT_GOAL`.
    assigns_the_goal: bool,
    /// What `$(.DEFAULT_GOAL)` holds in each place the configuration reads it.
    goals_read: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// Those, and the variables it exports, once asked for
    /// ([`MakeModel::names_a_process_has`]).
    names_a_process_has: std::cell::OnceCell<std::collections::BTreeSet<String>>,
    /// The variables the value of each reads where it is used, for those asked for
    /// ([`MakeModel::made_of`]).
    makings: std::cell::RefCell<std::collections::HashMap<String, std::collections::HashSet<String>>>,
    /// The file being read is one a generator wrote ([`managed`]).
    reads_a_generated_file: bool,
    /// What the lines that give a target a default say of a variable that has a value.
    own_defaults: own_defaults::OwnDefaults,
    /// The parameters the configuration read, by name, with where each landed
    /// ([`MakeModel::parameters`]). Shared by every resolution of the one
    /// configuration, so a parameter only a branch another switch value
    /// selects reads is one of the build's.
    pub(super) params: Shared<std::collections::BTreeMap<String, crate::plan::Parameter>>,
    /// The variables the configuration assigns whose value a reading of it
    /// took ([`MakeModel::assigned`]). Shared by every resolution of the one
    /// configuration, as the parameters are: one only a branch another switch
    /// value selects reads is read by the build.
    reads: Shared<std::collections::BTreeSet<String>>,
    /// The variables whose value holds a blank that a value ends with
    /// (`SRC = a.owl # the edit file`), its own or that of one it is made of, and that a
    /// step reads where it may show ([`MakeModel::as_words`]). Shared by every resolution
    /// of the one configuration, as the parameters are.
    pub(super) ending_blanks: Shared<std::collections::BTreeSet<String>>,
    /// The variables whose value ends with a blank that a reference to nothing leaves there
    /// (`W = a $(EMPTY)`), and that a step reads where it may show.
    left_with_a_blank: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// Where a value is read for no target ([`MakeModel::value_alone`]) or a line only looked
    /// at, what it stops the build that reads it with.
    stops_alone: std::cell::RefCell<Option<Option<String>>>,
    /// Whether what is being read is a line that is only looked at ([`MakeModel::line_words`]):
    /// what it comes to under a default decides nothing the plan states.
    only_looked_at: std::cell::Cell<bool>,
    /// The parameter whose value a recipe line is looked at with in place of the list of names
    /// it gives a target ([`MakeModel::line_words_of_a_list`]).
    looked_at_as_a_list: std::cell::RefCell<Option<String>>,
    /// The parameters a `patsubst` puts ahead of the `%` of what it makes of a word
    /// ([`crate::plan::Parameter::no_pattern`]).
    read_before_a_stem: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// The value each variable had where a line read it as the lines were read (`W := $(V)`,
    /// a prerequisite): one a later line gives it is another.
    read_early: std::cell::RefCell<std::collections::HashMap<String, std::collections::BTreeSet<String>>>,
    /// Each conditional that decided which lines are read, with its answer and with the values
    /// it read, by variable. A line below may give one of them another.
    asked_as_read: std::cell::RefCell<Vec<AskedAsRead>>,
    /// The values a conditional reads that is being read.
    read_by_a_conditional: std::cell::RefCell<Option<std::collections::BTreeMap<String, String>>>,
    /// Those this resolution reads without such a blank ([`Under::without_blanks`]).
    pub(super) without_blanks: std::collections::BTreeSet<String>,
    /// Those this resolution tells by where a run gives each its value
    /// ([`Under::left_to_some`]).
    pub(super) left_to_some: std::collections::BTreeSet<String>,
    /// Those that another resolution of the configuration leaves to the environment of a run
    /// ([`MakeModel::note_left_to_the_run_by`]).
    left_by_another: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// Whether every value is read without the blank it ends with, being part of one that
    /// is, and how many were read with theirs.
    bare: std::cell::Cell<bool>,
    blanks_read: std::cell::Cell<usize>,
    /// Whether what is being expanded comes to stand where words are read apart, outside
    /// quotes and with a blank after it: one more blank shows nowhere there.
    as_words: std::cell::Cell<bool>,
    /// Whether what is being expanded names the targets of a rule or what it needs, each word
    /// of which is one.
    names_of_a_rule: std::cell::Cell<bool>,
    /// Whether it is a list that a function takes word by word, which gives no blank between
    /// them on: one that ends a value standing [`as_words`](Self::as_words) there is none of
    /// what the function makes.
    in_a_list: std::cell::Cell<bool>,
    /// Whether what is read is what a rule needs, whose files a run may name
    /// ([`MakeModel::expand_needs_for`]).
    in_needs: std::cell::Cell<bool>,
    /// Whether the build makes something with an engine of owlmake's own
    /// ([`Under::engines`]).
    engines: bool,
    /// The switches a conditional tests whose value the configuration leaves to the run,
    /// each with whether it gives it a default ([`MakeModel::take_for_a_switch`]).
    run_switches: std::collections::BTreeMap<String, bool>,
    /// The variables the configuration leaves to the run that are switches of this
    /// resolution, besides the workflow switches ([`Under::switches`]).
    switches_of_the_run: std::collections::BTreeSet<String>,
    /// The variables a conditional inside the block of a switch compares with a boolean
    /// word, and the ones any other conditional consults
    /// ([`MakeModel::may_be_switches_of_the_run`]).
    compared_inside_a_switch: std::collections::BTreeSet<String>,
    consulted_otherwise: std::collections::BTreeSet<String>,
    /// Of each variable a line gives a default (`NAME ?= …`), the innermost half of a
    /// conditional the line stands in ([`half_of`]).
    defaulted_in: std::collections::BTreeMap<String, usize>,
    /// How many halves of conditionals this resolution has come to.
    halves: usize,
    /// The workflow switches a recipe of one of owlmake's own engines was read
    /// under ([`MakeModel::engine_switches`]).
    engine_switches: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// The texts the conditionals compare each parameter with, by the
    /// parameter's name ([`MakeModel::compared`]): the cases its values fall
    /// in. Shared by every resolution of the one configuration, as the
    /// parameters are, since a conditional inside a branch only another case
    /// selects is read only there.
    pub(super) tests: Shared<std::collections::BTreeMap<String, Compared>>,
    /// The lines whose messages no plan states, each with why ([`MakeModel::say`]). Shared by
    /// every resolution of the one configuration, since each may read others.
    left_out: Shared<std::collections::BTreeMap<String, String>>,
    /// What each parameter read so far is where a run names no value: the text the first
    /// reading of it gave. A reading that gives another, or none a plan can state, is of
    /// a default the configuration makes. Shared by every resolution of the one
    /// configuration from its first line on ([`Under::first`]).
    defaults: Shared<std::collections::BTreeMap<String, String>>,
    /// The parameters whose default the configuration makes of something else
    /// ([`crate::plan::Parameter::computed`]). Shared as `tests` is.
    computed: Shared<std::collections::BTreeSet<String>>,
    /// The parameters a run may name a file by that a rule needs
    /// ([`MakeModel::named_by_a_run`]).
    named_in_needs: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// Those of the resolution this one is another of, which names no file by any other.
    named_in_needs_there: Option<std::collections::BTreeSet<String>>,
    /// The parameters the plan is written for the runs that name: a line of the configuration
    /// stops the build where a run names no value for one. A target may be named by such a one
    /// ([`MakeModel::expand_targets_for`]).
    pub(super) named_by_every_run: std::collections::BTreeSet<String>,
    /// The other parameters a target is named by, which may be such ones
    /// ([`MakeModel::ways_past_the_stop`]).
    names_a_target: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// The files that are named so, each as a plan states it.
    files_needed: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// The variables the configuration gives a value of its own that no plan tells a run
    /// that names them by ([`MakeModel::leave_to_the_configuration`]). Shared as `tests` is.
    untold: Shared<std::collections::BTreeSet<String>>,
    /// The variables a run's command line replaces where the environment does not
    /// ([`MakeModel::replaced_by_command_line`]).
    replaced_by_command_line: Shared<std::collections::BTreeSet<String>>,
    /// The case this resolution takes each parameter named here to be of. A
    /// conditional that tests the parameter answers as that case does; one
    /// not named answers as its default does. Everywhere else the parameter
    /// is read as it always is, so a step still refers to the run's value.
    assumed: std::collections::BTreeMap<String, crate::plan::Case>,
}

/// A pattern target as one resolution of a configuration states it, and what it is held
/// to: the rule it is of, and the names that are read by the rule and made from the target.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct HeldTarget {
    pub rule: Rule,
    pub names: Vec<String>,
    pub target: serde_json::Value,
    pub computes: Vec<crate::plan::stem_values::StemValue>,
}

/// What holding a pattern target to its rule found ([`MakeModel::held_once`]).
#[derive(Clone, Debug)]
pub(super) struct Holding {
    of: HeldTarget,
    /// The variables the names were read with, each as it stood.
    asked: std::collections::BTreeMap<String, Standing>,
    /// Which name the rule makes otherwise, as a refusal says it.
    otherwise: Option<String>,
}

/// All that a resolution of the configuration has to say of one variable where a rule
/// is read.
#[derive(Clone, Debug, PartialEq)]
struct Standing {
    value: Option<Variable>,
    replaced_default: Option<Variable>,
    /// The lines that give it to a target or to those of a pattern.
    lines: Vec<TargetVariable>,
    case: Option<crate::plan::Case>,
    exported: Option<bool>,
    /// What it is besides, each told by a list of the resolution: given by a command line,
    /// left to the run, `private` and the like ([`MakeModel::standing`]).
    how: [bool; 10],
}

/// A recipe being read ([`MakeModel::read_a_recipe`]).
pub(super) struct ReadingARecipe<'a> {
    make: &'a MakeModel,
    target: &'a str,
    /// What the recipe that was being read, where one was, takes so far.
    before: Taking,
}

/// What a recipe being read has to do with the variables that pass between recipes.
#[derive(Clone, Debug, Default)]
struct Taking {
    variables: crate::plan::RecipeVariables,
    /// Those it reads after it has assigned them, each with the value its steps hold,
    /// or `None` for one no command line spells.
    its_own: std::collections::BTreeMap<String, Option<String>>,
    /// The ways to write the value of a parameter for which a function of the recipe makes
    /// another text of the names it opens than its steps hold
    /// ([`crate::plan::ArtefactPlan::not_written_as`]). `None` where no recipe is being read.
    not_written_as: Option<std::collections::BTreeMap<String, Vec<String>>>,
}

/// What a recipe that has been read has to do with the variables of the configuration
/// ([`ReadingARecipe::done`]).
pub(super) struct OfARecipe {
    /// What it gives to the recipes run after it, and takes from those run before it.
    pub(super) variables: crate::plan::RecipeVariables,
    /// The variables that pass between recipes whose value its steps hold as it assigns them
    /// itself, each with that value ([`crate::plan::ArtefactPlan::own_variables`]).
    pub(super) its_own: std::collections::BTreeMap<String, Option<String>>,
    /// As [`crate::plan::ArtefactPlan::not_written_as`].
    pub(super) not_written_as: std::collections::BTreeMap<String, Vec<String>>,
}

impl ReadingARecipe<'_> {
    /// What the recipe has to do with the variables of the configuration, its lines having
    /// been read with `autos`. A command a value it gives is made of joins its `captures`.
    pub(super) fn done(self, autos: &Autos, captures: &mut Captures) -> OfARecipe {
        let make = self.make;
        let mut gives = std::collections::BTreeMap::new();
        let mut overrides = std::collections::BTreeSet::new();
        for (name, AssignedInARecipe { variable, overrides: over, .. }) in autos.assigned() {
            if !make.handed.get(&name).is_some_and(|handed| make.others_than(&handed.to, self.target)) {
                continue;
            }
            // A value each recipe that reads it expands for itself, or made of what a
            // file or a folder holds when a step runs, is none to state.
            let lists = |piece: &Piece| matches!(piece, Piece::Text(text) if names_a_listing_for(text, self.target));
            let stated = (variable.simple || !variable.value.contains('$'))
                && !pieces(&variable.value).iter().any(lists);
            overrides.extend(over.then(|| name.clone()));
            gives.insert(name, stated.then(|| make.written(&variable.value, captures, Some(self.target))));
        }
        let taking = make.taking.replace(self.before);
        OfARecipe {
            variables: crate::plan::RecipeVariables { gives, overrides, ..taking.variables },
            its_own: taking.its_own,
            not_written_as: taking.not_written_as.unwrap_or_default(),
        }
    }
}

/// What there is to say of a line that gives `target` another recipe than a line above it did.
fn gives_another_recipe(target: &str) -> String {
    format!("make: warning: overriding recipe for target `{}`", crate::plan::listing::shown(target))
}

/// Whether a run that only says what it would do (`-n`) carries out the recipe line that is
/// written `line` and `expanded`, to have the makes it starts say what they would do: one
/// that names a make by `$(MAKE)` itself, and one that opens with a `+`.
fn is_run_in_a_dry_run(line: &str, expanded: &str) -> bool {
    let opens_with_a_plus = |line: &str| {
        let command = line.trim_start_matches([' ', '\t', '@', '+', '-']);
        line[..line.len() - command.len()].contains('+')
    };
    line.contains("$(MAKE)") || line.contains("${MAKE}") || opens_with_a_plus(line) || opens_with_a_plus(expanded)
}

/// The step that hands the recipe line written `line`, which comes to `expanded`, to its shell
/// whole.
pub(super) fn whole_line(line: &str, expanded: &str) -> Step {
    let mut step = super::robot::whole_line(expanded);
    if !is_run_in_a_dry_run(line, expanded) {
        step.not_started_in_a_dry_run();
    }
    step
}

/// The variables recipes have to do with, by name, each with the targets whose
/// recipes do.
type OfRecipes = std::collections::BTreeMap<String, std::collections::BTreeSet<String>>;

/// What the recipes of a configuration assign and read
/// ([`MakeModel::handed_over`]).
#[derive(Clone, Debug, Default)]
struct ByRecipes {
    assign: OfRecipes,
    /// Those of them a command line gives a value in place of the recipe's: the
    /// ones assigned without `override`.
    yield_to_a_command_line: std::collections::BTreeSet<String>,
    /// And those of which a recipe assigns one the plan does not tell a run's value from
    /// ([`AssignedInARecipe::told`]).
    untold: std::collections::BTreeSet<String>,
    read: OfRecipes,
    /// The names a line of theirs has its shell read (`$$NAME`).
    read_by_a_shell: OfRecipes,
    /// The targets whose recipes start a process, and the names one may read in its
    /// environment.
    start_a_process: std::collections::BTreeSet<String>,
    read_by_a_process: std::collections::BTreeSet<String>,
}

/// The variables one recipe assigns and another reads, by name.
pub(super) type HandedOver = std::collections::BTreeMap<String, Handed>;

/// The targets of the recipes a variable passes between.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Handed {
    /// Those whose recipes assign it.
    pub by: std::collections::BTreeSet<String>,
    /// Those whose recipes read it before they assign it, if they do.
    pub to: std::collections::BTreeSet<String>,
}


/// What one resolution of a configuration is made under, besides the
/// configuration itself.
#[derive(Clone, Copy, Default)]
pub struct Under<'a> {
    /// Switches bound to a value, as a command line binds them.
    pub flags: &'a [(&'a str, &'a str)],
    /// The case each parameter named is taken to be of where a conditional
    /// tests it.
    pub cases: &'a [(String, crate::plan::Case)],
    /// The variables the configuration assigns that only its recipes read,
    /// where a step can be handed a run's value
    /// ([`recipe_only`](super::planner::recipe_only)). A command line gives
    /// such a variable another value, so its value is written into no step:
    /// it is a parameter of the build wherever it is read, and a test a
    /// recipe makes of it stays a branch of the recipe. `None` where they are
    /// still to be told; every other resolution of the one configuration is
    /// given the ones its first resolution told.
    pub recipe_only: Option<&'a [String]>,
    /// The resolution this one is another of, whose parameters have the defaults they
    /// have here ([`MakeModel::default_of`]).
    pub first: Option<&'a MakeModel>,
    /// The build makes something with an engine of owlmake's own, which its workflow
    /// switches say whether to run ([`MakeModel::take_for_a_switch`]).
    pub engines: bool,
    /// The variables the configuration leaves to the run that are switches all the same
    /// ([`MakeModel::may_be_switches_of_the_run`]).
    pub switches: Option<&'a std::collections::BTreeSet<String>>,
    /// The variables read without the blank their value ends with, or a value they are made
    /// of does, as a run whose command line gives each the same value without it reads them.
    pub without_blanks: Option<&'a std::collections::BTreeSet<String>>,
    /// What the configuration takes the value of `VERSION` or `TODAY` for as it is read has
    /// the value itself, and the plan is held to it: a run that names another is refused.
    /// Otherwise it refers to the run's, which a plan cannot always say
    /// ([`MakeModel::cannot_refer_to_the_release`]).
    pub release_as_read: bool,
    /// The variables told by where a run gives each its value
    /// ([`MakeModel::left_to_some_runs`]).
    pub left_to_some: Option<&'a std::collections::BTreeSet<String>>,
    /// The lists rules need that are left for a run to fill
    /// ([`MakeModel::list_left_to_a_run`]).
    pub lists: Lists<'a>,
}

/// Which lists a rule needs a resolution of a configuration leaves for a run to fill.
#[derive(Clone, Copy, Default)]
pub enum Lists<'a> {
    /// Those whose variable it reads as a parameter ([`Under::recipe_only`]).
    #[default]
    OfParameters,
    /// Every one: the resolution is to tell which of those variables is one.
    Every,
    /// Those of these targets, each with the variable the list is: the lists of the
    /// resolution this one is another of.
    Of(&'a std::collections::BTreeMap<String, String>),
}

impl<'a> Under<'a> {
    /// A resolution with `flags` bound and every parameter at its default.
    pub fn flags(flags: &'a [(&'a str, &'a str)]) -> Under<'a> {
        Under { flags, ..Default::default() }
    }
}

/// The directory of the file at `path`.
fn dir_of(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

impl MakeModel {
    pub fn parse_file(path: &Path) -> Result<MakeModel> {
        Self::parse_file_with(path, dir_of(path), &[])
    }

    /// [`parse_file`] with COMMAND-LINE variable assignments seeded before
    /// parsing.
    ///
    /// A command-line assignment overrides every in-file one and is in effect
    /// from the start, which matters because the conditionals are evaluated
    /// while parsing: OBA wraps its import rules in `ifeq ($(IMP),true)`, its
    /// mirror rules in `ifeq ($(MIR),true)` and its patterns in
    /// `ifeq ($(PAT),true)`. With `IMP=false MIR=false` those rules are never
    /// DEFINED, so `imports/merged_import.owl` is a plain source file. Binding
    /// the overrides only after the parse would leave the rules defined, and the
    /// build would re-mirror all twenty of OBA's imports when the run's own
    /// switches ask for none.
    ///
    /// [`parse_file`]: MakeModel::parse_file
    ///
    /// The build runs in `dir`, and that is where it looks for the files the one at `path`
    /// includes.
    pub fn parse_file_with(path: &Path, dir: &Path, overrides: &[(String, String)]) -> Result<MakeModel> {
        Self::parse_impl(&[path.to_path_buf()], dir, overrides, Under::default())
    }

    /// [`MakeModel::parse_file_with`], of a configuration that is several files, read in this
    /// order.
    pub fn parse_files_with(paths: &[PathBuf], dir: &Path, overrides: &[(String, String)]) -> Result<MakeModel> {
        Self::parse_impl(paths, dir, overrides, Under::default())
    }

    /// Parse with some workflow flags bound to values other than `true`.
    ///
    /// Ingest resolves the repo with every flag TRUE so the plan is a function of
    /// the repo alone. A flag whose FALSE branch defines a DIFFERENT recipe for
    /// the same target — uPheno's `tmp/all_pattern_terms.txt` — is invisible to
    /// that parse, so ingest reads it here and records the consequence in the
    /// plan rather than leaving execution to guess it.
    pub fn parse_files_with_flags(
        paths: &[PathBuf],
        dir: &Path,
        overrides: &[(String, String)],
        under: Under,
    ) -> Result<MakeModel> {
        Self::parse_impl(paths, dir, overrides, under)
    }

    /// The workflow switches, by their variables: what owlmake builds with an engine
    /// of its own — the mirrors, the import modules, the pattern products — is built or
    /// left alone by what a run says of them.
    ///
    /// They gate whole rule sets (`ifeq ($(IMP),true)`), so the value in force
    /// during the parse decides which rules EXIST. Ingest reads the configuration under
    /// the value it gives each itself, and again under the other
    /// ([`MakeModel::other_value`]), and never under one of the command line or of the
    /// environment: `om make --regenerate IMP=false` would write a plan with the import
    /// rules deleted, and turn one run's switches into repo configuration. Which half a
    /// run builds is the run's to say, by its command line and, for a switch the
    /// configuration gives only a default or no value, by its environment
    /// ([`MakeModel::run_switches`]).
    ///
    /// One that no conditional tests is no switch: it decides no rule, and is a
    /// variable like any other — a parameter where the configuration leaves it to
    /// the run, or assigns it and only recipes read it.
    pub const WORKFLOW_FLAGS: [&'static str; 5] = crate::plan::STANDARD_SWITCHES;

    /// The release version, under whatever name the configuration gives it.
    ///
    /// It is a run input, so like a workflow flag it must not reach the parse.
    /// The configuration binds `TODAY ?= $(shell date …)`, and `?=` leaves an
    /// existing binding alone — so a value seeded here survives the parse and is
    /// expanded into every rule target built from it, freezing one release date
    /// into the plan: on MONDO, `sources/$(TODAY)/doid.owl` becomes
    /// `sources/2026-08-19/doid.owl` in 113 places. The plan then describes one
    /// date and no other, and a run under any other date is told its plan is
    /// stale — an instruction a repo with no build configuration cannot follow.
    ///
    /// Left out of the parse, `bind_release_version` resolves the version to
    /// [`VERSION_REF`] afterwards and the plan carries one field the run reads.
    ///
    /// [`VERSION_REF`]: crate::plan::VERSION_REF
    pub const RELEASE_VERSION_VARS: [&'static str; 2] = ["TODAY", "VERSION"];

    /// Whether a variable is an input of every run rather than configuration, and
    /// so is not bound while the configuration is parsed.
    pub(super) fn is_run_input(name: &str) -> bool {
        Self::RELEASE_VERSION_VARS.contains(&name)
    }

    /// Whether a conditional tests a workflow switch whose value the configuration
    /// leaves to the run, asked once it is read.
    pub(super) fn tests_a_switch_of_the_run(&self) -> bool {
        let (tests, params) = (self.tests.borrow(), self.params.borrow());
        let tested = |name: &&str| tests.contains_key(*name) || params.contains_key(*name);
        Self::WORKFLOW_FLAGS.iter().filter(|name| self.left_to_the_run(name)).any(|name| tested(name))
    }

    /// The variables this resolution was given for switches ([`Under::switches`]).
    pub(super) fn switches_of_the_run(&self) -> &std::collections::BTreeSet<String> {
        &self.switches_of_the_run
    }

    /// The variables whose value the configuration leaves to the run that may be switches
    /// for all that: every conditional on one stands inside the block of a switch and
    /// compares it with a boolean word (`ifeq ($(DEEP),true)` inside `ifeq ($(FAST),true)`,
    /// with `DEEP ?= false`). A target it changes has another recipe for some values of both
    /// together, which the plan states for switches ([`crate::plan::BranchOf::Switches`]) and
    /// not for a switch and a parameter.
    ///
    /// A switch has one value, so what gives it a default is plain text and stands above
    /// every conditional on it, in the same half of a block where it stands in one. A line
    /// that reads such a one may stand outside that half, where it has no value.
    pub(super) fn may_be_switches_of_the_run(&self) -> Vec<&String> {
        let left = |name: &&String| {
            !self.consulted_otherwise.contains(*name)
                && self.left_to_the_run(name)
                && !self.recipe_only.contains(*name)
                && !Self::is_run_input(name)
                && !(self.read_by_lines.contains(*name) && self.defaulted_in.get(*name).is_some_and(|half| *half != 0))
        };
        self.compared_inside_a_switch.iter().filter(left).collect()
    }

    /// Whether the build makes something with an engine of owlmake's own.
    pub(super) fn has_engines(&self) -> bool {
        self.engines
    }

    /// Take `name` for a switch, which a conditional tests, in a build that makes
    /// something with an engine: whether the engine runs is what its workflow switches
    /// say. One the configuration gives only a default (`PAT ?= true`), or no value at
    /// all, which leaves it off, is a switch there all the same: the rules under its
    /// other value are the half of the build it selects, whoever gives it that value
    /// ([`MakeModel::run_switches`]). In any other build it is a parameter like any
    /// variable the configuration leaves to the run, whose cases the plan states.
    ///
    /// So is any other variable that this resolution is given for a switch
    /// ([`Under::switches`]).
    pub(super) fn take_for_a_switch(&mut self, name: &str) {
        let of_an_engine = self.engines && Self::WORKFLOW_FLAGS.contains(&name);
        if !(of_an_engine || self.switches_of_the_run.contains(name)) || !self.left_to_the_run(name) {
            return;
        }
        let given = self.vars.contains_key(name);
        self.vars.entry(name.to_string()).or_insert_with(|| Variable::recursive(""));
        self.defaulted.remove(name);
        self.run_switches.insert(name.to_string(), given);
        if given && self.read_unassigned.borrow().contains(name) {
            self.refuse_two_values(name);
        }
    }

    /// Refuse the switch `name`, which has one value above a line that gives it one and
    /// another below it: a plan states a switch with one.
    fn refuse_two_values(&self, name: &str) {
        self.refuse(format!("the switch `{name}`, which is read above a line that gives it a value, and below it as well"));
    }

    /// The switches whose value the configuration leaves to the run, each with the
    /// one it has where a run gives none: the environment of a run gives one a value
    /// as its command line does.
    pub(super) fn run_switches(&self) -> std::collections::BTreeMap<String, String> {
        let tested = self.run_switches.keys().map(|name| (name, self.tested_value(name).unwrap_or_default()));
        let of_engines = self.engine_switches.borrow();
        let of_engines = of_engines.iter().filter(|name| !self.recipe_only.contains(*name));
        let of_engines = of_engines.map(|name| (name, self.default_of(name)));
        tested.chain(of_engines).map(|(name, value)| (name.clone(), value)).collect()
    }

    /// Take the switches of `other`, another resolution of the one configuration, for
    /// the ones this one leaves to the run: a resolution is given the value of each
    /// switch it is made under, and cannot tell.
    pub(super) fn share_run_switches(&mut self, other: &MakeModel) {
        self.run_switches = other.run_switches.clone();
    }

    /// Bind in `autos` each workflow switch of `switches` that a run gives its
    /// value ([`MakeModel::left_to_the_run`]) as on. A recipe of something
    /// owlmake builds with an engine of its own says what is done while the
    /// switch is on; whether the engine runs at all is what the switch's refresh
    /// group says of a run, so the engine is given no test of it. One such a
    /// recipe reads is a switch of the build
    /// ([`MakeModel::engine_switches`]).
    pub(super) fn with_switches_on(&self, switches: &[&str], autos: &mut Autos) {
        for switch in switches.iter().filter(|switch| self.read_as_on(switch)) {
            autos.set(switch, "true");
        }
    }

    /// Whether a recipe of an engine's is read with the workflow switch `switch` on whatever
    /// value this resolution of the configuration has for it
    /// ([`MakeModel::with_switches_on`]).
    pub(super) fn read_as_on(&self, switch: &str) -> bool {
        self.left_to_the_run(switch) || self.run_switches.contains_key(switch)
    }

    /// The workflow switches only the recipes of owlmake's own engines are read
    /// under, each with the value the configuration gives it: no conditional
    /// tests one, and whether the engine runs is the run's to say.
    pub(super) fn engine_switches(&self) -> std::collections::BTreeMap<String, String> {
        self.engine_switches.borrow().iter().map(|name| (name.clone(), self.default_of(name))).collect()
    }

    /// Whether the configuration assigns the workflow switch `name` and none of its
    /// conditionals tests it, so that only recipes do.
    pub(super) fn tested_by_recipes_alone(&self, name: &str) -> bool {
        Self::WORKFLOW_FLAGS.contains(&name)
            && self.vars.contains_key(name)
            && !self.cond_vars.contains_key(name)
            && !self.switch_vars.contains(name)
    }

    /// Have `name` among the switches the recipes of owlmake's engines are read under
    /// ([`MakeModel::engine_switches`]).
    pub(super) fn switch_of_the_engines(&self, name: &str) {
        self.engine_switches.borrow_mut().insert(name.to_string());
    }

    /// Whether a run gives the variable `name` its value: the configuration
    /// assigns it none, or only a default, or only its recipes read it.
    pub(super) fn left_to_the_run(&self, name: &str) -> bool {
        !self.vars.contains_key(name) || self.defaulted.contains(name) || self.recipe_only.contains(name)
    }

    /// Resolve `$(VERSION)` to a REFERENCE, and record what it defaults to.
    ///
    /// Called once the whole configuration is parsed (the override file may
    /// redefine `VERSION`). `version_default` is what a run that says nothing
    /// gets; afterwards `$(VERSION)` expands to [`VERSION_REF`] and `$(TODAY)`
    /// to [`VERSION_TODAY`], the day the build runs whatever version it
    /// stamps, so each reaches the plan as a reference rather than as a date
    /// frozen into every string built from it.
    ///
    /// A configuration whose version calls `date` itself resolves to a reference
    /// to the clock ([`clock_ref`]); one that reads it out of a file names the
    /// file ([`version_file`](Self::version_file)); one that runs any other
    /// command is refused, since the plan would hold what the command printed
    /// while the plan was written.
    ///
    /// [`VERSION_REF`]: crate::plan::VERSION_REF
    /// [`VERSION_TODAY`]: crate::plan::VERSION_TODAY
    /// [`clock_ref`]: crate::plan::clock_ref
    pub fn bind_release_version(&mut self) {
        for name in Self::RELEASE_VERSION_VARS {
            self.hold_to_values_given_twice(name);
        }
        // A configuration that gives one of them no value, or an empty one, has a variable of
        // that name like any other it leaves to its caller: it releases under the day, which
        // is the clock's. One it assigns nothing is still one it assigns, which only a command
        // line replaces.
        let mut given_nothing = Vec::new();
        let read_above = self.inputs_read_above.borrow().clone();
        for name in Self::RELEASE_VERSION_VARS {
            let assigned = self.value_of_input(name).is_empty() && self.vars.remove(name).is_some();
            if assigned && self.assigned_inputs.get(name) != Some(&true) {
                given_nothing.push((name.to_string(), Variable::recursive(hold(HeldKind::Param, name, ""))));
            }
        }
        let added: Vec<(String, Variable)> = std::mem::take(&mut self.added_to_inputs)
            .into_iter()
            .map(|(name, text)| (name, self.read_whole(|| self.value_anywhere(&text)).trim().to_string()))
            .map(|(name, text)| (name, Variable::simple(text)))
            .collect();
        self.added_to_inputs.extend(added);
        let of_the_run = Self::RELEASE_VERSION_VARS.map(|name| (name, the_runs(name, &self.value_of_input_as_it_is(name))));
        let day = self.stated_input("TODAY", "the day", crate::plan::VERSION_CLOCK);
        let version = self.stated_input("VERSION", "the release version", crate::plan::VERSION_TODAY);
        // Every line is read: what one is made of the other is no reading above a line.
        self.inputs_read_above = read_above.into();
        if let [file] = crate::plan::file_refs(&version)[..] {
            if version == crate::plan::file_ref(file) {
                self.version_file = Some(file.to_string());
            }
        }
        (self.day_default, self.version_default) = (day, version);
        self.release_is_bound = true;
        for (name, default) in [("VERSION", crate::plan::VERSION_REF), ("TODAY", &self.day_default)] {
            // The plan has a field for the version, and the day is the clock's where it says
            // nothing of it: what is left to say is where a value comes from.
            let has_its_own = name == "TODAY" && default != crate::plan::VERSION_CLOCK;
            let partly = self.partly_overriding.contains(name);
            let yields = self.assigned_inputs.get(name) == Some(&true);
            let is_defined = self.params.borrow().get(name).is_some_and(|parameter| parameter.defined);
            let is_told = has_its_own || yields || partly || is_defined || self.overrides_every_run(name);
            if self.vars.contains_key(name) && is_told {
                let mut params = self.params.borrow_mut();
                let parameter = params.entry(name.to_string()).or_default();
                parameter.default = default.to_string();
                let added = self.added_by_lines(name);
                // What a run makes of its own value and the line's is no value the plan states.
                parameter.fixed |= partly || added.is_none();
                parameter.added = added.unwrap_or_default();
                if partly {
                    self.computed.borrow_mut().insert(name.to_string());
                }
            }
        }
        for (name, refers) in of_the_run {
            if self.vars.contains_key(name) {
                self.vars.insert(name.to_string(), refers);
                self.command_line_vars.insert(name.to_string());
            }
        }
        self.vars.extend(given_nothing);
        self.refuse_names_a_value_alone_makes();
    }

    /// What the lines of the configuration add to the value a run's environment gives `name`,
    /// the release version or the day ([`crate::plan::Parameter::added`]), and none where that
    /// is no text: the plan is then held to its own value. This is asked once
    /// [`MakeModel::bind_release_version`] has read them.
    fn added_by_lines(&self, name: &str) -> Option<String> {
        let added = self.added_to_inputs.get(name).map_or("", |added| added.value.as_str());
        let is_text = pieces(added).iter().all(|piece| matches!(piece, Piece::Text(_))) && !added.contains('{');
        is_text.then(|| added.to_string())
    }

    /// Whether no run gives `name`, the release version or the day, a value in place of the
    /// configuration's ([`crate::plan::Parameter::overrides`]).
    fn overrides_every_run(&self, name: &str) -> bool {
        Self::is_run_input(name) && self.settled.contains(name) && !self.partly_overriding.contains(name)
    }

    /// Refuse a prerequisite written as text (`x: rel/3/a.txt`) that a pattern rule named with
    /// the release version or the day (`rel/$(VERSION)/%.txt`) makes where that has one value:
    /// how it is made is part of the plan, and is so under that value alone.
    fn refuse_names_a_value_alone_makes(&self) {
        let values = [(crate::plan::VERSION_REF, &self.version_default), (crate::plan::VERSION_TODAY, &self.day_default)];
        let refers = |text: &str| values.iter().any(|(reference, _)| text.contains(reference));
        let patterns: Vec<(&String, String)> = (self.pattern_rules.iter().flat_map(|rule| &rule.targets))
            .filter(|pattern| refers(pattern))
            .map(|pattern| (pattern, values.iter().fold(pattern.clone(), |name, (reference, value)| name.replace(reference, value))))
            .collect();
        if patterns.is_empty() {
            return;
        }
        let needed = self.rules.values().flat_map(|rule| rule.prereqs.iter().chain(&rule.order_only));
        let needed: std::collections::BTreeSet<&String> = needed.filter(|need| !refers(need)).collect();
        for need in needed {
            if self.rules.contains_key(need) || !self.pattern_rules_for(need).is_empty() {
                continue;
            }
            if let Some((pattern, _)) = patterns.iter().find(|(_, as_given)| Stem::of(as_given, "%", need).is_some()) {
                self.refuse(format!("the prerequisite `{need}`, which the rule for `{pattern}` makes for one release alone"));
                self.takes_the_release.set(true);
            }
        }
    }

    /// The release version and the day as the configuration gives each
    /// ([`crate::plan::SwitchVariables::inputs`]).
    pub(super) fn inputs(&self) -> std::collections::BTreeMap<String, crate::plan::Parameter> {
        let input = |name: &str| {
            let (partly, overrides) = (self.partly_overriding.contains(name), self.overrides_every_run(name));
            let added = self.added_by_lines(name);
            crate::plan::Parameter {
                // One the configuration gives no value is no reference to the run's.
                default: if self.command_line_vars.contains(name) { self.value_of_input(name) } else { String::new() },
                command_line_only: self.assigned_inputs.get(name) == Some(&false) && !overrides,
                overrides,
                fixed: partly || added.is_none(),
                computed: partly,
                added: added.unwrap_or_default(),
                ..Default::default()
            }
        };
        Self::RELEASE_VERSION_VARS.iter().map(|name| (name.to_string(), input(name))).collect()
    }

    /// The value the configuration gives `name`, an input of every run, as a plan states it:
    /// a literal, the clock, another input or what a file the repository holds has in it.
    /// `none` is what it is where the configuration gives none, and `what` names it in the
    /// refusal of any other: a plan would hold what a command printed on the day it was
    /// written.
    fn stated_input(&self, name: &str, what: &str, none: &str) -> String {
        let Some(var) = self.vars.get(name) else { return none.to_string() };
        let given = self.value_anywhere(var);
        // Another input that the configuration gives no value is the run's to give, or nothing.
        let given: String = pieces(&given)
            .into_iter()
            .map(|piece| match piece {
                Piece::Text(text) => text.to_string(),
                Piece::Held(held) if held.kind == HeldKind::Param && Self::is_run_input(&held.key) => {
                    self.carried_parameter(&held.key, Quoting::Quoted)
                }
                Piece::Held(held) => hold(held.kind, &held.key, &held.command),
            })
            .collect();
        let given = self.settle_parameters(&given, &|| super::gate::Structural::plan_value(&format!("$({name})")));
        // Reading one file the repository holds is how a configuration names the
        // file its version is in. One that a pattern rule may make is that where it is all
        // the version is: a run that makes it again finds that out
        // ([`crate::plan::Plan::version_file`]).
        let whole = pieces(given.trim());
        let is_the_version = name == "VERSION" && whole.len() == 1;
        let stated: String = whole
            .into_iter()
            .map(|piece| match piece {
                Piece::Text(text) => text.to_string(),
                Piece::Held(held) => match self.read_by(&held).filter(|file| is_the_version || !self.may_make(file)) {
                    Some(file) => crate::plan::file_ref(&file),
                    None => hold(held.kind, &held.key, &held.command),
                },
            })
            .collect();
        if !holds_command(&stated) {
            return stated;
        }
        self.uncarried.borrow_mut().insert(format!(
            "{what}, which {} computes: a plan states its {} as a literal, as the \
             day of the build or as what one file holds, and a run names another with {name}=",
            held_commands(&stated).iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", "),
            what.rsplit(' ').next().unwrap_or(what),
        ));
        none.to_string()
    }

    /// Hold the plan to the value of `name`, the release version or the day, where the
    /// configuration takes it at once and a line below gives it another: the plan has one,
    /// which is the last. It is refused where such a place refers to the run's instead.
    fn hold_to_values_given_twice(&mut self, name: &str) {
        let last = self.value_of_input(name);
        let read = self.inputs_read.borrow().get(name).cloned().unwrap_or_default();
        for value in read.iter().filter(|value| **value != shown(&last)) {
            if self.release_as_read {
                self.hold_to(name, &last);
                self.computed.borrow_mut().insert(name.to_string());
                continue;
            }
            let as_it_is = |value: &str| match value.is_empty() {
                true => "nothing".to_string(),
                false => format!("`{value}`"),
            };
            self.refuse(format!(
                "`$({name})`, which a line takes the value of where it is {} and which is {} once every line is read: \
                 a plan has one {}",
                as_it_is(value),
                as_it_is(&shown(&last)),
                if name == "TODAY" { "day" } else { "release version" }
            ));
        }
    }

    /// Whether the plan is refused, and the configuration takes the value of the release
    /// version or the day as it is read: what it makes of one may be what a plan cannot say
    /// of a value only a run knows ([`Under::release_as_read`]).
    pub(super) fn cannot_refer_to_the_release(&self) -> bool {
        !self.release_as_read && self.takes_the_release.get() && !self.uncarried.borrow().is_empty()
    }

    /// A model holding no rules yet, with the run's switches and assignments bound
    /// as they must be before any rule is added: a switch the run does not set is
    /// on, and what the run does set outranks every later assignment.
    pub fn with_flags(dir: &Path, overrides: &[(String, String)], under: Under) -> MakeModel {
        let flags = under.flags;
        let mut m = MakeModel::default();
        m.assumed = under.cases.iter().cloned().collect();
        m.recipe_only = under.recipe_only.unwrap_or_default().iter().cloned().collect();
        m.engines = under.engines;
        m.switches_of_the_run = under.switches.cloned().unwrap_or_default();
        m.release_as_read = under.release_as_read;
        match under.lists {
            Lists::OfParameters => {}
            Lists::Every => m.every_list = true,
            Lists::Of(lists) => m.lists_told = Some(lists.clone()),
        }
        m.without_blanks = under.without_blanks.cloned().unwrap_or_default();
        m.left_to_some = under.left_to_some.cloned().unwrap_or_default();
        m.named_by_every_run = under.cases.iter().map(|(name, _)| name).filter(|name| m.is_assumed_named(name)).cloned().collect();
        if let Some(first) = under.first {
            m.ending_blanks = first.ending_blanks.share();
            (m.defaults, m.computed, m.untold) = (first.defaults.share(), first.computed.share(), first.untold.share());
            m.named_in_needs_there = Some(first.named_in_needs.borrow().clone());
            m.named_by_every_run = first.named_by_every_run.clone();
            m.holdings = first.holdings.share();
            m.replaced_by_command_line = first.replaced_by_command_line.share();
        }
        // A value a resolution asks for has to WIN over the file's own
        // `PAT = true`, which is an ordinary assignment and would otherwise
        // overwrite it as the parse reaches it, so it is bound as a command
        // line's. That is how the recipe of a branch the plan did not take is
        // read, for a workflow switch as for one of the repository's own
        // invention. A variable a run gives its value is none to resolve under
        // another: every resolution refers to the run's.
        for (k, v) in flags.iter().filter(|(k, _)| !Self::is_run_input(k) && !m.recipe_only.contains(*k)) {
            m.vars.insert(k.to_string(), Variable::recursive(*v));
            m.command_line_vars.insert(k.to_string());
        }
        // `MAKE` is the variable a recipe recurses through rather than naming a
        // binary (`$(MAKE) IMP=true … all_imports -B` is the ODK's own
        // `refresh-imports`). It has to be bound: left undefined it expands to
        // nothing, turning such a line into a bare variable assignment that maps
        // to no step at all. Ingest resolves the command word to owlmake's own
        // `make`, the same rewrite it applies to the other tool words a recipe
        // can name (see `robot::parse_command`).
        m.vars.insert("MAKE".to_string(), Variable::recursive("make"));
        // The shell a recipe line is handed to, unless the configuration names
        // another: never the one of whoever runs the build.
        m.vars.insert("SHELL".to_string(), Variable::recursive("/bin/sh"));
        // It has a value from the start, so that a default (`?=`) gives it none.
        m.vars.insert(crate::plan::DEFAULT_GOAL.to_string(), Variable::simple(""));
        // How many makes a run is under: a run says so itself, by what the make that
        // started it left in its environment, and one that none started is under none.
        // An assignment of the configuration's replaces it, and a default does not.
        m.vars.insert(crate::plan::MAKELEVEL.to_string(), Variable::simple("0"));
        m.defaulted.insert(crate::plan::MAKELEVEL.to_string());
        m.vars.insert(shell::FLAGS_NAME.to_string(), Variable::recursive("-c"));
        // A Makefile's relative paths are relative to its own directory, and the
        // parse itself resolves some: `ifeq` conditionals, and the `$(wildcard …)`
        // in a rule's prerequisite list. Bind the base directory BEFORE reading
        // the file, or those expansions answer against whatever directory the
        // process happens to have been launched from — and a repo planned from
        // its root would lose every DOSDP pattern named
        // `$(wildcard ../patterns/data/default/*.tsv)`.
        m.base_dir = Some(dir.to_path_buf());
        for (k, v) in overrides {
            // The release version does NOT reach the parse: it would be frozen
            // into every path built from it. The plan is a function of the repo,
            // not of the invocation, and the version is honoured at BUILD time
            // instead. A switch resolved under a value has that one.
            if Self::is_run_input(&k) || flags.iter().any(|(flag, _)| flag == k) {
                continue;
            }
            m.vars.insert(k.clone(), Variable::recursive(v.as_str()));
            m.command_line_vars.insert(k.clone());
        }
        m
    }

    fn parse_impl(paths: &[PathBuf], dir: &Path, overrides: &[(String, String)], under: Under) -> Result<MakeModel> {
        let mut m = Self::with_flags(dir, overrides, under);
        for path in paths {
            m.read_file(path, path.strip_prefix(dir).unwrap_or(path))?;
        }
        Ok(m)
    }

    /// The configuration in the file at `path` without the file `own` it includes, which
    /// is read by itself.
    pub(super) fn parse_without(path: &Path, own: &str, overrides: &[(String, String)], under: Under) -> Result<MakeModel> {
        let mut m = Self::with_flags(dir_of(path), overrides, under);
        m.read_apart = Some(own.to_string());
        m.overlay_file(path)?;
        Ok(m)
    }

    /// What there is to say of the lines of the configuration, once for each of them that
    /// says it. Every resolution comes to it; the one a repository is loaded with says it.
    pub(super) fn noted(&self) -> &[String] {
        &self.noted
    }

    pub fn overlay_file(&mut self, path: &Path) -> Result<()> {
        self.read_file(path, path.file_name().map_or(path, Path::new))
    }

    /// Read the file at `path`, which the build calls `name`.
    fn read_file(&mut self, path: &Path, name: &Path) -> Result<()> {
        let text = std::fs::read_to_string(path)?;
        self.reading.push(name.to_string_lossy().into_owned());
        self.build_files.extend(self.reading.last().cloned());
        self.ingest(&text)?;
        self.reading.pop();
        Ok(())
    }

    /// Add rules and assignments a repository wrote itself and keeps somewhere
    /// other than a file of its own — in its configuration, say. They are read as
    /// any of its rules are.
    pub fn overlay_text(&mut self, text: &str) -> Result<()> {
        self.ingest(text)
    }

    /// Note what the conditionals of `lines` hold ([`MakeModel::inside_conditionals`]):
    /// each line, whichever half of a conditional it is in and whether or not that
    /// is the half this resolution takes. So is noted whether one starts a make, and
    /// whether one asks how many a run is under. The lines stand inside the conditional
    /// `within` where there is one.
    fn note_what_conditionals_hold(&mut self, lines: &[String], within: Option<&CondFrame>) {
        self.starts_a_make |= lines.iter().any(|line| {
            line.contains("(MAKE") || line.contains("{MAKE") || (line.starts_with('\t') && names_a_make(line))
        });
        self.asks_its_level |= lines.iter().any(|line| line.contains(crate::plan::MAKELEVEL));
        let mut open: Vec<Vec<String>> = within.map(|frame| frame.flags.clone()).into_iter().collect();
        // A file that no conditional includes stands in a frame of its own.
        let outer = open.iter().filter(|flags| flags.is_empty()).count();
        let mut below_a_rule = false;
        for line in lines {
            let about = variable_line(line);
            let of_a_recipe = line.starts_with('\t') && below_a_rule;
            let read = strip_comment(line);
            let directive = (!of_a_recipe && about.is_none()).then(|| parse_conditional(read.trim())).flatten();
            if !of_a_recipe && directive.is_none() && !read.trim().is_empty() {
                let is_a_rule = |at: usize| parse_target_variable(read[at + 1..].trim_start_matches(':')).is_none();
                below_a_rule = about.is_none() && rule_colon(&read).is_some_and(is_a_rule);
            }
            let mut names = read_in(line);
            if let Some((_, says)) = &about {
                self.made_of.entry(says.name_as_read()).or_default().extend(names.iter().cloned());
            }
            if open.len() > outer && !of_a_recipe {
                let words = line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
                self.in_conditionals.extend(words.filter(|word| crate::plan::is_shell_name(word)).map(str::to_string));
                self.assigned_in_conditionals.extend(about.iter().map(|(_, says)| says.name_as_read()));
                self.in_conditionals.extend(names.iter().cloned().chain(about.iter().map(|(_, says)| says.name_as_read())));
            }
            if directive.is_none() {
                self.read_by_lines.extend(names.iter().cloned());
            }
            if !of_a_recipe && ["$(error", "${error"].iter().any(|stops| line.contains(stops)) {
                self.may_stop = true;
                self.may_stop_under.extend(open.iter().flatten().cloned());
            }
            names.extend(about.map(|(_, says)| says.name_as_read()));
            if let Some(Directive::If(k) | Directive::ElseIf(k)) = &directive {
                names.extend(Self::cond_var_names(k));
            }
            for tested in open.iter().flatten() {
                self.inside_conditionals.entry(tested.clone()).or_default().extend(names.iter().cloned());
            }
            match directive {
                Some(Directive::If(k)) => open.push(Self::cond_var_names(&k)),
                Some(Directive::ElseIf(k)) => open.last_mut().into_iter().for_each(|f| f.extend(Self::cond_var_names(&k))),
                Some(Directive::Endif) => drop(open.pop()),
                Some(Directive::Else) | None => {}
            }
        }
    }

    fn ingest(&mut self, text: &str) -> Result<()> {
        self.texts_read += 1;
        self.reading_at = vec![self.texts_read];
        self.reads_its_lines.set(true);
        let closed = self.reading_text(text, |make| make.ingest_within(&as_a_plan_states_it(text), None));
        self.reads_its_lines.set(false);
        if !closed? {
            self.refuse("a conditional that no `endif` closes".to_string());
        }
        Ok(())
    }

    /// What `read` gives, which reads a line of the rules owlmake supplies.
    pub(super) fn as_a_line<T>(&self, read: impl FnOnce() -> T) -> T {
        let before = self.reads_its_lines.replace(true);
        let made = read();
        self.reads_its_lines.set(before);
        made
    }

    /// Note what the line just read, in the conditionals `open`, stops the build by where it is
    /// the first to stop it. The lines below it are read all the same: where a line stops a
    /// build is one thing, and what a build it does not stop is made of is another.
    fn note_a_stop(&mut self, open: &[CondFrame]) {
        if self.stopped.borrow().is_some() && self.stopped_by.is_empty() {
            self.stopped_by = open.iter().flat_map(|frame| frame.flags.iter().cloned()).collect();
            self.stopped_by.append(&mut self.asked_by_the_line.borrow_mut());
        }
    }

    /// What a line of the configuration stops the build with (`$(error …)`), as this
    /// resolution reads it, where one does: the text as a plan states it, which refers to
    /// the parameters it names.
    pub(super) fn stops(&self) -> Option<String> {
        let text = self.stopped.borrow().clone()?;
        let stated = pieces(&text).into_iter().map(|piece| match piece {
            Piece::Text(text) => text.to_string(),
            Piece::Held(held) if held.kind == HeldKind::Param => self.carried_as_read(&held, Quoting::Quoted),
            Piece::Held(held) => shown(&hold(held.kind, &held.key, &held.command)),
        });
        Some(stated.collect())
    }

    /// The other cases of the parameters that a line which stops the build was read under
    /// (`ifndef X`), each with those of `cases`, which this resolution is made under: a run of
    /// one of them may go on past the line. The first to try stands last.
    pub(super) fn ways_past_the_stop(
        &self,
        cases: &[(String, crate::plan::Case)],
    ) -> Vec<Vec<(String, crate::plan::Case)>> {
        let tested = self.tested_parameters();
        let names_a_target = self.names_a_target.borrow();
        let mut names: Vec<&String> = Vec::new();
        for name in self.stopped_by.iter().filter(|name| tested.contains_key(*name) || names_a_target.contains(*name)) {
            names.retain(|before| *before != name);
            names.push(name);
        }
        let mut ways = Vec::new();
        for name in names {
            let others = || cases.iter().filter(|(other, _)| other != name).cloned();
            // One a target is named by is held to its default here, and a run that names it
            // names the target by that.
            let Some(texts) = tested.get(name) else {
                if !self.is_assumed_named(name) {
                    ways.push(others().chain([(name.clone(), crate::plan::Case::Other)]).collect());
                }
                continue;
            };
            let here = self.assumed_case(name).unwrap_or_else(|| match self.computed(name) {
                true => crate::plan::Case::Unnamed,
                false => self.case_of(name, texts),
            });
            for case in texts.cases().into_iter().chain([crate::plan::Case::Other]).filter(|case| *case != here) {
                ways.push(others().chain([(name.clone(), case)]).collect());
            }
        }
        ways
    }

    /// The variables that a line which stops the build was read under, but for the switches.
    pub(super) fn stopped_by(&self) -> impl Iterator<Item = &String> {
        self.stopped_by.iter().filter(|name| !self.switch_vars.contains(name.as_str()))
    }

    /// The case this resolution is told to take the parameter `name` to be of.
    pub(super) fn assumed_case(&self, name: &str) -> Option<crate::plan::Case> {
        self.assumed.get(name).cloned()
    }

    /// Read the lines of `text`, which stand inside the conditional `within` where there is
    /// one. `false` where they open a conditional they do not close, or close that one.
    fn ingest_within(&mut self, text: &str, within: Option<CondFrame>) -> Result<bool> {
        let logical = join_continuations(text);
        self.note_what_conditionals_hold(&logical, within.as_ref());
        // Makefile conditional directives (`ifeq`/`ifneq`/`ifdef`/`ifndef` …
        // `else` … `endif`) evaluated against the variable table as it stands at
        // that point in the file. ODK relies on this:
        // e.g. the `ifeq ($(MIR),true)` mirror rules are gated by the in-file
        // default `MIR = true` (set earlier in the same Makefile), and the
        // `ifeq ($(ODK_DEBUG),yes)` block is inactive because `ODK_DEBUG` is
        // unset. Flattening both branches would wrongly ingest inactive rules
        // (and, "last wins", let them clobber the active ones).
        let mut cond: Vec<CondFrame> = within.into_iter().collect();
        let outer = cond.len();
        let mut i = 0;
        let depth = self.reading_at.len();
        while i < logical.len() {
            self.note_a_stop(&cond);
            self.asked_by_the_line.borrow_mut().clear();
            self.reading_at.truncate(depth);
            self.reading_at.push(i);
            if self.leaves_a_rule_open(&logical, &mut i, &mut cond)? {
                continue;
            }
            let raw = &logical[i];
            i += 1;
            let line = strip_comment(raw);
            let trimmed = line.trim();
            let about = variable_line(&line);
            self.note_what_a_switch_assigns(about.as_ref(), &cond);
            self.note_a_default(about.as_ref(), &cond);
            // A `define VAR … endef` multi-line variable. The block body is
            // a *variable value*, not rules — this is essential because ODK's
            // `define data`/help block contains lines like `* test: …`,
            // `* reason_test: …` that would otherwise be parsed as (empty-recipe)
            // rules and, being later in the file, clobber the real
            // `test`/`reason_test`/`odkversion`/`validate_idranges`/… rules
            // ("last wins").
            if let Some((modifiers, Says::Defined(header))) = &about {
                // An assignment operator may follow the name, and assigns the body as it
                // assigns a value on one line; with none, the variable is recursive.
                let (name, op) = variable_definition(header).map_or((*header, "="), |(name, op, _)| (name, op));
                let body = self.body_of_a_define(&logical, &mut i, trimmed, true);
                if let Some(name) = self.name_on_a_line(name, trimmed) {
                    self.assign_as_marked(name.trim(), op, &body.join("\n"), modifiers);
                }
                continue;
            }
            if let Some((optional, names)) = included::included(trimmed) {
                self.include(trimmed, optional, names, &cond)?;
                continue;
            }
            match about {
                Some((modifiers, Says::Assigned { name, op, value })) => {
                    if let Some(name) = self.name_on_a_line(name, trimmed) {
                        self.assign_as_marked(&name, op, value, &modifiers);
                    }
                    continue;
                }
                Some((modifiers, Says::Undefined(name))) => {
                    if let Some(name) = self.name_on_a_line(name, trimmed) {
                        self.undefine(name.trim(), modifiers.contains(&"override"));
                    }
                    continue;
                }
                Some((_, Says::Defined(_))) | None => {}
            }
            // `export NAME…` and `unexport NAME…` say it of variables assigned
            // elsewhere, and of every variable where they name none.
            let mut words = trimmed.split_whitespace();
            if let Some(directive @ ("export" | "unexport")) = words.next() {
                let export = directive == "export";
                let named = words.collect::<Vec<_>>().join(" ");
                if named.is_empty() {
                    self.exports_all = export;
                }
                let names = self.expand_for(&named, &|| super::gate::Structural::plan_value(trimmed));
                // Where nothing gives one a value, it has the run's, or none, from here on.
                let unset = names.split_whitespace().filter(|name| export && !self.vars.contains_key(*name));
                let unset: Vec<String> = unset.map(str::to_string).collect();
                self.own_defaults.declared.extend(unset);
                self.exports.extend(names.split_whitespace().map(|name| (name.to_string(), export)));
                self.undefined.retain(|undefined| !names.split_whitespace().any(|name| name == undefined));
                self.own_defaults.given_alone.retain(|given| !names.split_whitespace().any(|name| name == given));
                if !export {
                    self.withheld.extend(names.split_whitespace().map(str::to_string));
                }
                continue;
            }
            // `vpath PATTERN FOLDERS` has files looked for in other folders.
            let mut words = trimmed.split_whitespace();
            if words.next() == Some("vpath") && !words.next().is_some_and(|word| word.starts_with(':')) {
                self.refuse_a_search(trimmed, self.expand(trimmed).split_whitespace().skip(2));
                continue;
            }
            // A tab opens a recipe line, and there is no rule for this one: each line
            // above that is not a rule's has ended the rule before it.
            if raw.starts_with('\t') {
                self.refuse(format!("a line that starts with a tab, as a recipe's does, below no rule (`{trimmed}`)"));
                continue;
            }
            // A line that names no rule by itself may be one once its variables are read.
            let read = match names_a_rule(&line, raw) {
                true => None,
                false => match self.rule_a_line_comes_to(raw, trimmed) {
                    Some(rule) => Some(rule),
                    None => continue,
                },
            };
            let line = read.as_deref().map_or(line, strip_comment);
            let raw = read.as_deref().unwrap_or(raw);
            // The recipe line a rule's own line holds is the recipe's first, and a
            // `#` in it is the shell's to read.
            let own_recipe = own_line_recipe(raw);
            let line = own_recipe.map_or(line, |at| strip_comment(&raw[..at]));
            if let Some(colon) = rule_colon(&line) {
                // `a b &: c` groups its targets: the `&` belongs to the
                // separator and names nothing.
                let (targets_s, grouped) = match line[..colon].strip_suffix('&') {
                    Some(targets) => (targets.trim().to_string(), true),
                    None => (line[..colon].trim().to_string(), false),
                };
                let (after_colon, double_colon) = match line[colon + 1..].strip_prefix(':') {
                    Some(after) => (after, true),
                    None => (&line[colon + 1..], false),
                };
                let rest = after_colon.trim().to_string();
                // Where the value holds a `;`, a `#` after it is part of the value.
                let whole = unquoted_semicolon(raw).and(rule_colon(raw)).map_or(after_colon, |at| after_the_colon(raw, at));
                if self.give_targets_a_variable(&targets_s, whole) {
                    continue;
                }
                // Collect the following recipe lines (tab-prefixed) — THROUGH any
                // make conditional that guards them. ODK puts the whole body of
                // `sparql_test` and `custom_reports` inside an
                // `ifneq ($(SPARQL_VALIDATION_QUERIES),)` that opens on the line
                // directly beneath the target, so a collector that stopped at the
                // first non-tab line would record `steps: []` and drop the
                // recipe's command line on the floor — a plan that silently says
                // the check does nothing.
                //
                // Conditionals met here are the FILE's, not the recipe's: they
                // are evaluated as the file is parsed, and a recipe simply
                // continues across them. So they are applied to the enclosing
                // stack, and a tab line joins the recipe only while every frame
                // is active. Of the other lines, one in a half that is not taken
                // says nothing and one in a half that is ends the recipe.
                //
                // The stack has to be the enclosing one, never a fresh one local
                // to the recipe. The ODK's `custom_reports` body is guarded by
                // `ifneq ($(SPARQL_EXPORTS_ARGS),)`, and once that closes a local
                // stack would go on to swallow the NEXT block's opening `ifeq` as
                // if it were the recipe's own: the enclosing stack would never
                // open that block, its `else` would be ignored as unmatched, and
                // BOTH branches would be ingested. uPheno's
                // `tmp/all_pattern_terms.txt` would then carry the `PAT=false`
                // recipe over the union of both branches' prerequisites — an
                // unbuildable target whose import seed loses every pattern term.
                // The guards are the frames in force at the RULE LINE itself,
                // captured before the collector below walks on: a recipe that
                // ends at its block's `endif` has that frame popped from `cond`
                // during collection, and reading the stack afterwards would
                // record the last rule of every guarded block as unguarded.
                let rule_guards: Vec<String> = {
                    let mut g: Vec<String> = Vec::new();
                    for f in cond.iter().flat_map(|c| c.flags.iter()) {
                        if !g.contains(f) {
                            g.push(f.clone());
                        }
                    }
                    g
                };
                // The target list is expanded here, as it rarely depends on
                // automatic variables, and before the recipe is collected: a
                // conditional among its lines may read the goal this rule names.
                let installs_one =
                    !targets_s.is_empty() && targets_s.split_whitespace().all(|target| self.installs_a_plugin(target));
                let targets: Vec<String> = match installs_one {
                    true => Vec::new(),
                    false => self
                        .saying(&line, || self.expand_targets_for(&targets_s))
                        .split_whitespace()
                        .map(name_written)
                        .collect(),
                };
                self.take_the_goal_from(&targets);
                let mut recipe: Vec<String> =
                    own_recipe.map(|at| before_comment(raw[at + 1..].trim_start()).to_string()).into_iter().collect();
                while i < logical.len() {
                    let l = &logical[i];
                    if let Some(stripped) = l.strip_prefix('\t') {
                        if cond.iter().all(|c| c.active) {
                            recipe.push(before_comment(stripped).to_string());
                        }
                        i += 1;
                        continue;
                    }
                    if !self.leaves_a_rule_open(&logical, &mut i, &mut cond)? {
                        break;
                    }
                }
                // A rule that installs a plugin is read no further, so nothing it names
                // is read.
                if installs_one {
                    continue;
                }
                let mut recipe = self.as_a_plan_has_it(&targets_s, recipe);
                let rest = self.without_folders_of_plugins(&targets_s, &rest, &mut recipe);
                // `target: normal… | order-only…` — split on the separator
                // token. `|` is punctuation, never a filename.
                let left_to_a_run = match double_colon {
                    true => None,
                    false => self.list_left_to_a_run(&rest, &targets),
                };
                let mut needs = left_to_a_run.unwrap_or_else(|| {
                    let names_files = !targets.iter().any(|target| declares_about_targets(target));
                    let why = || super::gate::Structural::prerequisites(&targets.join(" "));
                    self.saying(&line, || self.expand_needs_for(&rest, names_files, &why))
                });
                // A variable among the prerequisites may bring the `;` and the
                // recipe line after it.
                let may_bring_one = own_recipe.is_none();
                if let Some(at) = may_bring_one.then(|| unquoted_semicolon(&needs)).flatten() {
                    recipe.insert(0, before_comment(needs[at + 1..].trim_start()).to_string());
                    needs.truncate(at);
                }
                let pattern = static_pattern(&needs).map(|(pattern, rest)| {
                    needs = rest;
                    pattern
                });
                // A colon would be that of a static pattern rule, whose target pattern has a
                // `%`: no build reads the line as anything else.
                let targets = match pattern {
                    Some(_) => targets,
                    None => self.of_one_kind(targets, &line),
                };
                if let Some(word) = Some(&needs).filter(|_| pattern.is_none()).and_then(|needs| word_with_a_colon(needs)) {
                    self.refuse(format!(
                        "`{word}` among what `{targets_s}` needs, in the line `{}`: what stands before a colon there is \
                         the target pattern of a static pattern rule, which has a `%`. A colon that is part of a name \
                         has a backslash before it",
                        line.trim()
                    ));
                }
                // A name with a `%` or a reference in it is no file's yet.
                let of_the_files = |name: String| match is_pattern(&name) || name.contains('$') {
                    true => name,
                    false => self.files_named(&name, &targets.join(" ")),
                };
                let all: Vec<String> = prerequisite_words(&needs)
                    .into_iter()
                    .map(|word| self.path_stated(&name_written(word)))
                    .map(of_the_files)
                    .collect();
                let bar = all.iter().position(|t| t == "|");
                let (prereqs, order_only) = match bar {
                    Some(i) => (all[..i].to_vec(), all[i + 1..].to_vec()),
                    None => (all, Vec::new()),
                };
                let rule = Rule {
                    targets: targets.clone(),
                    prereqs,
                    order_only,
                    recipe: sent_to_the_plan_file(recipe, &targets_s),
                    guards: rule_guards,
                    grouped,
                    double_colon,
                    ..Rule::default()
                };
                match pattern {
                    Some(pattern) => {
                        let mut does_not_fit = |target: &str| {
                            self.noted.push(format!("make: target `{target}` does not fit the target pattern `{pattern}`"));
                        };
                        let rules = rule.for_each_target(&pattern, self.expands_again, &mut does_not_fit);
                        rules.into_iter().for_each(|rule| self.add_rule(rule));
                    }
                    None => self.add_rule(rule),
                }
            }
        }
        self.reading_at.truncate(depth);
        self.note_a_stop(&cond);
        Ok(cond.len() == outer)
    }

    /// The rule the line `raw` comes to, which holds no colon of its own and is about no
    /// variable: `$(RULE)` where `RULE` is `out.txt: in.txt`, as text that reads as that rule.
    /// `line` is the line without its comment and the blanks around it.
    ///
    /// `None` where it comes to nothing, as one that only prints does (`$(info …)`) and one
    /// that is a command alone (`$(shell mkdir -p tmp)`), which a build runs as it starts. And
    /// where it comes to any other text, which refuses the plan: such a line says nothing of a
    /// build.
    fn rule_a_line_comes_to(&self, raw: &str, line: &str) -> Option<String> {
        // Its expansion is where an `$(eval …)` is refused.
        if self.holds_an_eval(line) {
            self.expand(line);
            return None;
        }
        // What stands behind a `;` is a line of the recipe, which is read when that is.
        let (head, recipe) = match unquoted_semicolon(raw) {
            Some(at) => (raw[..at].trim(), Some(&raw[at..])),
            None => (line, None),
        };
        let why = || super::gate::Structural::line_of_a_rule(line);
        let refused = self.uncarried.borrow().clone();
        let stopped = self.stopped.borrow().is_some();
        self.messages.replace(Some(Vec::new()));
        let read = self.read_as(true, || self.expand_inner(head, &Autos::default(), 0));
        let messages = self.messages.take().unwrap_or_default();
        if !messages.is_empty() {
            self.say(messages, line, &refused);
        }
        if !stopped && self.stopped.borrow().is_some() {
            return None;
        }
        let is_whole = !leaves_a_reference_open(head);
        let said = match may_say_something(&read) {
            _ if !is_whole => head.to_string(),
            true => self.under_the_release(self.settle(&read, &why)),
            false => String::new(),
        };
        let said = said.trim();
        if said.is_empty() && recipe.is_none() {
            self.run_for_what_it_does(&read);
            return None;
        }
        let (names, its_own) = match unquoted_semicolon(said) {
            Some(at) => (&said[..at], Some(&said[at..])),
            None => (said, None),
        };
        // A `$` is part of a name, and not of the value a rule's line gives a variable.
        let can_be_written = |colon: usize| match names.contains('$') {
            true => parse_target_variable(after_the_colon(names, colon)).is_none(),
            false => true,
        };
        if !is_whole || names.contains(['#', '\n']) || !rule_colon(names).is_some_and(can_be_written) {
            let opens_with_blanks = match raw.starts_with(' ') {
                true => ": a line of a recipe starts with a tab, and this one with a blank",
                false => "",
            };
            self.refuse(format!("a line that is no rule, no variable and no directive (`{line}`){opens_with_blanks}"));
            return None;
        }
        // The names stand as they are read, and a recipe is read when it runs.
        Some([&names.replace('$', "$$"), its_own.unwrap_or_default(), recipe.unwrap_or_default()].concat())
    }

    /// `targets`, those of the rule `line`, as one kind of rule has them: names with the `%` of
    /// a pattern, or names without. A line whose first name has one and another has none is no
    /// rule. Where the first has none, a name with one is that of a file, `%` and all, and so is
    /// a name whose `%` has a backslash before it ([`PERCENT`]).
    fn of_one_kind(&mut self, targets: Vec<String>, line: &str) -> Vec<String> {
        let targets: Vec<String> = targets.iter().map(|target| with_its_percents_read(target)).collect();
        let patterns = targets.iter().filter(|target| is_pattern(target)).count();
        if patterns == 0 || patterns == targets.len() {
            return targets;
        }
        if is_pattern(&targets[0]) {
            self.refuse(format!(
                "the line `{}`, whose targets are a pattern and a name that is none: a rule is for the one or for the other",
                line.trim()
            ));
            return targets;
        }
        let as_text = |target: String| if is_pattern(&target) { target.replace('%', &PERCENT.to_string()) } else { target };
        let targets: Vec<String> = targets.into_iter().map(as_text).collect();
        let of_a_file = targets.iter().find(|target| target.contains(PERCENT)).map(|target| with_percents(target));
        self.noted.push(format!(
            "make: warning: `{}` names a target without a `%` first, so `{}` is a file of that name there and no pattern",
            line.trim(),
            of_a_file.unwrap_or_default()
        ));
        targets
    }

    /// Have what names a target with a `%` in its name name it as its rule does
    /// ([`PERCENT`]): what another rule needs, and what is declared phony. Asked once every
    /// line is read. What a pattern rule needs, and what says of a pattern which files to
    /// keep, has the `%` of the pattern.
    pub(super) fn name_targets_with_a_percent(&mut self) {
        let named: std::collections::BTreeMap<String, String> =
            self.rules.keys().filter(|target| target.contains(PERCENT)).map(|target| (with_percents(target), target.clone())).collect();
        if named.is_empty() {
            return;
        }
        let as_its_rule_does = |needs: &mut Vec<String>| {
            needs.iter_mut().filter_map(|need| named.get(need.as_str()).map(|target| (target, need))).for_each(|(target, need)| *need = target.clone());
        };
        for (_, rule) in self.rules.iter_mut().filter(|(target, _)| !is_pattern(target) && !declares_about_targets(target)) {
            for rule in std::iter::once(&mut rule.prereqs).chain(std::iter::once(&mut rule.order_only)) {
                as_its_rule_does(rule);
            }
            rule.several.iter_mut().for_each(|one| {
                as_its_rule_does(&mut one.prereqs);
                as_its_rule_does(&mut one.order_only);
            });
        }
        let phony: Vec<(String, Vec<String>)> =
            self.phony.iter().filter_map(|name| Some((named.get(name)?.clone(), self.phony_under(name).to_vec()))).collect();
        phony.iter().for_each(|(name, guards)| self.call_phony(name, guards));
    }

    /// Take the default goal from a rule for `targets`, where nothing names one yet: the
    /// first of them. A dot-target is skipped only when it ALSO contains no slash, so
    /// `.PHONY` is skipped but `../patterns/foo.owl` is not.
    fn take_the_goal_from(&mut self, targets: &[String]) {
        let named = self.vars.get(crate::plan::DEFAULT_GOAL).is_some_and(|goal| !goal.value.is_empty());
        if named || targets.first().is_some_and(|t| is_pattern(t)) {
            return;
        }
        if let Some(t) = targets.iter().find(|t| !t.starts_with('.') || t.contains('/')) {
            let goal = self.ruled_name(t).unwrap_or_else(|| t.clone());
            self.vars.insert(crate::plan::DEFAULT_GOAL.to_string(), Variable::simple(goal));
        }
    }

    /// The repo's default goal: the target a bare build makes, which the
    /// configuration names itself (`.DEFAULT_GOAL := all`) or which is the first
    /// explicit, non-pattern target it has a rule for. EFO's is
    /// `all: all_imports all_gwas all_components release qc` — a release AND its
    /// QC — so a bare build that stopped at the release artefacts would quietly
    /// stop running the checks.
    ///
    /// The name is empty where the configuration leaves it no one target: a bare build
    /// then has nothing to make. `None` where neither the configuration nor a rule of it
    /// says anything of one.
    pub(super) fn default_goal(&self) -> Option<String> {
        let goal = self.vars.get(crate::plan::DEFAULT_GOAL)?;
        if goal.value.is_empty() && !self.assigns_the_goal {
            return None;
        }
        let why = super::gate::Structural::default_goal;
        let names = match goal.simple {
            true => self.settle(&goal.value, &why),
            false => self.expand_for(&goal.value, &why),
        };
        let mut names = names.split_whitespace().map(crate::plan::plain_name);
        let goal = names.next().filter(|_| names.next().is_none());
        Some(goal.unwrap_or_default().to_string())
    }

    /// Put `rule`, of a pattern, in the place of the first there is for its target.
    pub(super) fn replace_pattern_rule(&mut self, rule: Rule) {
        let of_its_pattern = |there: &Rule| rule.targets.iter().any(|t| there.targets.contains(t));
        let Some(at) = self.pattern_rules.iter().position(of_its_pattern) else { return self.add_rule(rule) };
        self.pattern_rules.remove(at);
        self.add_rule(rule);
        if let Some(rule) = self.pattern_rules.pop() {
            self.pattern_rules.insert(at, rule);
        }
    }

    /// Whether a switch decides that `target`, which `rule` makes, is phony, and has no part in
    /// whether there is that rule: `.PHONY: report.txt` inside `ifeq ($(FRESH),true)` and the
    /// rule for `report.txt` outside it, or none anywhere.
    pub(super) fn is_phony_by_a_switch(&self, target: &str, rule: Option<&Rule>) -> bool {
        let of_the_rule = |flag: &String| rule.is_some_and(|rule| rule.guards.contains(flag));
        self.phony_under.get(target).is_some_and(|under| !under.iter().any(of_the_rule))
    }

    /// Hold `name` for phony, by a line that stands under the switches `guards`.
    pub(super) fn call_phony(&mut self, name: &str, guards: &[String]) {
        let is_new = self.phony.insert(name.to_string());
        match (guards.is_empty(), is_new, self.phony_under.get_mut(name)) {
            (true, _, _) => drop(self.phony_under.remove(name)),
            (false, true, _) => drop(self.phony_under.insert(name.to_string(), guards.to_vec())),
            (false, false, Some(under)) => under.extend(guards.iter().cloned()),
            (false, false, None) => {}
        }
    }

    /// The switches the lines that call `target` phony stand under, where each stands under one.
    pub(super) fn phony_under(&self, target: &str) -> &[String] {
        self.phony_under.get(target).map_or(&[], Vec::as_slice)
    }

    /// Add one rule to the model: a `.PHONY` declaration extends the phony set, a
    /// pattern rule joins the pattern rules, and an explicit rule is merged into
    /// what the model already holds for each of its targets. The first explicit
    /// target becomes the default goal.
    ///
    /// The one way a rule enters a model, whether it was read from a file or
    /// built as data, so both mean the same thing.
    pub fn add_rule(&mut self, rule: Rule) {
        let rule = self.named_as_ruled(rule);
        // `.PHONY: a b c` declares targets that name no file, so they are
        // always out of date. Recorded so the plan can carry the set and
        // execution can apply the staleness rule to the rest instead of
        // rebuilding the whole release path on every QC run.
        if rule.targets.iter().any(|t| t == ".PHONY") {
            rule.prereqs.iter().for_each(|name| self.call_phony(name, &rule.guards));
        }
        self.expands_again |= rule.targets.iter().any(|t| t == ".SECONDEXPANSION");
        self.keeps_every_file += i64::from(rule.prereqs.is_empty() && rule.targets.iter().any(|t| t == ".SECONDARY"));
        if rule.targets.iter().any(|t| t == ".SUFFIXES") {
            self.suffixes.take(&rule.prereqs);
        }
        self.read_dollars_in(rule.prereqs.iter().chain(&rule.order_only));
        // Under `.POSIX` a line stops at the first of its commands that fails, unless
        // the configuration says itself what its shell is given.
        if rule.targets.iter().any(|t| t == ".POSIX") {
            let flags = self.vars.entry(shell::FLAGS_NAME.to_string()).or_insert_with(|| Variable::recursive("-c"));
            if flags.value == "-c" {
                *flags = Variable::recursive("-ec");
            }
        }
        if rule.targets.iter().any(|t| is_pattern(t)) {
            // A pattern rule defined again, with the same prerequisites, takes
            // the place of the one before it. One with others is a second rule
            // for the same names, and so is each a plan file states: the file says
            // of each under which values of the switches there is a rule.
            let stands = |r: &Rule| {
                (r.stated.is_some() && rule.stated.is_some())
                    || (&r.targets, &r.prereqs, &r.order_only) != (&rule.targets, &rule.prereqs, &rule.order_only)
            };
            let (stand, before) = std::mem::take(&mut self.pattern_rules).into_iter().partition(stands);
            self.pattern_rules = stand;
            if !before.is_empty() {
                self.defined_again.extend(rule.targets.iter().cloned());
                self.replaced.extend(before);
            }
            self.pattern_rules.push(rule);
        } else {
            self.take_the_goal_from(&rule.targets);
            if rule.grouped {
                if let Some((lead, others)) = rule.targets.split_first() {
                    for t in others {
                        self.made_by.insert(t.clone(), lead.clone());
                    }
                }
            }
            for t in &rule.targets.clone() {
                // MERGE, do not replace. Prerequisites accumulate across
                // every explicit rule for a target, and a single recipe
                // is kept ("last one wins", with a warning). Every ODK
                // Makefile ends with `include <ont>.Makefile`, and those
                // override files extend `test:` with repo checks — OBA's
                // adds one line, `test: check_children_oba`. Replacing
                // would let that line DELETE the whole seven-member ODK
                // QC pipeline from the plan, leaving `om test` to run two
                // repo greps and report success.
                match self.rules.entry(t.clone()) {
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(rule.clone());
                    }
                    std::collections::hash_map::Entry::Occupied(mut e) => {
                        let old = e.get_mut();
                        if old.double_colon != rule.double_colon && !declares_about_targets(t) {
                            self.uncarried.borrow_mut().insert(format!(
                                "`{t}` has a rule with one colon and another with two, which is no build make reads"
                            ));
                        }
                        if old.double_colon && rule.double_colon {
                            old.and_then(&rule);
                            continue;
                        }
                        // Which END the later rule's prerequisites join
                        // depends on whether it also carries a RECIPE.
                        // For `t: a a2` followed by `t: b b2`:
                        //   later rule has a recipe  → `$^ = b b2 a a2`
                        //   later rule has none      → `$^ = a a2 b b2`
                        // An overriding recipe relinks the target and its
                        // own prerequisites lead; a bare prerequisite line
                        // just accumulates in the order the file is read.
                        //
                        // Both halves matter here. Prepending is what makes
                        // `$<` for HPO's `hp.owl` the edit file rather
                        // than the earlier rule's
                        // `hp-simple-non-classified.owl`, so the release
                        // is built from the whole edit file and not from a
                        // reduced subset. And appending is what keeps
                        // `test:` in ODK order, so the profile check
                        // builds `hp.owl` BEFORE `test_obo` writes
                        // `hp.obo`; reversed, `hp.obo` is older than
                        // `hp.owl`, the release rule re-makes it, and the
                        // shipped file is the release conversion instead
                        // of the `test_obo` product the ODK actually
                        // publishes.
                        let overrides = !rule.recipe.is_empty();
                        if overrides && !old.recipe.is_empty() && !declares_about_targets(t) {
                            self.replaced.push(Rule { targets: vec![t.clone()], ..old.clone() });
                        }
                        // A name both give is a prerequisite twice, which
                        // `$+` says and nothing else does ([`Needed`]).
                        let before = old.clone();
                        match overrides {
                            true => old.need_both(&rule, &before),
                            false => old.need_both(&before, &rule),
                        }
                        // The guards follow the RECIPE. When a later rule
                        // overrides the recipe from inside a guarded
                        // block, the recipe the plan will run exists only
                        // under that flag — UBERON's base rule for
                        // `../mappings/biomappings.sssom.tsv` is an
                        // unguarded `test -f $@`, and its override file
                        // replaces it with a fetch pipeline inside
                        // `ifeq ($(strip $(MIR)),true)`. A prerequisite-
                        // only line changes no recipe and so no guard.
                        if overrides {
                            old.guards = rule.guards.clone();
                        }
                        if !rule.recipe.is_empty() {
                            // One of `.PRECIOUS` or its kind is no use to any
                            // build, and is said of all the same.
                            if !old.recipe.is_empty() {
                                self.noted.push(gives_another_recipe(t));
                            }
                            old.recipe = rule.recipe.clone();
                        }
                        // What the `%` of a static pattern rule stands for is said of
                        // the target, whichever of its rules has the recipe.
                        if rule.stem.is_some() {
                            old.stem = rule.stem.clone();
                        }
                        // The targets of a grouped rule stand in the order it lists
                        // them, which is the order they are made in.
                        let named = std::mem::take(&mut old.targets);
                        let (first, then) = match rule.grouped {
                            true => (rule.targets.clone(), named),
                            false => (named, rule.targets.clone()),
                        };
                        old.targets = first;
                        for tg in then {
                            if !old.targets.contains(&tg) {
                                old.targets.push(tg);
                            }
                        }
                        old.grouped |= rule.grouped;
                    }
                }
            }
        }
    }

    /// Read the conditional directive `dir`, which `line` is: what it consults, and which
    /// rules it leaves.
    fn take_conditional(&mut self, mut dir: Directive, line: &str, stack: &mut Vec<CondFrame>) {
        self.refuse_out_of_place(&dir, line, stack);
        let continues = matches!(dir, Directive::ElseIf(_));
        let mut asked = None;
        if let Directive::If(k) | Directive::ElseIf(k) = &mut dir {
            self.read_by_a_conditional.replace(Some(Default::default()));
            let (own, around) = match stack.split_last() {
                Some((own, around)) if continues => (Some(own), around),
                _ => (None, &stack[..]),
            };
            let is_asked = around.iter().all(|frame| frame.active) && !own.is_some_and(|own| own.taken);
            if is_asked {
                self.name_what_is_tested(k, line);
                asked = Some(k.clone());
            }
            *self.comparing.borrow_mut() = Self::operands_alone(k);
            match is_asked {
                true => self.comes_to_test.extend(Self::cond_var_names(k)),
                false => self.tested_in_another_half(k),
            }
            let compares = self.tests_a_boolean(k);
            for name in Self::cond_var_names(k) {
                let is_another_switch = |flag: &String| *flag != name && self.switch_vars.contains(flag);
                let inside = around.iter().flat_map(|frame| &frame.flags).any(is_another_switch);
                let alone = || Self::operands_alone(k).iter().any(|(operand, _)| *operand == name);
                let below_its_default = self.defaulted_in.get(&name).is_none_or(|half| stands_in(around, *half));
                match inside && compares && below_its_default && alone() {
                    true => self.compared_inside_a_switch.insert(name),
                    false => self.consulted_otherwise.insert(name),
                };
            }
            self.consulted(k);
        }
        let ends = matches!(dir, Directive::Endif);
        self.apply_conditional(dir, stack);
        if let Some(asked) = asked {
            self.note_its_answer(asked, stack.last().is_some_and(|frame| frame.active));
        }
        self.read_by_a_conditional.take();
        if let Some(frame) = stack.last_mut().filter(|_| !ends) {
            self.halves += 1;
            frame.half = self.halves;
        }
        self.comparing.borrow_mut().clear();
    }

    /// Refuse the directive `dir`, which `line` is, where `stack` holds no conditional it is
    /// part of: an `endif` or an `else` below no `if`, or an `else` below the last half of one.
    fn refuse_out_of_place(&self, dir: &Directive, line: &str, stack: &mut [CondFrame]) {
        let what = match (dir, stack.last_mut()) {
            (Directive::If(_), _) | (Directive::Endif, Some(_)) => return,
            (Directive::Else, Some(own)) if !own.at_its_last_half => {
                own.at_its_last_half = true;
                return;
            }
            (Directive::ElseIf(_), Some(own)) if !own.at_its_last_half => return,
            (Directive::Endif, None) => "an `endif` below no conditional",
            _ => "an `else` below no conditional, or below another `else` of one",
        };
        self.refuse(format!("{what} (`{line}`)"));
    }

    /// Give `k`, where it is an `ifdef` or an `ifndef`, the name of the variable it asks
    /// about, which may be made of other variables (`ifdef $(NAME)_FILES`). Where `line`,
    /// which opens the conditional, compares no two texts and has to, the plan is refused.
    fn name_what_is_tested(&self, k: &mut CondKind, line: &str) {
        let (CondKind::Def(asked) | CondKind::Ndef(asked)) = k else { return };
        if asked.is_empty() && line.split_whitespace().any(|word| matches!(word, "ifeq" | "ifneq")) {
            self.refuse(format!("a conditional that does not name the two texts it compares (`{line}`)"));
        }
        let why = || super::gate::Structural::conditional(asked);
        let name = self.under_the_release(self.expand_for(asked, &why));
        if name.split_whitespace().count() > 1 {
            self.refuse(format!("a conditional that asks whether `{asked}` is defined, which is no one variable's name"));
        }
        *asked = name.trim().to_string();
    }

    /// Read the line of `logical` at `i` where it is one a rule's recipe goes on below: a
    /// blank line or a comment, the directive of a conditional, which opens or closes a
    /// frame of `cond`, and any line in a half of a conditional this resolution does not
    /// take, for what the line says of the build in the other half. `i` is then at the
    /// line after it. Returns whether it was such a line.
    fn leaves_a_rule_open(&mut self, logical: &[String], i: &mut usize, cond: &mut Vec<CondFrame>) -> Result<bool> {
        let line = strip_comment(&logical[*i]);
        let trimmed = line.trim();
        // A line about a variable is that whatever the variable is called (`else = 1`),
        // and a directive is one in either half, so that the frames stay balanced.
        let about = variable_line(&line);
        let directive = about.is_none().then(|| parse_conditional(trimmed)).flatten();
        let taken = cond.iter().all(|frame| frame.active);
        if taken && directive.is_none() && !trimmed.is_empty() {
            return Ok(false);
        }
        *i += 1;
        if let Some(directive) = directive {
            self.take_conditional(directive, trimmed, cond);
            return Ok(true);
        }
        self.note_what_a_switch_assigns(about.as_ref(), cond);
        self.note_a_default(about.as_ref(), cond);
        if let Some((modifiers, says)) = &about {
            self.assigned_where_not_taken(modifiers, says);
            if matches!(says, Says::Defined(_)) {
                self.body_of_a_define(logical, i, trimmed, false);
            }
        } else if let Some((optional, names)) = included::included(trimmed) {
            self.include(trimmed, optional, names, cond)?;
        }
        Ok(true)
    }

    /// Note the default `about`, what a line says of a variable, gives it where the line
    /// stands inside the conditionals `cond`. One below another that holds there gives
    /// nothing; one below a conditional on the variable, one made of other variables, and a
    /// second one leave it no switch ([`MakeModel::may_be_switches_of_the_run`]).
    fn note_a_default(&mut self, about: Option<&(Vec<&str>, Says)>, cond: &[CondFrame]) {
        let Some((_, says @ Says::Assigned { op: "?=", value, .. })) = about else { return };
        let name = says.name_as_read();
        if self.defaulted_in.get(&name).is_some_and(|half| stands_in(cond, *half)) {
            return;
        }
        if value.contains('$') || self.defaulted_in.contains_key(&name) || self.compared_inside_a_switch.contains(&name) {
            self.consulted_otherwise.insert(name.clone());
        }
        self.defaulted_in.insert(name, half_of(cond));
    }

    /// Note the variable `about`, what a line says of one, is of, where the line stands
    /// inside a conditional of `cond` on a switch ([`MakeModel::switched`]).
    fn note_what_a_switch_assigns(&mut self, about: Option<&(Vec<&str>, Says)>, cond: &[CondFrame]) {
        if let Some((_, says)) = about {
            if cond.iter().flat_map(|frame| &frame.flags).any(|flag| self.switch_vars.contains(flag)) {
                self.switched.insert(says.name_as_read());
            }
        }
    }

    /// The lines of the `define` that `line` opens, which start at `i` of `logical`, in a
    /// half of a conditional that is `taken` or is not. `i` is then below its `endef`.
    fn body_of_a_define<'a>(&self, logical: &'a [String], i: &mut usize, line: &str, taken: bool) -> &'a [String] {
        let from = *i;
        let closed = closing_endef(&logical[from..], taken).map(|at| from + at);
        *i = closed.map_or(logical.len(), |at| at + 1);
        if closed.is_none() {
            self.refuse(format!("a `define` that no `endef` closes (`{line}`)"));
        }
        &logical[from..closed.unwrap_or(logical.len())]
    }

    /// Note the variable a line assigns that stands in a half of a conditional this
    /// resolution does not take ([`MakeModel::assigned_in_another_half`]). `modifiers`
    /// are the words the line opens with, and `says` is the rest of it.
    fn assigned_where_not_taken(&mut self, modifiers: &[&str], says: &Says) {
        let op = match says {
            Says::Assigned { op, .. } => *op,
            Says::Defined(header) => variable_definition(header).map_or("=", |(_, op, _)| op),
            Says::Undefined(_) => return,
        };
        if op != "?=" && !modifiers.contains(&"override") {
            self.assigned_in_another_half.insert(says.name_as_read());
        }
    }

    /// Note what the conditional `k`, which stands in a half this resolution does not
    /// take, compares with a boolean word: a variable that half assigns above it and
    /// nothing here does ([`MakeModel::take_switches_of_another_half`]).
    fn tested_in_another_half(&mut self, k: &CondKind) {
        if !self.tests_a_boolean(k) {
            return;
        }
        for name in Self::cond_var_names(k) {
            if self.assigned_in_another_half.contains(&name) && !self.vars.contains_key(&name) {
                let words = self.words_compared_with(k, &name);
                self.switches_in_another_half.entry(name).or_default().extend(&words);
            }
        }
    }

    /// Take for switches the variables that one half of a conditional alone assigns and
    /// tests, where this resolution takes the other: with `DEEP = false` and
    /// `ifeq ($(DEEP),true)` inside `ifeq ($(FAST),true)`, a run gives `DEEP` either value
    /// beside `FAST=true`, and no other run asks for it. Nothing here gives such a switch
    /// a value. A variable a rule or an assignment reads as well is none: it
    /// is what the run gives it where nothing assigns it. This is for a resolution under
    /// the values the configuration gives its switches: one under another value of theirs
    /// has the switches that one has.
    pub(super) fn take_switches_of_another_half(&mut self) {
        for (name, words) in std::mem::take(&mut self.switches_in_another_half) {
            let is_another = self.vars.contains_key(&name)
                || self.read_by_lines.contains(&name)
                || self.comes_to_test.contains(&name)
                || self.exports.contains_key(&name);
            if is_another {
                continue;
            }
            self.switch_vars.insert(name.clone());
            self.compared_with.entry(name.clone()).or_default().extend(&words);
            self.cond_vars.entry(name).or_default();
        }
    }

    /// Read the value of the switch `name` as a conditional on it does, which takes
    /// none of its text: the blank it ends with is part of it.
    pub(super) fn value_compared(&self, name: &str) -> String {
        self.comparing.borrow_mut().push((name.to_string(), false));
        let value = self.expand(&format!("$({name})"));
        self.comparing.borrow_mut().clear();
        value
    }

    /// The variable that is the whole of an operand of the conditional `k`, and whether
    /// the blanks around its value are compared too: they are none of
    /// `$(strip $(MIR))`. Neither is where both are one: each is then told apart by
    /// whatever the other holds.
    fn operands_alone(k: &CondKind) -> Vec<(String, bool)> {
        let alone = |operand: &Operand| Some((operand.alone()?.to_string(), !operand.stripped));
        match k {
            CondKind::Eq(a, b) | CondKind::Ne(a, b) => match (alone(a), alone(b)) {
                (Some(_), Some(_)) => Vec::new(),
                (a, b) => a.or(b).into_iter().collect(),
            },
            CondKind::Def(name) | CondKind::Ndef(name) => vec![(name.trim().to_string(), true)],
        }
    }

    /// Record what the conditional `k` consults, as the configuration stands
    /// where the conditional is written: the value in force HERE is the one
    /// that selects the branch whose rules the plan records, and a later
    /// assignment may move it.
    ///
    /// A parameter is not recorded: the configuration gives it no value, or one a run
    /// replaces, and what a conditional makes of the run's is said by the parameter's
    /// cases. Nor is a variable no run gives another value ([`MakeModel::settled`]).
    fn consulted(&mut self, k: &CondKind) {
        let mut names = Self::cond_var_names(k);
        names.iter().for_each(|name| self.take_for_a_switch(name));
        if self.tells_a_parameter_by_the_release(k) {
            names.retain(|name| !Self::is_run_input(name));
        }
        let is_switch = self.tests_a_boolean(k);
        let by_the_release = match k {
            CondKind::Eq(a, b) | CondKind::Ne(a, b) => self.by_the_release(a, b),
            CondKind::Def(_) | CondKind::Ndef(_) => None,
        };
        if let Some(ByTheRelease::OnlyFor(input, _)) = &by_the_release {
            if !names.iter().any(|name| name == input) {
                names.push(input.to_string());
            }
        }
        let asks_for_text = matches!(k, CondKind::Def(_) | CondKind::Ndef(_));
        for name in names {
            if asks_for_text && self.is_defined_by_its_text(&name) {
                self.take_for_defined(&name);
                if Self::is_run_input(&name) {
                    continue;
                }
            }
            if self.defined_by_their_text.contains(&name) {
                if is_switch || self.switch_vars.contains(&name) || self.run_switches.contains_key(&name) {
                    self.refuse(format!("the switch `{name}`, which `ifdef` finds defined by a text that comes to nothing"));
                }
                continue;
            }
            let tested = format!("$({name})");
            let of_the_run = sole_parameter(&self.expand_inner(&tested, &Autos::default(), 0)).is_some();
            let left = of_the_run || (self.computed(&name) && self.left_to_the_run(&name));
            if left || self.settled.contains(&name) {
                continue;
            }
            let value = self.expand_for(&tested, &|| super::gate::Structural::conditional(&tested));
            // The version and the day are tested under those the configuration gives, but for
            // one that every value of either answers alike, or that one value tells from the
            // others.
            let value = match (Self::is_run_input(&name), &by_the_release) {
                (true, Some(ByTheRelease::Always(_))) => continue,
                (true, _) => self.value_of_input_as_it_is(&name),
                (false, Some(_)) => value,
                (false, None) => self.under_the_release(value),
            };
            // The release version and the day have a value in each run, and no other half.
            match is_switch && !Self::is_run_input(&name) {
                true => self.switch_vars.insert(name.clone()),
                false => self.tested_as_no_switch.insert(name.clone()),
            };
            let mut words = self.words_compared_with(k, &name);
            if let Some(ByTheRelease::OnlyFor(input, text)) = &by_the_release {
                if name == *input && words.is_empty() {
                    words.add(text.clone(), false);
                }
            }
            let is_text = |word: &String| pieces(word).iter().all(|p| matches!(p, Piece::Text(_))) && !refers_to_the_release(word);
            if Self::is_run_input(&name) && (words.is_empty() || !words.exact.iter().chain(&words.stripped).all(is_text)) {
                self.inputs_held.borrow_mut().insert(name.clone());
            }
            self.compared_with.entry(name.clone()).or_default().extend(&words);
            self.cond_vars.entry(name).or_insert(value);
        }
    }

    /// Whether the variable `name` holds any text, asked as the conditional
    /// `ifneq ($(name),)` asks it where the configuration stands now: what it
    /// consults is recorded as that conditional's is ([`MakeModel::consulted`]).
    pub(super) fn holds_text(&mut self, name: &str) -> bool {
        let test = CondKind::Ne(Operand::from(format!("$({name})").as_str()), Operand::from(""));
        *self.comparing.borrow_mut() = Self::operands_alone(&test);
        self.read_by_a_conditional.replace(Some(Default::default()));
        self.consulted(&test);
        let holds = self.eval_cond(&test);
        self.note_its_answer(test, holds);
        self.comparing.borrow_mut().clear();
        holds
    }

    /// Keep the `answer` of the conditional `asked` with the values it read.
    fn note_its_answer(&self, asked: CondKind, answer: bool) {
        let read = self.read_by_a_conditional.take().unwrap_or_default();
        self.asked_as_read.borrow_mut().push(AskedAsRead { asked, answer, read });
    }

    /// Whether `asked` has another answer where the variables have the values they have in the
    /// end than it had where it stood.
    fn is_answered_otherwise(&self, asked: &AskedAsRead) -> bool {
        let held = self.inputs_held.borrow().clone();
        let answer = self.leaving_no_trace(|| {
            *self.comparing.borrow_mut() = Self::operands_alone(&asked.asked);
            let before = self.stops_alone.replace(Some(None));
            let answer = self.eval_cond(&asked.asked);
            self.stops_alone.replace(before);
            self.comparing.borrow_mut().clear();
            answer
        });
        *self.inputs_held.borrow_mut() = held;
        answer != asked.answer
    }

    /// Whether a conditional holds.
    fn eval_cond(&self, k: &CondKind) -> bool {
        match k {
            CondKind::Eq(a, b) => self.compared(a, b),
            CondKind::Ne(a, b) => !self.compared(a, b),
            CondKind::Def(name) => self.is_defined(name),
            CondKind::Ndef(name) => !self.is_defined(name),
        }
    }

    /// Whether `ifdef` finds the variable `name` defined: it was assigned some text, be that
    /// one blank or a reference to a variable that is empty.
    fn is_defined(&self, name: &str) -> bool {
        use crate::plan::Case;
        if !self.is_defined_by_its_text(name) {
            return !self.compared(&Operand::from(format!("$({name})").as_str()), &Operand::from(""));
        }
        // The text is that of a default, which a run may give another value.
        let is_a_default = self.left_to_the_run(name) && !Self::is_run_input(name);
        match self.assumed.get(name).filter(|_| is_a_default) {
            Some(Case::Is(value) | Case::Replaced(Some(value))) => !value.is_empty(),
            _ => true,
        }
    }

    /// Whether the text a line assigns the variable `name` alone says that it is defined: the
    /// text refers to something (`X = $(E)`, `X = $(shell COMMAND)`), and what it comes to is
    /// nothing, or is known only when a build runs. `ifdef` asks for neither. The text of a
    /// default is such a one whatever it comes to, since a run may give the variable no text.
    fn is_defined_by_its_text(&self, name: &str) -> bool {
        let refers = |var: &&Variable| {
            !var.simple && pieces(&var.value).iter().any(|piece| matches!(piece, Piece::Text(text) if text.contains('$')))
        };
        let Some(var) = self.vars.get(name).filter(refers) else { return false };
        if self.left_to_the_run(name) && !Self::is_run_input(name) {
            return true;
        }
        // The conditional reads no value, so one that stops the build stops none here.
        let value = self.read_whole(|| self.value_alone(var)).unwrap_or_default();
        value.is_empty() || holds_command(&value) || crate::plan::listing::holds_stand_in(&value)
    }

    /// Record that a conditional finds the variable `name` defined by its text
    /// ([`MakeModel::is_defined_by_its_text`]). A run that gives a default another value may
    /// give it none, which is a case of the parameter; one that gives the release version or
    /// the day none ([`crate::plan::Parameter::defined`]), or that names a variable a line
    /// assigns, is refused.
    fn take_for_defined(&mut self, name: &str) {
        if self.settled.contains(name) || self.command_line_vars.contains(name) {
            return;
        }
        if Self::is_run_input(name) {
            self.params.borrow_mut().entry(name.to_string()).or_default().defined = true;
            return;
        }
        if self.left_to_the_run(name) {
            self.computed.borrow_mut().insert(name.to_string());
            self.params.borrow_mut().entry(name.to_string()).or_default();
            self.tests.borrow_mut().entry(name.to_string()).or_default().add(String::new(), false);
            return;
        }
        self.cond_vars.remove(name);
        self.looked_up.borrow_mut().insert(name.to_string());
        self.defined_by_their_text.insert(name.to_string());
    }

    /// Whether the two operands of a conditional are the same text, the blanks around
    /// each included.
    ///
    /// Where one is a parameter and text beside it (`x$(X)`), and the other holds none,
    /// the answer is the run's to give: the other operand, without that text, is one the
    /// parameter's values are told apart by ([`MakeModel::tested_parameters`]),
    /// and this resolution answers as the case it takes the parameter to be of
    /// — the one named for it, else the one of its default. A parameter read
    /// any other way in a conditional decides the plan's shape under its
    /// default, as a command does.
    fn compared(&self, a: &Operand, b: &Operand) -> bool {
        let expanded = |operand: &Operand| self.with_what_is_asked(self.expand_inner(&operand.text, &Autos::default(), 0));
        let (ea, eb) = (expanded(a), expanded(b));
        let otherwise = || match self.by_the_release(a, b) {
            Some(ByTheRelease::Always(answer)) => answer,
            Some(ByTheRelease::OnlyFor(input, text)) => self.value_of_input(input) == text,
            None => self.tested(a) == self.tested(b),
        };
        let (beside, of, with) = match (beside_a_parameter(&ea), beside_a_parameter(&eb)) {
            (Some(beside), None) if !holds_parameter(&eb) => (beside, a, b),
            (None, Some(beside)) if !holds_parameter(&ea) => (beside, b, a),
            _ => {
                let answer = match (holds_parameter(&ea), holds_parameter(&eb)) {
                    (true, false) => self.compared_together(&ea, a.stripped, b),
                    (false, true) => self.compared_together(&eb, b.stripped, a),
                    _ => None,
                };
                return answer.unwrap_or_else(otherwise);
            }
        };
        let BesideAParameter { name, before, after } = beside;
        if of.stripped {
            if !before.trim().is_empty() || !after.trim().is_empty() {
                return otherwise();
            }
            let text = self.text_of_the_release(with).unwrap_or_else(|| self.tested(with));
            return self.is_of_the_text(&name, &text, true);
        }
        let text = match self.text_of_the_release(with) {
            Some(text) if !shows_beside(&before, &text, &after) => return otherwise(),
            Some(text) => text,
            None => self.tested(with),
        };
        // `x$(X)` is the text where the parameter is what comes after the `x`.
        let text = text.strip_prefix(before.as_str()).and_then(|text| text.strip_suffix(after.as_str()));
        text.is_some_and(|text| self.is_of_the_text(&name, text, false))
    }

    /// Whether `all`, what the operand of a conditional that reads several parameters comes to,
    /// is the text of the other, `with`: `$(A)$(B)` is `11` where both are `1`, and where one
    /// is `11` and the other empty. Each parameter is told by the part of the text it is in
    /// one of these. `None` where a plan cannot tell them so: where the text is made of the
    /// release version or the day, or may be parted in more ways than a plan is written for,
    /// and where `stripped`, without the blanks around it, unless it is then empty.
    fn compared_together(&self, all: &str, stripped: bool, with: &Operand) -> Option<bool> {
        let parts = parameters_and_text(all)?;
        if self.text_of_the_release(with).is_some() || refers_to_the_release(all) {
            return None;
        }
        let with = self.expand_inner(&with.text, &Autos::default(), 0);
        if holds_command(&with) || crate::plan::listing::holds_stand_in(&with) || (stripped && !with.trim().is_empty()) {
            return None;
        }
        if with.len() > super::planner::MOST_CASE_COMBINATIONS {
            return None;
        }
        let ways = match stripped {
            true => {
                let is_blank = parts.iter().all(|part| part.as_ref().map_or(true, |text| text.trim().is_empty()));
                let empty = parts.iter().filter_map(|part| Some((part.as_ref().err()?.clone(), String::new())));
                Vec::from_iter(is_blank.then(|| empty.collect()))
            }
            false => ways_to_be(&with, &parts),
        };
        let mut told: std::collections::BTreeMap<&String, std::collections::BTreeSet<&String>> = Default::default();
        for (name, text) in ways.iter().flatten() {
            told.entry(name).or_default().insert(text);
        }
        if told.values().map(|texts| texts.len() + 1).product::<usize>() > super::planner::MOST_CASE_COMBINATIONS {
            return None;
        }
        // Every part is asked of, so that each is a case of its parameter.
        let is_so = |way: &std::collections::BTreeMap<String, String>| {
            let asked: Vec<bool> = way.iter().map(|(name, text)| self.is_of_the_text(name, text, stripped)).collect();
            asked.into_iter().all(|is_so| is_so)
        };
        let answers: Vec<bool> = ways.iter().map(is_so).collect();
        for name in told.keys() {
            self.tests.borrow_mut().entry(name.to_string()).or_default().beside_others = true;
        }
        Some(answers.into_iter().any(|is_so| is_so))
    }

    /// How the release version and the day answer whether `a` and `b`, the operands of a
    /// conditional, are the same text, where either holds one of them beside other text, or
    /// both do. `None` where neither does, where an operand is one of them alone, and where
    /// more than one text of either decides it, or the blanks in it.
    fn by_the_release(&self, a: &Operand, b: &Operand) -> Option<ByTheRelease> {
        let is_an_input = |operand: &Operand| operand.alone().is_some_and(Self::is_run_input);
        if is_an_input(a) || is_an_input(b) {
            return None;
        }
        let read = |operand: &Operand| {
            let text = self.expand_inner(&operand.text, &Autos::default(), 0);
            (!holds_command(&text)).then(|| operand.compared(text))
        };
        let strips = a.stripped || b.stripped;
        let (a, b) = (read(a)?, read(b)?);
        let has_a_blank = |(name, _): &(&str, &str)| self.value_of_input_as_it_is(name).trim() != self.value_of_input_as_it_is(name);
        if !(refers_to_the_release(&a) || refers_to_the_release(&b)) || REFERENCES_TO_THE_RELEASE.iter().any(has_a_blank) {
            return None;
        }
        // Without its blanks, a text that an empty version stands in is made of others.
        if a != b && strips {
            return None;
        }
        let (mut a, mut b) = (parts_of_the_release(&a), parts_of_the_release(&b));
        let begins_alike = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
        (a, b) = (a.split_off(begins_alike), b.split_off(begins_alike));
        while a.last().is_some_and(|last| b.last() == Some(last)) {
            (a.pop(), b.pop());
        }
        let refers = |parts: &[Result<char, &'static str>]| parts.iter().filter(|part| part.is_err()).count();
        let (with, text) = match (refers(&a), refers(&b)) {
            (0, 0) => return Some(ByTheRelease::Always(a == b)),
            (_, 0) => (a, b),
            (0, _) => (b, a),
            _ => return None,
        };
        let at = with.iter().position(|part| part.is_err())?;
        let after = with.iter().rev().take_while(|part| part.is_ok()).count();
        if text.len() < at + after || text[..at] != with[..at] || text[text.len() - after..] != with[with.len() - after..] {
            return Some(ByTheRelease::Always(false));
        }
        let input = with[at].err().filter(|_| refers(&with) == 1)?;
        let between = text[at..text.len() - after].iter().filter_map(|part| part.ok()).collect();
        Some(ByTheRelease::OnlyFor(input, between))
    }

    /// What `operand`, which a conditional compares a parameter with, comes to where that is
    /// made of the release version or the day (`v$(VERSION)`): the text with the reference to
    /// it, which is another one for each version. `None` where it is made of neither, or of more
    /// than their texts.
    fn text_of_the_release(&self, operand: &Operand) -> Option<String> {
        if self.release_as_read {
            return None;
        }
        let text = self.expand_inner(&operand.text, &Autos::default(), 0);
        let has_a_blank = |(name, _): &(&str, &str)| {
            let value = self.value_of_input_as_it_is(name);
            value.trim() != value || holds_command(&value)
        };
        let met = |(_, reference): &&(&str, &str)| text.contains(reference);
        let is_text = !holds_command(&text) && !REFERENCES_TO_THE_RELEASE.iter().filter(met).any(has_a_blank);
        (is_text && refers_to_the_release(&text)).then(|| operand.compared(text))
    }

    /// Whether the conditional `k` tells the value of a parameter by a text made of the release
    /// version or the day ([`MakeModel::text_of_the_release`]): for each of those it is the
    /// parameter that is told apart, and no version is.
    fn tells_a_parameter_by_the_release(&self, k: &CondKind) -> bool {
        let (CondKind::Eq(a, b) | CondKind::Ne(a, b)) = k else { return false };
        let is_one = |of: &Operand, with: &Operand| {
            let read = beside_a_parameter(&self.expand_inner(&of.text, &Autos::default(), 0));
            let Some(beside) = read.filter(|beside| !Self::is_run_input(&beside.name)) else { return false };
            let text = self.text_of_the_release(with);
            text.is_some_and(|text| match of.stripped {
                true => beside.before.trim().is_empty() && beside.after.trim().is_empty(),
                false => shows_beside(&beside.before, &text, &beside.after),
            })
        };
        is_one(a, b) || is_one(b, a)
    }

    /// Whether the value of the parameter `name` is `text`, as it is or, where `stripped`,
    /// without the blanks around it. The values a run may give it are then told apart by
    /// that, as this resolution takes it to be.
    fn is_of_the_text(&self, name: &str, text: &str, stripped: bool) -> bool {
        self.tests.borrow_mut().entry(name.to_string()).or_default().add(text.to_string(), stripped);
        if self.reads_its_lines.get() {
            self.asked_by_the_line.borrow_mut().push(name.to_string());
        }
        self.taken_to_be(name, &|value| match stripped {
            true => crate::plan::without_blanks(value) == text,
            false => value == text,
        })
    }

    /// Whether `is` says so of the value this resolution takes the parameter `name` to have:
    /// the one named for it, else its default.
    fn taken_to_be(&self, name: &str, is: &dyn Fn(&str) -> bool) -> bool {
        let default = match self.without_blanks.contains(name) {
            true => self.bare_parameter_default(name),
            false => self.default_of(name),
        };
        self.params.borrow_mut().entry(name.to_string()).or_default().default = default.clone();
        // The case it is told to be of, or the one its default is of.
        let of_the_default = || {
            let texts = self.tests.borrow().get(name).cloned()?;
            match self.case_of(name, &texts) {
                crate::plan::Case::Is(text) if refers_to_the_release(&text) => Some(text),
                _ => None,
            }
        };
        match self.assumed.get(name) {
            Some(crate::plan::Case::Is(value) | crate::plan::Case::Replaced(Some(value))) => is(value),
            Some(crate::plan::Case::Other | crate::plan::Case::Replaced(None)) => false,
            // A default made of the release version is a text for one version alone.
            Some(crate::plan::Case::Unnamed) | None if refers_to_the_release(&default) && !is("") => {
                is(&self.under_the_release(default))
            }
            Some(crate::plan::Case::Unnamed) | None => is(&of_the_default().unwrap_or(default)),
        }
    }

    /// The case of `texts`, those the parameter `name` is told by, that its default is of. A text
    /// made of the release version or the day is the one the configuration's own make it.
    pub(super) fn case_of(&self, name: &str, texts: &Compared) -> crate::plan::Case {
        let default = self.default_of(name);
        let is_it = |text: &&String| refers_to_the_release(text) && self.release_in(text.to_string(), &|_, _| {}) == default;
        match texts.exact.iter().chain(&texts.stripped).find(is_it) {
            Some(text) if !texts.exact.contains(&default) => crate::plan::Case::Is(text.clone()),
            _ => texts.case(&default),
        }
    }

    /// Whether the value of the parameter `name`, which a line adds to, is no text at all, as
    /// this resolution takes it to be: no blank follows it then.
    fn adds_to_nothing(&self, name: &str) -> bool {
        self.tests.borrow_mut().entry(name.to_string()).or_default().added_to = true;
        self.taken_to_be(name, &|value| value.is_empty())
    }

    /// What a conditional's operand expands to. A conditional decides which
    /// rules exist, so a command its operand holds is answered now.
    fn tested(&self, operand: &Operand) -> String {
        let why = || super::gate::Structural::conditional(&operand.text);
        let text = self.expand_for(&operand.text, &why);
        // The release version or the day by itself is told by the text it is compared with
        // ([`MakeModel::consulted`]).
        let is_an_input = operand.alone().is_some_and(Self::is_run_input);
        operand.compared(match is_an_input {
            true => self.release_in(text, &|_, _| {}),
            false => self.under_the_release(text),
        })
    }

    /// Whether a conditional tests its variable against a boolean word, which is
    /// what makes that variable a SWITCH rather than something the repository
    /// happens to have set. `ifeq ($(BRI),true)` is a switch; `ifneq
    /// ($(SPARQL_VALIDATION_QUERIES),)` is a presence test.
    fn tests_a_boolean(&self, k: &CondKind) -> bool {
        let boolean = |operand: &Operand| {
            let operand = self.expand_inner(&operand.text, &Autos::default(), 0);
            !holds_command(&operand) && crate::plan::is_boolean_word(&operand)
        };
        match k {
            CondKind::Eq(a, b) | CondKind::Ne(a, b) => boolean(a) || boolean(b),
            // `ifdef`/`ifndef` ask whether a variable is set at all, which is a
            // fact about the repository and not a question with two answers.
            CondKind::Def(_) | CondKind::Ndef(_) => false,
        }
    }

    /// The texts the conditional `k` compares the variable `name` with: the other operand
    /// where it is all of one, and nothing where it is part of one, or read by a function.
    fn words_compared_with(&self, k: &CondKind, name: &str) -> Compared {
        let mut words = Compared::default();
        let (a, b) = match k {
            CondKind::Eq(a, b) | CondKind::Ne(a, b) => (a, b),
            CondKind::Def(asked) | CondKind::Ndef(asked) => {
                if asked.trim() == name {
                    words.add(String::new(), false);
                }
                return words;
            }
        };
        let Some((_, exactly)) = Self::operands_alone(k).into_iter().find(|(alone, _)| alone == name) else { return words };
        for operand in [a, b].into_iter().filter(|operand| !refers_to(&operand.text, name)) {
            let word = operand.compared(self.expand_inner(&operand.text, &Autos::default(), 0));
            if !holds_command(&word) {
                words.add(word, !exactly);
            }
        }
        words
    }

    /// How the configuration tells the values of the switch `flag` apart, in what has
    /// been read of it so far.
    pub(super) fn switch_words(&self, flag: &str) -> crate::plan::SwitchWords {
        let of_conditionals = self.compared_with.get(flag).cloned();
        let by_recipes_alone = of_conditionals.is_none() && self.engine_switches.borrow().contains(flag);
        if of_conditionals.is_none() && !by_recipes_alone {
            return Default::default();
        }
        let mut compared = of_conditionals.unwrap_or_default();
        if let Some(tested) = self.tested_with.borrow().get(flag) {
            compared.extend(tested);
        }
        if by_recipes_alone && compared.is_empty() {
            compared.add("true".to_string(), true);
        }
        let mut held = self.held.borrow().get(flag).cloned().unwrap_or_default();
        // One it is compared with is told from every other as it is.
        held.retain(|value| !compared.exact.contains(value));
        crate::plan::SwitchWords::of(compared, held)
    }

    /// How the conditionals tell the values of `name`, the release version or the day, apart,
    /// where that is all it decides of the plan's shape in every resolution made so far.
    pub(super) fn input_words(&self, name: &str) -> Option<crate::plan::SwitchWords> {
        let compared = self.compared_with.get(name).filter(|_| !self.inputs_held.borrow().contains(name))?;
        Some(crate::plan::SwitchWords::of(compared.clone(), Default::default()))
    }

    /// Take it that a conditional compares the switch `flag` with `word`: as its value is,
    /// or without the blanks around it where `stripped`.
    pub(super) fn compare_switch_with(&mut self, flag: &str, word: &str, stripped: bool) {
        self.switch_vars.insert(flag.to_string());
        self.compared_with.entry(flag.to_string()).or_default().add(word.to_string(), stripped);
    }

    /// Take it that the switch `flag` is told apart as `words` says.
    pub(super) fn state_switch_words(&mut self, flag: &str, words: &crate::plan::SwitchWords) {
        self.compared_with.insert(flag.to_string(), words.compared());
        self.held.borrow_mut().entry(flag.to_string()).or_default().extend(words.held.iter().cloned());
    }

    /// What a conditional finds the variable `name` to be ([`MakeModel::cond_vars`]), as a
    /// plan states it: a switch, the release version and the day without the blanks around
    /// the value, where no conditional tells the value from the one without them.
    pub(super) fn tested_value(&self, name: &str) -> Option<String> {
        let value = self.cond_vars.get(name)?;
        let told = |compared: &Compared| compared.case(value) != compared.case(value.trim());
        let is_trimmed = self.switch_vars.contains(name) || Self::is_run_input(name);
        let as_it_is = !is_trimmed || self.compared_with.get(name).is_some_and(told);
        Some(if as_it_is { value.as_str() } else { value.trim() }.to_string())
    }

    /// Whether the variable `name`, called as a switch of every build is (`MIR`), is none
    /// of this one: its conditionals compare it with no boolean word, so nothing says what
    /// its other half is.
    pub(super) fn is_a_switch_by_name_alone(&self, name: &str) -> bool {
        self.tested_as_no_switch.contains(name) && !self.switch_vars.contains(name) && !self.engine_switches.borrow().contains(name)
    }

    /// Whether the value `value` turns the switch `flag` on.
    pub(super) fn turned_on(&self, flag: &str, value: &str) -> bool {
        self.switch_words(flag).turned_on_by(value)
    }

    /// Whether the configuration has the switch `flag` on.
    pub(super) fn has_on(&self, flag: &str) -> bool {
        self.turned_on(flag, self.cond_vars.get(flag).map_or("", String::as_str))
    }

    /// The value that selects the other half of the conditionals on the switch `flag`
    /// ([`crate::plan::SwitchWords::other`]).
    pub fn other_value(&self, flag: &str) -> String {
        self.switch_words(flag).other(self.cond_vars.get(flag).map_or("", String::as_str))
    }

    /// The variable names a conditional consults, for [`MakeModel::cond_vars`].
    fn cond_var_names(k: &CondKind) -> Vec<String> {
        let mut out = Vec::new();
        let mut scan = |text: &str| {
            out.extend(references(text).filter_map(|reference| match reference {
                Reference::Variable(name) if crate::plan::is_parameter_name(name) => Some(name.to_string()),
                _ => None,
            }));
        };
        match k {
            CondKind::Eq(a, b) | CondKind::Ne(a, b) => {
                scan(&a.text);
                scan(&b.text);
            }
            CondKind::Def(v) | CondKind::Ndef(v) if v.contains('$') => scan(v),
            // A name made of variables that hold nothing is none.
            CondKind::Def(v) | CondKind::Ndef(v) => out.extend(Some(v.clone()).filter(|name| !name.is_empty())),
        }
        out
    }

    /// Apply a conditional directive to the branch stack. A new `if*` is only
    /// evaluated when its enclosing branch is active; `else`/`else if*` only
    /// activate when the enclosing branch is active and no prior branch of this
    /// conditional has been taken.
    fn apply_conditional(&self, dir: Directive, stack: &mut Vec<CondFrame>) {
        // EVERY variable the condition consults, not just the five ODK names: a
        // repository invents its own switches (`BRI` gates UBERON's whole bridge
        // section) and a rule guarded by one is exactly as conditional as a rule
        // guarded by `MIR`. Narrowing this to a fixed list left such a switch with
        // no targets to pin, so the plan could not declare it.
        let guard_names = |k: &CondKind| -> Vec<String> { Self::cond_var_names(k) };
        match dir {
            Directive::If(k) => {
                let parent_active = stack.iter().all(|c| c.active);
                let flags = guard_names(&k);
                let val = parent_active && self.eval_cond(&k);
                // When the parent is inactive, mark `taken` so no nested `else`
                // spuriously activates; the frame stays inactive regardless.
                let taken = val || !parent_active;
                stack.push(CondFrame { active: val, taken, flags, at_its_last_half: false, half: 0 });
            }
            Directive::ElseIf(k) => {
                let n = stack.len();
                if n == 0 {
                    return; // malformed `else` without `if`; ignore
                }
                let parent_active = stack[..n - 1].iter().all(|c| c.active);
                let top = &mut stack[n - 1];
                // The branch chain is gated by every flag any of its conditions
                // consults, so the frame's set grows along the chain.
                for f in guard_names(&k) {
                    if !top.flags.contains(&f) {
                        top.flags.push(f);
                    }
                }
                if parent_active && !top.taken {
                    let val = self.eval_cond(&k);
                    top.active = val;
                    top.taken |= val;
                } else {
                    top.active = false;
                }
            }
            Directive::Else => {
                let n = stack.len();
                if n == 0 {
                    return;
                }
                let parent_active = stack[..n - 1].iter().all(|c| c.active);
                let top = &mut stack[n - 1];
                if parent_active && !top.taken {
                    top.active = true;
                    top.taken = true;
                } else {
                    top.active = false;
                }
            }
            Directive::Endif => {
                stack.pop();
            }
        }
    }

    /// The name `written` comes to, on a line of the configuration that is about the
    /// variable: it may be made of other variables (`$(N)_A = 1`), and is part of what the
    /// plan is written under. `None` where it is empty, which refuses the plan.
    fn name_on_a_line(&self, written: &str, line: &str) -> Option<String> {
        let name = self.under_the_release(self.expand_for(written, &|| super::gate::Structural::variable_of(line)));
        if name.trim().is_empty() {
            self.refuse(format!("a variable whose name is empty (`{line}`)"));
            return None;
        }
        (!self.is_named_by_a_listing(&name, line)).then_some(name)
    }

    /// Whether `name`, which a variable of the line `line` comes to, is made of the names a
    /// listing gives, which refuses the plan: which variables there are would depend on the
    /// files there are.
    fn is_named_by_a_listing(&self, name: &str, line: &str) -> bool {
        let listed = crate::plan::listing::holds_stand_in(name);
        if listed {
            self.refuse(format!("a variable whose name is made of the names of files (`{line}`)"));
        }
        listed
    }

    /// Assign `name` as a line does whose `modifiers` say `override`, `export` or `private`.
    fn assign_as_marked(&mut self, name: &str, op: &str, value: &str, modifiers: &[&str]) {
        let overrides = modifiers.contains(&"override");
        // A default yields to what a run gives the variable, marked so or not.
        if overrides && op != "?=" {
            self.overriding.insert(name.to_string());
            // It has this value whatever a run gives it, where another resolution may leave it
            // to its recipes.
            self.recipe_only.remove(name);
            let is_taken_above = self.inputs_read.borrow().contains_key(name);
            if Self::is_run_input(name) && !self.settled.contains(name) && (op == "+=" || is_taken_above) {
                self.partly_overriding.insert(name.to_string());
            }
            if op != "+=" || (!self.vars.contains_key(name) && self.is_left_to_the_caller(name)) {
                self.settled.insert(name.to_string());
            }
        }
        if modifiers.contains(&"private") {
            if matches!(name, "SHELL" | shell::FLAGS_NAME) {
                self.refuse(format!("`private {name}`, which leaves the recipes without the shell it names"));
            }
            self.private.insert(name.to_string());
        }
        if overrides {
            self.keep_from_plain_lines(name, op);
        }
        match !overrides && self.stands_above_a_plain_line(name, op, &format!("{name} {op} {value}")) {
            // The line changes nothing, and a command it holds is run all the same.
            true => match op {
                ":=" | "::=" => drop(self.expanded_variable(name, value)),
                "!=" => drop(self.printed_variable(name, value)),
                _ => {}
            },
            false => self.apply_assignment(name, op, value),
        }
        // A command the value is made of runs before the line exports the variable.
        if modifiers.contains(&"export") {
            self.exports.insert(name.to_string(), true);
            self.own_defaults.given_alone.remove(name);
        }
    }

    /// Take it that a line marked `override` assigns `name` with `op`: below it a line that is
    /// not marked so leaves the variable as it is ([`MakeModel::kept`]). A default given to a
    /// variable that has a value already says nothing of it.
    fn keep_from_plain_lines(&mut self, name: &str, op: &str) {
        let is_default = op == "?=";
        if is_default && self.vars.contains_key(name) && !self.undefined.contains(name) {
            return;
        }
        let is_the_runs = !self.undefined.contains(name) && (self.is_left_to_the_caller(name) || Self::is_run_input(name));
        match is_default && is_the_runs {
            true => self.kept_by_default.insert(name.to_string()),
            false => {
                self.kept_by_default.remove(name);
                self.kept.insert(name.to_string())
            }
        };
    }

    /// Whether the value of `name` stands whatever `line`, which is not marked `override` and
    /// is about the variable with `op`, says of it. Where that is the run's to say, the plan
    /// is refused.
    fn stands_above_a_plain_line(&self, name: &str, op: &str, line: &str) -> bool {
        let is_the_runs = op != "?=" && self.kept_by_default.contains(name);
        if is_the_runs {
            self.refuse(format!(
                "`{}` below `override {name} ?= …`, which changes `{name}` only where the environment of a run gives it a value",
                line.lines().next().unwrap_or_default().trim_end()
            ));
        }
        is_the_runs || self.kept.contains(name)
    }

    /// Whether the variable `name` is kept from what `autos` is read for: a line marks it
    /// `private`, and a target is what it is read for.
    fn is_kept_from(&self, name: &str, autos: &Autos) -> bool {
        self.private.contains(name) && (autos.given.is_some() || self.reads_for_a_target.get())
    }

    /// `undefine NAME`: below the line the variable `name` holds nothing, whatever the
    /// lines above it assign and the run's environment gives it, and is exported only where
    /// a line below says so. What a command line gives it stands, unless the line is marked
    /// `override`, and so does what an assignment marked so gives it.
    fn undefine(&mut self, name: &str, overrides: bool) {
        if MAKES_OWN.contains(&name) || Self::is_run_input(name) || matches!(name, "MAKE" | "SHELL" | CURDIR) {
            return self.refuse(format!("`undefine {name}`: a plan has the value of `{name}` from the run or the build itself"));
        }
        let stands = !overrides && self.stands_above_a_plain_line(name, "undefine", &format!("undefine {name}"));
        if stands || (!overrides && self.command_line_vars.contains(name)) {
            return;
        }
        if overrides {
            self.kept.remove(name);
            self.kept_by_default.remove(name);
            self.command_line_vars.remove(name);
            self.overriding.insert(name.to_string());
            self.settled.insert(name.to_string());
        }
        self.exports.remove(name);
        self.private.remove(name);
        self.apply_assignment(name, "=", "");
        self.undefined.insert(name.to_string());
        self.taken_away.insert(name.to_string());
    }

    /// Refuse the plan for each variable an `undefine` takes from the run's environment
    /// and that a process is known to read there, where no line below exports it: a plan
    /// states a value for it there, and not that there is none.
    fn refuse_what_is_taken_away(&self) {
        let exported = self.exported_names();
        let given = |name: &String| exported.contains(name.as_str()) && !self.undefined.contains(name);
        for name in self.taken_away.iter().filter(|name| self.exports.get(*name).is_none() && !given(name)) {
            if self.reads_from_an_environment(name) {
                self.refuse(format!(
                    "`undefine {name}`: what a recipe runs reads `{name}` from its environment, and is to find none there"
                ));
            }
        }
    }

    /// The variable `name` of a line that gives it what `command` prints (`NAME != COMMAND`).
    /// The command runs once, as one of an immediate assignment does. The variable is
    /// expanded where it is read, what was printed as well as what is added to it.
    fn printed_variable(&self, name: &str, command: &str) -> Variable {
        let command = self.expand_inner(command, &Autos::default(), 0);
        if command.contains('\n') {
            self.refuse(format!("`{name} != …`, whose command is of more than one line"));
        }
        let printed = self.substitution(HeldKind::Expanded, command.trim());
        let named = pieces(&printed).into_iter().map(|piece| match piece {
            Piece::Text(text) => text.to_string(),
            Piece::Held(h) => {
                let command = self.name_each_held(name, &h.command, true, false);
                hold(HeldKind::Named, &self.name_of(name, &h, command, false, true), "")
            }
        });
        Variable::recursive(named.collect::<String>())
    }

    fn apply_assignment(&mut self, name: &str, op: &str, val: &str) {
        // A command-line assignment overrides every in-file one, whatever the
        // operator (`=`, `:=`, `?=`, `+=`).
        if self.command_line_vars.contains(name) {
            return;
        }
        self.assigns_the_goal |= name == crate::plan::DEFAULT_GOAL;
        // One that a line above undefines has no value for a default to yield to.
        let op = if self.undefined.remove(name) && op == "?=" { "=" } else { op };
        // One an `export` above names has a value for a default to yield to, though it is empty.
        if op == "?=" && !self.vars.contains_key(name) && self.has_a_value_for_all(name) {
            return;
        }
        // `OWLTOOLS` names owlmake's own owltools, which runs no JVM, so a heap
        // size set in front of it sets nothing and is no part of its value.
        let val = if name == "OWLTOOLS" { without_heap_size(val) } else { val };
        if self.run_switches.get(name).is_some_and(|given| !given || op != "?=") {
            self.refuse_two_values(name);
        }
        let is_default = op == "?=";
        let default = self.vars.get(name).filter(|_| !is_default && self.defaulted.contains(name)).cloned();
        if Self::is_run_input(name) {
            let is_the_runs = !self.vars.contains_key(name) || self.assigned_inputs.get(name) == Some(&true);
            if op == "+=" && is_the_runs {
                self.assigned_inputs.insert(name.to_string(), true);
                self.added_to_inputs.entry(name.to_string()).or_insert_with(|| Variable::recursive("")).add(&Variable::recursive(val));
            } else if !is_default || !self.vars.contains_key(name) {
                self.assigned_inputs.insert(name.to_string(), is_default);
                self.added_to_inputs.remove(name);
            }
        } else if is_default && !self.vars.contains_key(name) {
            self.defaulted.insert(name.to_string());
        }
        // Whether the line adds text alone to what a run or a default gives the variable, and
        // nothing has read it so far.
        let is_text = |text: &str| !text.contains(['$', '`', '\n', '{']) && !holds_command(text) && text.trim() == text;
        let adds_text = op == "+=" && is_text(val) && !self.looked_up.borrow().contains(name) && {
            let of_a_default = |default: &Variable| !default.simple && default.bare.is_none() && is_text(&default.value);
            self.additions.contains_key(name)
                || default.as_ref().is_some_and(of_a_default)
                || (!self.vars.contains_key(name) && self.is_left_to_the_caller(name))
        };
        if !adds_text && (op != "?=" || !self.vars.contains_key(name)) {
            self.additions.remove(name);
        }
        match op {
            "?=" => {
                self.vars.entry(name.to_string()).or_insert_with(|| Variable::recursive(val));
            }
            "+=" if default.is_some() => {
                if val.is_empty() {
                    return;
                }
                self.add_to_a_default(name, val);
            }
            "+=" => {
                // A variable keeps its flavour when it is appended to: what is
                // appended to a simply expanded one is expanded now, as `:=`
                // expands it, and what is appended to a recursive one — or to
                // none, which makes it recursive — is kept as written. A blank
                // parts the two, and with no text to append there is neither.
                let text = match self.vars.get(name) {
                    Some(var) if var.simple => self.expanded_variable(name, val),
                    // Added to what the run's environment gives the variable, where
                    // it gives it something.
                    None if self.is_left_to_the_caller(name) && {
                        // A run that names none has nothing here, whatever its default is where
                        // another half of a conditional gives it one.
                        !self.value_of_the_configurations(name, &Autos::default(), 0).is_empty() && !self.adds_to_nothing(name)
                    } =>
                    {
                        let mut given = Variable::recursive(hold(HeldKind::Param, name, ""));
                        given.add(&Variable::recursive(val));
                        self.recipe_only.remove(name);
                        given
                    }
                    _ => Variable::recursive(val),
                };
                self.vars.entry(name.to_string()).or_insert_with(|| Variable::recursive("")).add(&text);
            }
            ":=" | "::=" => {
                let value = self.expanded_variable(name, val);
                self.vars.insert(name.to_string(), value);
            }
            "!=" => {
                let printed = self.printed_variable(name, val);
                self.vars.insert(name.to_string(), printed);
            }
            _ => {
                self.vars.insert(name.to_string(), Variable::recursive(val));
            }
        }
        if adds_text {
            // Working out what there is to add to is no reading of the configuration's.
            self.looked_up.borrow_mut().remove(name);
            let mut added = Variable::recursive(self.additions.remove(name).unwrap_or_default());
            added.add(&Variable::recursive(val));
            self.additions.insert(name.to_string(), added.value);
        }
        if op != "?=" {
            self.defaulted.remove(name);
        }
        if let Some(default) = default {
            self.replaced_defaults.insert(name.to_string(), default);
            // What a line above read is what the run gives it.
            if self.reads.borrow().contains(name) {
                self.read_unassigned.borrow_mut().insert(name.to_string());
            }
        }
    }

    /// Say of each variable that lines only add text to what the plan states of it alone: its
    /// default, with the text in it, and the text, which a run adds to what its environment
    /// gives ([`crate::plan::Parameter::added`]). The steps then refer to it as to one that
    /// has a default and nothing more, and no target is told apart by where its value is
    /// from.
    ///
    /// Asked once the configuration is read whole. One that something reads while it is
    /// read, that a conditional tests or a line inside one is about, that has a value of its
    /// own for some target or that no command line replaces is told by its cases.
    ///
    /// Every resolution of one configuration says the same of a variable: what a conditional
    /// has to do with it is asked of the lines of all its halves, and one that `first`, the
    /// resolution this one is another of, tells by its cases is told so here.
    pub(super) fn state_additions(&mut self, first: Option<&MakeModel>) {
        let additions = std::mem::take(&mut self.additions);
        if self.leaves_a_file_unread || additions.is_empty() {
            return;
        }
        let of_conditionals = self.behind_conditionals();
        for (name, text) in additions {
            let is_tested = self.tests.borrow().get(&name).is_some_and(|texts| !texts.by_no_conditional());
            let is_a_switch = self.cond_vars.contains_key(&name)
                || self.switch_vars.contains(&name)
                || self.run_switches.contains_key(&name)
                || Self::WORKFLOW_FLAGS.contains(&name.as_str());
            if is_tested
                || is_a_switch
                || !self.is_left_to_the_caller(&name)
                || self.looked_up.borrow().contains(&name)
                || Self::names_it(&of_conditionals, &name)
                || first.is_some_and(|first| !first.stated_additions.contains_key(&name))
                || self.overriding.contains(&name)
                || self.command_line_vars.contains(&name)
                || self.exports.get(&name) == Some(&false)
                || self.target_variables.iter().any(|line| line.name == name)
            {
                continue;
            }
            let mut default = self.replaced_defaults.remove(&name).unwrap_or_else(|| Variable::recursive(""));
            default.add(&Variable::recursive(text.as_str()));
            self.vars.insert(name.clone(), default);
            self.defaulted.insert(name.clone());
            self.reads.borrow_mut().remove(&name);
            self.read_unassigned.borrow_mut().remove(&name);
            self.params.borrow_mut().remove(&name);
            self.tests.borrow_mut().remove(&name);
            self.defaults.borrow_mut().remove(&name);
            self.computed.borrow_mut().remove(&name);
            self.replaced_by_command_line.borrow_mut().remove(&name);
            self.stated_additions.insert(name, text);
        }
    }

    /// The variables that the lines inside conditionals name, and those that the ones they
    /// name are made of.
    fn behind_conditionals(&self) -> std::collections::BTreeSet<String> {
        let mut found = self.in_conditionals.clone();
        let mut left: Vec<String> = found.iter().cloned().collect();
        while let Some(name) = left.pop() {
            let made_of = self.made_of.iter().filter(|(made, _)| match name.strip_suffix('*') {
                Some(opens) => made.starts_with(opens),
                None => **made == name || made.strip_suffix('*').is_some_and(|opens| name.starts_with(opens)),
            });
            for of in made_of.flat_map(|(_, of)| of) {
                if found.insert(of.clone()) {
                    left.push(of.clone());
                }
            }
        }
        found
    }

    /// Refuse each variable of which this resolution does not say what lines add to it as
    /// `first` does, the resolution this one is another of: a target of the one would have
    /// what a run gives the variable, and the text added to it, in another way than the plan
    /// says of the variable.
    pub(super) fn hold_additions_to(&self, first: &MakeModel) {
        let [here, there] = [&self.stated_additions, &first.stated_additions];
        for name in here.keys().chain(there.keys()).collect::<std::collections::BTreeSet<_>>() {
            let is_given = self.command_line_vars.contains(name) || first.command_line_vars.contains(name);
            if !is_given && here.get(name) != there.get(name) {
                first.refuse(format!(
                    "what is added to the variable `{name}` (`{name} += …`), which differs between two values a run \
                     may give a variable that a conditional tests"
                ));
            }
        }
    }

    /// Add `text` to the variable `name`, which has a default: to what the environment of a
    /// run gives it, or to the default where it gives it none
    /// ([`MakeModel::default_added_to`]).
    ///
    /// A blank comes between the two unless the first is no text at all. Whether the
    /// environment's value is none is a case of the parameter. A default written with a
    /// reference (`NAME ?= $(OTHER)`) is text, whatever the reference comes to.
    fn add_to_a_default(&mut self, name: &str, text: &str) {
        use crate::plan::Case;
        let is_nothing = match self.vars.get(name).is_some_and(|default| default.value.contains('$')) {
            // What it refers to is read where the variable is, and a line below may assign it.
            true => {
                self.computed.borrow_mut().insert(name.to_string());
                self.params.borrow_mut().entry(name.to_string()).or_default();
                self.tests.borrow_mut().entry(name.to_string()).or_default().added_to = true;
                matches!(self.assumed.get(name), Some(Case::Is(value) | Case::Replaced(Some(value))) if value.is_empty())
            }
            false => self.adds_to_nothing(name),
        };
        // Its value is made of what the run gives it, and none a run's stands in the place of.
        self.recipe_only.remove(name);
        let mut variable = Variable::recursive("");
        if !is_nothing {
            variable = Variable::recursive(format!("$({name}{ADDED_TO})"));
        }
        variable.add(&Variable::recursive(text));
        self.vars.insert(name.to_string(), variable);
        self.reads.borrow_mut().insert(name.to_string());
    }

    /// What a line adds to ([`MakeModel::add_to_a_default`]) where it stands in the value of
    /// the variable `name`: the run's value of it, or its default.
    fn default_added_to(&self, name: &str, autos: &Autos, depth: usize) -> String {
        let Some(default) = self.replaced_defaults.get(name) else { return String::new() };
        let read = || self.value_of(default, autos, depth + 1);
        let value = crate::plan::listing::read_again(&self.read_whole(read), &mut || self.next_reading());
        let given = self.read_whole(|| match self.computed(name) {
            true => self.told_by_name(name, value.clone()),
            false => self.read_parameter(name, value.clone(), Some(default)),
        });
        if self.bare.get() && given == value { read() } else { given }
    }

    /// Whether the variable `name`, which nothing has assigned yet, is one a run gives a
    /// value: no input of every run, and none that make or the build has a value for.
    fn is_left_to_the_caller(&self, name: &str) -> bool {
        crate::plan::is_parameter_name(name)
            && !Self::is_run_input(name)
            && !MAKES_OWN.contains(&name)
            && name != crate::plan::LAUNCHER
    }

    /// Whether the variable `name` has the value a run gives it, or a default in plain text, and
    /// a plan may tell one from the run's command line from that.
    fn is_left_to_a_run(&self, name: &str) -> bool {
        let is_text = |default: &Variable| self.defaulted.contains(name) && !default.value.contains('$');
        self.is_left_to_the_caller(name) && self.tells_a_command_line(name) && self.vars.get(name).is_none_or(is_text)
    }

    /// `val` expanded where it is assigned to `name`, for a simply expanded
    /// variable: each command it holds is given a name ([`MakeModel::name_held`]).
    fn expanded_once(&self, name: &str, val: &str) -> String {
        self.name_held(name, &self.expand_inner(val, &Autos::default(), 0))
    }

    /// [`MakeModel::expanded_once`], as the simply expanded variable that holds it.
    fn expanded_variable(&self, name: &str, val: &str) -> Variable {
        self.simple_variable(val, &|text| self.expanded_once(name, text))
    }

    /// The simply expanded variable that holds what `expand` makes of `val`.
    fn simple_variable(&self, val: &str, expand: &dyn Fn(&str) -> String) -> Variable {
        let before = self.blanks_read.get();
        let mut variable = Variable::simple(expand(val));
        let written = without_its_blank(val);
        if self.blanks_read.get() != before || written.is_some() {
            // What a command it holds is called by is given once.
            variable.bare = match variable.value.contains(HELD_OPEN) {
                true => without_its_blank(&variable.value).filter(|_| written.is_some()).map(str::to_string),
                false => Some(self.read_bare(|| expand(written.unwrap_or(val)))),
            };
        }
        variable
    }

    /// What a reference to `var` gives: a simply expanded variable's value as
    /// it stands, and a recursive one's expanded where it is read, with
    /// `autos` bound. A value that is a blank and nothing else is that however it is read.
    fn value_of(&self, var: &Variable, autos: &Autos, depth: usize) -> String {
        let read = |text: &str| match var.simple {
            true => text.to_string(),
            false => self.expand_inner(text, autos, depth),
        };
        let Some(bare) = &var.bare else { return read(&var.value) };
        if self.bare.get() {
            let value = read(bare);
            if !value.trim().is_empty() {
                return value;
            }
        }
        let value = read(&var.value);
        if !value.trim().is_empty() && !(self.in_a_list.get() && self.as_words.get()) {
            self.blanks_read.set(self.blanks_read.get() + 1);
        }
        value
    }

    /// What `read` gives with every value it reads without the blank it was written with
    /// ([`Variable::bare`]).
    fn read_bare<T>(&self, read: impl FnOnce() -> T) -> T {
        let before = self.bare.replace(true);
        let made = read();
        self.bare.set(before);
        made
    }

    /// What `read` gives with every value it reads as it was written, inside of
    /// [`MakeModel::read_bare`] too, where the blanks it reads are none of what that gives.
    fn read_whole<T>(&self, read: impl FnOnce() -> T) -> T {
        let (bare, blanks) = (self.bare.replace(false), self.blanks_read.get());
        let made = read();
        if bare {
            self.bare.set(true);
            self.blanks_read.set(blanks);
        }
        made
    }

    /// Whether a concrete file name is spelled out in the build configuration —
    /// as an explicit rule's target, or among any explicit rule's prerequisites
    /// (order-only included). A name reached only through pattern-rule
    /// instantiation is not mentioned, which is what makes the file an
    /// intermediate of its chain.
    pub fn mentioned_explicitly(&self, name: &str) -> bool {
        self.rules.contains_key(name)
            || self.rules.values().any(|r| {
                r.prereqs.iter().chain(r.order_only.iter()).any(|p| p == name)
            })
    }

    /// The rule that makes a target, with what the `%` of a pattern rule stands
    /// for in its name: an explicit rule first, then the first of the pattern
    /// rules its name fits ([`MakeModel::pattern_rules_for`]). An explicit rule
    /// that gives prerequisites and no recipe adds them to the first pattern rule
    /// that gives one ([`MakeModel::joined_rules`]).
    pub fn rule_for<'a>(&'a self, target: &str) -> Option<(&'a Rule, Option<Stem>)> {
        let ruled = self.ruled_name(target);
        let name = ruled.as_deref().unwrap_or(target);
        if let Some(first) = self.joined_rules(name).first() {
            return Some((&first.rule, Some(first.stem.clone())));
        }
        if let Some(r) = self.rules.get(name) {
            return Some((r, None));
        }
        self.pattern_rules_for(target).into_iter().next().map(|(rule, stem)| (rule, Some(stem)))
    }

    /// The pattern rules `name` is of the shape of, in the order make takes
    /// them: the shortest stem first, and of stems of one length the rule that
    /// is defined first. A pattern with no `/` fits a name in any folder by its
    /// last part. One that is `%` alone, with one colon, is for the names no other
    /// pattern fits. A phony name is no file, and no pattern rule is for it.
    pub(super) fn pattern_rules_for(&self, name: &str) -> Vec<(&Rule, Stem)> {
        if self.phony.contains(name) {
            return Vec::new();
        }
        let mut fits: Vec<(&Rule, &String, Stem)> = self
            .pattern_rules
            .iter()
            .flat_map(|rule| rule.targets.iter().filter_map(move |t| Some((rule, t, Stem::of(t, "%", name)?))))
            .collect();
        // One a plan file states for one name makes no other.
        let of_another = |rule: &Rule| rule.stated.as_ref().and_then(|stated| stated.only_for.as_ref()).is_some_and(|one| one != name);
        fits.retain(|(rule, _, _)| !of_another(rule));
        // One a plan file has no rule in as it is written makes no name another does.
        let has_a_rule = |rule: &Rule| rule.stated.as_ref().is_none_or(|stated| stated.has_a_rule);
        if fits.iter().any(|(rule, _, _)| has_a_rule(rule)) {
            fits.retain(|(rule, _, _)| has_a_rule(rule));
        }
        // One that gives prerequisites and no recipe makes no name.
        let needs_something = |rule: &Rule| !(rule.prereqs.is_empty() && rule.order_only.is_empty());
        fits.retain(|(rule, _, _)| !rule.recipe.is_empty() || !needs_something(rule) || self.states(rule));
        let for_any_name = |rule: &Rule, pattern: &str| pattern == ANY_NAME && !rule.double_colon;
        if fits.iter().any(|(_, pattern, _)| *pattern != "%") {
            fits.retain(|(rule, pattern, _)| !for_any_name(rule, pattern));
        }
        fits.retain(|(rule, pattern, _)| {
            !for_any_name(rule, pattern) || !self.names_of_a_kind(rule).iter().any(|kind| Stem::of(kind, "%", name).is_some())
        });
        fits.sort_by_key(|(_, _, stem)| stem.whole().len());
        fits.into_iter().map(|(rule, _, stem)| (rule, stem)).collect()
    }

    /// The names `mirror-<id>` that a rule needs beside the rule for that mirror. Such a
    /// name is a target like any other, whose recipe runs for whatever needs it.
    pub(crate) fn mirrors_others_need(&self) -> &std::collections::HashSet<String> {
        self.mirrors_others_need.get_or_init(|| {
            let names: std::collections::BTreeSet<&String> = self
                .rules
                .keys()
                .chain(&self.phony)
                .filter(|name| name.len() > "mirror-".len() && name.starts_with("mirror-"))
                .collect();
            let mut needed = std::collections::HashSet::new();
            if names.is_empty() {
                return needed;
            }
            let dir = self.expand("$(MIRRORDIR)");
            let dir = if dir.trim().is_empty() { "mirror" } else { dir.trim() };
            let is_its_own = |target: &str, name: &str| {
                crate::build::same_path(target, &format!("{dir}/{}.owl", &name["mirror-".len()..]))
            };
            let explicit = self.rules.iter().filter(|(target, _)| !declares_about_targets(target));
            let by_pattern = self.pattern_rules.iter().flat_map(|rule| rule.targets.iter().map(move |t| (t, rule)));
            for (target, rule) in explicit.chain(by_pattern) {
                let of_a_pattern = is_pattern(target);
                let mut autos = Autos::default();
                autos.set("@", target);
                for need in rule.prereqs.iter().chain(&rule.order_only) {
                    // What a second expansion gives a pattern rule is known for one of its
                    // targets, and not for the rule.
                    let need = match need.contains('$') && !self.is_a_name_with_a_dollar(need) {
                        true if of_a_pattern => continue,
                        true => self.expand_prerequisites(need, &autos, target),
                        false => need.clone(),
                    };
                    for need in need.split_whitespace().filter(|need| need.starts_with("mirror-")) {
                        for name in &names {
                            // The stem a pattern has where its prerequisite is the name.
                            let stem = match of_a_pattern && is_pattern(need) {
                                true => match_pattern(need, name),
                                false => (need == *name).then(String::new),
                            };
                            if stem.is_some_and(|stem| !is_its_own(&percent_replaced(target, &stem), name)) {
                                needed.insert(name.to_string());
                            }
                        }
                    }
                }
            }
            needed
        })
    }

    /// The patterns whose names say what kind of file they are, and that no `rule` for any
    /// name at all makes though no pattern rule is for them: each suffix the build knows
    /// ([`Suffixes`]), what the rules every make has make of its own accord, and each pattern
    /// a line says no more of (`%.log:`). A plan file states them itself.
    pub(super) fn names_of_a_kind(&self, rule: &Rule) -> Vec<String> {
        if let Some(stated) = &rule.stated {
            return stated.not_for.clone();
        }
        let mut kinds: Vec<String> = Vec::new();
        let without_rules = self.is_without_built_in_rules();
        match &self.suffixes {
            Suffixes::Known if without_rules => {}
            Suffixes::Known => kinds.extend(KNOWN_SUFFIXES.split(' ').map(|suffix| format!("%{suffix}"))),
            Suffixes::Listed(listed) => kinds.extend(listed.iter().map(|suffix| format!("%{suffix}"))),
        }
        if !without_rules {
            kinds.extend(["%.out", "%.c", "%.tex"].map(str::to_string));
        }
        let says_no_more = |rule: &&Rule| rule.recipe.is_empty() && rule.prereqs.is_empty() && rule.stated.is_none();
        kinds.extend(self.pattern_rules.iter().filter(says_no_more).flat_map(|rule| rule.targets.iter().cloned()));
        let mut seen = std::collections::HashSet::new();
        kinds.retain(|kind| kind != ANY_NAME && seen.insert(kind.clone()));
        kinds
    }

    /// Whether the configuration has its runs do without the rules every make has
    /// (`MAKEFLAGS += -r`).
    fn is_without_built_in_rules(&self) -> bool {
        let Some(flags) = self.vars.get("MAKEFLAGS").filter(|_| !self.command_line_vars.contains("MAKEFLAGS")) else {
            return false;
        };
        flags.value.split_whitespace().enumerate().any(|(at, word)| match word.strip_prefix("--") {
            Some(option) => option == "no-builtin-rules",
            None => {
                let letters = word.strip_prefix('-').or_else(|| (at == 0).then_some(word)).unwrap_or("");
                letters.chars().all(|c| c.is_ascii_alphabetic()) && letters.contains('r')
            }
        })
    }

    /// The pattern rules for any name at all, which are used for a name no other
    /// pattern fits.
    pub(super) fn rules_for_any_name(&self) -> impl Iterator<Item = &Rule> {
        self.pattern_rules.iter().filter(|rule| !rule.double_colon && rule.targets.iter().any(|t| t == ANY_NAME))
    }

    /// Whether `rule` stands for a target a plan file states whole, whose steps
    /// are the file's and no recipe.
    fn states(&self, rule: &Rule) -> bool {
        rule.targets.iter().any(|t| self.stated.contains(t))
    }

    /// The ways a pattern rule makes `target`, whose own rules give it
    /// prerequisites and no recipe, in the order they are tried. None for any
    /// other target.
    pub(super) fn joined_rules(&self, target: &str) -> &[Joined] {
        self.joined.get(target).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The pattern rules that make `name`, each with the rule to plan it by and
    /// what its `%` stands for: that rule itself, or, where the name has a rule of
    /// its own that gives no recipe, the two joined.
    pub(super) fn made_by_patterns(&self, name: &str) -> Vec<(&Rule, &Rule, Stem)> {
        if self.rules.contains_key(name) {
            return self
                .joined_rules(name)
                .iter()
                .map(|way| (&self.pattern_rules[way.by], &way.rule, way.stem.clone()))
                .collect();
        }
        self.pattern_rules_for(name).into_iter().map(|(rule, stem)| (rule, rule, stem)).collect()
    }

    /// [`MakeModel::made_by_patterns`], for a name that something made by the pattern rules
    /// `using` needs. As in make, none of those is used again on the way to what it needs, and
    /// a rule for any name at all (`%: %.gen`) makes nothing a pattern rule needs: a chain of
    /// pattern rules has an end, whatever they are.
    ///
    /// A name the configuration spells out ([`MakeModel::is_named`]) is one make looks for
    /// afresh, with none of them in use.
    pub(super) fn made_by_patterns_beneath(&self, name: &str, using: &[&Rule]) -> Vec<(&Rule, &Rule, Stem)> {
        let mut ways = self.made_by_patterns(name);
        if !using.is_empty() {
            let for_any_name = |rule: &Rule| self.rules_for_any_name().any(|any| std::ptr::eq(any, rule));
            ways.retain(|(pattern, _, _)| !using.iter().any(|used| std::ptr::eq(*used, *pattern)) && !for_any_name(pattern));
        }
        ways
    }

    /// Settle which targets a pattern rule makes though they have a rule of their
    /// own: one whose rules give it prerequisites and no recipe is made by a
    /// pattern rule its name fits, whose recipe then has those prerequisites after
    /// the pattern rule's own. A phony name is no file and no pattern rule is for
    /// it, a rule whose recipe is empty (`target: ;`) has one, and a target a plan
    /// file states whole is made as the file says. Of several rules each is one that a
    /// pattern rule may give a recipe.
    ///
    /// Asked once, when every rule has been read.
    pub(super) fn join_pattern_rules(&mut self) {
        let mut joined = HashMap::new();
        for (target, own) in &self.rules {
            if !own.recipe.is_empty()
                || !own.several.is_empty()
                || self.phony.contains(target)
                || self.stated.contains(target)
                || self.made_by.contains_key(target)
                || declares_about_targets(target)
            {
                continue;
            }
            let mut ways: Vec<Joined> = Vec::new();
            for (rule, stem) in self.pattern_rules_for(target) {
                let Some(by) = self.pattern_rules.iter().position(|r| std::ptr::eq(r, rule)) else { continue };
                let fits = |t: &&String| Stem::of(t, "%", target).as_ref() == Some(&stem);
                let Some(pattern) = rule.targets.iter().find(fits) else { continue };
                if (rule.recipe.is_empty() && !self.states(rule)) || self.never_used(by, pattern) {
                    continue;
                }
                ways.push(Joined { rule: rule.with_own(own), stem, by });
            }
            if !ways.is_empty() {
                joined.insert(target.clone(), ways);
            }
        }
        self.joined = joined;
    }

    /// Whether no rule is for `name` but pattern rules for names in no folder,
    /// which it fits by its last part: `sub/diffr-x` and `diffr-%`. It may as
    /// well be a file of the repository.
    pub(super) fn fits_by_its_last_part(&self, name: &str) -> bool {
        !self.rules.contains_key(name)
            && self.pattern_rules_for(name).first().is_some_and(|(rule, _)| {
                rule.targets.iter().any(|t| Stem::by_the_last_part(t, "%", name))
            })
    }

    /// Whether no rule is for `name` but those for any name (`%: %.gen`), or one of
    /// those comes first.
    pub(super) fn fits_as_any_name(&self, name: &str) -> bool {
        !self.rules.contains_key(name)
            && self.pattern_rules_for(name).first().is_some_and(|(rule, _)| rule.targets.iter().any(|t| t == "%"))
    }

    /// The pattern rules `name` is of the shape of that may make it, for some files there
    /// are ([`MakeModel::pattern_rules_for`], [`MakeModel::never_used`]).
    pub(super) fn pattern_rules_that_may_make(&self, name: &str) -> Vec<(&Rule, Stem)> {
        let mut fits = self.pattern_rules_for(name);
        fits.retain(|(rule, stem)| {
            let at = self.pattern_rules.iter().position(|r| std::ptr::eq(r, *rule));
            let pattern = rule.targets.iter().find(|t| Stem::of(t, "%", name).as_ref() == Some(stem));
            !at.zip(pattern).is_some_and(|(at, pattern)| self.never_used(at, pattern))
        });
        fits
    }

    /// Whether the `nth` pattern rule makes no name by `pattern`, whatever files
    /// there are and whatever switches a run gives: a rule defined before it for
    /// the same pattern needs no file that it does not need too.
    pub(super) fn never_used(&self, nth: usize, pattern: &str) -> bool {
        let needs = |rule: &Rule| -> std::collections::BTreeSet<String> {
            let of_the_name = |p: &&String| is_pattern(p) || !self.is_named_under_every_switch(p);
            rule.prereqs.iter().chain(&rule.order_only).filter(of_the_name).cloned().collect()
        };
        let wanted = needs(&self.pattern_rules[nth]);
        self.pattern_rules[..nth]
            .iter()
            .filter(|earlier| !earlier.recipe.is_empty() && earlier.targets.iter().any(|t| t == pattern))
            .any(|earlier| needs(earlier).is_subset(&wanted))
    }

    /// Whether the configuration names `file` outside the pattern rules, so that
    /// a rule that needs it can be used whether or not it is there yet: as a
    /// phony target, or in an explicit rule.
    pub(super) fn is_named(&self, file: &str) -> bool {
        self.phony.contains(file) || self.mentioned_explicitly(file)
    }

    /// Whether the configuration names `file` outside the pattern rules
    /// ([`MakeModel::is_named`]) whichever value a run gives each switch: a rule
    /// that stands inside a conditional names nothing under the other value.
    fn is_named_under_every_switch(&self, file: &str) -> bool {
        self.phony.contains(file)
            || self.rules.iter().any(|(target, rule)| {
                rule.guards.is_empty() && (target == file || rule.prereqs.iter().chain(&rule.order_only).any(|p| p == file))
            })
    }

    /// The target a rule of the configuration states that `name` names,
    /// where `name` stands for the names of a listing: the rule's own reading
    /// of the same pattern. A target made from each name of a pattern is one
    /// target of the plan, however many places of the configuration read the
    /// pattern to name it.
    pub(super) fn ruled_name(&self, name: &str) -> Option<String> {
        use crate::plan::listing;
        if !listing::holds_stand_in(name) || self.rules.contains_key(name) {
            return None;
        }
        let wanted = listing::of_any_reading(name);
        let mut found: Vec<&String> =
            self.rules.keys().filter(|k| listing::holds_stand_in(k) && listing::of_any_reading(k) == wanted).collect();
        found.sort();
        found.first().map(|k| k.to_string())
    }

    /// `rule` with each target it makes from the names of a pattern named as
    /// the rule the configuration already has for those targets names it: one
    /// target a file, however many rules read the pattern to name it, so that
    /// a later rule's recipe replaces the earlier one's and their
    /// prerequisites join. A prerequisite made from the same reading as the
    /// target goes with it.
    fn named_as_ruled(&self, mut rule: Rule) -> Rule {
        use crate::plan::listing;
        let mut readings: Vec<(usize, usize)> = Vec::new();
        for target in &rule.targets {
            let Some(ruled) = self.ruled_name(target) else { continue };
            for (mark, by) in listing::marks(target).iter().zip(listing::marks(&ruled)) {
                readings.push((mark.reading, by.reading));
            }
        }
        if readings.is_empty() {
            return rule;
        }
        for word in rule.targets.iter_mut().chain(&mut rule.prereqs).chain(&mut rule.order_only) {
            *word = listing::remarked(word, &mut |mark| {
                if let Some((_, by)) = readings.iter().find(|(of, _)| *of == mark.reading) {
                    mark.reading = *by;
                }
            });
        }
        rule
    }

    /// Name each prerequisite that stands for the targets of a rule over a
    /// listing as that rule names them ([`MakeModel::ruled_name`]): a target
    /// has one name in every rule, however many places of the configuration
    /// read the pattern to name it.
    pub(super) fn name_prerequisites_as_ruled(&mut self) {
        let named = |words: &[String]| -> Vec<String> {
            words.iter().map(|word| self.ruled_name(word).unwrap_or_else(|| word.clone())).collect()
        };
        let renamed: Vec<(String, Vec<String>, Vec<String>)> = self
            .rules
            .iter()
            .filter(|(_, rule)| {
                rule.prereqs.iter().chain(&rule.order_only).any(|w| crate::plan::listing::holds_stand_in(w))
            })
            .map(|(target, rule)| (target.clone(), named(&rule.prereqs), named(&rule.order_only)))
            .collect();
        let patterned: Vec<(Vec<String>, Vec<String>)> =
            self.pattern_rules.iter().map(|rule| (named(&rule.prereqs), named(&rule.order_only))).collect();
        for (target, prereqs, order_only) in renamed {
            if let Some(rule) = self.rules.get_mut(&target) {
                rule.prereqs = prereqs;
                rule.order_only = order_only;
            }
        }
        for (rule, (prereqs, order_only)) in self.pattern_rules.iter_mut().zip(patterned) {
            rule.prereqs = prereqs;
            rule.order_only = order_only;
        }
    }

    /// Refuse the plan for `what`, which no plan can state.
    pub(super) fn refuse(&self, what: String) {
        self.uncarried.borrow_mut().insert(what);
    }

    /// Refuse `line`, which has a file that is not where a rule names it looked for in
    /// `folders`, where there are any. A plan names each file where it is.
    fn refuse_a_search<'a>(&self, line: &str, mut folders: impl Iterator<Item = &'a str>) {
        if let Some(folder) = folders.next() {
            self.refuse(format!(
                "`{line}`, by which make looks in other folders too for the files that rules name: a plan names each file \
                 where it is, so a rule has to give its folder (`{}/…`)",
                folder.split(':').next().unwrap_or(folder)
            ));
        }
    }

    /// [`MakeModel::refuse_a_search`] for `VPATH`, once every line is read.
    pub(super) fn refuse_a_search_by_vpath(&self) {
        if let Some(var) = self.vars.get("VPATH") {
            self.refuse_a_search(&format!("VPATH = {}", var.value), self.expand("$(VPATH)").split_whitespace());
        }
    }

    /// The options the configuration gives every run of its build: what it assigns
    /// `MAKEFLAGS`, and `-i` where `.IGNORE:` names no target, which make takes for that
    /// option and hands to the makes its recipes start.
    pub(super) fn run_options(&self) -> Vec<crate::plan::RunOption> {
        let mut options = self.options_in_makeflags();
        if self.rules.get(".IGNORE").is_some_and(|ignored| ignored.prereqs.is_empty()) {
            options.push(crate::plan::RunOption::IgnoreErrors);
        }
        options.sort();
        options.dedup();
        options
    }

    /// The options in what the configuration assigns `MAKEFLAGS`. Those that change nothing
    /// of what a build makes (`-s`, `-j`, `--warn-undefined-variables`) are none, and one
    /// that does and that owlmake has not is refused by name, as is a variable given a value
    /// there.
    fn options_in_makeflags(&self) -> Vec<crate::plan::RunOption> {
        let Some(var) = self.vars.get("MAKEFLAGS").filter(|_| !self.command_line_vars.contains("MAKEFLAGS")) else {
            return Vec::new();
        };
        let value = self.settle_parameters(&self.value_anywhere(var), &|| {
            super::gate::Structural::plan_value("$(MAKEFLAGS)")
        });
        // What a command prints may be how many jobs a run has, or how much of the
        // machine, which changes nothing of what a build makes.
        let words = pieces(&value).into_iter().map(|piece| match piece {
            Piece::Text(text) => text.replace(HELD_WORD, " "),
            Piece::Held(_) => HELD_WORD.to_string(),
        });
        let value = words.collect::<String>();
        let how_much = ["-j", "-l", "-O", "--jobs=", "--load-average=", "--max-load=", "--output-sync="];
        let is_known = |word: &&str| !word.contains(HELD_WORD) || how_much.iter().any(|option| word.starts_with(option));
        if crate::plan::listing::holds_stand_in(&value) || !value.split_whitespace().all(|word| is_known(&word)) {
            self.refuse("`MAKEFLAGS`, whose options are known only as a build runs".to_string());
            return Vec::new();
        }
        let (options, without) = crate::cmd::make::options_of_makeflags(&value);
        for word in without {
            self.refuse(format!("`{word}` in `MAKEFLAGS`, which owlmake has no option for"));
        }
        options
    }

    /// What `s` expands to where the plan states the value: a product's name,
    /// a directory, a setting. A command the value holds is answered now.
    ///
    /// The question is the planner's own — whether the configuration names an
    /// edit file, a catalog, a list of products — so a variable `s` itself
    /// names that the configuration never assigns answers with nothing, and
    /// is no parameter the configuration reads. The blanks between the words of the answer
    /// and around it are no part of it.
    pub fn expand(&self, s: &str) -> String {
        let asked = self.without_unassigned(s);
        self.expand_words_for(&asked, &|| super::gate::Structural::plan_value(s))
    }

    /// `s` without the references it makes itself to variables the
    /// configuration never assigns, the target being read for included.
    fn without_unassigned(&self, s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut i = 0;
        while let Some(at) = s[i..].find('$').map(|p| i + p) {
            out.push_str(&s[i..at]);
            match s[at + 1..].chars().next() {
                Some('(' | '{') => {
                    let (inner, end) = read_balanced(s, at + 1);
                    let assigned = self.vars.contains_key(&inner) || self.own.borrow().contains_key(&inner);
                    if assigned || !crate::plan::is_parameter_name(&inner) {
                        out.push_str(&s[at..end]);
                    }
                    i = end;
                }
                Some(c) => {
                    out.push('$');
                    out.push(c);
                    i = at + 1 + c.len_utf8();
                }
                None => {
                    out.push('$');
                    i = at + 1;
                }
            }
        }
        out.push_str(&s[i..]);
        out
    }

    /// As [`expand`](Self::expand), where the value decides the part of the
    /// plan's shape `why` names.
    pub(super) fn expand_for(&self, s: &str, why: &dyn Fn() -> super::gate::Structural) -> String {
        self.settle(&self.expand_inner(s, &Autos::default(), 0), why)
    }

    /// As [`expand_for`](Self::expand_for), where what `s` gives is read word by word.
    pub(super) fn expand_words_for(&self, s: &str, why: &dyn Fn() -> super::gate::Structural) -> String {
        self.settle(&self.expand_names(s, why), why)
    }

    /// What `s` expands to where it is read word by word and decides what `why` names.
    fn expand_names(&self, s: &str, why: &dyn Fn() -> super::gate::Structural) -> String {
        let before = self.names_of_a_rule.replace(why().is_a_list());
        let expanded = self.read_as(true, || self.expand_inner(s, &Autos::default(), 0));
        self.names_of_a_rule.set(before);
        expanded
    }

    /// What a recipe line expands to. No command it names runs: each is held
    /// in the text ([`park`], [`MakeModel::carry`]), the ones its shell would
    /// run between backticks among them.
    fn expand_with(&self, s: &str, autos: &Autos) -> String {
        let alone = autos.given.is_none().then(|| autos.apart());
        let tests = compared_in_tests(s);
        for (name, text, without_blanks) in &tests {
            self.tested_with.borrow_mut().entry(name.clone()).or_default().add(text.clone(), *without_blanks);
        }
        *self.tested.borrow_mut() = tests.into_iter().map(|(name, ..)| name).collect();
        let expanded = self.read_as(true, || self.expand_inner(s, alone.as_ref().unwrap_or(autos), 0));
        self.tested.borrow_mut().clear();
        self.hold_backticks(&expanded)
    }

    /// What `$(eval TEXT)` does in a recipe: TEXT is expanded, and each line of what
    /// that gives is read as a line of the configuration. One that assigns a
    /// variable gives it that value for what stands after it, in the rest of its
    /// own line and in the lines of the recipe below it, as a line of the
    /// configuration would: a line that gives the target a variable of its own
    /// goes before it, and so does a command line, unless it says `override`.
    ///
    /// All of a recipe's lines are expanded before the first of them runs, so the
    /// value is worked out here, and a command in it is one the build runs as the
    /// recipe starts. What that prints is read again as part of the assignment, and
    /// its capture says so.
    ///
    /// A plan has no other use for one: anything else TEXT may hold is refused by
    /// name, and so is one that no recipe holds.
    fn assign_in_a_recipe(&self, text: &str, autos: &Autos, depth: usize) {
        let refuse = |why: &str| {
            self.refuse(format!("`$(eval {})`{}: {why}", crate::plan::listing::shown(text.trim_end()), match autos.target() {
                Some(target) => format!(" in the recipe of `{}`", crate::plan::stems::spelled(target)),
                None => String::new(),
            }))
        };
        let Some(table) = &autos.given else {
            return refuse("owlmake reads `$(eval …)` in a recipe and nowhere else, so what it states would be lost");
        };
        // The text as it is read, each command it holds standing as one mark: what
        // the command itself is made of is none of the assignment's.
        let mut held: Vec<Held> = Vec::new();
        let expanded = self.read_as(false, || self.expand_inner(text, autos, depth + 1));
        let mut read = String::new();
        for piece in pieces(&expanded) {
            match piece {
                Piece::Text(text) => read.push_str(text),
                Piece::Held(h) => {
                    read.push_str(&format!("{HELD_OPEN}{}{HELD_CLOSE}", held.len()));
                    held.push(h);
                }
            }
        }
        let whole = |text: &str| {
            held.iter().enumerate().fold(text.to_string(), |text, (n, h)| {
                text.replace(&format!("{HELD_OPEN}{n}{HELD_CLOSE}"), &hold(h.kind, &h.key, &h.command))
            })
        };
        // What a stretch of the text beside a command is, the marks of others in it left out.
        let beside = |text: &str| {
            let unmarked = |(n, part): (usize, &'_ str)| match part.split_once(HELD_CLOSE) {
                Some((_, after)) if n > 0 => after.to_string(),
                _ => part.to_string(),
            };
            let said: String = text.split(HELD_OPEN).enumerate().map(unmarked).collect();
            match said.trim().is_empty() || text.ends_with('\\') {
                _ if text.is_empty() => Beside::Nothing,
                true => Beside::Unknown,
                false => Beside::Text,
            }
        };
        for line in read.lines().map(strip_comment).filter(|line| !line.trim().is_empty()) {
            let named = |name: &str| !name.contains(HELD_OPEN) && !crate::plan::listing::holds_stand_in(name);
            let (modifiers, name, op, value) = match variable_line(&line) {
                Some((modifiers, Says::Assigned { name, op, value })) if op != "!=" && named(name) => (modifiers, name, op, value),
                _ => return refuse("a plan has a value for a variable the recipe assigns, and nothing else it may state"),
            };
            if modifiers.contains(&"export") {
                return refuse("it puts the variable in the environment of every recipe run after it (`export`)");
            }
            let given_as_it_runs = |h: &Held| matches!(h.kind, HeldKind::Expanded | HeldKind::Stripped | HeldKind::Chosen);
            for (n, h) in held.iter().enumerate().filter(|(_, h)| given_as_it_runs(h)) {
                let mark = format!("{HELD_OPEN}{n}{HELD_CLOSE}");
                for (at, _) in value.match_indices(&mark) {
                    let assigned = Assigned { before: beside(&value[..at]), after: beside(&value[at + mark.len()..]) };
                    self.read_as_assignment
                        .borrow_mut()
                        .entry(h.key.clone())
                        .and_modify(|read| {
                            *read = Assigned { before: read.before.or(assigned.before), after: read.after.or(assigned.after) }
                        })
                        .or_insert(assigned);
                }
            }
            let value = whole(value);
            let overrides = modifiers.contains(&"override");
            let stands = self.command_line_vars.contains(name)
                || autos.overrides(name)
                || (!overrides && self.stands_above_a_plain_line(name, op, line.trim()));
            let adds_nothing = op == "+=" && value.is_empty();
            if (stands && !overrides) || adds_nothing {
                continue;
            }
            self.ask(name);
            // What the variable holds already, where that is not left to the run.
            let left_to_the_run = self.defaulted.contains(name) || self.recipe_only.contains(name);
            let given = autos.given(name);
            let before = given.clone().or_else(|| self.vars.get(name).filter(|_| !left_to_the_run).cloned());
            let now = |value: &str| self.expand_inner(value, autos, depth + 1);
            // It adds to what a run gives the variable, where nothing else has given it a value:
            // to its default, or to what the environment has. A command line's value stands as
            // it is, but where the line says `override`.
            let adds_to_the_runs = op == "+="
                && match autos.assigned().get(name) {
                    Some(given) => given.told,
                    None => before.is_none() && !self.own.borrow().contains_key(name) && self.is_left_to_a_run(name),
                };
            if adds_to_the_runs && !overrides {
                self.replaced_by_command_line.borrow_mut().insert(name.to_string());
                self.tests.borrow_mut().entry(name.to_string()).or_default();
                if matches!(self.assumed.get(name), Some(crate::plan::Case::Replaced(_))) {
                    continue;
                }
            }
            // What is added to is what the recipes run before this one leave there.
            let taken = match op {
                "+=" if given.is_none() => {
                    self.read_by_the_recipe(name, autos);
                    self.taken(name, true, autos, depth)
                }
                _ => None,
            };
            let variable = match op {
                "?=" if before.is_some() || left_to_the_run || self.own.borrow().contains_key(name) => continue,
                "?=" => return refuse("it gives the variable a value only where the run has none, its environment included"),
                "+=" if taken.is_some() || given.as_ref().is_some_and(|given| takes_a_variable(&given.value)) => {
                    let flavor = given.as_ref().or_else(|| self.vars.get(name)).is_some_and(|variable| variable.simple);
                    // Which flavor the variable has there, and so whether what the
                    // text refers to is read now or where the variable is, is said
                    // by the recipe that assigned it last. So is whether a value
                    // made of it alone is there for a blank to follow.
                    let made_of_it_alone = |given: &Variable| {
                        !pieces(&given.value).iter().any(|piece| matches!(piece, Piece::Text(text) if !text.is_empty()))
                    };
                    if value.contains('$') || given.as_ref().is_some_and(made_of_it_alone) {
                        self.taking.borrow_mut().variables.holds.insert(name.to_string());
                    }
                    let follows = || given.as_ref().map(|given| format!("{} ", given.value)).unwrap_or_default();
                    let added = if flavor { now(&value) } else { value };
                    Variable { value: format!("{}{added}", taken.unwrap_or_else(follows)), simple: flavor, bare: None }
                }
                "+=" if adds_to_the_runs && before.is_none() => {
                    let is_nothing = self.adds_to_nothing(name);
                    let read = match self.vars.contains_key(name) {
                        true => self.value_of_the_builds(name, autos, depth),
                        false => self.unassigned(name),
                    };
                    let mut variable = Variable::recursive(if is_nothing { String::new() } else { read });
                    variable.add(&Variable::recursive(value));
                    variable
                }
                "+=" => {
                    let mut variable = before.unwrap_or_else(|| {
                        let why = || super::gate::Structural::plan_value(&format!("$({name})"));
                        match left_to_the_run || self.vars.contains_key(name) {
                            true => Variable::simple(self.settle_parameters(&self.value_of_the_builds(name, autos, depth), &why)),
                            false => Variable::recursive(self.settle_parameters(&self.unassigned(name), &why)),
                        }
                    });
                    let added = match variable.simple {
                        true => self.simple_variable(&value, &now),
                        false => Variable::recursive(value),
                    };
                    variable.add(&added);
                    variable
                }
                "=" => Variable::recursive(value),
                _ => self.simple_variable(&value, &now),
            };
            self.assigned_by_the_recipe(name, overrides, adds_to_the_runs, autos);
            table.borrow_mut().insert(name.to_string(), AssignedInARecipe { variable, overrides, told: adds_to_the_runs });
        }
    }

    /// Record that the recipe read with `autos` assigns the variable `name`, in
    /// place of a command line's value where it `overrides` one, and as one the plan tells
    /// from that where it is `told`.
    fn assigned_by_the_recipe(&self, name: &str, overrides: bool, told: bool, autos: &Autos) {
        let Some(target) = autos.recipe_of() else { return };
        let mut by_recipes = self.by_recipes.borrow_mut();
        by_recipes.assign.entry(name.to_string()).or_default().insert(target.to_string());
        if !overrides {
            by_recipes.yield_to_a_command_line.insert(name.to_string());
        }
        if !told {
            by_recipes.untold.insert(name.to_string());
        }
    }

    /// Record that the recipe read with `autos`, where it is one, reads the variable
    /// `name`, which none of its lines has assigned.
    fn read_by_the_recipe(&self, name: &str, autos: &Autos) {
        let Some(target) = autos.recipe_of() else { return };
        self.by_recipes.borrow_mut().read.entry(name.to_string()).or_default().insert(target.to_string());
    }

    /// Whether a recipe of one of `targets` is run besides that of `target`: that of
    /// another, of another name where `target` stands for several, or of another of the
    /// rules `target` has.
    fn others_than(&self, targets: &std::collections::BTreeSet<String>, target: &str) -> bool {
        let stands_for_several = |t: &str| t.contains(crate::plan::stems::MARK) || crate::plan::listing::holds_stand_in(t);
        targets.iter().any(|t| t != target || stands_for_several(t) || self.is_run_rule_by_rule(t))
    }

    /// Whether `target` has several rules of which each is run for reasons of its own. Rules
    /// that need nothing are all run each time.
    pub(super) fn is_run_rule_by_rule(&self, target: &str) -> bool {
        self.rules.get(target).filter(|rule| !rule.several.is_empty()).is_some_and(|rule| {
            !rule.prereqs.is_empty()
                || !rule.order_only.is_empty()
                || (rule.several.iter().any(|one| one.recipe.is_empty()) && self.a_pattern_gives_a_recipe(target))
        })
    }

    /// Whether a pattern rule may give a recipe to a rule for `target` that has none.
    pub(super) fn a_pattern_gives_a_recipe(&self, target: &str) -> bool {
        self.pattern_rules_for(target).iter().any(|(rule, _)| !rule.recipe.is_empty() || self.states(rule))
    }

    /// The variables one recipe of the configuration assigns (`$(eval NAME := …)`)
    /// and another reads, as far as its recipes have been read. A recipe that reads
    /// one is read with it as what the run has ([`HeldKind::Given`]), which every
    /// recipe has to be: they are read again under what this gives.
    ///
    /// A recipe reads its own variables only once in a run. A pattern's is run for
    /// every name of its shape, and what it assigns for one it reads for the next.
    pub(super) fn handed_over(&self) -> HandedOver {
        let by_recipes = self.by_recipes.borrow();
        let mut handed = self.handed.clone();
        for (name, by) in &by_recipes.assign {
            let mut to = by_recipes.read.get(name).cloned().unwrap_or_default();
            let holds = |read: &String| read == name || self.made_of(read, name);
            for (_, there) in by_recipes.read_by_a_shell.iter().filter(|(read, _)| holds(read)) {
                to.extend(there.iter().cloned());
            }
            if by_recipes.read_by_a_process.iter().any(holds) {
                to.extend(by_recipes.start_a_process.iter().cloned());
            }
            if to.iter().any(|target| self.others_than(by, target)) {
                let passing = handed.entry(name.clone()).or_default();
                passing.by.extend(by.iter().cloned());
                passing.to.extend(to.iter().cloned());
            }
        }
        handed
    }

    /// Whether the recipe of `target`, of something owlmake makes with an engine of its
    /// own, reads the variable `name`. An engine starts no program that would read it in
    /// its environment; a download goes through the proxy that names.
    pub(super) fn an_engines_recipe_reads(&self, target: &str, name: &str) -> bool {
        let by_recipes = self.by_recipes.borrow();
        let holds = |read: &String| read == name || self.made_of(read, name);
        let mut proxies = by_recipes.read_by_a_process.iter().filter(|read| read.to_ascii_lowercase().ends_with("_proxy"));
        by_recipes.read.get(name).is_some_and(|to| to.contains(target))
            || by_recipes.read_by_a_shell.iter().any(|(read, to)| to.contains(target) && holds(read))
            || (by_recipes.start_a_process.contains(target) && proxies.any(holds))
    }

    /// Whether the recipe of `target` gives a variable to the recipes run after it
    /// ([`MakeModel::handed_over`]).
    pub(super) fn gives_a_variable(&self, target: &str) -> bool {
        use crate::plan::stems::MARK;
        let names = |named: &String| {
            crate::plan::listing::same_prerequisite(named, target)
                || (named.contains(MARK) && Stem::of(named, MARK, target).is_some())
        };
        self.handed.values().any(|passing| passing.by.iter().any(names))
    }

    /// What the environment of the recipe of `target`, read with `autos`, holds of the
    /// variables recipes assign ([`Step::Export`]): each whose value is what a recipe
    /// assigns, or is made of that, as it is once the recipe's lines have been read. They
    /// are the ones the configuration exports, and those that stand in the place of one
    /// the run's environment has ([`crate::plan::Exported::replaces`]) where a process
    /// reads it: `named`, which the recipe's lines have their shells read, and, where the
    /// recipe `starts_a_process`, each one a process is known to read. The commands that
    /// make a value join `captures`.
    pub(super) fn environment_recipes_assign(
        &self,
        target: &str,
        named: std::collections::BTreeSet<String>,
        starts_a_process: bool,
        autos: &Autos,
        captures: &mut Captures,
    ) -> std::collections::BTreeMap<String, crate::plan::Exported> {
        for name in &named {
            let mut by_recipes = self.by_recipes.borrow_mut();
            by_recipes.read_by_a_shell.entry(name.clone()).or_default().insert(target.to_string());
        }
        if starts_a_process {
            let first = self.names_a_process_has.get().is_none();
            let names = self.names_a_process_has();
            let mut by_recipes = self.by_recipes.borrow_mut();
            by_recipes.start_a_process.insert(target.to_string());
            if first {
                by_recipes.read_by_a_process.extend(names.iter().cloned());
            }
        }
        let assigned: Vec<String> = self.by_recipes.borrow().assign.keys().chain(self.handed.keys()).cloned().collect();
        if assigned.is_empty() {
            return Default::default();
        }
        let mut read = named;
        if starts_a_process {
            read.extend(self.names_a_process_has().iter().cloned());
        }
        let of_a_recipe = |name: &String| {
            assigned.iter().any(|one| one == name || self.made_of(name, one))
                && !self.own.borrow().contains_key(name)
                && self.exports.get(name) != Some(&false)
                && !matches!(name.as_str(), "MAKE" | "SHELL" | "MAKEFLAGS")
        };
        let value = |name: String| {
            // What a command line gives it stands in the environment by itself.
            let its_own = self.taking.borrow().its_own.get(&name).cloned();
            let value = self.named_value(&name, autos, 0);
            if autos.given(&name).is_some() {
                let mut taking = self.taking.borrow_mut();
                match its_own {
                    Some(value) => taking.its_own.insert(name.clone(), value),
                    None => taking.its_own.remove(&name),
                };
            }
            let value = self.written(&value, captures, Some(target));
            let overrides = self.overriding.contains(&name) || autos.overrides(&name);
            let replaces = !self.exports_where_assigned(&name);
            (name, crate::plan::Exported::Made { value, commands: Vec::new(), overrides, replaces })
        };
        read.into_iter().filter(of_a_recipe).collect::<Vec<_>>().into_iter().map(value).collect()
    }

    /// Hold each parameter that no recipe reads but the one that assigns it to its
    /// default, once every recipe has been read. A command line's value stands in place
    /// of the one the recipe assigns, which the steps hold, and the plan is written
    /// under none. One that a recipe only adds to is told from that. Of one that passes
    /// between recipes each target says what its steps hold ([`ReadingARecipe::done`]).
    pub(super) fn fix_what_recipes_assign(&self) {
        let by_recipes = self.by_recipes.borrow();
        let fixed = |name: &&String| self.params.borrow().contains_key(*name) && !self.handed.contains_key(*name);
        for name in by_recipes.untold.iter().filter(fixed).collect::<Vec<_>>() {
            self.fix_parameter(name);
        }
    }

    /// Record that the recipe read with `autos` reads the variable `name` as `value`,
    /// which it has assigned it, where the variable passes between recipes: a command
    /// line that names it another gives the recipe that.
    fn read_as_the_recipe_assigns_it(&self, name: &str, value: &str, autos: &Autos) {
        let is_told = autos.assigned().get(name).is_some_and(|given| given.told);
        if autos.recipe_of().is_none() || !self.handed.contains_key(name) || autos.overrides(name) || is_told {
            return;
        }
        let value = self.stated_value(value);
        let its_own = &mut self.taking.borrow_mut().its_own;
        let held = its_own.entry(name.to_string()).or_insert_with(|| value.clone());
        // One line may read it as another value than the next.
        if *held != value {
            *held = None;
        }
    }

    /// The value of the variable `name`, `and_a_blank` where it has one, as the
    /// recipe read with `autos` takes it from the recipes run before it: `None`
    /// where no other recipe assigns it.
    fn taken(&self, name: &str, and_a_blank: bool, autos: &Autos, depth: usize) -> Option<String> {
        let target = autos.recipe_of()?;
        self.handed.get(name).filter(|handed| self.others_than(&handed.by, target))?;
        self.read.borrow_mut().insert(name.to_string());
        let key = format!("{name}{}", if and_a_blank { " " } else { "" });
        let default = match self.left_to_the_run(name) && crate::plan::is_parameter_name(name) {
            true => hold(HeldKind::Param, name, ""),
            false => self.value_of_the_configurations(name, autos, depth),
        };
        Some(hold(HeldKind::Given, &key, &default))
    }

    /// Begin to read the recipe of `target`: what its lines, read until
    /// [`ReadingARecipe::done`], take from other recipes is kept.
    pub(super) fn read_a_recipe<'a>(&'a self, target: &'a str) -> ReadingARecipe<'a> {
        let taking = Taking { not_written_as: Some(Default::default()), ..Default::default() };
        ReadingARecipe { make: self, target, before: self.taking.replace(taking) }
    }

    /// Whether expanding `text` runs an `$(eval …)`: it holds one, or reads a
    /// variable whose text does.
    pub(super) fn holds_an_eval(&self, text: &str) -> bool {
        let holds = |text: &str| text.contains("$(eval") || text.contains("${eval");
        let reads = |name: &str| refers_to(text, name) || text.contains(&format!("call {name}"));
        holds(text) || self.vars.iter().any(|(name, variable)| !variable.simple && holds(&variable.value) && reads(name))
    }

    /// Whether a rule of its own makes `file`. Whether a pattern rule does is the files'
    /// to say, and they are read when a build runs ([`MakeModel::may_make`]).
    fn makes(&self, file: &str) -> bool {
        !self.phony.contains(file) && self.rules.get(file).is_some_and(|r| !r.recipe.is_empty())
    }

    /// Whether a rule makes `file`, or a pattern rule does where the files it makes it from
    /// are there.
    fn may_make(&self, file: &str) -> bool {
        // One for every name is for a file only where nothing else is known of it.
        let for_any_name = |rule: &Rule, stem: &Stem| stem.whole() == file && !rule.double_colon;
        self.makes(file)
            || self.pattern_rules_for(file).iter().any(|(rule, stem)| !rule.recipe.is_empty() && !for_any_name(rule, stem))
    }

    /// Whether `cmd` names a file a rule of this configuration makes, as one of
    /// its words: `head -1 tmp/n.txt`, `wc -l < tmp/n.txt`, `grep -c x ./tmp/n.txt`.
    /// A word that is a pattern over file names (`tmp/*.txt`) names no one file.
    fn names_made_file(&self, cmd: &str) -> bool {
        shell_words(cmd).any(|w| self.may_make(w))
    }

    /// What this configuration asks for that no plan can state, each named
    /// ([`MakeModel::uncarried`]); and each command answered while the
    /// configuration was read that names a file a rule makes — a rule read
    /// after it, so that the answer was whatever the file held on the day of
    /// the reading.
    pub fn uncarried_reads(&self) -> Vec<String> {
        self.uncarried.borrow().iter().cloned().collect()
    }

    /// Whether the configuration reads the variable `name` anywhere: a
    /// conditional consults it, or a rule, a recipe line or an assignment that
    /// was read expanded it. A switch the configuration never reads decides
    /// nothing in it, whatever value a run gives it.
    pub fn reads_variable(&self, name: &str) -> bool {
        self.cond_vars.contains_key(name)
            || self.switch_vars.contains(name)
            || self.reads.borrow().contains(name)
            || self.params.borrow().contains_key(name)
            || self.engine_switches.borrow().contains(name)
    }

    fn expand_inner(&self, s: &str, autos: &Autos, depth: usize) -> String {
        if depth > 64 || !s.contains('$') {
            return s.to_string();
        }
        let bytes = s.as_bytes();
        let mut out = String::with_capacity(s.len());
        let mut i = 0;
        // What is open at the end of `out`, and how much of that was read for it.
        let as_words = self.as_words.get();
        let mut open: (Option<char>, usize) = (None, 0);
        let mut stands_as_words = |out: &str, after: &str| {
            open = (quote_open_after(open.0, &out[open.1..]), out.len());
            open.0.is_none() && after.chars().next().is_none_or(char::is_whitespace)
        };
        while i < bytes.len() {
            // A command the text holds is the build's to run, and a `$` in it no
            // reference of the configuration.
            if bytes[i] == HELD_OPEN as u8 {
                let end = i + held_length(&s[i..]);
                out.push_str(&s[i..end]);
                i = end;
                continue;
            }
            if bytes[i] == b'$' && i + 1 < bytes.len() {
                let c = bytes[i + 1];
                if c == b'(' || c == b'{' {
                    let (inner, end) = read_balanced(s, i + 1);
                    let as_words = as_words && stands_as_words(&out, &s[end..]);
                    out.push_str(&self.read_as(as_words, || self.eval_ref(&inner, c, autos, depth)));
                    i = end;
                    continue;
                } else if c == b'$' {
                    // `$$` is the escape for a literal `$`, so a single `$`
                    // reaches the shell (e.g. `grep -v '^$$'`, `$$(wc -l …)`).
                    out.push('$');
                    i += 2;
                    continue;
                } else {
                    // `$V` is `$(V)`: a name of one character, automatic or not.
                    let name = s[i + 1..].chars().next().expect("a character follows `$`");
                    let name = name.to_string();
                    let end = i + 1 + name.len();
                    let as_words = as_words && stands_as_words(&out, &s[end..]);
                    out.push_str(&self.read_as(as_words, || self.named_value(&name, autos, depth)));
                    i = end;
                    continue;
                }
            }
            // Everything up to the next `$` or held command is text, copied as it is.
            let ends_the_text = |(_, c): &(usize, char)| matches!(*c, '$' | HELD_OPEN);
            let next = s[i..].char_indices().skip(1).find(ends_the_text).map_or(s.len(), |(p, _)| i + p);
            out.push_str(&s[i..next]);
            i = next;
        }
        out
    }

    /// Evaluate the contents of a `$(...)`, or of what the other bracket `open` opens: a
    /// variable reference, automatic variable, or function call.
    fn eval_ref(&self, inner: &str, open: u8, autos: &Autos, depth: usize) -> String {
        // Detect a function call on the RAW text — do *not* pre-expand, because
        // `foreach` binds a loop variable that its body references.
        if let Some((name, args)) = inner.split_once(char::is_whitespace) {
            let is_a_message = matches!(name, "info" | "warning") && self.messages.borrow().is_some();
            if is_a_message || is_make_function(name) {
                return self.eval_function(name, args, open, autos, depth);
            }
            if looks_like_function_call(name) {
                self.unknown_functions.borrow_mut().insert(name.to_string());
            }
        }
        // Variable reference (the name itself may be computed, e.g. `$($(x))`).
        let name = self.read_as(false, || self.expand_inner(inner, autos, depth + 1));
        if let Some(made) = self.substitution_reference(inner, &name, autos, depth) {
            return made;
        }
        // Which variable a computed name reads is decided while the plan is
        // written, so a parameter the name is made of is held to its default, and
        // what a command or a listing gives is no name a plan can state.
        let name = self.under_the_release(self.settle(&name, &|| super::gate::Structural::variable_name(inner)));
        if crate::plan::listing::holds_stand_in(&name) {
            self.refuse_of_listing(inner, "which variable that is depends on the files");
        }
        if crate::plan::holds_run_reference(&name) {
            self.uncarried.borrow_mut().insert(format!(
                "`$({})`: which variable that is depends on `{name}`, which only a run knows, and a plan states what \
                 the variable holds",
                inner.trim()
            ));
        }
        self.named_value(&name, autos, depth)
    }

    /// What `$(NAME:FROM=TO)` gives: each word of what `$(NAME)` gives with the FROM it
    /// ends in replaced by TO, or, with a `%` in FROM, what `$(patsubst FROM,TO,$(NAME))`
    /// gives. `inner` is what stands between the parentheses and `expanded` what that
    /// expands to. `None` where it is no such reference: it has no `:`, or no `=` after
    /// one, and is the name of a variable.
    fn substitution_reference(&self, inner: &str, expanded: &str, autos: &Autos, depth: usize) -> Option<String> {
        let parts = |text: &str| {
            let (name, change) = text.split_once(':')?;
            let (from, to) = change.split_once('=')?;
            Some((name.to_string(), from.to_string(), to.to_string()))
        };
        // What a command prints says nothing of how the reference is written.
        let written: String = pieces(&self.at_defaults(expanded))
            .into_iter()
            .map(|piece| match piece {
                Piece::Text(text) => text,
                Piece::Held(_) => "",
            })
            .collect();
        parts(&written)?;
        let as_written = parts(expanded).filter(|(name, from, to)| ![name, from, to].into_iter().any(|text| holds_command(text)));
        if let Some((name, from, to)) = as_written {
            let (from, to) = if is_pattern(&from) { (from, to) } else { (format!("%{from}"), format!("%{to}")) };
            let of = self.read_as(true, || self.named_value(&name, autos, depth));
            if let Some(made) = self.made_of_names("patsubst", &[from, to, of], autos) {
                return Some(made);
            }
        }
        let why = || super::gate::Structural::function(inner);
        let (name, from, to) = parts(&self.settle(expanded, &why))?;
        let (from, to) = if is_pattern(&from) { (from, to) } else { (format!("%{from}"), format!("%{to}")) };
        let of = self.settle(&self.read_as(true, || self.named_value(&name, autos, depth)), &why);
        match self.of_the_name("patsubst", &[&from, &to, &of]) {
            OfTheName::AsText => {}
            OfTheName::Value(value) => return Some(value),
            OfTheName::Unstated => self.stem_use(format!("is read by `$({expanded})`")),
        }
        let made = self.of_the_run(inner, &[from, to, of], &|a| self.words_renamed(inner, &a[0], &a[1], &a[2]));
        Some(self.hold_computed(inner, made))
    }

    /// What `$(NAME)` gives, NAME being a name and no text to expand.
    fn named_value(&self, name: &str, autos: &Autos, depth: usize) -> String {
        if let Some(name) = name.strip_suffix(ADDED_TO) {
            return self.default_added_to(name, autos, depth);
        }
        if let Some(v) = autos.get(name) {
            if Self::WORKFLOW_FLAGS.contains(&name) {
                self.engine_switches.borrow_mut().insert(name.to_string());
            }
            return self.automatic(name, v, autos);
        }
        // `$(@D)` and `$(@F)`: the folder of each name an automatic variable
        // gives, with no slash at its end, and the name in that folder.
        let has_parts = |of: &&str| of.chars().count() == 1 && *of != "|" && autos.get(of).is_some();
        if let Some(of) = name.strip_suffix(['D', 'F']).filter(has_parts) {
            let made = if name.ends_with('D') { format!("$(patsubst %/,%,$(dir $({of})))") } else { format!("$(notdir $({of}))") };
            return self.expand_inner(&made, autos, depth + 1);
        }
        if name.contains(EACH_WORD) {
            self.word_told.set(true);
        }
        if crate::plan::stem_values::holds_mark(name) {
            if let Some(value) = self.looked_up(name, autos, depth) {
                return value;
            }
            self.stem_use(format!("names the variable `$({name})`"));
        }
        self.ask(name);
        self.expanding.borrow_mut().push(name.to_string());
        let value = self.variable_named(name, autos, depth);
        self.expanding.borrow_mut().pop();
        value
    }

    /// What the variable `name` is to a reader with these `autos`: the target's own, what a
    /// line of the recipe has assigned, or the build's.
    fn variable_named(&self, name: &str, autos: &Autos, depth: usize) -> String {
        if let Some(value) = self.own_value(name, autos, depth) {
            return value;
        }
        if self.is_kept_from(name, autos) {
            return String::new();
        }
        if let Some(given) = autos.given(name) {
            let read = || self.value_of(&given, autos, depth + 1);
            let value = if autos.overrides(name) { read() } else { self.with_its_blanks(name, read) };
            self.read_as_the_recipe_assigns_it(name, &value, autos);
            // What the value lists, it lists again where it is read. The name the target
            // is made for is that name wherever it stands.
            let of_target: Vec<usize> =
                crate::plan::listing::marks(autos.target().unwrap_or("")).iter().map(|mark| mark.reading).collect();
            return crate::plan::listing::read_again_but(&value, &of_target, &mut || self.next_reading());
        }
        self.value_of_the_builds(name, autos, depth)
    }

    /// What the target being read for has as the value of the variable `name`,
    /// where a line gives it one of its own.
    fn own_value(&self, name: &str, autos: &Autos, depth: usize) -> Option<String> {
        let own = self.own.borrow().get(name).cloned()?;
        self.own_read.borrow_mut().insert(name.to_string());
        if own.added_to_the_runs {
            self.undecided.borrow_mut().insert(format!(
                "a line for a pattern adds to `{name}`, which a recipe that has it made gives a value on a make's command line: \
                 what the two come to depends on what that make made before it"
            ));
        }
        let value = self.as_the_lines_give_it(name, &own, autos, depth);
        let otherwise = own.otherwise.as_ref();
        // What the environment comes to is no plan's where the build assigns the variable
        // below the line, or where the lines for patterns give a default too.
        let is_assigned = self.vars.contains_key(name) && !self.defaulted.contains(name);
        if (own.how.yields && is_assigned) || otherwise.is_some_and(|there| there.how.yields || !own.yields_alone()) {
            self.hold_in_environment(name, crate::plan::HeldInEnvironment::Value);
        }
        // Nor is what a command line comes to where a line for a pattern adds to it.
        if otherwise.is_some_and(|there| there.added_by_a_pattern || there.how.overriding || !self.tells_a_command_line(name)) {
            self.fix_parameter(name);
            return Some(value);
        }
        let told = |there: &&Box<OwnVariable>| own.yields_alone() && !there.how.yields && !is_assigned;
        let Some(otherwise) = otherwise.filter(told) else {
            return Some(match own.yields_alone() {
                // Marked `private`, the line hides from every target what a run gives, and
                // from this one too, which then has no value of its own.
                true if own.how.private && self.private.contains(name) => {
                    let named = |case: &crate::plan::Case| *case != crate::plan::Case::Unnamed;
                    let told = self.told_by_name(name, value);
                    if self.assumed.get(name).is_some_and(named) { String::new() } else { told }
                }
                true => self.told_by_name(name, value),
                false if self.yields_to_a_command_line(name, &own) => self.told_by_a_command_line(name, value),
                false => value,
            });
        };
        // Beside lines for patterns that give the variable, a default of the target's own is
        // told from what a command line gives and from what the environment does.
        let of_a_command_line = self.told_by_a_command_line(name, String::new());
        self.computed.borrow_mut().insert(name.to_string());
        Some(match self.assumed.get(name) {
            Some(crate::plan::Case::Replaced(_)) => of_a_command_line,
            Some(crate::plan::Case::Is(_) | crate::plan::Case::Other) => {
                self.as_the_lines_give_it(name, otherwise, autos, depth)
            }
            Some(crate::plan::Case::Unnamed) | None => value,
        })
    }

    /// The value of `own`, what the lines for the target being read for give it as the
    /// variable `name`.
    fn as_the_lines_give_it(&self, name: &str, own: &OwnVariable, autos: &Autos, depth: usize) -> String {
        let read = || {
            // What is added to follows a blank only where there is something to follow, which
            // of a variable the configuration leaves to its caller is a case of it.
            let first = own.after_the_builds.then(|| {
                let is_kept = self.is_kept_from(name, autos);
                let value = match is_kept {
                    true => String::new(),
                    false => self.value_of_the_builds(name, autos, depth),
                };
                if takes_a_variable(&value) {
                    self.taking.borrow_mut().variables.holds.insert(name.to_string());
                }
                let value = match self.recipe_only.contains(name) {
                    true => self.with_its_blanks(name, || match sole_parameter(&value) {
                        Some(of) if of == name => self.default_made_of_parameters(name).unwrap_or_else(|| self.at_defaults(&value)),
                        _ => self.at_defaults(&value),
                    }),
                    false => value,
                };
                // What an `override` adds to is what a command line gives, where one does and
                // the target has it.
                let value = match own.how.overriding && !is_kept && self.tells_a_command_line(name) {
                    true => self.told_by_a_command_line(name, value),
                    false => value,
                };
                let holds_text = pieces(&value).iter().any(|piece| matches!(piece, Piece::Text(text) if !text.trim().is_empty()));
                match sole_parameter(&value).as_deref() == Some(name) {
                    true if self.adds_to_nothing(name) => String::new(),
                    true => value,
                    false if holds_text => value,
                    false => self.settle_parameters(&value, &|| super::gate::Structural::plan_value(&format!("$({name})"))),
                }
            });
            // A line that adds no text adds no blank either. One is between the value of
            // the build and what the lines give, though they give nothing.
            let parts = own.parts.iter().filter(|part| !part.value.is_empty()).map(|part| {
                crate::plan::listing::read_again(&self.value_of(part, autos, depth + 1), &mut || self.next_reading())
            });
            let given = parts.collect::<Vec<_>>().join(" ");
            match first.filter(|first| !first.is_empty()) {
                Some(first) => format!("{first} {given}"),
                None => given,
            }
        };
        // An `override` has its blank whatever a run gives the variable.
        if own.how.overriding { read() } else { self.with_its_blanks(name, read) }
    }

    /// Whether a value a run's command line gives the variable `name` stands in the place
    /// of `own`, the one a target has. One from the environment does not. What it comes to
    /// where a line for a pattern adds to the variable depends on how many of the targets
    /// above this one the pattern fits, which no plan says.
    pub(super) fn yields_to_a_command_line(&self, name: &str, own: &OwnVariable) -> bool {
        !own.how.overriding && !own.added_by_a_pattern && self.tells_a_command_line(name)
    }

    /// Whether a plan may tell a value a run's command line gives the variable `name` from
    /// one the configuration gives it.
    fn tells_a_command_line(&self, name: &str) -> bool {
        crate::plan::is_parameter_name(name)
            && !self.overriding.contains(name)
            && !self.command_line_vars.contains(name)
            && !self.cond_vars.contains_key(name)
            && !self.untold.borrow().contains(name)
            && !Self::is_run_input(name)
            && !matches!(name, crate::plan::LAUNCHER | "MAKE" | "SHELL")
    }

    /// What the variable `name` is for a target no line gives one of its own: in a
    /// recipe, what the recipes run before it have left it as.
    fn value_of_the_builds(&self, name: &str, autos: &Autos, depth: usize) -> String {
        self.read_by_the_recipe(name, autos);
        match self.taken(name, false, autos, depth) {
            Some(taken) => taken,
            None => self.value_of_the_configurations(name, autos, depth),
        }
    }

    /// What the release version or the day (`name`, which `var` gives a value) is where the
    /// configuration takes its value as it is read, in an immediate assignment, a target's
    /// name or a prerequisite: the run's, which the plan refers to, or the value it has
    /// there, which the plan is held to ([`Under::release_as_read`]). One that is nothing
    /// there is what a variable the configuration does not assign is.
    fn read_of_the_run(&self, name: &str, var: Option<&Variable>, autos: &Autos, depth: usize) -> String {
        self.takes_the_release.set(true);
        if var.is_none() {
            self.inputs_read_above.borrow_mut().insert(name.to_string());
        }
        let whole = var.map_or_else(String::new, |var| self.read_whole(|| self.value_anywhere(var)));
        let value = whole.trim().to_string();
        let is_compared = self.comparing.borrow().iter().any(|(compared, _)| compared == name);
        if !is_compared {
            self.inputs_read.borrow_mut().entry(name.to_string()).or_default().insert(shown(&value));
        }
        if self.release_as_read {
            self.hold_to(name, &value);
            return value;
        }
        match value.is_empty() {
            true => self.unassigned(name),
            false => {
                let refers = the_runs(name, &whole);
                let read = || self.value_of(&refers, autos, depth + 1);
                // A conditional tells the value by its blank in every resolution.
                if is_compared { read() } else { self.with_its_blanks(name, read) }
            }
        }
    }

    /// `text`, which decides part of the plan's shape, with the release version and the day
    /// it refers to as the configuration gives each: the plan is written under those, and a
    /// run that names another is refused.
    fn under_the_release(&self, text: String) -> String {
        self.release_in(text, &|name, value| self.hold_to(name, value))
    }

    /// `text` with the values the configuration gives the release version and the day in
    /// place of what refers to them. `met` is told of each there is.
    fn release_in(&self, text: String, met: &dyn Fn(&str, &str)) -> String {
        let mut text = text;
        for (name, reference) in REFERENCES_TO_THE_RELEASE {
            if text.contains(reference) {
                let value = self.value_of_input(name);
                met(name, &value);
                text = text.replace(reference, &value);
            }
        }
        text
    }

    /// The value the configuration gives the release version (`VERSION`) or the day
    /// (`TODAY`) where it stands now, which may be made of the day or of what a command
    /// prints.
    fn value_of_input(&self, name: &str) -> String {
        self.value_of_input_as_it_is(name).trim().to_string()
    }

    /// As [`value_of_input`](Self::value_of_input), with the blanks around it, which a
    /// conditional reads.
    fn value_of_input_as_it_is(&self, name: &str) -> String {
        match self.vars.get(name) {
            _ if self.release_is_bound && name == "TODAY" => self.day_default.clone(),
            _ if self.release_is_bound => self.version_default.clone(),
            Some(var) => self.read_whole(|| self.value_anywhere(var)),
            None => String::new(),
        }
    }

    /// Record that part of the plan is decided under `value` for `name`, an input of every
    /// run. One a conditional tests is recorded with what it tests.
    fn hold_to(&self, name: &str, value: &str) {
        self.inputs_held.borrow_mut().insert(name.to_string());
        if !self.cond_vars.contains_key(name) {
            let mut params = self.params.borrow_mut();
            let parameter = params.entry(name.to_string()).or_default();
            parameter.default = value.to_string();
            parameter.fixed = true;
        }
    }

    /// What the variable `name` is as the configuration leaves it, or as the run
    /// gives it.
    fn value_of_the_configurations(&self, name: &str, autos: &Autos, depth: usize) -> String {
        self.read.borrow_mut().insert(name.to_string());
        self.looked_up.borrow_mut().insert(name.to_string());
        match self.vars.get(name) {
            var if Self::is_run_input(name) && !self.release_is_bound => self.read_of_the_run(name, var, autos, depth),
            Some(var) => {
                if !self.reads.borrow().contains(name) {
                    self.reads.borrow_mut().insert(name.to_string());
                }
                if name == crate::plan::DEFAULT_GOAL {
                    self.goals_read.borrow_mut().insert(var.value.clone());
                }
                let compared = self.comparing.borrow().iter().find(|(n, _)| n == name).map(|(_, exactly)| *exactly);
                let read = || self.value_of(var, autos, depth + 1);
                if self.stops_by_default(name, var) {
                    use crate::plan::Case;
                    let is_named = matches!(self.assumed.get(name), Some(Case::Is(_) | Case::Other | Case::Replaced(_)));
                    let by_a_line = self.reads_its_lines.get();
                    if !is_named && by_a_line {
                        self.asked_by_the_line.borrow_mut().push(name.to_string());
                    }
                    let stopped = (!is_named).then(read);
                    return stopped.filter(|_| !by_a_line).unwrap_or_else(|| hold(HeldKind::Param, name, ""));
                }
                // A blank that no conditional tells the value by shows nowhere there.
                let value = match compared == Some(false) || self.left_to_the_run(name) {
                    true => self.read_whole(read),
                    false => self.with_its_blanks(name, read),
                };
                if let Some(read) = self.read_by_a_conditional.borrow_mut().as_mut() {
                    read.insert(name.to_string(), value.trim().to_string());
                } else if self.reads_its_lines.get() {
                    self.read_early.borrow_mut().entry(name.to_string()).or_default().insert(value.trim().to_string());
                }
                let compared = compared.is_some();
                let tested = depth == 0 && self.tested.borrow().iter().any(|n| n == name);
                if !compared && !tested && self.taken.borrow_mut().insert(name.to_string()) {
                    // A text that lines make of what a run gives (`V += 2`) is the one it is by
                    // default. In the build of a case of another parameter no plan says so: that
                    // parameter is held to its default, and a run may give this one any value.
                    let text = value.trim_start();
                    let text = if self.assumed.is_empty() { self.at_defaults(text) } else { text.to_string() };
                    self.held.borrow_mut().entry(name.to_string()).or_default().insert(text);
                }
                // Each reference to a variable is a place of its own: what the
                // value lists, it lists again there.
                let value = crate::plan::listing::read_again(&value, &mut || self.next_reading());
                // The names of a listing that a recipe gives the variable are held
                // as `$^` is, which it gives them with: the recipe line they come to
                // stand in decides how a plan says so.
                if self.command_line_vars.contains(name) && unheld_stand_in(&value) {
                    return hold(HeldKind::Computed, &format!("$({name})"), &value);
                }
                if self.left_to_the_run(name) {
                    // What its default is, and whether one stands for each reading, is so
                    // of the whole value.
                    let given = self.read_whole(|| self.read_parameter(name, value.clone(), Some(var)));
                    // The text a run that names none has is read with the blank it ends with, or
                    // without, as any other value is.
                    return if given == value { self.with_its_blanks(name, read) } else { given };
                }
                match self.replaced_by_a_command_line(name) {
                    true => self.told_by_a_command_line(name, value),
                    false => value,
                }
            }
            None => self.unassigned(name),
        }
    }

    /// What `read` gives, the value of the variable `name`, which a step is given and a
    /// command line that names the variable replaces: recorded where it holds a blank that a
    /// value was written with and that may show ([`MakeModel::ending_blanks`]), and without
    /// each where this resolution reads the variable so ([`Under::without_blanks`]).
    fn with_its_blanks(&self, name: &str, read: impl Fn() -> String) -> String {
        let is_given = self.command_line_vars.contains(name) && !Self::is_run_input(name);
        let stands = is_given || self.overriding.contains(name);
        if self.bare.get() || (!stands && self.without_blanks.contains(name)) {
            return self.read_bare(read);
        }
        let before = self.blanks_read.get();
        let value = read();
        // One that a reference to nothing leaves (`a $(EMPTY)`) is stated with the value.
        let is_left = self.blanks_read.get() == before && value.ends_with([' ', '\t']) && !value.trim().is_empty();
        if is_left && !stands && !self.as_words.get() {
            self.left_with_a_blank.borrow_mut().insert(name.to_string());
        }
        // The names that share a blank are written a comma apart ([`crate::plan::blank_ref`]).
        if self.blanks_read.get() != before && !stands && !self.as_words.get() && !name.contains(',') {
            self.ending_blanks.borrow_mut().insert(name.to_string());
        }
        value
    }

    /// What `read` gives where what it expands is read `as_words` or not
    /// ([`MakeModel::as_words`]).
    fn read_as<T>(&self, as_words: bool, read: impl FnOnce() -> T) -> T {
        let before = self.as_words.replace(as_words);
        let made = read();
        self.as_words.set(before);
        made
    }

    /// The words `list` comes to, for a function that takes each by itself.
    fn read_a_list(&self, list: &str, autos: &Autos, depth: usize) -> String {
        let before = self.in_a_list.replace(true);
        let read = self.read_as(true, || self.expand_inner(list, autos, depth));
        self.in_a_list.set(before);
        read
    }

    /// What a reading of the parameter `name` gives, which the configuration makes
    /// `value` where a run names none: the reference to it. A default that is itself left
    /// to the run, or computed by a command, is no value a plan can state as one, and nor
    /// is one that differs from what another reading gave, under another case of a
    /// parameter or for another target. What makes such a default stands in the steps of
    /// a run that names no value.
    fn read_parameter(&self, name: &str, value: String, var: Option<&Variable>) -> String {
        let made = var.is_some_and(|var| match self.recipe_only.contains(name) && made_of_parameters(&value) {
            // Its default refers to those it is made of.
            true => self.value_anywhere(var) != value,
            false => self.is_made_for_a_reading(var, &value),
        });
        if !made && *self.defaults.borrow_mut().entry(name.to_string()).or_insert_with(|| value.clone()) == value {
            return hold(HeldKind::Param, name, "");
        }
        self.told_by_name(name, value)
    }

    /// What a reading of the parameter `name` gives where only a run that names no value
    /// has `value` there: that, or the reference to the parameter, by which this
    /// resolution is of ([`crate::plan::Parameter::computed`]).
    fn told_by_name(&self, name: &str, value: String) -> String {
        use crate::plan::Case;
        self.computed.borrow_mut().insert(name.to_string());
        self.tests.borrow_mut().entry(name.to_string()).or_default();
        match self.assumed.get(name) {
            Some(Case::Is(_) | Case::Other | Case::Replaced(_)) => hold(HeldKind::Param, name, ""),
            Some(Case::Unnamed) | None => {
                if self.in_needs.get() {
                    self.name_a_file_by(name);
                }
                if !self.comparing.borrow().iter().any(|(compared, _)| compared == name) {
                    self.taken_in_these_runs.borrow_mut().insert(name.to_string());
                }
                value
            }
        }
    }

    /// What a reading of the variable `name` gives where the configuration itself gives it
    /// `value` there, which a run's command line replaces and its environment does not:
    /// that, or the reference to the parameter, by which this resolution is of
    /// ([`crate::plan::Parameter::replaced_by_command_line`]).
    fn told_by_a_command_line(&self, name: &str, value: String) -> String {
        self.replaced_by_command_line.borrow_mut().insert(name.to_string());
        self.tests.borrow_mut().entry(name.to_string()).or_default();
        match self.assumed.get(name) {
            Some(crate::plan::Case::Replaced(_)) => hold(HeldKind::Param, name, ""),
            _ => value,
        }
    }

    /// Whether the plan tells apart a value of the variable `name` from a run's command
    /// line, which stands also where the configuration gives it one of its own, and one
    /// from the run's environment ([`crate::plan::Parameter::replaced_by_command_line`]).
    pub(super) fn replaced_by_command_line(&self, name: &str) -> bool {
        self.replaced_by_command_line.borrow().contains(name)
    }

    /// The variables [`MakeModel::replaced_by_command_line`] is so of.
    pub(super) fn all_replaced_by_command_line(&self) -> Vec<String> {
        self.replaced_by_command_line.borrow().iter().cloned().collect()
    }

    /// Take the variable `name` for one whose value from a command line the plan does not
    /// tell ([`MakeModel::replaced_by_command_line`]): it is the parameter `read`, as the
    /// configuration reads it, or none, and what a target has of its own holds for it.
    pub(super) fn leave_to_the_configuration(&self, name: &str, read: Option<&crate::plan::Parameter>) {
        self.untold.borrow_mut().insert(name.to_string());
        self.replaced_by_command_line.borrow_mut().remove(name);
        let mut tests = self.tests.borrow_mut();
        if tests.get(name).is_some_and(|texts| texts.is_empty()) && !self.computed(name) {
            tests.remove(name);
        }
        let mut params = self.params.borrow_mut();
        params.remove(name);
        params.extend(read.map(|read| (name.to_string(), read.clone())));
    }

    /// Whether the plan tells a run whose command line gives the variable `name`, which
    /// the configuration assigns, a value: one that has another value for some target
    /// ([`MakeModel::yields_to_a_command_line`]), and one read above the line that assigns
    /// it. That is the run's there, and a command line gives it one value in both places,
    /// where the environment gives it one there alone. One taken for a switch is told by what
    /// the plan says of its two halves, and a run gives it one value whoever names it.
    fn replaced_by_a_command_line(&self, name: &str) -> bool {
        !self.command_line_vars.contains(name)
            && !self.overriding.contains(name)
            && name != crate::plan::LAUNCHER
            && !self.cond_vars.contains_key(name)
            && !self.run_switches.contains_key(name)
            && !self.switches_of_the_run.contains(name)
            && !self.untold.borrow().contains(name)
            && (self.replaced_by_command_line(name)
                || self.read_unassigned.borrow().contains(name)
                || self.left_to_some.contains(name))
    }

    /// Whether `value`, which a reading of the default `var` gave, is none it has
    /// everywhere: it holds what only a build knows, or the target it was read for, or a
    /// variable of that target's own, or a command between backticks, which the shell of the
    /// line that reads it runs.
    fn is_made_for_a_reading(&self, var: &Variable, value: &str) -> bool {
        holds_command(value) || runs_between_backticks(value) || (var.value.contains('$') && self.value_alone(var).as_deref() != Ok(value))
    }

    /// The value of `var` read for no target. One that stops the build that reads it is
    /// refused.
    fn value_anywhere(&self, var: &Variable) -> String {
        self.value_alone(var).unwrap_or_else(|text| {
            self.refuse(stops_every_build(&shown(&text)));
            String::new()
        })
    }

    /// The value of `var` read for no target, or what it stops the build that reads it with
    /// (`$(error …)`).
    fn value_alone(&self, var: &Variable) -> Result<String, String> {
        let own = std::mem::take(&mut *self.own.borrow_mut());
        let before = self.stops_alone.replace(Some(None));
        let value = self.value_of(var, &Autos::default(), 0);
        let stops = self.stops_alone.replace(before).flatten();
        *self.own.borrow_mut() = own;
        stops.map_or(Ok(value), Err)
    }

    /// Whether the default of the parameter `name`, which `var` gives, stops the build of a run
    /// that names no value and comes to read it (`X ?= $(error set X)`). It is then one the
    /// configuration makes ([`crate::plan::Parameter::computed`]).
    fn stops_by_default(&self, name: &str, var: &Variable) -> bool {
        let stops = self.left_to_the_run(name) && var.value.contains('$') && self.value_alone(var).is_err();
        if stops {
            self.computed.borrow_mut().insert(name.to_string());
            self.tests.borrow_mut().entry(name.to_string()).or_default();
        }
        stops
    }

    /// Whether the configuration makes the default of the parameter `name`
    /// ([`crate::plan::Parameter::computed`]).
    pub(super) fn computed(&self, name: &str) -> bool {
        self.computed.borrow().contains(name) || self.named_in_needs.borrow().contains(name)
    }

    /// What a function call gives. What a function made of a listing is held
    /// ([`HeldKind::Computed`]): it stands for names the directory gives when
    /// the plan is resolved, and where it comes to stand in a recipe line
    /// decides how a plan says so.
    fn eval_function(&self, name: &str, args: &str, open: u8, autos: &Autos, depth: usize) -> String {
        let value = self.function_value(name, args, open, autos, depth);
        // What `foreach`, `call` and a choice give is made of what their bodies gave,
        // each held as it is; a listing is held as itself.
        if matches!(name, "shell" | "wildcard" | "foreach" | "call" | "eval" | "if" | "or" | "and") || value.is_empty() {
            return value;
        }
        self.hold_computed(&format!("{name} {}", args.trim()), value)
    }

    /// `value`, which `$(call)` gives, held where it is made of a listing.
    fn hold_computed(&self, call: &str, value: String) -> String {
        if !unheld_stand_in(&value) {
            return value;
        }
        let value = self.settle(&value, &|| super::gate::Structural::function(call));
        hold(HeldKind::Computed, &format!("$({call})"), &value)
    }

    /// What `function`, which the reference `$(call)` asks for, gives for `args`, where
    /// they may hold what only a run knows ([`super::run_text`]): its version, its day
    /// or its clock. Where the answer depends on what that is, the build runs a
    /// replacement of text as a command ([`replacement`]), and any other function is
    /// refused by name.
    fn of_the_run(&self, call: &str, args: &[String], function: &dyn Fn(&[String]) -> String) -> String {
        use super::run_text;
        if !args.iter().any(|arg| run_text::holds(arg)) {
            return function(args);
        }
        // The function is asked for several texts, and what it finds in the first
        // stands for them all.
        let asked = std::cell::Cell::new(false);
        let once = |args: &[String]| {
            let before = (self.uncarried.borrow().clone(), self.stem_uses.borrow().clone());
            let made = function(args);
            if asked.replace(true) {
                (*self.uncarried.borrow_mut(), *self.stem_uses.borrow_mut()) = before;
            }
            made
        };
        run_text::computed(args, &once).unwrap_or_else(|references| {
            if let Some(command) = call.starts_with("subst ").then(|| replacement(args)).flatten() {
                return self.substitution(HeldKind::Expanded, &command);
            }
            self.refuse(format!(
                "what `$({})` makes of {}: each run gives that its value, and the answer is another one for \
                 another value. A plan refers to it, and to a time in any format `date` prints",
                call.trim(),
                references.iter().map(|r| format!("`{r}`")).collect::<Vec<_>>().join(" and ")
            ));
            String::new()
        })
    }

    /// The words of `text`, each that fits `pattern` made into `to`: the first `%` of `to`
    /// is what the `%` of `pattern` stands for in the word, and any other is a `%`. A
    /// pattern with no `%` fits the word it is, and `to` is then the word it becomes.
    /// `call` is the reference that asks for it.
    fn words_renamed(&self, call: &str, pattern: &str, to: &str, text: &str) -> String {
        let renamed = |word: &str| match fit(pattern, word) {
            Fit::Matches(stem) if is_pattern(pattern) => self.made_for_one(call, word, percent_replaced(to, &stem)),
            Fit::Matches(_) => self.made_for_one(call, word, to.to_string()),
            Fit::No => word.to_string(),
            Fit::Undecided => {
                self.refuse_of_listing(call, "whether the pattern matches depends on the name");
                word.to_string()
            }
        };
        text.split_whitespace().map(renamed).collect::<Vec<_>>().join(" ")
    }

    /// Record that the text a pattern rule's `%` stands for decides `what`
    /// ([`MakeModel::stem_uses`]).
    fn stem_use(&self, what: String) {
        self.stem_uses.borrow_mut().insert(what);
    }

    /// What `read` gives, which reads rules for names nothing asks for: what reading them
    /// notes of the configuration — the variables read and how, what recipes assign, what
    /// no plan states — is as it was once it is done.
    pub(super) fn leaving_no_trace<T>(&self, read: impl FnOnce() -> T) -> T {
        macro_rules! putting_back {
            ($($noted:ident)*) => {{
                $(let $noted = self.$noted.borrow().clone();)*
                let made = read();
                $(*self.$noted.borrow_mut() = $noted;)*
                made
            }};
        }
        putting_back!(
            tested_with taken held taken_in_these_runs inputs_read inputs_read_above read read_by unknown_functions undecided uncarried
            by_recipes looked_up read_unassigned goals_read params reads ending_blanks engine_switches
            left_with_a_blank read_before_a_stem read_early tests defaults computed untold replaced_by_command_line
            named_in_needs files_needed
        )
    }

    /// Which name `hold` finds that the rule of the pattern target `of` makes otherwise. It
    /// is not asked again for a target stated and held so before, in this resolution or
    /// another of the one configuration, where each variable the names were read with
    /// stands here as it did there.
    pub(super) fn held_once(&self, of: HeldTarget, hold: impl FnOnce() -> Option<String>) -> Option<String> {
        let as_it_stood = |(name, stood): (&String, &Standing)| self.standing(name) == *stood;
        let held = |holding: &&Holding| holding.of == of && holding.asked.iter().all(as_it_stood);
        if let Some(holding) = self.holdings.borrow().iter().find(held) {
            return holding.otherwise.clone();
        }
        self.asked.replace(Some([shell::PROGRAM_NAME, shell::FLAGS_NAME].map(str::to_string).into()));
        let otherwise = hold();
        let asked = self.asked.take().unwrap_or_default().into_iter().map(|name| (name.clone(), self.standing(&name)));
        self.holdings.borrow_mut().push(Holding { of, asked: asked.collect(), otherwise: otherwise.clone() });
        otherwise
    }

    /// Keep that a reading asks for the variable `name`, where that is asked.
    fn ask(&self, name: &str) {
        if let Some(asked) = self.asked.borrow_mut().as_mut().filter(|asked| !asked.contains(name)) {
            asked.insert(name.to_string());
        }
    }

    /// How the variable `name` stands in this resolution.
    fn standing(&self, name: &str) -> Standing {
        Standing {
            value: self.vars.get(name).cloned(),
            replaced_default: self.replaced_defaults.get(name).cloned(),
            lines: self.target_variables.iter().filter(|line| line.name == name).cloned().collect(),
            case: self.assumed.get(name).cloned(),
            exported: self.exports.get(name).copied(),
            how: [
                self.command_line_vars.contains(name),
                self.left_to_the_run(name),
                self.overriding.contains(name),
                self.settled.contains(name),
                self.private.contains(name),
                self.undefined.contains(name),
                self.without_blanks.contains(name),
                self.cond_vars.contains_key(name),
                self.run_switches.contains_key(name),
                self.replaced_by_a_command_line(name),
            ],
        }
    }

    /// What stands for `value`, which the pattern rule being read computes: one it
    /// computes twice is stated once.
    fn stem_value(&self, value: crate::plan::stem_values::StemValue) -> String {
        use crate::plan::stem_values::{mark, MOST};
        let mut values = self.stem_values.borrow_mut();
        let n = values.iter().position(|v| *v == value).unwrap_or_else(|| {
            values.push(value);
            values.len() - 1
        });
        if n >= MOST {
            self.stem_use(format!("decides more than {MOST} texts"));
            return String::new();
        }
        mark(n + 1).to_string()
    }

    /// Whether `text` holds a value computed from the name that may be no word, or
    /// several.
    fn holds_words_of_the_name(&self, text: &str) -> bool {
        fn is_one(values: &[crate::plan::stem_values::StemValue], n: usize) -> bool {
            values.get(n - 1).is_some_and(|value| value.is_one_word(&|m| m < n && is_one(values, m)))
        }
        crate::plan::stem_values::values_in(text).any(|n| !is_one(&self.stem_values.borrow(), n))
    }

    /// Whether `name`, a prerequisite, is the name of one file whatever a run or the name of a
    /// pattern target gives in it.
    pub(super) fn is_one_name(&self, name: &str) -> bool {
        !self.holds_words_of_the_name(name)
    }

    /// The parameters that a run may give no value but their defaults, as far as is known.
    pub(super) fn held_to_their_defaults(&self) -> Vec<String> {
        self.params.borrow().iter().filter(|(_, parameter)| parameter.fixed).map(|(name, _)| name.clone()).collect()
    }

    /// Whether `text` is nothing but values computed from the name each of which may be
    /// nothing.
    fn may_be_nothing(&self, text: &str) -> bool {
        !text.is_empty() && text.chars().all(|c| self.holds_words_of_the_name(c.encode_utf8(&mut [0; 4])))
    }

    /// What is made of each word of `list`, a text that holds a value computed from the
    /// name: `made`, which says it with [`EACH_WORD`] where the word goes. `None` where
    /// no one replacement says it.
    fn for_each_word(&self, list: &str, made: &str) -> Option<String> {
        use crate::plan::stem_values::StemValue;
        let once = made.matches(EACH_WORD).count() == 1 && !made.contains('%');
        once.then(|| {
            let to = made.replace(EACH_WORD, "%");
            self.stem_value(StemValue::Rename { of: list.to_string(), pattern: "%".into(), to })
        })
    }

    /// The names `needed`, a target's prerequisites, each once: a file that is looked up for
    /// the target's name may be one the target needs besides. Those that stand before what is
    /// looked up are told already, and stand as they are.
    fn each_needed_once(&self, needed: &str) -> String {
        use crate::plan::stem_values::StemValue;
        let names: Vec<&str> = needed.split_whitespace().collect();
        let told = names.iter().take_while(|name| !self.holds_words_of_the_name(name)).count();
        let (told, others) = names.split_at(told);
        let others = match told {
            [] => others.join(" "),
            _ => self.stem_value(StemValue::Drop {
                of: others.join(" "),
                patterns: told.iter().map(|name| name.to_string()).collect(),
            }),
        };
        let others = self.stem_value(StemValue::Once { of: others });
        told.iter().copied().chain([others.as_str()]).collect::<Vec<_>>().join(" ")
    }

    /// The first of `needs`, the prerequisites of a target, as `$<` gives it: the first
    /// word of them where a value computed from the name says what they are.
    pub(super) fn first_needed(&self, needs: &[String], target: &str) -> Option<String> {
        let first = needs.first()?;
        Some(match self.holds_words_of_the_name(first) {
            true => self.stem_value(crate::plan::stem_values::StemValue::Words { of: needs.join(" "), from: 1, to: 1 }),
            false => first_prerequisite(first, target),
        })
    }

    /// What `$(name)` gives, `name` holding the text of a pattern target's name: what
    /// the configuration says of each text it could be, where the text is one word of
    /// the variable's name and says which. `None` where a plan cannot state that.
    fn looked_up(&self, name: &str, autos: &Autos, depth: usize) -> Option<String> {
        use crate::plan::stem_values::{holds_mark, is_mark, StemValue, KEY};
        let at = name.find(is_mark)?;
        let after = &name[at + name[at..].chars().next()?.len_utf8()..];
        let (before, of) = (&name[..at], &name[at..name.len() - after.len()]);
        if (before.is_empty() && after.is_empty()) || holds_mark(after) || self.holds_words_of_the_name(of) {
            return None;
        }
        let fits = |name: &str| name.len() > before.len() + after.len() && name.starts_with(before) && name.ends_with(after);
        // A value one target is given for itself is none of the build's.
        if self.target_variables.iter().any(|line| fits(&line.name)) {
            return None;
        }
        let mut named: Vec<&String> = self.vars.keys().filter(|name| fits(name)).collect();
        named.sort();
        let mut values = std::collections::BTreeMap::new();
        for name in named {
            let value = match self.is_kept_from(name, autos) {
                true => String::new(),
                false => self.value_of_the_builds(name, autos, depth),
            };
            let is_text = !holds_command(&value)
                && !crate::plan::listing::holds_stand_in(&value)
                && !crate::plan::holds_run_reference(&value);
            if !is_text {
                return None;
            }
            values.insert(name[before.len()..name.len() - after.len()].to_string(), value);
        }
        Some(self.stem_value(StemValue::LookUp { of: of.to_string(), values, variable: format!("{before}{KEY}{after}") }))
    }

    /// What `$(name …)` gives of `args`, its arguments expanded, where one holds the text
    /// of a pattern target's name. A text with no value in it that may be several words
    /// is as many words as it is written as, so a function of whole words gives it back
    /// as it was given.
    fn of_the_name(&self, name: &str, args: &[&str]) -> OfTheName {
        use crate::plan::stem_values::{holds_mark, holds_value, StemValue};
        use OfTheName::*;
        // A function of whole words gives back the one that stands for each.
        if args.iter().any(|a| a.contains(EACH_WORD))
            && !matches!(name, "strip" | "firstword" | "lastword" | "words" | "addprefix" | "addsuffix" | "join")
        {
            self.word_told.set(true);
        }
        if !args.iter().any(|a| holds_mark(a)) {
            return AsText;
        }
        let words_of_it = |text: &str| self.holds_words_of_the_name(text);
        let words = |text: &str| -> Vec<String> { text.split_whitespace().map(str::to_string).collect() };
        let value = |value: StemValue| Value(self.stem_value(value));
        // The names of a listing are not there to be computed with.
        let listed = args.iter().any(|a| crate::plan::listing::holds_stand_in(a));
        let stated = match (name, args) {
            // A command runs when the build does, on the text as the build has it.
            ("shell" | "eval", _) => AsText,
            ("strip" | "firstword" | "lastword" | "words", [list]) if !words_of_it(list) => AsText,
            ("strip", [list]) => value(StemValue::Keep { of: list.to_string(), patterns: vec!["%".into()] }),
            ("firstword", [list]) => value(StemValue::Words { of: list.to_string(), from: 1, to: 1 }),
            ("word", [n, list]) if !holds_mark(n) => match n.trim().parse() {
                Ok(n) if words_of_it(list) => value(StemValue::Words { of: list.to_string(), from: n, to: n }),
                _ => AsText,
            },
            ("wordlist", [from, to, list]) if !holds_mark(from) && !holds_mark(to) => {
                match (from.trim().parse(), to.trim().parse()) {
                    (Ok(from), Ok(to)) if words_of_it(list) => value(StemValue::Words { of: list.to_string(), from, to }),
                    _ => AsText,
                }
            }
            // Words keep their places only where there is one.
            ("sort", [list]) if !words_of_it(list) && list.split_whitespace().count() < 2 => AsText,
            ("join", [first, second]) if !words_of_it(first) && !words_of_it(second) => AsText,
            // A name's extension is in the text after what it holds of the name, or begins
            // in that.
            ("suffix", [list]) if !words_of_it(list) && list.split_whitespace().all(extension_is_written) => AsText,
            // A path of several words, or of none, is no path put behind a folder.
            ("realpath" | "abspath", [list]) if !holds_value(list) => AsText,
            ("addprefix" | "addsuffix", [affix, list]) if !words_of_it(affix) => {
                let made = match name {
                    "addprefix" => format!("{affix}{EACH_WORD}"),
                    _ => format!("{EACH_WORD}{affix}"),
                };
                match self.lists_as_text.get() && words_of_it(list) {
                    true => self.for_each_word(list, &made).map_or(AsText, Value),
                    false => AsText,
                }
            }
            ("patsubst", [pattern, _, text]) if !words_of_it(text) && !the_stem_decides_what_fits(pattern, text) => AsText,
            ("patsubst", [pattern, to, text]) => value(StemValue::Rename {
                of: text.to_string(),
                pattern: pattern.to_string(),
                to: to.to_string(),
            }),
            ("subst", [text, with, of]) => {
                value(StemValue::Replace { of: of.to_string(), text: text.to_string(), with: with.to_string() })
            }
            ("filter", [patterns, of]) => value(StemValue::Keep { of: of.to_string(), patterns: words(patterns) }),
            ("filter-out", [patterns, of]) => value(StemValue::Drop { of: of.to_string(), patterns: words(patterns) }),
            ("notdir", [of]) => value(StemValue::FileName { of: of.to_string() }),
            ("basename", [of]) => value(StemValue::WithoutExtension { of: of.to_string() }),
            ("dir", [of]) => {
                let folder = self.stem_value(StemValue::Folder { of: of.to_string() });
                match words_of_it(&folder) || of.split_whitespace().count() > 1 {
                    false => Value(format!("{folder}/")),
                    true => value(StemValue::Rename { of: folder, pattern: "%".into(), to: "%/".into() }),
                }
            }
            _ => Unstated,
        };
        match stated {
            Value(_) if listed => Unstated,
            stated => stated,
        }
    }

    /// The next reading of a pattern.
    pub(super) fn next_reading(&self) -> usize {
        let n = self.readings.get() + 1;
        self.readings.set(n);
        n
    }

    /// Refuse what the function call `call` makes of a listing: `why` it is
    /// not one thing for each name the listing will give.
    fn refuse_of_listing(&self, call: &str, why: &str) {
        self.uncarried.borrow_mut().insert(format!(
            "what `$({})` makes of a listing: {why}. A plan states what is made from each file a pattern names, \
             and the files are read when the plan is resolved; a count of them, a choice among them or a test \
             of them is not one thing for each file",
            crate::plan::listing::shown(call.trim())
        ));
    }

    /// What takes the one name that `only` says of `list`, where that is what is made of each
    /// name of one listing and nothing more ([`crate::plan::Each::only`]).
    fn one_of_a_listing(&self, list: &str, only: crate::plan::listing::Only, autos: &Autos) -> Option<String> {
        let mut words = list.split_whitespace();
        let (word, None) = (words.next()?, words.next()) else { return None };
        let is_a_listing = names_a_listing_for(word, autos.target().unwrap_or(""));
        is_a_listing.then(|| crate::plan::listing::one_of(word, only)).flatten()
    }

    /// The words `made` for the one name `word` stands for, as the words of
    /// one name: a stand-in among several says which words go with it.
    fn made_for_one(&self, call: &str, word: &str, made: String) -> String {
        use crate::plan::listing;
        if !listing::stands_for_each(word) || made.split_whitespace().count() < 2 {
            return made;
        }
        let words: Vec<&str> = made.split_whitespace().collect();
        match listing::as_one_unit(&words) {
            Ok(unit) => unit.join(" "),
            Err(e) => {
                self.refuse_of_listing(call, &e.to_string());
                made
            }
        }
    }

    /// What an automatic variable gives. The prerequisites of a target hold
    /// the names of a listing where a stand-in in them is no part of the
    /// target's own name: the first prerequisite is then the first of those
    /// names alone, and a list of prerequisites is held as what a function
    /// makes of a listing is.
    fn automatic(&self, name: &str, value: &str, autos: &Autos) -> String {
        if matches!(name, "^" | "+" | "|") && self.holds_words_of_the_name(value) {
            use crate::plan::stem_values::StemValue;
            let once = || self.each_needed_once(value);
            match (name, self.lists_as_text.get()) {
                // The names of a listing are not there to be told from what is looked up.
                ("^", _) if crate::plan::listing::holds_stand_in(value) => {
                    self.stem_use("is among `$^`, beside the names of a listing".to_string());
                }
                ("^", false) => return once(),
                (_, true) => {
                    let of = if name == "^" { once() } else { value.to_string() };
                    return self.stem_value(StemValue::Keep { of, patterns: vec!["%".into()] });
                }
                _ => {}
            }
        }
        if !names_a_listing_for(value, autos.target().unwrap_or("")) {
            return value.to_string();
        }
        match name {
            "<" => first_prerequisite(value, autos.target().unwrap_or("")),
            "^" | "+" | "|" => hold(HeldKind::Computed, &format!("$({name})"), value),
            _ => value.to_string(),
        }
    }

    /// What the function `name` gives for `args`, the text of its arguments, in a call that
    /// the bracket `open` opens.
    fn function_value(&self, name: &str, args: &str, open: u8, autos: &Autos, depth: usize) -> String {
        // `eval TEXT` gives nothing: what it does is assign.
        if name == "eval" {
            self.assign_in_a_recipe(args.trim_start(), autos, depth);
            return String::new();
        }
        // `foreach VAR,LIST,BODY`: expand LIST now, BODY once per item with VAR
        // bound (BODY must NOT be pre-expanded).
        if name == "foreach" {
            let a = arguments(name, args, open);
            if a.len() == 3 {
                let var = self.read_as(false, || self.expand_inner(a[0], autos, depth + 1)).trim().to_string();
                let list = self.read_a_list(a[1], autos, depth + 1);
                // The list is walked word by word, so a command it holds is
                // answered now.
                let given = [list];
                let list = self.settle(&given[0], &|| super::gate::Structural::function(&format!("foreach {args}")));
                let list = self.still_naming(&given, list);
                let list = super::run_text::a_reference_a_word(&list);
                let body = a[2];
                return list
                    .split_whitespace()
                    .map(|w| {
                        let mut sub = autos.clone();
                        if self.lists_as_text.get() && self.holds_words_of_the_name(w) && !autos.hold(EACH_WORD) {
                            sub.set(&var, EACH_WORD);
                            let told = self.word_told.replace(false);
                            let made = self.expand_inner(body, &sub, depth + 1);
                            if let Some(made) = self.for_each_word(w, &made).filter(|_| !self.word_told.get()) {
                                self.word_told.set(told);
                                return made;
                            }
                            self.word_told.set(told);
                        }
                        sub.set(&var, w);
                        let made = self.expand_inner(body, &sub, depth + 1);
                        // What is made for a stand-in is made for each name
                        // it stands for: its words go together.
                        if !crate::plan::listing::stands_for_each(w) {
                            return made;
                        }
                        let made = self.settle(&made, &|| super::gate::Structural::function(&format!("foreach {args}")));
                        let made = self.made_for_one(&format!("foreach {args}"), w, made);
                        hold(HeldKind::Computed, &format!("$(foreach {})", args.trim()), &made)
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
            }
            self.has_its_arguments(name, a.len());
            return String::new();
        }
        // `call NAME,ARG…`: NAME's value expanded with `$(1)`, `$(2)`, … bound to
        // the arguments and `$(0)` to NAME. The value must NOT be pre-expanded,
        // for the same reason as `foreach`'s body: it refers to parameters that
        // exist only inside the call. The arguments are expanded first, where the
        // call is written, so a `$@` or an enclosing call's `$(1)` among them
        // means what it means there.
        //
        // EFO writes its release this way: one `define reason_release` holding
        // the `merge … reason -r $(1) … $(3) annotate … -o $(2)` command line, and
        // the ELK and the HermiT builds each a `$(call reason_release,…)` of it.
        if name == "call" {
            let a = split_top_commas(args, open);
            // Which one is called is part of what the plan states.
            let var = self.read_as(false, || self.expand_inner(a[0], autos, depth + 1));
            let var = self.settle(&var, &|| super::gate::Structural::variable_name(&format!("call {args}"))).trim().to_string();
            if matches!(var.as_str(), "if" | "or" | "and") {
                return self.chosen(&var, &a[1..], autos, depth + 1);
            }
            // A built-in function called by name runs as that function, on the
            // arguments as written (it expands its own), and reads none after the last it takes.
            if var != "call" && is_make_function(&var) {
                let given = &a[1..a.len().min(most_arguments(&var).saturating_add(1))];
                return self.function_value(&var, &given.join(","), open, autos, depth + 1);
            }
            self.ask(&var);
            if self.is_kept_from(&var, autos) && !self.own.borrow().contains_key(&var) {
                return String::new();
            }
            let given = autos.given(&var);
            if given.is_none() {
                self.called(&var);
                self.read_by_the_recipe(&var, autos);
                // What is called is read with the arguments, as a value a recipe
                // leaves the run cannot be.
                if self.taken(&var, false, autos, depth).is_some() {
                    self.taking.borrow_mut().variables.holds.insert(var.clone());
                }
            } else {
                // As is one the recipe has assigned, whatever it was called with.
                self.read_as_the_recipe_assigns_it(&var, "\n", autos);
            }
            let Some(called) = given.as_ref().or_else(|| self.vars.get(&var)) else {
                if NOT_IMPLEMENTED.contains(&var.as_str()) {
                    self.unknown_functions.borrow_mut().insert(var);
                }
                return String::new();
            };
            let mut sub = autos.without_parameters();
            sub.set("0", &var);
            for (n, arg) in a[1..].iter().enumerate() {
                sub.set(&(n + 1).to_string(), &self.read_as(false, || self.expand_inner(arg, autos, depth + 1)));
            }
            // Those a call around it is given more of are nothing in this one.
            (a.len()..=autos.parameters()).for_each(|n| sub.set(&n.to_string(), ""));
            // A simply expanded variable gives its value as it stands, so
            // the parameters bound here reach nothing in it.
            let value = self.value_of(called, &sub, depth + 1);
            // A value of several lines is several command lines where a recipe
            // calls it, each its own shell. Nothing here splits a recipe line
            // after expansion, so the lines would be read as ONE command: refuse,
            // the way an unknown function is refused, rather than plan that.
            if value.lines().filter(|l| !l.trim().is_empty()).count() > 1 {
                self.unknown_functions
                    .borrow_mut()
                    .insert(format!("call (of `{var}`, whose value is several lines)"));
                return String::new();
            }
            return value;
        }
        // These expand the arguments they come to, and no other.
        if matches!(name, "if" | "or" | "and") {
            return self.chosen(name, &arguments(name, args, open), autos, depth);
        }
        // All other functions: expand each argument first.
        let given = arguments(name, args, open);
        if !self.has_its_arguments(name, given.len()) {
            return String::new();
        }
        let expand = |(n, a): (usize, &&str)| {
            match n + 1 == given.len() && reads_words(name) {
                true => self.read_a_list(a, autos, depth + 1),
                false => self.read_as(false, || self.expand_inner(a, autos, depth + 1)),
            }
        };
        let expanded: Vec<String> = given.iter().enumerate().map(expand).collect();
        self.given_text(name, args, &expanded, autos)
    }

    /// What the function `name`, given `args` as they are written, makes of `expanded`,
    /// what each of them expands to.
    fn given_text(&self, name: &str, args: &str, expanded: &[String], autos: &Autos) -> String {
        // A `%` is one to every function, whether or not it is the text of a target's name.
        let texts: Vec<String> = expanded.iter().map(|text| with_percents(text)).collect();
        let expanded = &texts[..];
        // A function computes on text, so a command its arguments hold is
        // answered now. `shell` takes one as part of its own command, and
        // `wildcard` is itself held: what its patterns
        // hold — a parameter, a command — is answered where the listing is
        // read off the repository, and left to the build where the build
        // lists the files.
        // `strip` changes nothing but the blanks of what a command prints, or of what a run
        // gives a parameter, so the build does it where it has that.
        if let Some(held) = (name == "strip").then(|| stripped_command(&expanded[0])).flatten() {
            return held;
        }
        let call = format!("{name} {}", args.trim());
        // Called only while a line that may print is read.
        if matches!(name, "info" | "warning") {
            let text = expanded[0].clone();
            let message = if name == "info" { Message::Info(text) } else { Message::Warning(text) };
            self.messages.borrow_mut().as_mut().into_iter().for_each(|messages| messages.push(message.clone()));
            return String::new();
        }
        if name == "error" {
            return self.stop(&expanded[0], autos);
        }
        if name == "origin" {
            return self.origin(&expanded[0], autos);
        }
        // What a build looks for among the targets of a run.
        if let [argument, goals] = expanded {
            if !holds_command(argument) && goals.trim() == hold(HeldKind::Param, crate::plan::asked::GOALS, "") {
                if let Some(asked) = crate::plan::asked::of_the_goals(name, argument) {
                    return self.read_parameter(&asked, String::new(), None);
                }
            }
        }
        if let ("words" | "firstword" | "lastword", [names]) = (name, expanded) {
            let is_automatic = matches!(args.trim(), "$^" | "$+" | "$(^)" | "$(+)" | "${^}" | "${+}");
            let of_the_list = |list: &str| is_automatic && names.trim() == hold(HeldKind::Param, list, "");
            let looked_at = self.looked_at_as_a_list.borrow();
            match looked_at.as_deref() {
                Some(_) if names.contains(ALL_IT_NEEDS) => return ALL_IT_NEEDS.to_string(),
                Some(list) if of_the_list(list) => return "1".to_string(),
                _ => {}
            }
        }
        // Of a choice the build makes, a function computes on either text.
        if !matches!(name, "shell" | "wildcard" | "eval") {
            let of_one = |expanded: &[String]| {
                let value = self.given_text(name, args, expanded, autos);
                self.hold_computed(&call, value)
            };
            if let Some(chosen) = self.of_each_choice(&call, expanded, &of_one) {
                return chosen;
            }
        }
        if matches!(name, "realpath" | "abspath") {
            if let OfTheName::Unstated = self.of_the_name(name, &[&expanded[0]]) {
                self.stem_use(format!("is given to `$({call})`"));
            }
            return self.absolute(name, &expanded[0]);
        }
        if let Some(made) = self.made_of_names(name, expanded, autos) {
            return made;
        }
        if let Some(written) = self.put_into_each_word(name, args, expanded, autos) {
            return written;
        }
        if let Some(part) = functions::part_of_a_name_here(name, &expanded[0]) {
            return part;
        }
        let given = expanded;
        let expanded: Vec<String> = match name {
            "shell" | "wildcard" => expanded.to_vec(),
            "firstword" | "lastword" => expanded
                .iter()
                .map(|a| self.settle(a, &|| super::gate::Structural::function(&format!("{name} {args}")).of_one_name()))
                .map(|a| crate::plan::listing::words_as_one_name(&a))
                .collect(),
            _ => expanded
                .iter()
                .map(|a| self.settle(a, &|| super::gate::Structural::function(&format!("{name} {args}")).in_a_rule(self.names_of_a_rule.get())))
                .collect(),
        };
        let made = match name {
            "shell" | "eval" | "wildcard" => return self.function_of_text(name, args, &expanded, autos),
            _ => self.of_the_run(&call, &expanded, &|expanded| {
                self.function_of_text(name, args, expanded, autos)
            }),
        };
        self.still_naming(given, made)
    }

    /// What the function `name` gives where the text it puts into its answer as it is — a prefix,
    /// a suffix, what `subst` and `patsubst` put in the place of another — refers to parameters
    /// and nothing else of `expanded` does: the answer refers to them there, whatever value a run
    /// gives each. A `patsubst` reads a `%` and a `\` of what it puts in ahead of its own `%`, so a
    /// value may hold neither there ([`crate::plan::Parameter::no_pattern`]).
    fn put_into_each_word(&self, name: &str, args: &str, expanded: &[String], autos: &Autos) -> Option<String> {
        let put = match name {
            "addprefix" | "addsuffix" => 0,
            "subst" | "patsubst" => 1,
            _ => return None,
        };
        let elsewhere = |(n, text): (usize, &String)| n != put && holds_parameter(text);
        if !holds_parameter(expanded.get(put)?) || expanded.iter().enumerate().any(elsewhere) {
            return None;
        }
        // One character stands for each, as no text of a configuration is written with one.
        let stands = |n: usize| char::from_u32(0xF800 + n as u32).unwrap_or(char::REPLACEMENT_CHARACTER).to_string();
        let mut held: Vec<(String, Held)> = Vec::new();
        let mut parked = String::new();
        for piece in pieces(&expanded[put]) {
            match piece {
                Piece::Held(one) if one.kind == HeldKind::Param && one.key != CURDIR => {
                    let stand_in = stands(held.len());
                    parked.push_str(&stand_in);
                    held.push((stand_in, one));
                }
                Piece::Held(one) => parked.push_str(&hold(one.kind, &one.key, &one.command)),
                Piece::Text(text) => parked.push_str(text),
            }
        }
        if holds_parameter(&parked) {
            return None;
        }
        if name == "patsubst" {
            let own = parked.find('%').unwrap_or(parked.len());
            let is_text = |(_, one): &(String, Held)| !self.default_of(one.key.trim_end()).contains(['%', '\\']);
            if !held.iter().all(is_text) {
                return None;
            }
            let read = held.iter().filter(|(stand_in, _)| parked.find(stand_in.as_str()).is_some_and(|at| at < own));
            self.read_before_a_stem.borrow_mut().extend(read.map(|(_, one)| one.key.trim_end().to_string()));
        }
        let mut with = expanded.to_vec();
        with[put] = parked;
        let made = self.given_text(name, args, &with, autos);
        let put_back = |made: String, (stand_in, one): &(String, Held)| made.replace(stand_in, &hold(one.kind, &one.key, &one.command));
        Some(held.iter().fold(made, put_back))
    }

    /// What the function `name`, given `args` as they are written, makes of `expanded`,
    /// the text each of them is.
    fn function_of_text(&self, name: &str, args: &str, expanded: &[String], autos: &Autos) -> String {
        let a: Vec<&str> = expanded.iter().map(String::as_str).collect();
        // What a function of one argument is given.
        let eargs = a[0];
        match self.of_the_name(name, &a) {
            OfTheName::AsText => {}
            OfTheName::Value(value) => return value,
            OfTheName::Unstated => self.stem_use(format!("is given to `$({name} {})`", a.join(",").trim())),
        }
        use crate::plan::listing;
        let call = format!("{name} {}", args.trim());
        match name {
            // `sort` also REMOVES DUPLICATES, so `$(sort owl obo json owl)` names
            // three formats rather than four. It takes one list, so commas in it
            // are ordinary characters.
            //
            // The resulting ORDER is load-bearing too: it drives `MAIN_PRODUCTS` →
            // `MAIN_FILES` → the `rsync` argument order in `copy_release_files`, so
            // it is part of P4. And the chain it feeds is wider than uPheno's
            // products — with `sort` expanding to nothing, UBERON's `SUBSET_FILES`
            // was empty too, so `all_subsets` had no prerequisites and its 92
            // subset release artefacts could not be NAMED, let alone built.
            "sort" => {
                let mut words: Vec<&str> = eargs.split_whitespace().collect();
                words.sort_unstable();
                words.dedup();
                if listing::holds_words(eargs) {
                    self.refuse_of_listing(&call, "a file gives its words in an order of its own");
                }
                if words.iter().any(|w| !listing::is_in_the_order_of_its_names(w)) {
                    self.refuse_of_listing(&call, "the order of what is made of the names depends on the names");
                }
                // The names a stand-in will give sort among the other words
                // where it does only if no other word could fall between them.
                let head = |w: &str| listing::literal_ends(w).0.to_string();
                let unplaced = words.iter().any(|w| {
                    listing::stands_for_each(w)
                        && words.iter().any(|o| {
                            o != w
                                && if listing::holds_stand_in(o) {
                                    head(o).starts_with(&head(w)) || head(w).starts_with(&head(o))
                                } else {
                                    o.starts_with(&head(w))
                                }
                        })
                });
                if unplaced {
                    self.refuse_of_listing(&call, "the order of the names among the other words depends on the names");
                }
                words.join(" ")
            }
            "subst" => {
                if a.len() == 3 {
                    let (from, to) = (a[0], a[1]);
                    // A text replaced in every name is replaced in the stand-in
                    // only where no name could hold it in the part the
                    // stand-in stands for.
                    let inside = |piece: &str, at_end: bool| {
                        (1..from.len()).filter(|n| from.is_char_boundary(*n)).any(|n| {
                            if at_end { piece.ends_with(&from[..n]) } else { piece.starts_with(&from[n..]) }
                        })
                    };
                    let unsure = !from.is_empty()
                        && a[2].split_whitespace().filter(|w| listing::holds_stand_in(w)).any(|w| {
                            let (head, tail) = listing::literal_ends(w);
                            !from.contains('/') || inside(head, true) || inside(tail, false)
                        });
                    if unsure && from.contains(char::is_whitespace) {
                        self.refuse_of_listing(&call, "it replaces the blank between one name and the next");
                    } else if unsure {
                        self.refuse_of_listing(&call, "a name may hold the replaced text where no plan can see it");
                    }
                    match from {
                        // With nothing to replace, the text put in is put at the end.
                        "" => format!("{}{to}", a[2]),
                        _ => a[2].replace(from, to),
                    }
                } else {
                    String::new()
                }
            }
            "patsubst" => match a[..] {
                [pattern, to, text] => self.words_renamed(&call, pattern, to, text),
                _ => String::new(),
            },
            // The affix keeps its TRAILING whitespace ([`arguments`]). So the prefix in `merge $(addprefix -i , $^)` is `-i ` WITH the
            // space, and the expansion is `-i a -i b -i c` — a list of flags and
            // their values. Trimmed it would read `-ia -ib -ic`, which is not
            // `-i <file>`, and such a merge would be planned with none of its
            // inputs.
            "addprefix" => {
                if a.len() == 2 {
                    let pre = a[0];
                    a[1].split_whitespace()
                        .map(|w| self.made_for_one(&call, w, format!("{pre}{w}")))
                        .collect::<Vec<_>>()
                        .join(" ")
                } else { String::new() }
            }
            "addsuffix" => {
                if a.len() == 2 {
                    let suf = a[0];
                    a[1].split_whitespace()
                        .map(|w| self.made_for_one(&call, w, format!("{w}{suf}")))
                        .collect::<Vec<_>>()
                        .join(" ")
                } else { String::new() }
            }
            "filter" | "filter-out" => {
                if a.len() == 2 {
                    let pats: Vec<&str> = a[0].split_whitespace().collect();
                    let keep_if_match = name == "filter";
                    let mut kept: Vec<String> = Vec::new();
                    for w in a[1].split_whitespace() {
                        let fits: Vec<Fit> = pats.iter().map(|p| fit(p, w)).collect();
                        if fits.iter().any(|f| matches!(f, Fit::Matches(_))) {
                            if keep_if_match {
                                kept.push(w.to_string());
                            }
                            continue;
                        }
                        // A name left out is left out of the names the stand-in gives; one
                        // that is kept only where it matches has no one answer.
                        let mut word = w.to_string();
                        for (p, f) in pats.iter().zip(&fits) {
                            if !matches!(f, Fit::Undecided) {
                                continue;
                            }
                            // The names whose word `p` fits: the word is made of the same
                            // text around every name, so what `p` holds between that text is
                            // what such a name holds where the pattern is wild.
                            let (pre, suf) = around_the_percent(p).map_or((*p, None), |(pre, suf)| (pre, Some(suf)));
                            let others = listing::made_of_others(&word, pre, suf).filter(|_| !listing::holds_stand_in(p));
                            match others {
                                Some(others) if !keep_if_match => word = others,
                                _ => self.refuse_of_listing(&call, "whether a name is kept depends on the name"),
                            }
                        }
                        if !keep_if_match {
                            kept.push(word);
                        }
                    }
                    kept.join(" ")
                } else { String::new() }
            }
            "strip" => eargs.split_whitespace().collect::<Vec<_>>().join(" "),
            // A part of a name is taken of a stand-in where every name has
            // that part in the text around what the stand-in stands for.
            "dir" | "notdir" => {
                let parts: Vec<&str> = eargs
                    .split_whitespace()
                    .map(|w| match (w.rfind('/'), name) {
                        (Some(i), "dir") => &w[..=i],
                        (None, "dir") => "./",
                        (Some(i), _) => &w[i + 1..],
                        (None, _) => w,
                    })
                    .collect();
                // Of the one name its target has, the folder is the same whatever name that is.
                let target = autos.target().unwrap_or("");
                let is_of_the_target = |w: &str| !names_a_listing_for(w, target) && !listing::holds_words(w);
                let lost = |each: bool| {
                    eargs.split_whitespace().zip(&parts).any(|(w, part)| {
                        listing::holds_stand_in(w)
                            && listing::stands_for_each(w) == each
                            && !listing::holds_stand_in(part)
                            && !(name == "dir" && each && is_of_the_target(w))
                    })
                };
                if name == "dir" && listing::holds_words(eargs) && lost(true) {
                    self.refuse_of_listing(&call, "a word of a file may name a folder too");
                }
                if name == "notdir" && listing::holds_words(&parts.join(" ")) {
                    self.refuse_of_listing(&call, "a word of a file may name a folder too");
                }
                if lost(true) {
                    self.refuse_of_listing(&call, "it gives the same text for every name");
                }
                if lost(false) {
                    self.refuse_of_listing(&call, "it gives a text where the pattern names no file");
                }
                parts.join(" ")
            }
            "basename" => {
                let unsure = eargs
                    .split_whitespace()
                    .any(|w| listing::holds_stand_in(w) && !listing::literal_ends(w).1.contains('.'));
                if unsure {
                    self.refuse_of_listing(&call, "where a name's extension begins depends on the name");
                }
                // The extension is one of the file's own name: a `.` in the
                // name of its folder begins none.
                let without = |w: &str| {
                    let own = w.rfind('/').map_or(0, |slash| slash + 1);
                    w[..w[own..].rfind('.').map_or(w.len(), |dot| own + dot)].to_string()
                };
                eargs.split_whitespace().map(without).collect::<Vec<_>>().join(" ")
            }
            "suffix" => {
                for w in eargs.split_whitespace().filter(|w| listing::holds_stand_in(w)) {
                    match listing::literal_ends(w).1.contains(['.', '/']) {
                        true => self.refuse_of_listing(&call, "it gives the same text for every name"),
                        false => self.refuse_of_listing(&call, "a name's extension depends on the name"),
                    }
                }
                eargs.split_whitespace().filter_map(functions::extension).collect::<Vec<_>>().join(" ")
            }
            "join" => {
                let [first, second] = a[..] else { return String::new() };
                let lists = [first, second].map(|list| list.split_whitespace().count() > 0);
                if a.iter().any(|list| listing::holds_stand_in(list)) && lists == [true, true] {
                    self.refuse_of_listing(&call, "which words go together depends on how many names there are");
                }
                functions::joined(first, second)
            }
            // The text is found in what stands there whatever names there are, or
            // whether it is depends on them.
            "findstring" => {
                let [find, among] = a[..] else { return String::new() };
                let named = |list: &str| list.split_whitespace().any(|w| listing::holds_stand_in(w));
                let there = among.split_whitespace().any(|w| !listing::holds_stand_in(w) && w.contains(find));
                if named(find) || (named(among) && !there && !find.is_empty()) {
                    self.refuse_of_listing(&call, "a name may hold the text where no plan can see it");
                }
                if among.contains(find) { find.to_string() } else { String::new() }
            }
            // Which files there are is read where the answer is used: a
            // listing the plan records, or one the build makes.
            "wildcard" => {
                let id = self.held_ids.get();
                self.held_ids.set(id + 1);
                hold(HeldKind::Wildcard, &id.to_string(), eargs.trim())
            }
            // Word selection. HPO's DOSDP seed rule picks its inputs positionally
            // — `$(DOSDPT) terms --infile=$(word 2, $^) --template=$< …` — so the
            // term-file recipe only gets an `--infile=` path at all once `word`
            // expands.
            "word" => {
                let (n, rest) = (a[0], a.get(1).copied().unwrap_or(""));
                match n.trim().parse::<usize>() {
                    // Words are indexed from 1; out of range is empty.
                    Ok(i) if i >= 1 => {
                        if counted_among_names(rest, i, autos.target().unwrap_or("")) {
                            self.refuse_of_listing(&call, "which word that is depends on how many names there are");
                        }
                        rest.split_whitespace().nth(i - 1).unwrap_or("").to_string()
                    }
                    _ => String::new(),
                }
            }
            "wordlist" => {
                let number = |n: usize| a.get(n).and_then(|a| a.trim().parse::<usize>().ok()).unwrap_or(0);
                let (s, e, rest) = (number(0), number(1), a.get(2).copied().unwrap_or(""));
                if s == 0 || e < s {
                    String::new()
                } else {
                    if counted_among_names(rest, e, autos.target().unwrap_or("")) {
                        self.refuse_of_listing(&call, "which words those are depends on how many names there are");
                    }
                    rest.split_whitespace()
                        .skip(s - 1)
                        .take(e - s + 1)
                        .collect::<Vec<_>>()
                        .join(" ")
                }
            }
            "words" => {
                if names_a_listing_for(eargs, autos.target().unwrap_or("")) {
                    // In a recipe it is text, and the names are there to count when that is
                    // about to run.
                    if autos.is_a_recipes() && !self.names_of_a_rule.get() {
                        return hold(HeldKind::Counted, &format!("$({call})"), eargs);
                    }
                    self.refuse_of_listing(&call, "it counts the names");
                }
                eargs.split_whitespace().count().to_string()
            }
            "firstword" => {
                if let Some(one) = self.one_of_a_listing(eargs, listing::Only::First, autos) {
                    return one;
                }
                if counted_among_names(eargs, 1, autos.target().unwrap_or("")) {
                    self.refuse_of_listing(&call, "it takes one of the names");
                }
                eargs.split_whitespace().next().unwrap_or("").to_string()
            }
            "lastword" => {
                if let Some(one) = self.one_of_a_listing(eargs, listing::Only::Last, autos) {
                    return one;
                }
                let last = eargs.split_whitespace().next_back().unwrap_or("");
                if names_a_listing_for(last, autos.target().unwrap_or("")) {
                    self.refuse_of_listing(&call, "it takes one of the names");
                }
                last.to_string()
            }
            "shell" => self.substitution(HeldKind::Expanded, eargs.trim()),
            // One that writes a file writes it as the line that holds it is expanded.
            "file" => match eargs.trim().strip_prefix('<').map(str::trim) {
                Some(file) if !file.is_empty() => self.substitution(HeldKind::Expanded, &format!("{TEXT_OF}{file}")),
                _ => {
                    self.unknown_functions.borrow_mut().insert(name.to_string());
                    String::new()
                }
            },
            _ => String::new(),
        }
    }
}

/// What stands inside the brackets of `text`, a reference and nothing more.
fn referred_to(text: &str) -> Option<&str> {
    let within = text.strip_prefix("$(").and_then(|rest| rest.strip_suffix(')'));
    within.or_else(|| text.strip_prefix("${").and_then(|rest| rest.strip_suffix('}')))
}

/// What stands for all a target needs, a list left to a run among it, in a recipe line that is
/// looked at to tell whether it asks for that ([`MakeModel::line_words_of_a_list`]).
pub(super) const ALL_IT_NEEDS: &str = "\u{f8fd}";

/// What `call`, the text of a reference, takes of a list where it is a `filter-out` or a `filter`
/// (`filter-out b.txt %.bak,$(LIST)`) of words that `read` makes text, as an
/// [`crate::plan::Each`] states it ([`crate::plan::Each::except`],
/// [`crate::plan::Each::matching`]), and the list.
fn names_taken<'c>(call: &'c str, read: &dyn Fn(&str) -> String) -> Option<(Vec<String>, Vec<String>, &'c str)> {
    let (leaves_out, call) = match call.strip_prefix("filter-out") {
        Some(rest) => (true, rest),
        None => (false, call.strip_prefix("filter")?),
    };
    let (words, list) = call.split_once(',')?;
    let is_text = |word: &str| {
        let is_more = |c: char| "$(){}\\*?[".contains(c) || matches!(c, HELD_OPEN | HELD_CLOSE);
        !word.contains(is_more) && word.matches('%').count() < 2
    };
    let words = words.strip_prefix([' ', '\t'])?;
    if words.matches(['(', '{']).count() != words.matches([')', '}']).count() {
        return None;
    }
    let words = read(words);
    let mut words: Vec<String> = words.split_whitespace().map(|word| is_text(word).then(|| word.replace('%', "*"))).collect::<Option<_>>()?;
    words.sort();
    words.dedup();
    match leaves_out {
        true => Some((words, Vec::new(), list.trim())),
        // A `filter` by no word takes none.
        false if words.is_empty() => None,
        false => Some((Vec::new(), words, list.trim())),
    }
}

/// The prerequisites of a target that are not order-only, but for the target
/// itself, which is made from no file of its own name.
#[derive(Debug, Default, Clone)]
pub(super) struct Needed {
    /// Each name once, at the place its rule gives it first, as an order-only one or not.
    pub once: Vec<String>,
    /// The names as the rule gives them, one given twice twice.
    pub every: Vec<String>,
}

impl Needed {
    /// The prerequisites `names` of `target`.
    pub fn of(names: &[String], target: &str) -> Needed {
        Needed::among(names, names, target)
    }

    /// The prerequisites `names` of `target`, which stand among `all`, the order-only ones
    /// with them. One that is given as both is a normal one, where it is given first.
    pub fn among(all: &[String], names: &[String], target: &str) -> Needed {
        use crate::plan::listing::{prerequisites, same_prerequisite};
        let without_itself = |names: Vec<String>| names.into_iter().filter(|name| name != target).collect();
        // Which of two places names a file first is refused where the
        // prerequisites are the plan's ([`super::planner::expanded_prereqs`]).
        let mut once = prerequisites(all, target).unwrap_or_else(|_| names.to_vec());
        once.retain(|name| names.iter().any(|normal| same_prerequisite(normal, name)));
        Needed { once: without_itself(once), every: without_itself(names.to_vec()) }
    }
}

/// Automatic variables ($@, $<, $^, $+, $|, $*) and `foreach` loop variables, and what
/// the lines of a recipe assign.
#[derive(Debug, Default, Clone)]
pub struct Autos {
    map: HashMap<String, String>,
    /// What the `$(eval …)` of the recipe lines read so far assigns, for what is
    /// read after it: one table for the whole recipe, which the variables of a
    /// `foreach` or a `call` inside it share. `None` outside a recipe.
    given: Option<std::rc::Rc<std::cell::RefCell<HashMap<String, AssignedInARecipe>>>>,
}

/// `target`, one a rule line gives, with the `%` of a pattern as it stands, and any other as
/// text ([`PERCENT`]): one ahead of which a backslash stands. The backslashes ahead of a `%`
/// are read in pairs, and the first that has none left over is the pattern's.
fn with_its_percents_read(target: &str) -> String {
    if !target.contains("\\%") {
        return target.to_string();
    }
    let (mut read, mut left) = (String::new(), target);
    while let Some(at) = left.find('%') {
        let ahead = left[..at].trim_end_matches('\\');
        let backslashes = at - ahead.len();
        read.push_str(ahead);
        read.push_str(&"\\".repeat(backslashes / 2));
        if backslashes % 2 == 0 {
            return read + &left[at..];
        }
        read.push(PERCENT);
        left = &left[at + 1..];
    }
    read + left
}

/// `text` with each `%` that is text as it is ([`PERCENT`]).
pub(super) fn with_percents(text: &str) -> String {
    text.replace(PERCENT, "%")
}

/// What a recipe line assigns a variable (`$(eval NAME := …)`).
#[derive(Debug, Clone)]
struct AssignedInARecipe {
    variable: Variable,
    /// In place of a command line's value, and of any assigned without `override`.
    overrides: bool,
    /// Added to what the run gives the variable, which the plan tells from a command line's
    /// value ([`MakeModel::is_left_to_a_run`]).
    told: bool,
}

impl Autos {
    /// The variables of a recipe before its first line, with no automatic one set.
    pub(super) fn of_a_recipe() -> Autos {
        Autos { given: Some(Default::default()), ..Autos::default() }
    }

    /// Whether they are those of a recipe.
    fn is_a_recipes(&self) -> bool {
        self.given.is_some()
    }

    /// These variables for a reader of its own: what the lines it reads assign,
    /// no other reader of the recipe sees.
    pub(super) fn apart(&self) -> Autos {
        let given = self.given.as_ref().map(|given| given.borrow().clone()).unwrap_or_default();
        Autos { map: self.map.clone(), given: Some(std::rc::Rc::new(std::cell::RefCell::new(given))) }
    }

    /// The parameters that the variables hold which the recipe lines read so far
    /// assign at once (`:=`).
    pub(super) fn read_by_assignments(&self) -> Vec<String> {
        let opens = format!("{HELD_OPEN}p");
        let read = |text: &str| -> Vec<String> {
            text.split(&opens).skip(1).filter_map(|read| Some(read.split_once(HELD_SEP)?.0.to_string())).collect()
        };
        let given = self.given.iter().flat_map(|given| given.borrow().values().cloned().collect::<Vec<_>>());
        given.map(|one| one.variable).filter(|variable| variable.simple).flat_map(|variable| read(&variable.value)).collect()
    }

    /// The target whose recipe is read with these variables, where one is.
    fn recipe_of(&self) -> Option<&str> {
        self.given.as_ref()?;
        self.target().filter(|target| !target.contains(NO_TARGET))
    }

    /// The variables the recipe lines read so far have assigned, by name.
    fn assigned(&self) -> std::collections::BTreeMap<String, AssignedInARecipe> {
        let assigned = self.given.iter().flat_map(|given| given.borrow().clone());
        assigned.collect()
    }

    /// The variable `name` as a line of the recipe has assigned it.
    fn given(&self, name: &str) -> Option<Variable> {
        self.given.as_ref()?.borrow().get(name).map(|one| one.variable.clone())
    }

    /// Whether a line of the recipe has assigned the variable `name` in place of a
    /// command line's value.
    fn overrides(&self, name: &str) -> bool {
        self.given.as_ref().is_some_and(|given| given.borrow().get(name).is_some_and(|one| one.overrides))
    }

    /// Each automatic variable bound to text no file name holds, so that a value
    /// made of the target being built shows that it is. The text has a folder and a suffix,
    /// so that `$(basename $@)`, `$(@F)` and `$@` are three values.
    fn bound() -> Autos {
        let mut autos = Autos::of_a_recipe();
        for automatic in ["@", "<", "^", "+", "?", "*", "|"] {
            autos.set(automatic, &format!("{NO_TARGET}/{NO_TARGET}.{NO_TARGET}"));
        }
        autos
    }

    /// What a recipe for `target` reads: its name, what it needs of each kind as
    /// the rule names it, and what the `%` of a pattern rule stands for in the name.
    /// The order-only prerequisites are `$|` and no other list; a name given as
    /// both is a normal one.
    pub(super) fn of_rule(target: &str, needs: &Needed, order_only: &[String], stem: Option<&Stem>) -> Autos {
        let mut autos = Autos::of_a_recipe();
        autos.set("@", &folders::as_a_recipe_reads(target));
        autos.set_needs(needs);
        let mut last: Vec<&str> = Vec::new();
        for name in order_only {
            let normal = needs.once.iter().any(|need| crate::plan::listing::same_prerequisite(need, name));
            if !normal && !last.contains(&name.as_str()) {
                last.push(name);
            }
        }
        autos.set("|", &folders::as_a_recipe_reads(&last.join(" ")));
        if let Some(stem) = stem {
            autos.set("*", &crate::plan::stem_values::given_by_the_stem(stem, target));
        }
        autos
    }
    /// Bind what the target needs, those of its prerequisites that are not
    /// order-only: `$^` has each name once, `$+` every name its rule gives, `$<` the first of
    /// those, and `$?` is the build's to say ([`HeldKind::Newer`]).
    fn set_needs(&mut self, needs: &Needed) {
        let once = folders::as_a_recipe_reads(&needs.once.join(" "));
        self.set("<", &folders::as_a_recipe_reads(needs.every.first().map_or("", String::as_str)));
        self.set("^", &once);
        self.set("+", &crate::plan::listing::as_given(&folders::as_a_recipe_reads(&needs.every.join(" "))));
        let newer = if needs.once.is_empty() { String::new() } else { hold(HeldKind::Newer, "$?", &once) };
        self.set("?", &newer);
    }
    pub fn set(&mut self, k: &str, v: &str) {
        self.map.insert(k.to_string(), v.to_string());
    }
    /// Bind the automatic variable `k` to the value a run gives the parameter `name`.
    pub(super) fn set_to_parameter(&mut self, k: &str, name: &str) {
        self.set(k, &hold(HeldKind::Param, name, ""));
    }
    /// Whether `text` holds a name that a loop over a listing, or the target being
    /// built, stands for: one name, which is there.
    fn names_one(&self, text: &str) -> bool {
        use crate::plan::listing::marks;
        let of_several = |k: &str| matches!(k, "<" | "^" | "+" | "?" | "|") || k.bytes().all(|b| b.is_ascii_digit());
        let mut ones = self.map.iter().filter(|(k, _)| !of_several(k)).flat_map(|(_, v)| marks(v));
        let of = marks(text);
        !of.is_empty() && ones.any(|one| of.iter().any(|mark| !mark.first && mark.reading == one.reading))
    }
    /// Whether one of them has `text` in it.
    fn hold(&self, text: &str) -> bool {
        self.map.values().any(|value| value.contains(text))
    }
    /// The target these are bound for, when one is.
    pub(super) fn target(&self) -> Option<&str> {
        self.get("@")
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.map.get(k).map(|s| s.as_str())
    }
    /// How many arguments the `$(call …)` is given that reads the text these are bound for.
    fn parameters(&self) -> usize {
        self.map.keys().filter_map(|k| k.parse().ok()).max().unwrap_or(0)
    }
    /// These variables without the parameters of a `$(call …)`.
    fn without_parameters(&self) -> Autos {
        let map = self
            .map
            .iter()
            .filter(|(k, _)| !k.bytes().all(|b| b.is_ascii_digit()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Autos { map, given: self.given.clone() }
    }
}

/// The command that prints what `$(subst FROM,TO,TEXT)` gives for `args`, where TEXT
/// alone holds what a run gives: the build runs it once that is known.
fn replacement(args: &[String]) -> Option<String> {
    let [from, to, text] = args else { return None };
    let as_written = |part: &String| !super::run_text::holds(part) && !part.contains('\n');
    if args.iter().any(|part| crate::plan::stem_values::holds_mark(part)) {
        return None;
    }
    if from.is_empty() || !as_written(from) || !as_written(to) || crate::plan::listing::holds_stand_in(text) {
        return None;
    }
    let escaped = |part: &str, special: &str| {
        part.chars().fold(String::new(), |out, c| if special.contains(c) { out + "\\" + &c.to_string() } else { out + &c.to_string() })
    };
    let script = format!("s/{}/{}/g", escaped(from, "\\/.*[]^$"), escaped(to, "\\/&"));
    let quoted = |text: &str| format!("'{}'", text.replace('\'', "'\\''"));
    Some(format!("printf %s {} | sed {}", quoted(text), quoted(&script)))
}

/// Names recognised as Makefile functions (vs. variable references).
fn is_make_function(name: &str) -> bool {
    matches!(
        name,
        "patsubst" | "subst" | "foreach" | "addprefix" | "addsuffix" | "wildcard" | "shell"
            | "dir" | "notdir" | "basename" | "strip" | "filter" | "filter-out"
            | "word" | "wordlist" | "words" | "firstword" | "lastword" | "sort" | "eval"
            | "call" | "if" | "or" | "and" | "join" | "findstring" | "suffix"
            | "error" | "realpath" | "abspath" | "file" | "origin"
    )
}

/// The functions of a build configuration that owlmake does not implement: how a
/// variable is written rather than what it holds, and a message.
const NOT_IMPLEMENTED: [&str; 4] = ["flavor", "value", "info", "warning"];

/// Whether a `$(…)` body looks like a call to a function this parser does not
/// implement — a leading bare word followed by a space. Anything holding a `$` in
/// that word is a computed variable name (`$($(x)) …`), not a call.
fn looks_like_function_call(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('$')
        && name.chars().all(|c| c.is_ascii_lowercase() || c == '-')
}

/// The logical lines of a configuration's text: each line with the lines a
/// backslash at its end continues it with.
///
/// Outside a recipe, a backslash-newline and the blanks on either side of it
/// are one blank, however many of them follow one another: `A = x \`, `   y`
/// assigns `x y`. A recipe's line keeps the blanks before the backslash.
/// Inside double quotes the line goes on as the shell reads it: the
/// backslash-newline and the tab that opens the next line are taken out, and
/// the rest of that line is the quoted text.
///
/// A backslash at the end of a shell comment is part of the comment, which its
/// newline ends: what the next line holds is no part of the command before
/// it. `echo a # note \`, `echo b` is `echo a; echo b`.
fn join_continuations(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cont = false;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if cont && !cur.starts_with('\t') && own_line_recipe(&cur).is_none() {
            cur.truncate(cur.trim_end_matches([' ', '\t']).len());
            cur.push(' ');
            cur.push_str(line.trim_start_matches([' ', '\t']));
        } else if cont && before_comment(&cur).len() < cur.len() {
            cur.truncate(before_comment(&cur).len());
            if !expects_more(&cur) {
                cur.push_str("; ");
            }
            cur.push_str(line.trim_start());
        } else if cont && open_double_quote(&cur) {
            cur.push_str(line.strip_prefix('\t').unwrap_or(line));
        } else if cont {
            // Continuation: collapse leading whitespace to a single space.
            cur.push(' ');
            cur.push_str(line.trim_start());
        } else {
            cur = line.to_string();
        }
        if cur.ends_with('\\') {
            cur.pop();
            cont = true;
        } else {
            out.push(std::mem::take(&mut cur));
            cont = false;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Where a rule the repository has to write is stated: under `key` in the plan
/// file, the end of what such a rule says to whoever reaches it.
pub(super) fn stated_under(key: &str) -> String {
    format!("has to be stated under {key}: in {}!", crate::spec::PLAN_FILE)
}

/// Where a repository states how it publishes a release, the end of what the
/// command that publishes one says to whoever runs it in a repository that says
/// nothing of it.
pub(super) fn published_under() -> String {
    format!("under targets: in {}.", crate::spec::PLAN_FILE)
}

/// `recipe`, the recipe of a rule for `targets`, as the rule's line names them,
/// that can only say the repository has to write the rule: a module, a mirror,
/// a mapping set or a release artefact the configuration declares its own. Its
/// reader is sent where the plan file states such a rule ([`stated_under`]):
/// under `imports` for a module or a mirror, under `targets` for anything else.
fn sent_to_the_plan_file(recipe: Vec<String>, targets: &str) -> Vec<String> {
    static ELSEWHERE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let elsewhere =
        ELSEWHERE.get_or_init(|| regex::Regex::new(r"needs to be (overwritten|defined?) in \S+\.Makefile!").unwrap());
    static PUBLISHED: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let published =
        PUBLISHED.get_or_init(|| regex::Regex::new(r"(public release workflow) in \S+\.Makefile\.").unwrap());
    if !recipe.iter().any(|line| elsewhere.is_match(line) || published.is_match(line)) {
        return recipe;
    }
    let imported = targets.split_whitespace().any(|t| t.starts_with("$(IMPORTDIR)/") || t.starts_with("$(MIRRORDIR)/"));
    let stated = stated_under(if imported { "imports" } else { "targets" });
    recipe
        .into_iter()
        .map(|line| elsewhere.replace_all(&line, regex::NoExpand(&stated)).into_owned())
        .map(|line| published.replace_all(&line, format!("$1 {}", published_under())).into_owned())
        .collect()
}

/// `value`, as a configuration gives it to `OWLTOOLS`, without the heap size
/// set in front of the command: `OWLTOOLS_MEMORY=$(OWLTOOLS_MEMORY) owltools
/// --use-catalog` is `owltools --use-catalog`.
fn without_heap_size(value: &str) -> &str {
    match value.split_once([' ', '\t']) {
        Some((word, rest)) if word.starts_with("OWLTOOLS_MEMORY=") && !rest.trim().is_empty() => rest.trim_start(),
        _ => value,
    }
}

/// Whether a newline after the recipe line `line` ends no command: `line` holds
/// none yet, or it ends in an operator, a reserved word or the `)` of a `case`
/// pattern, which the shell reads a command after.
fn expects_more(line: &str) -> bool {
    let line = line.trim_start_matches(['\t', ' ', '@', '+', '-']).trim_end();
    line.is_empty()
        || line.ends_with([';', '&', '|', '('])
        || line.ends_with(')') && line.matches(')').count() > line.matches('(').count()
        || matches!(
            line.split_whitespace().next_back(),
            Some("if" | "then" | "elif" | "else" | "while" | "until" | "do" | "in" | "{" | "!")
        )
}

/// Whether the shell, reading `line`, is inside double quotes at its end: a
/// backslash outside single quotes takes the character after it as it is,
/// and single quotes hold a double quote as text.
fn open_double_quote(line: &str) -> bool {
    let (mut single, mut double) = (false, false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            '\\' if !single => {
                chars.next();
            }
            _ => {}
        }
    }
    double
}

/// One frame of the conditional-directive stack: `active` is whether this
/// branch's body is currently in effect; `taken` records that some branch of
/// this `if…else…endif` has already been selected (so later `else`s don't fire).
/// `flags` holds the workflow flags the conditional consults — every branch of
/// the conditional is gated by them, `else` included. `at_its_last_half` is whether no
/// `else` may follow: one that tests nothing has.
#[derive(Debug, Clone)]
struct CondFrame {
    active: bool,
    taken: bool,
    flags: Vec<String>,
    at_its_last_half: bool,
    /// Which of the halves of all the conditionals read so far the lines now stand in, and
    /// 0 where a file that is included in none is read.
    half: usize,
}

/// A conditional that decided which lines are read, as it was answered there.
#[derive(Clone, Debug)]
struct AskedAsRead {
    asked: CondKind,
    answer: bool,
    /// The value each variable had that it read.
    read: std::collections::BTreeMap<String, String>,
}

/// The innermost half of a conditional a line inside `cond` stands in, and 0 for none.
fn half_of(cond: &[CondFrame]) -> usize {
    cond.iter().rev().map(|frame| frame.half).find(|half| *half != 0).unwrap_or(0)
}

/// Whether a line inside the conditionals `cond` is read only where one that stands in
/// `half` is ([`half_of`]).
fn stands_in(cond: &[CondFrame], half: usize) -> bool {
    half == 0 || cond.iter().any(|frame| frame.half == half)
}

/// A parsed conditional directive. Operands are kept raw (unexpanded); the
/// variable table is consulted at evaluation time via `MakeModel::eval_cond`.
#[derive(Debug)]
enum Directive {
    If(CondKind),
    ElseIf(CondKind),
    Else,
    Endif,
}

#[derive(Clone, Debug)]
enum CondKind {
    Eq(Operand, Operand),
    Ne(Operand, Operand),
    Def(String),
    Ndef(String),
}

/// One side of an `ifeq`: a text, the blanks its expansion opens and ends with included.
/// Where a `$(strip …)` is all of it, it is what that is given, `stripped`: what is
/// compared is without the white space around it.
#[derive(Clone, Debug)]
struct Operand {
    text: String,
    stripped: bool,
}

impl From<&str> for Operand {
    fn from(text: &str) -> Operand {
        let inner = within_strip(text);
        Operand { text: inner.unwrap_or(text).to_string(), stripped: inner.is_some() }
    }
}

impl Operand {
    /// The variable whose value is all there is to it.
    fn alone(&self) -> Option<&str> {
        let within = |open, close| self.text.strip_prefix(open)?.strip_suffix(close);
        let name = within("$(", ")").or_else(|| within("${", "}"))?;
        crate::plan::is_parameter_name(name).then_some(name)
    }

    /// `value`, what the text expands to, as it is compared.
    fn compared(&self, value: String) -> String {
        match self.stripped {
            true => crate::plan::without_blanks(&value),
            false => value,
        }
    }
}

/// Parse a non-recipe line as a Makefile conditional directive, or `None` if it
/// is not one. Handles `ifeq`/`ifneq` (both `(a,b)` and quoted `"a" "b"` forms),
/// `ifdef`/`ifndef`, `else` (bare and `else if…`), and `endif`. What follows an
/// `endif`, or an `else` that opens no conditional of its own, says nothing.
fn parse_conditional(trimmed: &str) -> Option<Directive> {
    let (word, rest) = trimmed.split_once([' ', '\t']).unwrap_or((trimmed, ""));
    match word {
        "endif" => Some(Directive::Endif),
        "else" => Some(parse_cond_kind(rest.trim()).map_or(Directive::Else, Directive::ElseIf)),
        _ => parse_cond_kind(trimmed).map(Directive::If),
    }
}

/// Parse the `if*` keyword and operands of a conditional (no leading `else`). A blank
/// stands after the keyword. An `ifeq` that names no two texts is given as an `ifdef` of a
/// variable without a name, and is refused where it is asked
/// ([`MakeModel::name_what_is_tested`]).
fn parse_cond_kind(s: &str) -> Option<CondKind> {
    let (word, rest) = s.split_once([' ', '\t']).unwrap_or((s, ""));
    let rest = rest.trim();
    let equal = match word {
        "ifeq" => true,
        "ifneq" => false,
        "ifdef" => return Some(CondKind::Def(rest.to_string())),
        "ifndef" => return Some(CondKind::Ndef(rest.to_string())),
        _ => return None,
    };
    let operands = rest.starts_with(['(', '"', '\'']).then(|| parse_eq_operands(rest)).flatten();
    let operands = operands.map(|(a, b)| (Operand::from(a.as_str()), Operand::from(b.as_str())));
    Some(match operands {
        Some((a, b)) if equal => CondKind::Eq(a, b),
        Some((a, b)) => CondKind::Ne(a, b),
        None => CondKind::Def(String::new()),
    })
}

/// Parse the two operands of an `ifeq`/`ifneq`: either `(a,b)` (comma split at
/// the top paren level) or two quoted strings `"a" "b"` / `'a' 'b'`. The blanks on
/// either side of the comma are no part of the operands, and those next to the brackets
/// are.
fn parse_eq_operands(s: &str) -> Option<(String, String)> {
    if let Some(inner) = s.strip_prefix('(') {
        // Take up to the matching close paren; split on the first top-level comma.
        let mut depth = 0usize;
        let mut comma = None;
        let mut end = None;
        for (idx, c) in inner.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    if depth == 0 {
                        end = Some(idx);
                        break;
                    }
                    depth -= 1;
                }
                ',' if depth == 0 && comma.is_none() => comma = Some(idx),
                _ => {}
            }
        }
        let comma = comma?;
        let end = end?;
        if end < comma {
            return None;
        }
        let blank = [' ', '\t'];
        let a = inner[..comma].trim_end_matches(blank).to_string();
        let b = inner[comma + 1..end].trim_start_matches(blank).to_string();
        return Some((a, b));
    }
    // Quoted form: two quote-delimited tokens separated by whitespace.
    let a_q = s.chars().next()?;
    let rest = &s[a_q.len_utf8()..];
    let a_end = rest.find(a_q)?;
    let a = rest[..a_end].to_string();
    let after = rest[a_end + a_q.len_utf8()..].trim_start();
    let b_q = after.chars().next()?;
    if b_q != '"' && b_q != '\'' {
        return None;
    }
    let brest = &after[b_q.len_utf8()..];
    let b_end = brest.find(b_q)?;
    Some((a, brest[..b_end].to_string()))
}

/// `line` without the comment it ends in, as make reads a line of the configuration
/// that is no recipe line, whose comments are its shell's ([`before_comment`]).
///
/// A `#` starts a comment unless an odd number of backslashes stands before it. Half of
/// them stay, before a comment as before a `#` that is text: the value of
/// `SL_PREFIXES="PREFIX owl: <http://www.w3.org/2002/07/owl\#>"` holds `owl#`, which is
/// what reaches the SPARQL endpoint.
///
/// Inside a reference, `$(shell echo a \#b)`, a `#` starts none and a backslash is the
/// function's to read.
fn strip_comment(line: &str) -> String {
    let mut out = String::new();
    let mut backslashes = 0usize;
    let mut at = 0;
    while let Some(c) = line[at..].chars().next() {
        let from = at;
        at += c.len_utf8();
        match (c, line[at..].chars().next()) {
            ('#', _) => {
                out.truncate(out.len() - backslashes.div_ceil(2));
                if backslashes % 2 == 0 {
                    break;
                }
            }
            ('$', Some('(' | '{')) => at = read_balanced(line, at).1,
            ('$', Some('$')) => at += 1,
            _ => {}
        }
        backslashes = if c == '\\' { backslashes + 1 } else { 0 };
        out.push_str(&line[from..at]);
    }
    out
}

/// What a line about one variable says of it.
#[derive(Debug, PartialEq)]
enum Says<'a> {
    /// `NAME = VALUE`, with the operator.
    Assigned { name: &'a str, op: &'a str, value: &'a str },
    /// `define NAME`: what the line holds after the word. The value is the lines below,
    /// through `endef`.
    Defined(&'a str),
    /// `undefine NAME`.
    Undefined(&'a str),
}

impl Says<'_> {
    /// The variable, as [`read_in`] names one: of a name made of other variables, what it
    /// opens with and a `*`.
    fn name_as_read(&self) -> String {
        let name = match self {
            Says::Assigned { name, .. } | Says::Undefined(name) => name,
            Says::Defined(header) => variable_definition(header).map_or(*header, |(name, _, _)| name),
        };
        match name.find('$') {
            Some(at) => format!("{}*", &name[..at]),
            None => name.to_string(),
        }
    }
}

/// Where, among the lines below a `define`, the `endef` that closes it is. A comment may
/// follow the word, and a line a tab opens is one of the value. Each `define` among the
/// lines opens a block that an `endef` of its own closes, but in a half of a conditional
/// that is not `taken`: nothing there is read, and the first `endef` closes the block.
fn closing_endef(lines: &[String], taken: bool) -> Option<usize> {
    let mut open = 1;
    lines.iter().position(|line| {
        if !taken {
            return strip_comment(line).trim() == "endef";
        }
        match line.split_whitespace().next().filter(|_| !line.starts_with('\t')) {
            Some("define") => open += 1,
            Some("endef") => open -= 1,
            _ => {}
        }
        open == 0
    })
}

/// `line` as one about a variable, under the words it opens with: `override`, whose
/// variable no command line gives another value, `export`, whose variable is in the
/// environment of the recipes' commands, and `private`, whose variable the recipes do not
/// read. They may be combined. A word is itself the name
/// where an operator follows it (`override = 1`), and one that nothing about a variable
/// follows opens another line (`export NAME`).
fn variable_line(line: &str) -> Option<(Vec<&str>, Says<'_>)> {
    let (mut modifiers, mut rest) = (Vec::new(), line.trim_start());
    loop {
        if let Some((name, op, value)) = variable_definition(rest) {
            return Some((modifiers, Says::Assigned { name, op, value }));
        }
        let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        match word {
            "define" => return Some((modifiers, Says::Defined(after.trim()))),
            "undefine" => return Some((modifiers, Says::Undefined(after.trim()))),
            "export" | "override" | "private" => modifiers.push(word),
            _ => return None,
        }
        rest = after.trim_start();
    }
}

/// `text`, lines of the build configuration, with what reads as a reference of a plan's and
/// is text stated as a plan states it ([`crate::plan::text`]). `${NAME}` is a variable of the
/// configuration, and so is `$${NAME}` in the name of a prerequisite that is expanded twice.
fn as_a_plan_states_it(text: &str) -> std::borrow::Cow<'_, str> {
    let expands_twice = text.contains(".SECONDEXPANSION");
    crate::plan::text::stated_where(text, &|at| {
        let before = &text[..at];
        let dollars = before.len() - before.trim_end_matches('$').len();
        let of_a_recipe = || before.rsplit('\n').next().is_some_and(|line| line.starts_with('\t'));
        dollars % 2 == 0 && (dollars == 0 || !expands_twice || of_a_recipe())
    })
}

/// The variables of its environment the recipe line `line` reads as its shell
/// does: `$$NAME` and `$${NAME}`, the names after a `$` the configuration
/// leaves to the shell.
fn environment_references(line: &str) -> Vec<String> {
    line.split("$$")
        .skip(1)
        .map(|after| after.strip_prefix("{!").or(after.strip_prefix('{')).unwrap_or(after))
        .map(|after| after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>())
        .filter(|name| crate::plan::is_shell_name(name))
        .collect()
}

/// The assignment `line` is, under what it opens with ([`variable_line`]): the name, the
/// operator and the value.
fn parse_assignment(line: &str) -> Option<(&str, &str, &str)> {
    match variable_line(line)?.1 {
        Says::Assigned { name, op, value } => Some((name, op, value)),
        Says::Defined(_) | Says::Undefined(_) => None,
    }
}

/// The variable a rule's line gives its targets, from what the line has after
/// the colon, where that is one: how it gives it, its name, the operator and the
/// value (`private V = 1`). A word that says how is itself the name where the
/// operator follows it (`export = 1`).
fn parse_target_variable(rest: &str) -> Option<(Given, &str, &str, &str)> {
    let mut how = Given::default();
    let mut line = rest.trim_start();
    loop {
        if let Some((name, op, value)) = variable_definition(line) {
            how.yields = op == "?=";
            return Some((how, name, op, value));
        }
        let (word, after) = line.split_once(char::is_whitespace)?;
        match word {
            "private" => how.private = true,
            "override" => how.overriding = true,
            "export" => how.export = Some(true),
            "unexport" => how.export = Some(false),
            _ => return None,
        }
        line = after.trim_start();
    }
}

/// `line` as one that defines a variable: its name, the operator and the value.
/// The name is all there is before the operator, whatever its characters, and a
/// reference in it (`$(N)_A = 1`) is part of it, whatever stands in the reference.
/// It is one word, which may be empty, and holds no colon but an operator's.
fn variable_definition(line: &str) -> Option<(&str, &str, &str)> {
    let mut at = 0;
    loop {
        let rest = &line[at..];
        let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let operator = ["::=", ":=", "+=", "?=", "!=", "="].into_iter().find(|op| rest[blanks..].starts_with(op));
        if let Some(op) = operator {
            return Some((&line[..at], op, rest[blanks + op.len()..].trim_start()));
        }
        let next = rest.chars().next().filter(|c| blanks == 0 && !matches!(c, ':' | '#'))?;
        at = match next == '$' && rest[1..].starts_with(['(', '{']) {
            true => read_balanced(line, at + 1).1,
            false => at + next.len_utf8(),
        };
    }
}

/// What the rule `line`, whose colon stands at `colon`, has after it, or after both
/// where it has two.
fn after_the_colon(line: &str, colon: usize) -> &str {
    let rest = &line[colon + 1..];
    rest.strip_prefix(':').unwrap_or(rest)
}

/// Whether a backslash makes the character of `text` at `at` a part of the text: one that is
/// no part itself of a pair before it.
fn is_escaped(text: &str, at: usize) -> bool {
    text[..at].bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1
}

/// The name that `word`, a word of a rule's line, gives: `a:b.txt` where it is `a\:b.txt`. A
/// backslash before anything but a colon is part of the name.
fn name_written(word: &str) -> String {
    let mut name = String::with_capacity(word.len());
    for part in word.split_inclusive(':') {
        let text = part.strip_suffix(':').unwrap_or(part);
        if text.len() == part.len() || !is_escaped(part, text.len()) {
            name.push_str(part);
            continue;
        }
        let backslashes = text.len() - text.trim_end_matches('\\').len();
        name.push_str(&text[..text.len() - backslashes / 2 - 1]);
        name.push(':');
    }
    crate::plan::plain_name(&name).to_string()
}

/// Index of the rule-separating ':' (not part of `:=`), outside every reference. One with a
/// backslash before it is part of a name.
fn rule_colon(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'$' if matches!(bytes.get(i + 1), Some(b'(' | b'{')) => i = read_balanced(line, i + 1).1,
            b':' if is_escaped(line, i) => i += 1,
            b':' => {
                let assigns = bytes[i + 1..].starts_with(b"=") || bytes[i + 1..].starts_with(b":=");
                return (!assigns).then_some(i);
            }
            _ => i += 1,
        }
    }
    None
}

/// Whether the line `raw`, which is `line` without its comment, names a rule by itself: it
/// has a colon, which stands before any recipe line it holds.
fn names_a_rule(line: &str, raw: &str) -> bool {
    rule_colon(line).is_some_and(|colon| unquoted_semicolon(raw).is_none_or(|at| colon < at))
}

/// Whether `text` opens a reference (`$(NAME`) that no bracket closes.
fn leaves_a_reference_open(text: &str) -> bool {
    let mut at = 0;
    while let Some(dollar) = text[at..].find('$').map(|from| at + from) {
        at = dollar + 1;
        if text[at..].starts_with(['(', '{']) {
            let (inner, end) = read_balanced(text, at);
            if end < at + inner.len() + 2 {
                return true;
            }
            at = end;
        } else if text[at..].starts_with('$') {
            at += 1;
        }
    }
    false
}

/// Whether `text` holds more than blanks and what commands print, in each reading of a
/// choice it holds.
fn may_say_something(text: &str) -> bool {
    pieces(text).into_iter().any(|piece| match piece {
        Piece::Text(plain) => !plain.trim().is_empty(),
        Piece::Held(held) => match held.kind {
            HeldKind::Expanded | HeldKind::Stripped | HeldKind::Named => false,
            HeldKind::Chosen => functions::texts_of(&held.command)[1..].iter().any(|text| may_say_something(text)),
            _ => true,
        },
    })
}

/// Index of the `;` that ends the prerequisites of a rule whose line holds the
/// first line of its recipe: `target: needs ; command`. `None` for any other line,
/// a variable a rule sets for its target (`target: NAME = a; b`) among them.
fn own_line_recipe(line: &str) -> Option<usize> {
    if line.starts_with('\t') || parse_assignment(line).is_some() {
        return None;
    }
    let colon = rule_colon(line)?;
    let at = unquoted_semicolon(line)?;
    (at > colon && parse_target_variable(after_the_colon(line, colon)).is_none()).then_some(at)
}

/// Index of the first `;` of `text` that stands for itself: one before any
/// comment, outside every variable reference, with no backslash in front of it.
fn unquoted_semicolon(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b';' => return Some(i),
            b'#' => return None,
            b'\\' => i += 2,
            b'$' if matches!(bytes.get(i + 1), Some(b'(' | b'{')) => i = read_balanced(text, i + 1).1,
            b'$' => i += 2,
            _ => i += 1,
        }
    }
    None
}

/// The target pattern of a static pattern rule, whose colon `needs` holds, and
/// what follows it: `%.out` and `%.in` for `b.out: %.out: %.in`.
fn static_pattern(needs: &str) -> Option<(String, String)> {
    let mut colon = outside_dates(needs, ':')?;
    while is_escaped(needs, colon) {
        colon += 1 + outside_dates(&needs[colon + 1..], ':')?;
    }
    let (pattern, rest) = (needs[..colon].trim(), &needs[colon + 1..]);
    let one = is_pattern(pattern) && !pattern.contains(char::is_whitespace);
    one.then(|| (name_written(pattern), rest.to_string()))
}

/// The first word of a list of prerequisites with a colon that is no part of its name: one
/// with no backslash before it, in the text of the word itself. The line is read for its
/// colons before a second expansion reads the references it leaves (`$(NAME:a=b)`), so one
/// in those counts, and one in a reference of the plan's own (`{param:NAME}`) does not.
fn word_with_a_colon(needs: &str) -> Option<&str> {
    let plain = |word: &&str| !word.contains([HELD_OPEN, '{']) && !crate::plan::listing::holds_stand_in(word);
    let has_one = |word: &&str| rule_colon(word).is_some() || word.contains(":=");
    let expanded_again = |word: &&str| {
        let mut opens = word.match_indices(['$', ':']).map(|(at, _)| at).filter(|at| !is_escaped(word, *at));
        let refers = |at: &usize| word[*at..].starts_with("$(") || word[*at..].starts_with("${");
        opens.find(refers).is_some_and(|_| opens.any(|at| word[at..].starts_with(':')))
    };
    let of_the_plan = |word: &&str| word.match_indices('{').any(|(at, _)| !word[..at].ends_with('$'));
    prerequisite_words(needs)
        .into_iter()
        .find(|word| (plain(word) && has_one(word)) || (expanded_again(word) && !word.contains(HELD_OPEN) && !of_the_plan(word)))
}

/// The pattern every name fits.
const ANY_NAME: &str = "%";

/// The words of a list of prerequisites, a reference a second expansion will read
/// (`$(subst a,b,x y)`) being part of one word, whatever stands in it.
fn prerequisite_words(needs: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut starts = None;
    let mut at = 0;
    while let Some(c) = needs[at..].chars().next() {
        if c.is_whitespace() {
            words.extend(starts.take().map(|from| &needs[from..at]));
            at += c.len_utf8();
            continue;
        }
        starts.get_or_insert(at);
        at = match needs[at..].starts_with("$(") || needs[at..].starts_with("${") {
            true => read_balanced(needs, at + 1).1,
            false => at + c.len_utf8(),
        };
    }
    words.extend(starts.map(|from| &needs[from..]));
    words
}

/// Read a balanced `(...)`/`{...}` starting at `open` (index of the bracket).
/// Returns (inner, index just past the close bracket).
fn read_balanced(s: &str, open: usize) -> (String, usize) {
    let bytes = s.as_bytes();
    let (oc, cc) = (bytes[open], closing(bytes[open]));
    let mut depth = 0i32;
    let mut i = open;
    while i < bytes.len() {
        if bytes[i] == oc {
            depth += 1;
        } else if bytes[i] == cc {
            depth -= 1;
            if depth == 0 {
                return (s[open + 1..i].to_string(), i + 1);
            }
        }
        i += 1;
    }
    (s[open + 1..].to_string(), bytes.len())
}

/// The arguments `args` gives the function `name`, as they are written, in a call that the
/// bracket `open` opens: each is expanded by itself, so a comma or a blank that a reference
/// in one gives parts nothing. The blanks after the function's name belong to no argument,
/// and every other blank to the one it is written in: `$(subst +, ,a+b)` puts a blank in.
/// The last argument a function takes holds each comma after it.
fn arguments<'a>(name: &str, args: &'a str, open: u8) -> Vec<&'a str> {
    let takes = most_arguments(name);
    let args = args.trim_start();
    let mut out = split_top_commas(args, open);
    if out.len() > takes {
        out.truncate(takes);
        let before: usize = out[..takes - 1].iter().map(|a| a.len() + 1).sum();
        out[takes - 1] = &args[before..];
    }
    out
}

/// How many arguments the function `name` takes at most.
fn most_arguments(name: &str) -> usize {
    match name {
        "subst" | "patsubst" | "foreach" | "wordlist" | "if" => 3,
        "filter" | "filter-out" | "addprefix" | "addsuffix" | "word" | "join" | "findstring" => 2,
        "or" | "and" | "call" => usize::MAX,
        _ => 1,
    }
}

/// Split on the commas that part the arguments of a call the bracket `open` opens. One
/// between two brackets of that kind is part of an argument, and one between two of the
/// other kind parts them: `$(subst a,{b,c},x)` has four.
fn split_top_commas(s: &str, open: u8) -> Vec<&str> {
    let close = closing(open);
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, b) in s.bytes().enumerate() {
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
        } else if b == b',' && depth == 0 {
            parts.push(&s[start..i]);
            start = i + 1;
        }
    }
    parts.push(&s[start..]);
    parts
}

/// The bracket that closes what the bracket `open` opens.
fn closing(open: u8) -> u8 {
    if open == b'(' { b')' } else { b'}' }
}

/// How a `%` pattern stands to a word.
enum Fit {
    /// It matches, with this stem.
    Matches(String),
    No,
    /// The word stands for the names of a listing, and the pattern matches
    /// some names such a word could stand for and not others.
    Undecided,
}

/// Match the `%` pattern `pat` against `word`. A word that holds a stand-in
/// is matched by the text every name it stands for opens and closes with:
/// the answer for all of them, where there is one answer.
fn fit(pat: &str, word: &str) -> Fit {
    use crate::plan::listing;
    if !listing::holds_stand_in(word) && !listing::holds_stand_in(pat) {
        return match match_pattern(pat, word) {
            Some(stem) => Fit::Matches(stem),
            None => Fit::No,
        };
    }
    if listing::holds_stand_in(pat) {
        return if pat == word { Fit::Matches(String::new()) } else { Fit::Undecided };
    }
    let (head, tail) = listing::literal_ends(word);
    let Some((pre, suf)) = around_the_percent(pat) else {
        let could_be = pat.len() >= head.len() + tail.len() && pat.starts_with(head) && pat.ends_with(tail);
        return if could_be { Fit::Undecided } else { Fit::No };
    };
    let opens = if head.starts_with(pre) { Some(true) } else if pre.starts_with(head) { None } else { Some(false) };
    let closes = if tail.ends_with(suf) { Some(true) } else if suf.ends_with(tail) { None } else { Some(false) };
    match (opens, closes) {
        (Some(false), _) | (_, Some(false)) => Fit::No,
        (Some(true), Some(true)) => Fit::Matches(word[pre.len()..word.len() - suf.len()].to_string()),
        _ => Fit::Undecided,
    }
}

/// Whether one of the first `n` words of `list` stands for each name of a
/// listing: the `n`-th word is then not the same word however many names
/// there are. A word made from the name of `target` is one name.
fn counted_among_names(list: &str, n: usize, target: &str) -> bool {
    list.split_whitespace().take(n).any(|word| names_a_listing_for(word, target))
}

/// Whether `name` is a name that says something ABOUT targets — `.PHONY`,
/// `.PRECIOUS`, `.INTERMEDIATE`, `.SECONDEXPANSION` — rather than naming one: a
/// dot and then capitals. A path that begins with a dot is a target like any
/// other: `../sparql/terms.sparql` and `./report.txt` are files a rule makes.
pub(crate) fn declares_about_targets(name: &str) -> bool {
    name.strip_prefix('.').is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_uppercase() || c == '_')
    })
}

/// Whether which words of `text` fit the `%` pattern `pattern`, or what its `%` stands
/// for in one, depends on what the text of a pattern target's name holds and not only
/// on where it stands. A word is told by the text around what it holds of the name, as
/// long as the pattern's own text reaches no further into the word than that.
fn the_stem_decides_what_fits(pattern: &str, text: &str) -> bool {
    use crate::plan::stem_values::{holds_mark, is_mark};
    holds_mark(pattern)
        || text.split_whitespace().filter(|w| holds_mark(w)).any(|word| {
            let (Some(from), Some(last)) = (word.find(is_mark), word.rfind(is_mark)) else { return true };
            let before = &word[..from];
            let after = &word[last + word[last..].chars().next().map_or(0, char::len_utf8)..];
            match around_the_percent(pattern) {
                Some((opens, closes)) => opens.len() > before.len() || closes.len() > after.len(),
                None => {
                    pattern.len() > before.len() + after.len() && pattern.starts_with(before) && pattern.ends_with(after)
                }
            }
        })
}

/// Whether the extension of the file name `word` ends in, where it has one, is in the
/// text after what the word holds of a pattern target's name, whatever that is.
fn extension_is_written(word: &str) -> bool {
    use crate::plan::stem_values::is_mark;
    word.rsplit_once(is_mark).is_none_or(|(_, after)| after.contains(['.', '/']))
}

/// What stands for each word of a list while what is made of one is read
/// ([`MakeModel::for_each_word`]): a character nothing is written with.
const EACH_WORD: &str = "\u{F8E8}";

/// What a function gives where one of its arguments holds the text of a pattern
/// target's name ([`MakeModel::of_the_name`]).
enum OfTheName {
    /// What it gives for any text, which stands where the function puts it.
    AsText,
    /// This, which the target computes from the text.
    Value(String),
    /// Nothing a plan can state.
    Unstated,
}

/// Match a `%` pattern against a word, returning the stem if it matches.
pub(crate) fn match_pattern(pat: &str, word: &str) -> Option<String> {
    match around_the_percent(pat) {
        Some((pre, suf)) => {
            if word.len() >= pre.len() + suf.len()
                && word.starts_with(pre)
                && word.ends_with(suf)
            {
                Some(word[pre.len()..word.len() - suf.len()].to_string())
            } else {
                None
            }
        }
        None => (pat == word).then(|| String::new()),
    }
}

/// How an expansion holds a command the build runs, from the reading of the
/// configuration to the writing of the step that uses what it prints: the
/// kind, a key, and the command, between marks no recipe writes. It is written
/// into no plan — [`MakeModel::carry`] writes each as what the plan says, and
/// [`MakeModel::settle`] answers the ones a plan's shape depends on.
const HELD_SEP: char = '\u{4}';

/// What a command is called that a line of the configuration is alone.
pub(super) const COMMAND_ALONE: &str = "line";

/// What a value read for no target holds where it names the one being built.
const NO_TARGET: char = '\u{f8ff}';

/// What stands for the `%` of a target that is text and no pattern's, while the configuration
/// is read: a plan has the `%` ([`MakeModel::name_targets_with_a_percent`]).
pub(super) const PERCENT: char = '\u{f8fc}';

/// After the name of a variable in a reference: what a line of the configuration adds to,
/// the variable having a default ([`MakeModel::default_added_to`]).
const ADDED_TO: char = '\u{5}';

/// What opens the held command that is no command but `$(file <FILE)`: the text of the file
/// after it, as it is but for the newline it ends with, and nothing where it is not there.
const TEXT_OF: char = '\u{6}';

/// What kind of command an expansion holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HeldKind {
    /// One the configuration expands where it is written: it runs when the
    /// recipe it is part of is about to run, before any line of that recipe.
    Expanded,
    /// An [`HeldKind::Expanded`] command `$(strip …)` is given alone: what it
    /// prints is used with one blank between its words and none around them.
    Stripped,
    /// One the shell of a recipe line runs, between backticks, when the line
    /// runs.
    Backticks,
    /// One an immediate assignment made, which runs once for the whole build
    /// and is referred to by name ([`MakeModel::plan_captures`]).
    Named,
    /// No command: the value a run gives the parameter the key names
    /// ([`MakeModel::unassigned`]).
    Param,
    /// No command: the value the recipes run before this one have left the variable
    /// the key names ([`MakeModel::taken`]), with a blank after it, where it has
    /// one, if a blank follows the name. Its command is the value the variable has
    /// where none has given it one.
    Given,
    /// No command: `$(wildcard PATTERNS)`, the files there are of those
    /// names. Its command is the patterns. Where the plan's shape takes it,
    /// or a step names paths with it, a stand-in takes the place of the
    /// names each pattern will give ([`crate::plan::listing`]); in the text
    /// of a recipe line the build lists them when the recipe runs.
    Wildcard,
    /// No command: what was made of a listing — by a function, or by the
    /// prerequisites of a rule that name one — as text that holds the
    /// listing's stand-ins. Where it stands in a recipe line decides how a
    /// plan says it ([`MakeModel::park_line`]). Its key is how the
    /// configuration wrote it and its command the text.
    Computed,
    /// No command: `$?`, those of the prerequisites its command names that are newer
    /// than the target, which the build finds out as the recipe is about to run.
    Newer,
    /// No command: how many words its command, text that holds the stand-ins of a listing,
    /// comes to (`$(words $^)`), which the build counts as the recipe is about to run. Its
    /// key is how the configuration wrote it.
    Counted,
    /// No command: one of two texts, by whether a third holds anything, which only the
    /// run knows ([`functions::hold_choice`]). Its key is how the configuration wrote
    /// it and its command the three.
    Chosen,
}

impl HeldKind {
    /// Whether the key names the variable the value is that of.
    fn names_a_variable(self) -> bool {
        matches!(self, HeldKind::Named | HeldKind::Param | HeldKind::Given)
    }

    /// Whether what stands here is known only to the run and is no command: the value
    /// of a variable.
    fn is_the_runs(self) -> bool {
        matches!(self, HeldKind::Param | HeldKind::Given)
    }
}

/// The variables a shell, a text tool, an interpreter or a download reads from its
/// environment by itself.
pub(super) const READ_BY_PROGRAMS: &[&str] = &[
    "PATH", "HOME", "TZ", "LANG", "LC_ALL", "LC_COLLATE", "LC_CTYPE", "LC_NUMERIC", "PYTHONPATH", "PERL5LIB",
    "http_proxy", "https_proxy", "HTTPS_PROXY", "ftp_proxy", "FTP_PROXY", "all_proxy", "ALL_PROXY", "no_proxy", "NO_PROXY",
];

/// A command an expansion holds.
#[derive(Clone, Debug)]
struct Held {
    kind: HeldKind,
    /// What tells one held command from another: a number for a command met
    /// in the text, the name for a named one.
    key: String,
    /// The command; it may hold others, whose output is part of it. Of the value of a
    /// parameter it is [`WORDS`] where only its words are read, [`OPENS_A_PATH`] where it
    /// opens the name of a file, and nothing otherwise.
    command: String,
}

/// What is held of a parameter whose words alone are read (`$(strip $(NAME))`).
const WORDS: &str = "strip";

/// What is held of a parameter whose value opens the name of a file, in a recipe that has the
/// name from the build (`$<`).
const OPENS_A_PATH: &str = "path";

impl Held {
    /// `value`, that of the parameter held, as it is read here.
    fn as_read(&self, value: String) -> String {
        match self.command.as_str() {
            WORDS => crate::plan::words_of(&value),
            OPENS_A_PATH => crate::plan::plain_name(&value).to_string(),
            _ => value,
        }
    }
}

fn hold(kind: HeldKind, key: &str, command: &str) -> String {
    let kind = match kind {
        HeldKind::Expanded => 'x',
        HeldKind::Stripped => 's',
        HeldKind::Backticks => 'b',
        HeldKind::Named => 'n',
        HeldKind::Param => 'p',
        HeldKind::Given => 'g',
        HeldKind::Computed => 'c',
        HeldKind::Wildcard => 'w',
        HeldKind::Newer => 'q',
        HeldKind::Counted => 'm',
        HeldKind::Chosen => 'i',
    };
    format!("{HELD_OPEN}{kind}{key}{HELD_SEP}{command}{HELD_CLOSE}")
}

/// A command that a build runs once, when it starts, as a plan states it.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct MadeCapture {
    pub name: String,
    /// Where the configuration has it ([`NamedCommand::at`]).
    pub at: (Vec<usize>, usize),
    /// A line that is a command alone has it run, and no assignment.
    pub alone: bool,
    pub capture: crate::plan::step::Capture,
}

/// A command an immediate assignment made ([`HeldKind::Named`]), or a line that is a
/// command alone ([`MakeModel::run_for_what_it_does`]).
#[derive(Clone, PartialEq, Eq, Debug)]
struct NamedCommand {
    name: String,
    /// The line it is made on ([`MakeModel::reading_at`]), and which of the commands of that
    /// line it is.
    at: (Vec<usize>, usize),
    command: String,
    /// The shell the configuration named where the assignment stands.
    shell: crate::plan::RecipeShell,
    /// What the lines above the assignment export, of what the command may read
    /// ([`MakeModel::exported_so_far`]).
    exported: std::collections::BTreeMap<String, crate::plan::Exported>,
    /// The variables those lines assign that stand in the place of the ones the run's
    /// environment has, of what it may read and does not name.
    assigned: std::collections::BTreeMap<String, Variable>,
    /// What it prints is used as [`HeldKind::Stripped`] says.
    strip: bool,
    /// It is no command, and the three texts of a choice ([`HeldKind::Chosen`]).
    chooses: bool,
    /// Only a text of a choice refers to it, and it runs where the choice takes that.
    on_demand: bool,
    /// What it prints is expanded where it is read ([`MakeModel::printed_variable`]).
    expanded: bool,
    /// It runs for what it does ([`crate::plan::step::Capture::prints_nothing`]).
    prints_nothing: bool,
    /// It is made by a line that is a command alone, or that prints a message.
    alone: bool,
    /// It is no command, and the text of this message a line prints.
    message: Option<Message>,
}

/// A piece of expanded text: plain text, or a held command.
enum Piece<'a> {
    Text(&'a str),
    Held(Held),
}

/// Whether `text` holds what a command prints that a build runs once, as it starts, under
/// one of `names`, or one of two texts such a command chooses.
pub(super) fn holds_one_of(text: &str, names: &std::collections::HashSet<String>) -> bool {
    let held = |name: &String| ['n', 'i'].iter().any(|kind| text.contains(&format!("{HELD_OPEN}{kind}{name}{HELD_SEP}")));
    text.contains(HELD_OPEN) && names.iter().any(held)
}

/// `text` as its plain stretches and the commands it holds, outermost only: a
/// command held inside another is part of that one's command.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find(HELD_OPEN) {
        let after = &rest[open + HELD_OPEN.len_utf8()..];
        let mut depth = 1usize;
        let close = after.char_indices().find_map(|(i, c)| {
            match c {
                HELD_OPEN => depth += 1,
                HELD_CLOSE => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(i)
        });
        // Half a held command, which something cut in two, is text.
        let Some(close) = close else { break };
        let body = &after[..close];
        let kind = match body.chars().next() {
            Some('x') => HeldKind::Expanded,
            Some('s') => HeldKind::Stripped,
            Some('b') => HeldKind::Backticks,
            Some('n') => HeldKind::Named,
            Some('p') => HeldKind::Param,
            Some('g') => HeldKind::Given,
            Some('c') => HeldKind::Computed,
            Some('w') => HeldKind::Wildcard,
            Some('q') => HeldKind::Newer,
            Some('m') => HeldKind::Counted,
            Some('i') => HeldKind::Chosen,
            _ => break,
        };
        let Some((key, command)) = body[1..].split_once(HELD_SEP) else { break };
        if open > 0 {
            out.push(Piece::Text(&rest[..open]));
        }
        out.push(Piece::Held(Held { kind, key: key.to_string(), command: command.to_string() }));
        rest = &after[close + HELD_CLOSE.len_utf8()..];
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest));
    }
    out
}

/// `value`, what a line assigns, without the blank it is written with at its end, where it
/// has one and is more than that.
fn without_its_blank(value: &str) -> Option<&str> {
    let text = value.trim_end_matches([' ', '\t']);
    (text.len() < value.len() && !text.is_empty()).then_some(text)
}

/// Whether the last argument of the function `name` is a list of words, however many
/// blanks part them.
fn reads_words(name: &str) -> bool {
    matches!(
        name,
        "abspath" | "addprefix" | "addsuffix" | "basename" | "dir" | "filter" | "filter-out" | "firstword" | "join"
            | "lastword" | "notdir" | "patsubst" | "realpath" | "sort" | "strip" | "suffix" | "word" | "wordlist" | "words"
    )
}

/// The quote or backtick that stands open at the end of `text`, `open` being the one that
/// does ahead of it.
pub(super) fn quote_open_after(mut open: Option<char>, text: &str) -> Option<char> {
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let length = match c {
            HELD_OPEN => held_length(rest),
            '\\' if open != Some('\'') => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            _ => c.len_utf8(),
        };
        match (c, open) {
            ('"' | '\'' | '`', None) => open = Some(c),
            (c, Some(opened)) if c == opened => open = None,
            _ => {}
        }
        rest = &rest[length..];
    }
    open
}

/// How much of `text`, which opens with [`HELD_OPEN`], the held command it opens
/// with is.
fn held_length(text: &str) -> usize {
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            HELD_OPEN => depth += 1,
            HELD_CLOSE if depth == 1 => return i + c.len_utf8(),
            HELD_CLOSE => depth -= 1,
            _ => {}
        }
    }
    text.len()
}

/// The parameter `text` is, where it is one read of the whole of a parameter and nothing
/// besides. The directory a build runs in is no parameter a run names.
fn sole_parameter(text: &str) -> Option<String> {
    match &pieces(text.trim())[..] {
        [Piece::Held(h)] if h.kind == HeldKind::Param && h.key != CURDIR && h.command.is_empty() => Some(h.key.clone()),
        _ => None,
    }
}

/// A parameter whose whole value `text` reads once, and the text on each side of it.
struct BesideAParameter {
    name: String,
    before: String,
    after: String,
}

/// The parameter `text` reads, where it is one read of the whole of a parameter and text a
/// line writes out.
fn beside_a_parameter(text: &str) -> Option<BesideAParameter> {
    let parts = parameters_and_text(text)?;
    let at = parts.iter().position(|part| part.is_err())?;
    let written = |parts: &[Result<String, String>]| parts.iter().cloned().collect::<Result<String, String>>().ok();
    let name = parts[at].clone().err()?;
    Some(BesideAParameter { name, before: written(&parts[..at])?, after: written(&parts[at + 1..])? })
}

/// The parts of `text`, where each is text a line writes out or, as an error, the name of a
/// parameter whose whole value stands there.
fn parameters_and_text(text: &str) -> Option<Vec<Result<String, String>>> {
    let part = |piece| match piece {
        Piece::Text(text) => Some(Ok(text.to_string())),
        Piece::Held(h) => (h.kind == HeldKind::Param && h.key != CURDIR && h.command.is_empty()).then_some(Err(h.key)),
    };
    pieces(text).into_iter().map(part).collect()
}

/// Every way `text` is what `parts` ([`parameters_and_text`]) come to: the value of each
/// parameter in it.
fn ways_to_be(text: &str, parts: &[Result<String, String>]) -> Vec<std::collections::BTreeMap<String, String>> {
    type Values = std::collections::BTreeMap<String, String>;
    fn go(text: &str, parts: &[Result<String, String>], values: &Values, out: &mut Vec<Values>) {
        match parts.split_first() {
            None if text.is_empty() => out.push(values.clone()),
            None => {}
            Some((Ok(written), rest)) => {
                if let Some(text) = text.strip_prefix(written.as_str()) {
                    go(text, rest, values, out);
                }
            }
            Some((Err(name), rest)) => {
                if let Some(value) = values.get(name) {
                    return text.strip_prefix(value.as_str()).into_iter().for_each(|text| go(text, rest, values, out));
                }
                for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
                    let mut values = values.clone();
                    values.insert(name.clone(), text[..end].to_string());
                    go(&text[end..], rest, &values, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    go(text, parts, &Values::new(), &mut out);
    out
}

/// Whether `value` is one word where it stands unquoted in the command line of an ontology
/// command, and no option of it.
pub(super) fn is_one_word_of_a_command(value: &str) -> bool {
    !value.is_empty() && !value.starts_with('-') && !value.contains(|c| crate::spec::read_as_more(c, true, ""))
}

/// Whether `text` is the name of one file and nothing besides: no pattern over names, and
/// nothing a list of prerequisites reads in a way of its own.
fn is_a_name_and_no_more(text: &str) -> bool {
    !text.is_empty() && !text.contains(|c: char| c.is_whitespace() || "$`%*?[]{}|:;=#\\'\"()&<>~".contains(c)) && !holds_command(text)
}

/// The refusal of a configuration a line of which stops every build with `text`.
pub(super) fn stops_every_build(text: &str) -> String {
    format!("the configuration stops every build itself: {}", text.trim())
}

/// Whether all that `text` holds besides plain text is the value of parameters.
fn made_of_parameters(text: &str) -> bool {
    pieces(text).iter().all(|piece| match piece {
        Piece::Text(_) => true,
        Piece::Held(held) => held.kind == HeldKind::Param,
    })
}

/// `text`, the argument of a `$(strip …)`, as the command it is with its
/// output stripped, or as the words of the parameter it is, where it is one of either and
/// nothing besides. A listing is
/// none: its names are the plan's to state ([`crate::plan::listing`]).
fn stripped_command(text: &str) -> Option<String> {
    match &pieces(text.trim())[..] {
        [Piece::Held(h)]
            if matches!(h.kind, HeldKind::Expanded | HeldKind::Stripped)
                && h.command.split_whitespace().next() != Some("ls") =>
        {
            Some(hold(HeldKind::Stripped, &h.key, &h.command))
        }
        [Piece::Held(h)] if h.kind == HeldKind::Param && h.key != CURDIR && !MakeModel::is_run_input(&h.key) => {
            Some(hold(HeldKind::Param, &h.key, WORDS))
        }
        _ => None,
    }
}

/// Whether `text` holds a read of a parameter, at any depth.
fn holds_parameter(text: &str) -> bool {
    text.contains(&format!("{HELD_OPEN}p"))
}

/// What the `$(strip …)` that is all of `operand`, a conditional's, is given, where one is.
fn within_strip(operand: &str) -> Option<&str> {
    let called = |opens: &str, open: char, close: char| {
        let inner = operand.strip_prefix(opens)?.strip_suffix(close)?;
        // The bracket that closes the operand is the one that opens it.
        let mut depth = 0i32;
        let within = inner.chars().all(|c| {
            depth += i32::from(c == open) - i32::from(c == close);
            depth >= 0
        });
        (within && depth == 0).then(|| inner.trim())
    };
    called("$(strip ", '(', ')').or_else(|| called("${strip ", '{', '}'))
}

/// Whether `text` holds a command the build runs.
pub(crate) fn holds_command(text: &str) -> bool {
    text.contains([HELD_OPEN, HELD_CLOSE])
}

/// The commands `text` holds, as a message names them.
pub(super) fn held_commands(text: &str) -> Vec<String> {
    pieces(text)
        .into_iter()
        .filter_map(|p| match p {
            Piece::Held(h) if h.kind.names_a_variable() => Some(format!("$({})", h.key.trim_end())),
            Piece::Held(h) if matches!(h.kind, HeldKind::Computed | HeldKind::Counted | HeldKind::Chosen) => Some(h.key.clone()),
            Piece::Held(h) if h.kind == HeldKind::Wildcard => Some(format!("$(wildcard {})", shown(&h.command))),
            Piece::Held(h) => Some(shown(&h.command)),
            Piece::Text(_) => None,
        })
        .collect()
}

/// A command as a message shows it, the commands it holds written as the
/// substitutions they are.
fn shown(command: &str) -> String {
    pieces(command)
        .into_iter()
        .map(|p| match p {
            Piece::Text(t) => t.to_string(),
            Piece::Held(h) if h.kind.names_a_variable() => format!("$({})", h.key.trim_end()),
            Piece::Held(h) if matches!(h.kind, HeldKind::Computed | HeldKind::Counted | HeldKind::Chosen) => h.key.clone(),
            Piece::Held(h) if h.kind == HeldKind::Wildcard => format!("$(wildcard {})", shown(&h.command)),
            Piece::Held(h) => format!("$({})", shown(&h.command)),
        })
        .collect()
}

/// The command a build lists `$(wildcard PATTERNS)` with: the files there are
/// of each pattern's names, in byte order, a pattern that names none giving
/// none.
fn wildcard_command(patterns: &str) -> String {
    format!("LC_ALL=C; for f in {patterns}; do [ -e \"$f\" ] && echo \"$f\"; done")
}

/// Whether `text` holds a stand-in outside every command it holds.
fn unheld_stand_in(text: &str) -> bool {
    pieces(text).iter().any(|p| matches!(p, Piece::Text(t) if crate::plan::listing::holds_stand_in(t)))
}

/// A recipe line with each command it holds standing as one plain word, and
/// those commands: the line a recipe parser reads, which a command's own
/// blanks, quotes and pipes must not reach.
pub(super) struct Parked {
    pub line: String,
    held: Vec<(Held, Quoting)>,
    /// Whether each stands as a whole unquoted word of the line: blanks, or
    /// the ends of the line, on both sides of it.
    alone: Vec<bool>,
    /// Whether each is a parameter whose default is more to the line's shell than text of the
    /// word it stands in ([`Quoting::is_left_by`]).
    brings_more: Vec<bool>,
    /// Whether the line holds, as words of its own, what was made of a
    /// listing: names a step may be given.
    names: bool,
    /// Whether each does nothing but read one file the repository holds.
    reads: Vec<bool>,
    /// Whether a step is written with what that file holds where the command
    /// stands ([`MakeModel::name_the_files_read`]).
    by_file: Vec<bool>,
}

/// How a parked line takes what was made of a listing whose names are no part
/// of its target's own name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Listed {
    /// As its words where it stands in the line as words of its own, outside
    /// any quotes, so that a step may be given them as names; as a command
    /// anywhere else.
    Words,
    /// As its text, wherever it stands: the line is read and nothing of it
    /// is run.
    Text,
    /// As a command: one word, which the build lists when the recipe runs.
    Command,
}

/// The quotes of the line a held command stands in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Quoting {
    Bare,
    Single,
    Quoted,
}

impl Quoting {
    /// Whether `value`, where it stands so, is more to a shell than text of the one word it
    /// stands in: it closes the quotes, or has a blank or an operator where there are none.
    fn is_left_by(self, value: &str) -> bool {
        match self {
            Quoting::Bare => value.contains(|c: char| c.is_whitespace() || "\"'`\\;&|<>".contains(c)),
            Quoting::Single => value.contains('\''),
            Quoting::Quoted => value.contains(['"', '`']),
        }
    }
}

/// Whether text at `position` in the `field` of a step is the name of a file the step reads.
pub(super) fn is_a_file_read(position: crate::spec::StepText, field: &str) -> bool {
    position == crate::spec::StepText::Other && !matches!(field, "output" | "requires")
}

/// Whether `value`, written behind `before` on a command line, is more to its shell than text
/// of the word it stands in (`"$(URL)"` with `URL = "http://x.org/a?b=1&c=2"`).
pub(super) fn leaves_its_word(before: &str, value: &str) -> bool {
    let quoting = match quote_open_after(None, before) {
        None => Quoting::Bare,
        Some('\'') => Quoting::Single,
        Some(_) => Quoting::Quoted,
    };
    quoting.is_left_by(value)
}

impl Parked {
    /// Whether the line runs nothing: no more than the marks a recipe line may
    /// open with is left of it, as of one that only assigns (`@$(eval X := 1)`).
    pub(super) fn is_blank(&self) -> bool {
        super::robot::recipe_prefix(&self.line).0.trim().is_empty()
    }

    /// Whether the line's shell runs a command between backticks.
    pub(super) fn runs_backticks(&self) -> bool {
        self.held.iter().zip(&self.by_file).any(|((h, _), by_file)| h.kind == HeldKind::Backticks && !by_file)
    }

    /// Whether every command the line holds between backticks reads one file the
    /// repository holds.
    pub(super) fn backticks_only_read(&self) -> bool {
        self.held.iter().zip(&self.reads).all(|((h, _), reads)| h.kind != HeldKind::Backticks || *reads)
    }

    /// Whether a shell has to read the whole line, given the steps owlmake
    /// read out of it.
    ///
    /// A step owlmake runs itself takes what a command prints as one plain
    /// word in the text it stands in, and fails when the command printed
    /// anything else: an IRI of an ontology command, the address of a fetch.
    /// Two places cannot be served that way. A printed message is made of the
    /// words its shell reads, however many the command turns out to print, so
    /// an unquoted command in one is the shell's to read, and so is what another
    /// recipe gives a variable, whose value may hold a quote of its own. And a name the plan
    /// states — a path — cannot be what a command prints at all, so the line is
    /// left to its shell, unless it is an ontology command (`ontology`), whose
    /// steps are owlmake's own to run: such a line is left to its shell where the
    /// command reads one file, and is refused where it is any other. The file a
    /// line opens with is in none of its steps.
    ///
    /// Nor can the address of a fetch where the configuration gives the variable it is
    /// quotes of its own (`URL = "http://x.org/a?b=1&c=2"`) or words beside it.
    pub(super) fn needs_its_shell(&self, steps: &[Step], ontology: bool) -> bool {
        if self.held.is_empty() {
            return false;
        }
        let mut needs = false;
        let mut placed = vec![false; self.held.len()];
        let _ = crate::spec::rewrite_step_strings(steps, &mut |position, field, text| {
            for (n, (held, quoting)) in self.held.iter().enumerate() {
                if !text.contains(&parked_word(n)) {
                    continue;
                }
                placed[n] = true;
                needs |= match position {
                    crate::spec::StepText::ShellLine => false,
                    // What a command printed is read twice in a message, by the shell and
                    // by its `echo`.
                    crate::spec::StepText::Data => match field {
                        "message" => *quoting == Quoting::Bare || held.kind != HeldKind::Param || self.brings_more[n],
                        "url" => self.brings_more[n] && !ontology,
                        _ => false,
                    },
                    crate::spec::StepText::Other => !ontology || self.reads[n],
                };
            }
            Ok(None)
        });
        needs || self.reads.iter().zip(&placed).any(|(reads, placed)| *reads && !placed)
    }
}

/// `line` with each command its shell would run between backticks replaced by what
/// `answer` gives for it, or left as it is: a backtick opens one unless a backslash
/// precedes it or single quotes surround it, and the next backtick no backslash
/// precedes closes it. A backtick that opens nothing the line closes is text.
pub(crate) fn with_backticks(line: &str, answer: &dyn Fn(&str) -> Option<String>) -> String {
    if !line.contains('`') {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let (mut single, mut double) = (false, false);
    let mut depth = 0usize;
    let mut chars = line.char_indices();
    while let Some((i, c)) = chars.next() {
        // A command already held is not read again.
        match c {
            HELD_OPEN => depth += 1,
            HELD_CLOSE => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > 0 {
            out.push(c);
            continue;
        }
        match c {
            '\\' if !single => {
                out.push(c);
                if let Some((_, next)) = chars.next() {
                    out.push(next);
                }
            }
            '\'' if !double => {
                single = !single;
                out.push(c);
            }
            '"' if !single => {
                double = !double;
                out.push(c);
            }
            '`' if !single => {
                let after = &line[i + 1..];
                let mut escaped = false;
                let close = after.char_indices().find_map(|(j, c)| {
                    if escaped {
                        escaped = false;
                        return None;
                    }
                    escaped = c == '\\';
                    (c == '`').then_some(j)
                });
                match close {
                    Some(close) => {
                        let command = &after[..close];
                        out.push_str(&answer(command).unwrap_or_else(|| format!("`{command}`")));
                        // Step over the command and the backtick that closes it.
                        while let Some((j, _)) = chars.next() {
                            if j == i + 1 + close {
                                break;
                            }
                        }
                    }
                    None => out.push(c),
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Whether a shell that reads `text` runs a command between backticks.
fn runs_between_backticks(text: &str) -> bool {
    let found = std::cell::Cell::new(false);
    with_backticks(text, &|_| {
        found.set(true);
        None
    });
    found.get()
}

/// Whether `word`, of a parked line, may be empty: it holds nothing but what a command
/// prints or a run gives.
pub(super) fn may_be_empty(word: &str) -> bool {
    word.split(HELD_OPEN).all(|part| part.split_once(HELD_CLOSE).map_or(part, |(_, after)| after).is_empty())
}

/// The word that stands for the `n`-th command a parked line holds.
fn parked_word(n: usize) -> String {
    format!("{HELD_OPEN}{n}{HELD_CLOSE}")
}

/// The recipe line `expanded` of `target`, parked: what was made of a listing
/// stands in it as `listed` says, and anything made of the target's own name
/// as the text it is.
fn park(expanded: &str, target: &str, listed: Listed) -> Parked {
    let all = pieces(expanded);
    let mut line = String::with_capacity(expanded.len());
    let mut held = Vec::new();
    let mut names = false;
    let (mut single, mut double, mut escaped) = (false, false, false);
    for (at, piece) in all.iter().enumerate() {
        let h = match piece {
            Piece::Text(text) => {
                for c in text.chars() {
                    match c {
                        _ if escaped => escaped = false,
                        '\\' if !single => escaped = true,
                        '\'' if !double => single = !single,
                        '"' if !single => double = !double,
                        _ => {}
                    }
                }
                line.push_str(text);
                continue;
            }
            Piece::Held(h) => h,
        };
        escaped = false;
        if h.kind == HeldKind::Computed {
            let listing = names_a_listing_for(&h.command, target);
            let apart = !single
                && !double
                && line.chars().next_back().is_none_or(char::is_whitespace)
                && match all.get(at + 1) {
                    None => true,
                    Some(Piece::Text(next)) => next.chars().next().is_none_or(char::is_whitespace),
                    Some(Piece::Held(_)) => false,
                };
            if !listing || listed == Listed::Text || (listed == Listed::Words && apart) {
                names |= listing;
                line.push_str(&h.command);
                continue;
            }
        }
        line.push_str(&parked_word(held.len()));
        let quoting = match (single, double) {
            (true, _) => Quoting::Single,
            (_, true) => Quoting::Quoted,
            _ => Quoting::Bare,
        };
        held.push((h.clone(), quoting));
    }
    // A comment that came out of a variable's value, and the commands in it.
    line.truncate(before_comment(&line).len());
    held.truncate((0..held.len()).filter(|n| line.contains(&parked_word(*n))).count());
    let alone = held
        .iter()
        .enumerate()
        .map(|(n, (_, quoting))| {
            let word = parked_word(n);
            *quoting == Quoting::Bare
                && line.match_indices(&word).all(|(at, _)| {
                    line[..at].chars().next_back().is_none_or(char::is_whitespace)
                        && line[at + word.len()..].chars().next().is_none_or(char::is_whitespace)
                })
        })
        .collect();
    let none = vec![false; held.len()];
    Parked { line, held, alone, brings_more: none.clone(), names, reads: none.clone(), by_file: none }
}

/// Whether each command of `line` that holds `text` is the test of a shell (`[ … ]`).
pub(super) fn stands_in_tests(line: &str, text: &str) -> bool {
    // What says how the line is run (`@`) is ahead of its first command.
    let line = line.trim_start_matches(['@', '-', '+', ' ', '\t']);
    let mut holds_it = line.split(['|', ';', '&']).filter(|command| command.contains(text)).peekable();
    let is_a_test = |command: &str| {
        let before = |word: &&str| !matches!(*word, "if" | "elif" | "then" | "else" | "!" | "while" | "until");
        command.split_whitespace().find(before).is_some_and(|first| matches!(first, "[" | "[[" | "test"))
    };
    holds_it.peek().is_some() && holds_it.all(is_a_test)
}

/// Add to `tests` the test of each `if` of `steps`, as a step that does nothing else, and to
/// `lines` each line left whole to its shell.
fn tests_in<'s>(steps: &'s [Step], tests: &mut Vec<Step>, lines: &mut Vec<&'s str>) {
    for step in steps {
        match step {
            Step::Shell { command, .. } => lines.push(command),
            Step::Branch { condition, then_steps, else_steps } => {
                tests.push(Step::Branch { condition: condition.clone(), then_steps: Vec::new(), else_steps: Vec::new() });
                tests_in(then_steps, tests, lines);
                tests_in(else_steps, tests, lines);
            }
            Step::MayFail(steps) => tests_in(steps, tests, lines),
            Step::OrElse { steps, .. } => tests_in(steps, tests, lines),
            _ => {}
        }
    }
}

/// The texts of `steps` that hold the names of a listing, no part of the name
/// of `target`, where no element of a list can be repeated for each of them:
/// each with the field it stands in.
fn names_outside_lists(steps: &[Step], target: &str) -> Vec<(String, String)> {
    crate::spec::step_texts(steps)
        .into_iter()
        .filter(|(_, element, text)| {
            names_a_listing_for(text, target) && !(*element && !text.contains(char::is_whitespace))
        })
        .map(|(field, _, text)| (field, text))
        .collect()
}

/// What a target's steps capture, gathered while its recipe lines are carried.
#[derive(Default)]
pub(super) struct Captures {
    pub commands: Vec<crate::plan::step::Capture>,
    /// The steps are those of an engine of owlmake's own, which runs no capture:
    /// the text of a command line refers to a file a command reads.
    by_an_engine: bool,
    /// Which capture each held command became, by its key.
    numbered: HashMap<String, usize>,
    /// What is captured is part of a text a choice may not take, so its commands run
    /// where the choice does ([`crate::plan::step::Capture::on_demand`]).
    on_demand: bool,
}

impl MakeModel {
    /// What `$(shell COMMAND)` expands to: never what the command prints.
    ///
    /// A command that asks the time refers to the clock of the run
    /// ([`clock_ref`]), printed in the command's format: the time a build
    /// runs at is an input of that run. Any other command is held, to be run
    /// by the build that uses what it prints.
    ///
    /// [`clock_ref`]: crate::plan::clock_ref
    fn substitution(&self, kind: HeldKind, cmd: &str) -> String {
        if !holds_command(cmd) {
            if let Some(format) = date_format(cmd) {
                return crate::plan::clock_ref(&format);
            }
        }
        let id = self.held_ids.get();
        self.held_ids.set(id + 1);
        if self.may_follow_odk_1_7() && !self.expanding.borrow().is_empty() {
            self.held_within.borrow_mut().insert(id.to_string(), self.expanding.borrow().clone());
        }
        hold(kind, &id.to_string(), cmd)
    }

    /// The variables that a process of `command`, held under `key`, has as the run gives them
    /// though the build exports them: a value of theirs is made of what the command prints.
    fn made_by(&self, key: &str, command: &str) -> std::collections::BTreeSet<String> {
        let within = self.held_within.borrow();
        let own = self.own.borrow();
        let is_exported = |name: &&String| {
            own.contains_key(*name) || self.exports(name) || super::robot::names(command, name)
        };
        // No process has one that is kept from them all, whoever gives it a value.
        let is_withheld = |name: &&String| match own.get(*name).and_then(OwnVariable::said_of_exports) {
            Some(exported) => !exported,
            None => self.exports.get(*name) == Some(&false),
        };
        within.get(key).into_iter().flatten().filter(|name| is_exported(name) && !is_withheld(name)).cloned().collect()
    }

    /// The file whose contents are all that the held command `h` prints, where it has no
    /// rule of its own: one the repository holds, that a curator edits, or that a pattern
    /// rule makes where the files it makes it from are there. A step reads either once what
    /// its target needs is made. A file named
    /// after the text a pattern rule's `%` stands for is one file for each name,
    /// and none.
    fn read_by(&self, h: &Held) -> Option<String> {
        let command = match h.kind {
            HeldKind::Expanded | HeldKind::Stripped | HeldKind::Backticks => h.command.clone(),
            HeldKind::Named => self.named_command(&h.key),
            HeldKind::Param
            | HeldKind::Given
            | HeldKind::Computed
            | HeldKind::Wildcard
            | HeldKind::Newer
            | HeldKind::Counted
            | HeldKind::Chosen => return None,
        };
        let file = file_read(&command)?;
        (!self.makes(file) && !crate::plan::stem_values::holds_mark(file)).then(|| file.to_string())
    }

    /// Whether the default of a variable left to the run is made of what `file` holds.
    pub(super) fn a_default_reads(&self, file: &str) -> bool {
        self.defaulted.iter().filter_map(|name| self.vars.get(name)).filter(|var| var.value.contains(file)).any(|var| {
            let Ok(value) = self.value_alone(var) else { return false };
            let reads = std::cell::Cell::new(false);
            with_backticks(&value, &|command| {
                reads.set(reads.get() || file_read(command) == Some(file));
                None
            });
            let is_read = |piece: &Piece| matches!(piece, Piece::Held(held) if self.read_by(held).as_deref() == Some(file));
            reads.get() || pieces(&value).iter().any(is_read)
        })
    }

    /// Settle which of the files the commands of `parked` read are named in the
    /// steps read from it ([`crate::plan::file_ref`]), each reference being given
    /// what the file holds when the recipe is about to run.
    ///
    /// A step takes one plain word there, so it is where the shell would read what
    /// `` `cat FILE` `` prints as part of one word that a step takes as it stands:
    /// the address of a fetch, the IRI of an ontology command. What a build stamps
    /// as its version is one word however the line quotes it. Anywhere else the
    /// command is a command like any other.
    ///
    /// Nor is a file named that the recipe writes before the command would read it:
    /// a step of `earlier`, or one of this line. A script writes what it likes, so
    /// one that runs before is taken to write the file, unless what it holds is the
    /// version: that is the run's to say, as it starts.
    ///
    /// Where the steps are an engine's (`by_an_engine`), which runs no command for
    /// what it prints, so is a file `$(shell cat FILE)` reads.
    pub(super) fn name_the_files_read(
        &self,
        parked: &mut Parked,
        steps: &[Step],
        earlier: &[Step],
        by_an_engine: bool,
    ) {
        use crate::spec::StepText;
        for n in 0..parked.held.len() {
            let (held, quoting) = &parked.held[n];
            let Some(file) = self.read_by(held) else { continue };
            parked.reads[n] = true;
            let word = parked_word(n);
            let (mut stands, mut plainly) = (false, true);
            let mut look = |step: &Step| {
                let mut found = false;
                let _ = crate::spec::rewrite_step_strings(std::slice::from_ref(step), &mut |position, field, text| {
                    if text.contains(&word) {
                        found = true;
                        plainly &= position == StepText::Data && field != "message";
                    }
                    Ok(None)
                });
                stands |= found;
                found
            };
            let before = Step::flattened(steps).take_while(|step| !look(step)).cloned().collect::<Vec<_>>();
            steps.iter().for_each(|step| {
                look(step);
            });
            let stamped = crate::spec::stamped_texts(steps).iter().any(|text| text.contains(&word));
            let written = earlier.iter().chain(&before).any(|step| match stamped {
                true => crate::plan::gaps::names_as_written(step, &file),
                false => crate::plan::gaps::may_write(step, &file),
            });
            let one_word = *quoting == Quoting::Bare && (by_an_engine || held.kind == HeldKind::Backticks);
            parked.by_file[n] = stands && plainly && !written && (stamped || one_word);
        }
    }

    /// `line` with each command its shell would run between backticks held
    /// ([`with_backticks`]).
    fn hold_backticks(&self, line: &str) -> String {
        with_backticks(line, &|command| Some(self.substitution(HeldKind::Backticks, command)))
    }

    /// `text` with every command it holds answered now, because the plan's
    /// shape depends on the answer in the way `why` says.
    ///
    /// The one way a command of the configuration is answered while a plan is
    /// written, and no process is started for it: a listing is answered by
    /// the stand-in of each pattern it reads ([`crate::plan::listing`]), and
    /// any other command is refused, by name, and stands as nothing. A
    /// conditional takes no listing: it would decide which rules there are by
    /// the files there are.
    fn settle(&self, text: &str, why: &dyn Fn() -> super::gate::Structural) -> String {
        if self.names_its_files.get() && build_files::names_one(text) {
            return self.settle(&build_files::as_plain_names(text), why);
        }
        if !holds_command(text) {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let mut all = pieces(text).into_iter().peekable();
        while let Some(piece) = all.next() {
            let held = match piece {
                Piece::Text(t) => {
                    out.push_str(t);
                    continue;
                }
                Piece::Held(held) => held,
            };
            if held.kind == HeldKind::Param {
                out.push_str(&held.as_read(self.fixed_parameter(&held.key, &why())));
                continue;
            }
            if held.kind == HeldKind::Given {
                out.push_str(&self.settle(&self.as_none_has_given_it(&held), why));
                continue;
            }
            if held.kind == HeldKind::Wildcard {
                // The patterns are part of the plan here: a parameter they
                // hold stands at its default, and the plan says so. One that a file holds is
                // in no plan.
                let patterns = self.settle(&held.command, why);
                if crate::plan::reads_a_file(&patterns) {
                    self.refuse(format!(
                        "`$(wildcard {})`, where {}: which files those are is what a file holds, and a plan states \
                         the pattern",
                        crate::plan::listing::shown(&patterns),
                        why().decides()
                    ));
                    continue;
                }
                if why().tests() {
                    self.refuse_tested(&format!("$(wildcard {patterns})"), &why());
                    continue;
                }
                let names: Vec<String> = patterns
                    .split_whitespace()
                    .map(|p| self.names_of(crate::plan::Each::of(p, &[]), &why()))
                    .collect();
                out.push_str(&names.join(" "));
                continue;
            }
            if held.kind == HeldKind::Computed {
                if why().tests() && crate::plan::listing::stands_for_each(&held.command) {
                    self.refuse_tested(&held.key, &why());
                    continue;
                }
                out.push_str(&self.settle(&held.command, why));
                continue;
            }
            if held.kind == HeldKind::Newer {
                self.refuse(format!(
                    "`$?`, where {}: which prerequisites are newer than the target is known when the build is about \
                     to make it, and a plan states them only as words of a recipe",
                    why().decides()
                ));
                continue;
            }
            if held.kind == HeldKind::Counted {
                self.refuse(format!(
                    "`{}`, where {}: how many names there are is counted when the recipe is about to run, and a plan \
                     states that only as text of a recipe",
                    crate::plan::listing::shown(&held.key),
                    why().decides()
                ));
                continue;
            }
            if held.kind == HeldKind::Chosen || self.names_a_choice(&held) {
                self.refuse(format!(
                    "`{}`, where {}: which of its texts it gives is known only when the build runs",
                    crate::plan::listing::shown(&held_commands(&hold(held.kind, &held.key, &held.command)).concat()),
                    why().decides()
                ));
                continue;
            }
            // A name that is what a file of the repository holds is stated as that,
            // and a run reads the file as it starts. In a list each word the file holds is one.
            let ends = match all.peek() {
                Some(Piece::Text(after)) => after.starts_with(char::is_whitespace),
                Some(Piece::Held(_)) => false,
                None => true,
            };
            let is_a_list = why().is_a_list() && ends && !out.ends_with(|c: char| !c.is_whitespace());
            if let Some(file) = self.read_by(&held).filter(|_| why().is_a_name() && !is_a_list) {
                out.push_str(&crate::plan::file_ref(&file));
                continue;
            }
            let command = match held.kind {
                HeldKind::Named => {
                    self.more_than_a_variable.borrow_mut().insert(held.key.clone());
                    self.named_command(&held.key)
                }
                _ => held.command.clone(),
            };
            // What a command holds is part of it, answered first, and no list.
            let command = self.settle(&command, &|| why().of_one_name());
            if held.kind == HeldKind::Backticks {
                // Outside a recipe line no shell reads the backticks.
                out.push('`');
                out.push_str(&command);
                out.push('`');
                continue;
            }
            match self.list(&command, &why()) {
                Ok(_) if why().tests() => self.refuse_tested(&format!("$(shell {command})"), &why()),
                Ok(names) => out.push_str(&names),
                Err(_) if self.names_made_file(&command) => {
                    self.uncarried.borrow_mut().insert(format!(
                        "`$(shell {command})`, which reads a file the build makes, where {}",
                        why().decides()
                    ));
                }
                Err(refusal) => {
                    self.uncarried.borrow_mut().insert(refusal);
                }
            }
        }
        out
    }

    /// Refuse the listing `what`, which a conditional tests.
    fn refuse_tested(&self, what: &str, why: &super::gate::Structural) {
        self.uncarried.borrow_mut().insert(format!(
            "`{}`, where {}: which rules and assignments there are would depend on the files there are when \
             the plan is resolved. A plan states what is made from each file a pattern names, and one set of \
             rules",
            crate::plan::listing::shown(what),
            why.decides()
        ));
    }

    /// The stand-in for the names `each` gives, which decide what `why` says. A
    /// pattern with a folder that is one too is refused: a plan states the names of
    /// one folder. So does one with the text of a pattern rule's `%` in it: the names
    /// are those of another pattern for each name the rule makes.
    fn names_of(&self, each: crate::plan::Each, why: &super::gate::Structural) -> String {
        if crate::plan::stem_values::holds_mark(&each.pattern) {
            self.stem_use(format!("is part of `{}`, a pattern of file names", each.pattern));
            return String::new();
        }
        let wild = |part: &str| part.contains(['*', '?', '[']);
        if each.pattern.rsplit_once('/').is_some_and(|(folder, _)| wild(folder)) {
            self.uncarried.borrow_mut().insert(format!(
                "the files `{}` names, where {}: only the last part of a path may be a pattern",
                each.pattern,
                why.decides()
            ));
            return String::new();
        }
        each.stand_in(self.next_reading())
    }

    /// `word`, a prerequisite of `target` that holds a wildcard (`src/*.txt`), as
    /// what stands for the files it names, and any other as it is. A wildcard with a
    /// `\` before it is a character of a name.
    pub(super) fn files_named(&self, word: &str, target: &str) -> String {
        let wild = word.contains(['*', '?', '[']) && !word.contains(['\\', '|']);
        if !wild || crate::plan::listing::holds_stand_in(word) {
            return word.to_string();
        }
        self.names_of(crate::plan::Each::required(word), &super::gate::Structural::prerequisites(target))
    }

    /// What the listing `command` gives, as the one line a command
    /// substitution gives: the stand-in of each pattern it reads, in the
    /// order the names of the patterns sort in. A command that prints one file gives the
    /// words that file holds.
    ///
    /// A listing prints the names of all its patterns in byte order, so the
    /// order of two patterns is theirs only where no name of one could fall
    /// among the names of the other. It prints what a directory HOLDS, so a
    /// pattern that names one when the plan is resolved is refused there
    /// ([`crate::plan::Each::names_under`]).
    fn list(&self, command: &str, why: &super::gate::Structural) -> Result<String, String> {
        use crate::plan::{listing, Each};
        if let Some(file) = file_read(command).filter(|_| why.is_a_list()) {
            return Ok(self.names_of(Each::of_words(file), why));
        }
        let (patterns, excluding) = super::gate::listing(command, why)?;
        let mut each: Vec<Each> = patterns.iter().map(|p| Each::of(p, &excluding)).collect();
        let opens = |e: &Each| listing::literal_ends(&e.stand_in(0)).0.to_string();
        each.sort_by(|a, b| opens(a).cmp(&opens(b)).then(a.cmp(b)));
        each.dedup();
        for pair in each.windows(2) {
            let (a, b) = (opens(&pair[0]), opens(&pair[1]));
            if b.starts_with(&a) {
                let what = format!(
                    "the names of `{}` and of `{}` are printed in one order, which would depend on the names",
                    pair[0].pattern, pair[1].pattern
                );
                return Err(super::gate::no_listing(command, &what, why));
            }
        }
        let names: Vec<String> = each.iter().map(|e| e.stand_in(self.next_reading())).collect();
        Ok(names.join(" "))
    }

    /// A recipe line of `target` parked, and the steps `read` makes of it.
    ///
    /// A listing the line holds bare, in either spelling, is not read here:
    /// it stands in the line as a command does, for the build to list when
    /// the recipe runs ([`MakeModel::carry`]).
    ///
    /// What was made of a listing — by a function, or by the prerequisites
    /// of the target — is first read as the words it is. Where a step is
    /// GIVEN each of those words, an element of a list it states, the plan
    /// repeats that element for each file the pattern names when it is
    /// resolved. Where any of them comes to stand in a text of a step — a
    /// command line, a message — the line is read again with each such
    /// result as a command, and the build lists the files when the recipe
    /// runs.
    fn park_line(
        &self,
        expanded: &str,
        target: &str,
        read: &dyn Fn(&str) -> Vec<Step>,
    ) -> (Parked, Vec<Step>) {
        let parked = self.park_as(expanded, target, Listed::Words);
        let steps = read(&parked.line);
        if !parked.names || names_outside_lists(&steps, target).is_empty() {
            return (parked, steps);
        }
        let parked = self.park_as(expanded, target, Listed::Command);
        let steps = read(&parked.line);
        (parked, steps)
    }

    /// The recipe line `expanded` of `target` parked ([`park`]), with what is known of the
    /// variables it holds.
    fn park_as(&self, expanded: &str, target: &str, listed: Listed) -> Parked {
        let mut parked = park(expanded, target, listed);
        let brings_more = |(held, quoting): &(Held, Quoting)| {
            held.kind == HeldKind::Param && self.vars.get(&held.key).is_some_and(|var| quoting.is_left_by(&var.value))
        };
        parked.brings_more = parked.held.iter().map(brings_more).collect();
        parked
    }

    /// The command an immediate assignment named `name`, or nothing when the
    /// configuration made none of that name.
    fn named_command(&self, name: &str) -> String {
        self.named.borrow().iter().find(|n| n.name == name).map(|n| n.command.clone()).unwrap_or_default()
    }

    /// The value of an immediate assignment to `variable`, each command it
    /// holds given a name: an immediate assignment is evaluated once, so the
    /// command runs once, when a build starts, and every use of the variable
    /// refers to that one output.
    fn name_held(&self, variable: &str, value: &str) -> String {
        self.name_each_held(variable, value, false, false)
    }

    /// [`MakeModel::name_held`], for a text that is `within` a command or a choice,
    /// whose own listings run with it, and for one a choice may not take (`on_demand`).
    fn name_each_held(&self, variable: &str, value: &str, within: bool, on_demand: bool) -> String {
        if !holds_command(value) {
            return value.to_string();
        }
        let mut out = String::with_capacity(value.len());
        for piece in pieces(value) {
            let h = match piece {
                Piece::Text(t) => {
                    out.push_str(t);
                    continue;
                }
                Piece::Held(h) => h,
            };
            let command = match h.kind {
                HeldKind::Expanded | HeldKind::Stripped => self.name_each_held(variable, &h.command, true, on_demand),
                HeldKind::Wildcard if within => {
                    wildcard_command(&self.name_each_held(variable, &h.command, true, on_demand))
                }
                HeldKind::Chosen => {
                    let [asked, then, other] = functions::texts_of(&h.command);
                    let asked = self.name_each_held(variable, asked, true, on_demand);
                    let text = |text: &str| self.name_each_held(variable, text, true, true);
                    functions::choice_text(&asked, &text(then), &text(other))
                }
                _ => {
                    out.push_str(&hold(h.kind, &h.key, &h.command));
                    continue;
                }
            };
            out.push_str(&hold(HeldKind::Named, &self.name_of(variable, &h, command, on_demand, false), ""));
        }
        out
    }

    /// The name of `command`, what a build runs once for `h` in the value of `variable`:
    /// the one it has, or one made of the variable's. What it prints may be `expanded`
    /// where the variable is read ([`MakeModel::printed_variable`]).
    fn name_of(&self, variable: &str, h: &Held, command: String, on_demand: bool, expanded: bool) -> String {
        let (strip, chooses) = (h.kind == HeldKind::Stripped, h.kind == HeldKind::Chosen);
        let (exported, assigned) = match chooses {
            true => Default::default(),
            false => self.exported_so_far(&command, &self.made_by(&h.key, &command)),
        };
        let mut named = self.named.borrow_mut();
        let same = |n: &&mut NamedCommand| {
            (&n.command, n.strip, n.chooses, n.expanded) == (&command, strip, chooses, expanded)
                && (&n.exported, &n.assigned) == (&exported, &assigned)
        };
        if let Some(there) = named.iter_mut().skip(self.named_before.get()).find(same) {
            there.on_demand &= on_demand;
            if there.name != variable {
                self.more_than_a_variable.borrow_mut().insert(there.name.clone());
            }
            return there.name.clone();
        }
        let mut name = variable.to_string();
        let mut n = 1;
        while named.iter().any(|taken| taken.name == name) {
            n += 1;
            name = format!("{variable}.{n}");
        }
        let shell = self.shell_so_far();
        let at = (self.reading_at.clone(), named.iter().filter(|there| there.at.0 == self.reading_at).count());
        let (prints_nothing, alone, message) = (false, false, None);
        named.push(NamedCommand {
            name: name.clone(), at, command, shell, exported, assigned, strip, chooses, on_demand, expanded, prints_nothing, alone, message,
        });
        name
    }

    /// Have a build run, as it starts, each command `read` holds, which is all that a line
    /// of the configuration comes to. It runs for what it does: the line says what it prints,
    /// so it is to print nothing. It runs once for each such line, whatever ran above it.
    fn run_for_what_it_does(&self, read: &str) {
        for piece in pieces(read) {
            let Piece::Held(held) = piece else { continue };
            let before = self.named.borrow().len();
            self.named_before.set(before);
            let name = match held.kind {
                HeldKind::Named => held.key,
                _ => {
                    let named = self.name_held(COMMAND_ALONE, &hold(held.kind, &held.key, &held.command));
                    let mut named = pieces(&named).into_iter();
                    let Some(Piece::Held(Held { kind: HeldKind::Named, key, .. })) = named.next() else { continue };
                    key
                }
            };
            let mut made = self.named.borrow_mut();
            made.iter_mut().filter(|n| n.name == name).for_each(|n| n.prints_nothing = true);
            made.iter_mut().skip(before).for_each(|n| n.alone = true);
            self.named_before.set(made.len());
        }
    }

    /// What `read` gives, which reads part of the line `line` of a rule. What that prints
    /// (`$(info …)`) a build says as it starts.
    fn saying<T>(&self, line: &str, read: impl FnOnce() -> T) -> T {
        let refused = self.uncarried.borrow().clone();
        let before = self.messages.replace(Some(Vec::new()));
        let given = read();
        let messages = self.messages.replace(before).unwrap_or_default();
        if !messages.is_empty() {
            self.say(messages, line, &refused);
        }
        given
    }

    /// Have a build say `messages`, those the line `line` of the configuration prints, each
    /// with its text expanded, as it starts.
    ///
    /// A message makes no file, so one that no plan can state (`$(info $(MAKEFLAGS))`) costs
    /// the build nothing but itself: what was refused of it, beside `refused`, refuses no
    /// plan, and is said as one is written ([`MakeModel::left_out`]).
    fn say(&self, messages: Vec<Message>, line: &str, refused: &std::collections::BTreeSet<String>) {
        messages.iter().for_each(|message| {
            self.written(message.text(), &mut Captures::default(), Some(""));
        });
        let why: Vec<String> = self.uncarried.borrow().difference(refused).cloned().collect();
        if !why.is_empty() {
            self.uncarried.borrow_mut().retain(|reason| refused.contains(reason));
            self.left_out.borrow_mut().insert(line.to_string(), why.join("; "));
            return;
        }
        messages.into_iter().for_each(|message| self.say_one(message));
    }

    /// What there is to say of the lines of the configuration a build from the plan prints
    /// nothing of.
    pub(super) fn left_out(&self) -> Vec<String> {
        let say = |(line, why): (&String, &String)| {
            format!("make: warning: a build from the plan does not print what `{line}` says: {why}")
        };
        self.left_out.borrow().iter().map(say).collect()
    }

    fn say_one(&self, message: Message) {
        let read = message.text().clone();
        let before = self.named.borrow().len();
        self.named_before.set(before);
        let text = self.name_held(COMMAND_ALONE, &read);
        self.name_of(COMMAND_ALONE, &Held { kind: HeldKind::Computed, key: String::new(), command: text.clone() }, text, false, false);
        let mut made = self.named.borrow_mut();
        made.iter_mut().skip(before).for_each(|n| n.alone = true);
        if let Some(said) = made.last_mut() {
            said.message = Some(message);
        }
        self.named_before.set(made.len());
    }

    /// Whether `h` is what the build gives once for a choice ([`NamedCommand::chooses`]).
    fn names_a_choice(&self, h: &Held) -> bool {
        h.kind == HeldKind::Named && self.named.borrow().iter().any(|n| n.name == h.key && n.chooses)
    }

    /// A capture the plan file states, as the configuration it was written
    /// from named it.
    pub fn add_capture(&mut self, name: &str, capture: &crate::plan::step::Capture) {
        self.stated_captures.push((name.to_string(), capture.clone()));
    }

    /// The commands a build of this configuration runs once, when it starts,
    /// each under its name, in the order the configuration made them.
    pub fn plan_captures(&self) -> Vec<(String, crate::plan::step::Capture)> {
        self.with_stated_captures(self.captures_made())
    }

    /// The captures the plan file states, and then those of `made` it states none in the
    /// place of.
    pub(super) fn with_stated_captures(&self, made: Vec<MadeCapture>) -> Vec<(String, crate::plan::step::Capture)> {
        let stated = &self.stated_captures;
        let made = made.into_iter().filter(|made| !stated.iter().any(|(name, _)| *name == made.name));
        stated.iter().cloned().chain(made.map(|made| (made.name, made.capture))).collect()
    }

    /// The commands the lines of the configuration have a build run once, when it starts,
    /// in the order of the lines.
    pub(super) fn captures_made(&self) -> Vec<MadeCapture> {
        let mut out: Vec<MadeCapture> = Vec::new();
        let exported = self.exported_to_a_command();
        let made = self.named.borrow();
        for one in made.iter() {
            let NamedCommand { name, at, command, strip, chooses, on_demand, expanded, prints_nothing, alone, message, .. } = one;
            if let Some(message) = message {
                self.message_said(name, at, message.saying(command.clone()), &mut out);
                continue;
            }
            let mut capture = match chooses {
                true => {
                    let h = Held { kind: HeldKind::Chosen, key: name.clone(), command: command.clone() };
                    self.chosen_capture(&h, &mut Captures::default(), None)
                }
                false if command.starts_with(TEXT_OF) => crate::plan::step::Capture {
                    strip: *strip,
                    ..crate::plan::step::Capture::of_words(vec![self.text_of(command, &mut Captures::default(), None)])
                },
                false => {
                    let command = self.written(command, &mut Captures::default(), None);
                    let requires = super::robot::unvouched_tools_nested(&command);
                    crate::plan::step::Capture {
                        command,
                        words: Vec::new(),
                        on_demand: false,
                        requires,
                        as_assignment: None,
                        expanded: false,
                        strip: *strip,
                        word: false,
                        single_quoted: false,
                        prints_nothing: false,
                        given_by_command_line: false,
                        message: None,
                        under: Default::default(),
                        given: Vec::new(),
                        environment: self.exported_otherwise(one, &exported),
                    }
                }
            };
            capture.on_demand = *on_demand;
            capture.expanded = *expanded;
            capture.prints_nothing = *prints_nothing;
            capture.word = self.bare_named.borrow().contains(name);
            out.push(MadeCapture { name: name.clone(), at: at.clone(), alone: *alone, capture });
        }
        out
    }

    /// Add to `out` the capture `name`, which prints `message` where the line `at` stands. The
    /// files a pattern of the message names are read as the build starts too: each listing is
    /// a capture of its own ahead of it.
    fn message_said(&self, name: &str, at: &(Vec<usize>, usize), message: Message, out: &mut Vec<MadeCapture>) {
        let mut listed = Captures::default();
        let text = self.written(message.text(), &mut listed, Some(""));
        let made = |name: String, capture| MadeCapture { name, at: at.clone(), alone: true, capture };
        let mut names: Vec<String> = Vec::new();
        for capture in listed.commands {
            let is_taken = |name: &String| {
                out.iter().any(|there| there.name == *name) || self.named.borrow().iter().any(|there| there.name == *name)
            };
            let numbered = (2..).map(|n| format!("{COMMAND_ALONE}.{n}"));
            let free = numbered.into_iter().find(|name| !is_taken(name)).unwrap_or_default();
            out.push(made(free.clone(), capture));
            names.push(free);
        }
        let own = |number: &str| number.parse::<usize>().ok().and_then(|n| names.get(n.checked_sub(1)?));
        let text = crate::plan::step::bind_captures(&text, &|number| own(number).map(|name| crate::plan::step::capture_ref(name)));
        out.push(made(name.to_string(), crate::plan::step::Capture::printing(message.saying(text))));
    }

    /// `command` as a plan writes it: each command it holds a reference to
    /// that command's capture, among the captures of `target` — or, with no
    /// target, as a command the build runs once when it starts.
    fn written(&self, command: &str, captures: &mut Captures, target: Option<&str>) -> String {
        pieces(command)
            .into_iter()
            .map(|p| match p {
                Piece::Text(t) => t.to_string(),
                Piece::Held(h) if h.kind == HeldKind::Backticks => {
                    format!("`{}`", self.written(&h.command, captures, target))
                }
                Piece::Held(h)
                    if matches!(h.kind, HeldKind::Computed | HeldKind::Newer | HeldKind::Counted) && target.is_none() =>
                {
                    self.uncarried.borrow_mut().insert(format!(
                        "what `{}` makes of a listing, as part of a command the build runs once when it \
                         starts: the files are listed when a recipe runs",
                        h.key
                    ));
                    String::new()
                }
                Piece::Held(h) => self.capture(&h, Quoting::Quoted, captures, target.unwrap_or("")),
            })
            .collect()
    }

    /// The reference a step of `target` writes for the held command `h`,
    /// which joins the target's captures the first time it is met.
    fn capture(&self, h: &Held, quoting: Quoting, captures: &mut Captures, target: &str) -> String {
        if h.kind == HeldKind::Param {
            return self.carried_as_read(h, quoting);
        }
        if h.kind == HeldKind::Given {
            return self.carried_variable(h, quoting, captures, target);
        }
        if let Some(file) = self.read_by(h).filter(|_| captures.by_an_engine) {
            return crate::plan::file_ref(&file);
        }
        if h.kind == HeldKind::Named {
            if quoting == Quoting::Bare {
                self.bare_named.borrow_mut().insert(h.key.clone());
            }
            return crate::plan::step::capture_ref(&h.key);
        }
        // What was made of a listing is told from another by what it is, not
        // by how the configuration wrote it.
        let key = match h.kind {
            HeldKind::Computed | HeldKind::Newer | HeldKind::Counted | HeldKind::Chosen => {
                format!("{}{HELD_SEP}{}", h.key, crate::plan::listing::shown(&h.command))
            }
            _ => h.key.clone(),
        };
        let n = match captures.numbered.get(&key) {
            Some(n) => *n,
            None => {
                let mut capture = match h.kind {
                    HeldKind::Chosen => {
                        let single_quoted = quoting == Quoting::Single;
                        crate::plan::step::Capture { single_quoted, ..self.chosen_capture(h, captures, Some(target)) }
                    }
                    HeldKind::Computed => self.listed_capture(h, target),
                    HeldKind::Newer => {
                        let newer = self.names_a_run_gives(&h.command).unwrap_or_else(|| self.listed_capture(h, target).words);
                        crate::plan::step::Capture::of_words(vec![crate::plan::step::CaptureWord::Newer { newer }])
                    }
                    HeldKind::Counted => {
                        let mut capture = self.listed_capture(h, target);
                        capture.words = vec![crate::plan::step::CaptureWord::Count { count: capture.words }];
                        capture
                    }
                    _ if h.command.starts_with(TEXT_OF) => crate::plan::step::Capture {
                        strip: h.kind == HeldKind::Stripped,
                        ..crate::plan::step::Capture::of_words(vec![self.text_of(&h.command, captures, Some(target))])
                    },
                    _ => {
                        let command = match h.kind {
                            HeldKind::Wildcard => {
                                wildcard_command(&self.written(&h.command, captures, Some(target)))
                            }
                            _ => self.written(&h.command, captures, Some(target)),
                        };
                        let requires = super::robot::unvouched_tools_nested(&command);
                        crate::plan::step::Capture {
                            command,
                            words: Vec::new(),
                            on_demand: false,
                            requires,
                            as_assignment: self.read_as_assignment.borrow().get(&h.key).copied(),
                            expanded: false,
                            strip: h.kind == HeldKind::Stripped,
                            word: false,
                            single_quoted: quoting == Quoting::Single,
                            prints_nothing: false,
                            given_by_command_line: false,
                            message: None,
                            under: Default::default(),
                            given: Vec::new(),
                            environment: self.made_by(&h.key, &h.command).into_iter().map(|name| (name, None)).collect(),
                        }
                    }
                };
                capture.on_demand = captures.on_demand;
                captures.commands.push(capture);
                captures.numbered.insert(key, captures.commands.len());
                captures.commands.len()
            }
        };
        captures.commands[n - 1].on_demand &= captures.on_demand;
        captures.commands[n - 1].word |= quoting == Quoting::Bare;
        captures.commands[n - 1].single_quoted &= quoting == Quoting::Single;
        crate::plan::step::capture_ref(&n.to_string())
    }

    /// What the held `command` that [`TEXT_OF`] opens gives, as a capture states it.
    fn text_of(&self, command: &str, captures: &mut Captures, target: Option<&str>) -> crate::plan::step::CaptureWord {
        let file = self.written(command.trim_start_matches(TEXT_OF), captures, target);
        crate::plan::step::CaptureWord::Text { text_of: file }
    }

    /// The words of `names`, what a target needs, as a plan states them where a run gives part
    /// of one and none stands for the names of a listing.
    fn names_a_run_gives(&self, names: &str) -> Option<Vec<crate::plan::step::CaptureWord>> {
        let by_a_run = |piece: &Piece| matches!(piece, Piece::Held(held) if held.kind == HeldKind::Param);
        let all = pieces(names);
        let is_stated = all.iter().all(|piece| by_a_run(piece) || matches!(piece, Piece::Text(_)));
        if !is_stated || !all.iter().any(by_a_run) || crate::plan::listing::holds_stand_in(names) {
            return None;
        }
        let stated = |word: &str| {
            let words = pieces(word).into_iter().map(|piece| match piece {
                Piece::Text(text) => text.to_string(),
                Piece::Held(held) => self.carried_as_read(&held, Quoting::Quoted),
            });
            crate::plan::step::CaptureWord::Plain(words.collect())
        };
        Some(names.split_whitespace().map(stated).collect())
    }

    /// The capture of what was made of a listing, `h`, in a recipe of
    /// `target`: its words as a plan states them, each pattern's files to be
    /// listed when the recipe runs.
    fn listed_capture(&self, h: &Held, target: &str) -> crate::plan::step::Capture {
        use crate::plan::listing;
        use crate::plan::step::CaptureWord;
        let text = self.settle(&h.command, &|| super::gate::Structural::step_words(target));
        let made: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        let words = match listing::stated_words(&made, &listing::marks(target)) {
            Ok(stated) => stated
                .into_iter()
                .flat_map(|(each, words)| match each {
                    None => words.into_iter().map(CaptureWord::Plain).collect::<Vec<_>>(),
                    Some(each) => vec![CaptureWord::Each {
                        each: each.pattern,
                        excluding: each.excluding,
                        except: each.except,
                        matching: each.matching,
                        repeated: each.repeated,
                        required: each.required,
                        only: each.only,
                        r#as: words,
                    }],
                })
                .collect(),
            Err(e) => {
                self.uncarried.borrow_mut().insert(format!(
                    "what `{}` makes of a listing, in the recipe of `{}`: {e}",
                    h.key,
                    listing::shown(target)
                ));
                Vec::new()
            }
        };
        crate::plan::step::Capture::of_words(words)
    }

    /// The steps read from a parked recipe line of `target`, each command the
    /// line holds written as what the plan says of it.
    ///
    /// In a command line a shell reads, backticks stay the shell's own, run
    /// when the line runs, and any other command becomes a capture of the
    /// target. In text a step takes as it stands — an IRI, an annotation, an
    /// argument — a command becomes a capture too. Anywhere else a step names
    /// a path, which the plan states: the command is answered now.
    ///
    /// The names of a listing are a plan's to state only as an element of a
    /// list, which is repeated for each file. Steps come out of a parked line
    /// this way and no other, so where one of them holds such names as one
    /// value — a path it takes one of — the plan is refused, with the step's
    /// field named.
    pub(super) fn carry(
        &self,
        target: &str,
        steps: &[Step],
        parked: &Parked,
        captures: &mut Captures,
    ) -> Result<Vec<Step>> {
        let mut carried = self.carried(target, steps, parked, captures)?;
        carried.iter_mut().for_each(|step| super::robot::for_each_requires(step, &mut |tools| tools.retain(|tool| !tool.is_empty())));
        self.refuse_names_outside_lists(target, &carried);
        Ok(carried)
    }

    /// Refuse each text of `steps` that holds the names of a listing where
    /// the step takes one value.
    fn refuse_names_outside_lists(&self, what: &str, steps: &[Step]) {
        for (field, text) in names_outside_lists(steps, what) {
            self.uncarried.borrow_mut().insert(format!(
                "`{}` in the `{field}` of a step of `{}`: it holds the names of a listing, and the step takes \
                 one value there. A plan repeats an element of a list for each file a pattern names, and \
                 lists the files for the text of a command when its recipe runs",
                crate::plan::listing::shown(&text),
                crate::plan::listing::shown(what)
            ));
        }
    }

    fn carried(&self, target: &str, steps: &[Step], parked: &Parked, captures: &mut Captures) -> Result<Vec<Step>> {
        if parked.held.is_empty() {
            return Ok(steps.to_vec());
        }
        crate::spec::rewrite_step_strings(steps, &mut |position, field, text| {
            if !holds_command(text) {
                return Ok(None);
            }
            // A program that a command names as the line runs is none the plan can ask for.
            if field == "requires" && self.is_named_by_a_command(parked, text) {
                return Ok(Some(String::new()));
            }
            // A file the target needs is stated as it is there, whoever names it.
            if let Some(stated) = self.needed_path_stated(parked, text).filter(|_| position == crate::spec::StepText::Other) {
                return Ok(Some(stated));
            }
            let mut out = String::with_capacity(text.len());
            let mut rest = text;
            while let Some(open) = rest.find(HELD_OPEN) {
                let after = &rest[open + HELD_OPEN.len_utf8()..];
                let close = after.find(HELD_CLOSE);
                let parked_at = close.and_then(|c| after[..c].parse::<usize>().ok()).and_then(|n| parked.held.get(n));
                let (Some(close), Some((held, quoting))) = (close, parked_at) else {
                    anyhow::bail!(
                        "target `{target}`: a step was read out of part of a command its recipe line holds"
                    );
                };
                let by_file = after[..close].parse::<usize>().is_ok_and(|n| parked.by_file[n]);
                out.push_str(&rest[..open]);
                rest = &after[close + HELD_CLOSE.len_utf8()..];
                use crate::spec::StepText;
                if let Some(file) = self.read_by(held).filter(|_| by_file && position == StepText::Data) {
                    out.push_str(&crate::plan::file_ref(&file));
                    continue;
                }
                match (position, held.kind) {
                    (StepText::ShellLine, HeldKind::Backticks) => {
                        out.push('`');
                        out.push_str(&self.written(&held.command, captures, Some(target)));
                        out.push('`');
                    }
                    (StepText::ShellLine, _) => {
                        out.push_str(&self.capture(held, Quoting::Quoted, captures, target))
                    }
                    // A line with backticks is read as its shell's, whole.
                    (StepText::Data, HeldKind::Backticks) => anyhow::bail!(
                        "target `{target}`: `{}` stands between backticks in the `{field}` of a step that \
                         no shell runs",
                        shown(&held.command)
                    ),
                    (StepText::Data, _) => out.push_str(&self.capture(held, *quoting, captures, target)),
                    // The tools a command line needs are read off the line, and
                    // follow it.
                    (StepText::Other, kind) if kind.is_the_runs() && field == "requires" => {
                        out.push_str(&self.capture(held, Quoting::Quoted, captures, target))
                    }
                    // A file of a folder of the run is stated with the reference, as it is
                    // among what the target needs.
                    (StepText::Other, HeldKind::Param) if open == 0 && out.is_empty() && self.is_a_path_stated(held, rest) => {
                        out.push_str(&self.carried_parameter(&held.key, Quoting::Quoted))
                    }
                    // So is the file a list left to a run names, as the first of its names.
                    (StepText::Other, HeldKind::Param) if open == 0 && out.is_empty() && rest.is_empty() && self.names_the_file_of_a_list(&held.key) => {
                        self.params.borrow_mut().entry(held.key.clone()).or_default().one_file = true;
                        out.push_str(&crate::plan::Each::of_parameter(&held.key).first_name(self.next_reading()));
                    }
                    // One under the directory the build runs in, or under one above it, is stated
                    // from there.
                    (StepText::Other, _) if open == 0 && out.is_empty() && self.path_from_here(held, rest).is_some() => {
                        out = self.path_from_here(held, rest).unwrap_or_default();
                        rest = "";
                    }
                    (StepText::Other, _) => {
                        let why = || super::gate::Structural::step_path(target, field);
                        out.push_str(&self.settle(&hold(held.kind_settled(), &held.key, &held.command), &why));
                    }
                }
            }
            out.push_str(rest);
            Ok(Some(out))
        })
    }

    /// Whether `word`, the program of a command of the line `parked`, is made of what a command
    /// prints: one that lists no files, so that nobody can say which program that is before
    /// the line runs.
    fn is_named_by_a_command(&self, parked: &Parked, word: &str) -> bool {
        let is_told = |held: &Held| {
            let command = match held.kind {
                HeldKind::Expanded | HeldKind::Stripped | HeldKind::Backticks => held.command.clone(),
                HeldKind::Named => self.named_command(&held.key),
                _ => return true,
            };
            let why = super::gate::Structural::step_path("", "requires");
            file_read(&command).is_some() || super::gate::listing(&command, &why).is_ok()
        };
        let marks = word.split(HELD_OPEN).skip(1).filter_map(|mark| mark.split_once(HELD_CLOSE)?.0.parse::<usize>().ok());
        !marks.filter_map(|n| parked.held.get(n)).all(|(held, _)| is_told(held))
    }

    /// Take each of `names`, what a rule needs, that holds a `$` for what it is where the rule
    /// stands: below `.SECONDEXPANSION` text to expand again, and above it the name of a file
    /// with a `$` in it, which the rule writes `$$`.
    pub(super) fn read_dollars_in<'a>(&mut self, names: impl Iterator<Item = &'a String>) {
        for name in names.filter(|name| name.contains('$')) {
            let of_a_file = !self.expands_again;
            if *self.with_a_dollar.entry(name.clone()).or_insert(of_a_file) != of_a_file {
                self.refuse(format!(
                    "a prerequisite `{name}` above `.SECONDEXPANSION`, where it is the name of a file, and the same \
                     text below it, where it is expanded again"
                ));
            }
        }
    }

    /// Whether `need`, a prerequisite as its rule has it, is the name of a file with a `$` in
    /// it, which nothing expands.
    pub(super) fn is_a_name_with_a_dollar(&self, need: &str) -> bool {
        self.with_a_dollar.get(need) == Some(&true)
    }

    /// The names that `need`, a prerequisite as its rule has it, gives for any target.
    pub(super) fn names_in(&self, need: &str) -> Vec<String> {
        let names = |text: &str| text.split_whitespace().map(str::to_string).collect();
        match self.is_a_name_with_a_dollar(need) {
            true => names(need),
            false => names(&self.expand(need)),
        }
    }

    /// What a prerequisite list of `rule` expands to with the automatic
    /// variables bound, as its second expansion is: it names the targets the
    /// rule needs, so a command it holds is answered now.
    pub(super) fn expand_prerequisites(&self, s: &str, autos: &Autos, rule: &str) -> String {
        let expanded = self.read_as(true, || self.expand_inner(s, autos, 0));
        self.settle(&expanded, &|| super::gate::Structural::prerequisites(rule))
    }

    /// A recipe line of `target` as its commands are read, and the steps
    /// `read` makes of it; [`MakeModel::carry`] writes them into the plan. A
    /// parameter that is a whole word of a step owlmake runs itself is read
    /// at its default first ([`MakeModel::word_parameters_fixed`]; `ontology`
    /// says whether a line is an ontology command).
    ///
    /// Every reader of a recipe line comes through here or through
    /// [`MakeModel::engine_steps`], [`MakeModel::line_words`],
    /// [`MakeModel::fixed_line_words`] and [`MakeModel::engine_words`]: the
    /// expanded text of a line, with what it holds of listings, commands and
    /// parameters, is given to nothing else.
    pub(super) fn recipe_line(
        &self,
        line: &str,
        autos: &Autos,
        target: &str,
        read: &dyn Fn(&str) -> Vec<Step>,
        ontology: &dyn Fn(&str) -> bool,
    ) -> (Parked, Vec<Step>) {
        let expanded = self.marked_as_ignored(self.expand_with(line, autos), autos.target().unwrap_or(target));
        let held = self.word_parameters_fixed(&expanded, target, read, ontology);
        let (parked, mut steps) = self.park_line(&held, target, read);
        if !is_run_in_a_dry_run(line, &expanded) {
            steps.iter_mut().for_each(Step::not_started_in_a_dry_run);
        }
        (parked, steps)
    }

    /// The recipe line `line` of `target` with the mark of a line a recipe goes on
    /// past (`-`), where the configuration says so of the target's whole recipe, which
    /// `.IGNORE: TARGET…` does of those it names. One that names none is an option of the
    /// run ([`MakeModel::run_options`]).
    fn marked_as_ignored(&self, line: String, target: &str) -> String {
        if self.ignored_names().any(|name| name == target) {
            format!("-{line}")
        } else {
            line
        }
    }

    /// The targets whose recipes go on past what fails in them, as the configuration
    /// names them (`.IGNORE: TARGET…`).
    pub(super) fn ignored_names(&self) -> impl Iterator<Item = &String> {
        self.rules.get(".IGNORE").into_iter().flat_map(|ignored| &ignored.prereqs)
    }

    /// The files the configuration says of, by name, that the build keeps them
    /// (`.SECONDARY: FILE…`) or that they are on the way to others (`.INTERMEDIATE: FILE…`),
    /// and that no rule is for by name, the kept ones made from each name of a pattern among
    /// them. One known only when the build runs is left out.
    pub(super) fn names_said_of(&self) -> Vec<String> {
        let said = [".PRECIOUS", ".SECONDARY", ".NOTINTERMEDIATE", ".INTERMEDIATE"];
        let said = said.into_iter().filter_map(|said| Some((said, self.rules.get(said)?)));
        // What `.INTERMEDIATE` names by a listing is stated as that ([`crate::plan::Plan::transient_targets`]).
        let is_stated = |said: &str, name: &str| said == ".INTERMEDIATE" && crate::plan::listing::holds_stand_in(name);
        let names = said.flat_map(|(said, rule)| rule.prereqs.iter().map(move |text| (said, text)));
        let names = names.flat_map(|(said, text)| self.names_in(text).into_iter().filter(move |name| !is_stated(said, name)));
        let is_a_name = |name: &String| !is_pattern(name) && !holds_command(name);
        names.filter(|name| is_a_name(name) && !self.rules.contains_key(name)).collect()
    }

    /// Refuse a `.IGNORE` that names some of the targets one recipe makes and not
    /// the others: whether the recipe goes on past what fails would depend on which
    /// of them a run asks for.
    pub(super) fn refuse_a_recipe_ignored_for_some(&self) {
        let named: Vec<&String> = self.ignored_names().collect();
        for (target, lead) in &self.made_by {
            let of_one = named.contains(&target);
            if !named.is_empty() && of_one != named.contains(&lead) {
                let (one, other) = if of_one { (target, lead) } else { (lead, target) };
                self.refuse(format!(
                    "`.IGNORE` names `{one}` and not `{other}`, which the same recipe makes: whether it goes on past \
                     what fails depends on which of the two a run asks for"
                ));
            }
        }
    }

    /// The words of a recipe line of `target`, for a reader that takes no
    /// step from the line and only looks at what it holds — whether it names
    /// a tool, which targets it mentions, what it lacks: each command the
    /// line holds stands as one word that is no name, each parameter at its
    /// default with nothing said of it ([`MakeModel::at_defaults`]), since
    /// such a reading decides nothing a plan states under a value, and what
    /// was made of a listing as the text it is.
    pub(super) fn line_words(&self, line: &str, autos: &Autos, target: &str) -> String {
        let before = (self.stops_alone.replace(Some(None)), self.only_looked_at.replace(true));
        let expanded = self.at_defaults(&self.expand_with(line, autos));
        self.stops_alone.replace(before.0);
        self.only_looked_at.set(before.1);
        park(&expanded, target, Listed::Text).line
    }

    /// [`MakeModel::line_words`], where an automatic variable stands at the value a run gives
    /// `list`, for the names it gives the target. How many those are, and which is the first or
    /// the last, a recipe finds out as it starts, and so is told here of no value.
    pub(super) fn line_words_of_a_list(&self, line: &str, autos: &Autos, target: &str, list: &str) -> String {
        let before = self.looked_at_as_a_list.replace(Some(list.to_string()));
        let words = self.line_words(line, autos, target);
        self.looked_at_as_a_list.replace(before);
        words
    }

    /// [`MakeModel::line_words`], for a reader that takes a word of the line
    /// INTO the plan, as part of `what`, which a run gives no value: each
    /// parameter stands at its default and the plan records that it was
    /// written under it ([`MakeModel::settle_parameters`]).
    pub(super) fn fixed_line_words(&self, line: &str, autos: &Autos, target: &str, what: &str) -> String {
        let expanded = self.expand_with(line, autos);
        let expanded = self.settle_parameters(&expanded, &|| super::gate::Structural::engine_recipe(what));
        park(&expanded, target, Listed::Text).line
    }

    /// The first word after one of `options` that is an address of the web, of a recipe line of
    /// `what`, which the plan states and a run gives no value: each parameter in it stands at
    /// its default ([`MakeModel::fixed_line_words`]).
    pub(super) fn fixed_address_after(&self, options: &[&str], line: &str, autos: &Autos, target: &str, what: &str) -> Option<String> {
        let is_address = |word: &str| word.starts_with("http://") || word.starts_with("https://");
        let within = |text: &str| {
            let words: Vec<&str> = text.split_whitespace().collect();
            words.windows(2).find(|two| options.contains(&two[0]) && is_address(two[1])).map(|two| two[1].to_string())
        };
        within(&self.line_words(line, autos, target))?;
        let expanded = self.expand_with(line, autos);
        let words: Vec<&str> = folders::words_with_blanks(&expanded).into_iter().map(|(word, _)| word).collect();
        match words.windows(2).find(|two| options.contains(&two[0]) && is_address(&self.at_defaults(two[1]))) {
            Some(two) => {
                let word = self.settle_parameters(two[1], &|| super::gate::Structural::engine_recipe(what));
                let parked = park(&word, target, Listed::Text);
                Some(parked.line)
            }
            None => within(&self.fixed_line_words(line, autos, target, what)),
        }
    }

    /// [`MakeModel::fixed_line_words`], for a recipe line of something
    /// owlmake builds with an engine of its own (`what`): the pattern
    /// products. A command the line holds has no step of a target to run it,
    /// and is refused by name.
    pub(super) fn engine_words(&self, line: &str, autos: &Autos, what: &str) -> String {
        let expanded = self.expand_with(line, autos);
        let expanded = self.settle_parameters(&expanded, &|| super::gate::Structural::engine_recipe(what));
        let parked = park(&expanded, autos.target().unwrap_or(""), Listed::Text);
        if self.refuse_held(&parked, what) {
            return String::new();
        }
        let mut line = parked.line;
        for (n, (held, _)) in parked.held.iter().enumerate() {
            let file = self.read_by(held).map(|file| crate::plan::file_ref(&file));
            line = line.replace(&parked_word(n), &file.unwrap_or_default());
        }
        line
    }

    /// Refuse each command the parked line of `what` holds, and say whether there
    /// is one: nothing of an engine's own runs one. What one file holds the engine
    /// reads.
    fn refuse_held(&self, parked: &Parked, what: &str) -> bool {
        // A parameter left in the line is the folder of a file, which the run names.
        let refused = parked.held.iter().filter(|(held, _)| held.kind != HeldKind::Param && self.read_by(held).is_none());
        let any = refused.clone().next().is_some();
        for (held, _) in refused {
            let command = match held.kind {
                HeldKind::Named => format!("$({})", held.key),
                HeldKind::Chosen => held.key.clone(),
                HeldKind::Wildcard => format!("$(wildcard {})", shown(&held.command)),
                _ => shown(&held.command),
            };
            self.uncarried
                .borrow_mut()
                .insert(format!("`{command}` in the recipe of {what}, which owlmake builds with an engine of its own"));
        }
        any
    }

    /// Which of the parameters that `expanded`, a recipe line, holds stand in the tests its
    /// shell runs and nowhere else, of the steps `read` makes of the line: one for
    /// each, in the order the line has them.
    fn read_in_tests(&self, expanded: &str, target: &str, read: &dyn Fn(&str) -> Vec<Step>) -> Vec<bool> {
        let parked = park(expanded, target, Listed::Text);
        let is_a_parameter = |held: &Held| held.kind == HeldKind::Param && held.key != CURDIR;
        if !parked.held.iter().any(|(held, _)| is_a_parameter(held)) {
            return Vec::new();
        }
        let steps = read(&parked.line);
        // How many texts of `steps` each parameter stands in.
        let stands = |steps: &[Step]| {
            let mut places = vec![0; parked.held.len()];
            let _ = crate::spec::rewrite_step_strings(steps, &mut |_, _, text| {
                (0..places.len()).filter(|n| text.contains(&parked_word(*n))).for_each(|n| places[n] += 1);
                Ok(None)
            });
            places
        };
        let (mut tests, mut lines) = (Vec::new(), Vec::new());
        tests_in(&steps, &mut tests, &mut lines);
        let (anywhere, mut in_tests) = (stands(&steps), stands(&tests));
        for (n, places) in in_tests.iter_mut().enumerate() {
            *places += lines.iter().filter(|line| stands_in_tests(line, &parked_word(n))).count();
        }
        let of_parameters = (0..parked.held.len()).filter(|n| parked.held[*n].0.kind == HeldKind::Param);
        of_parameters.map(|n| is_a_parameter(&parked.held[n].0) && in_tests[n] > 0 && in_tests[n] == anywhere[n]).collect()
    }

    /// The steps `read` makes of a recipe line of something owlmake builds with
    /// an engine of its own (`what`): a mirror, the pattern products. `earlier`
    /// are those of the lines before it. A command the line holds has no step of a
    /// target to run it, and is refused by name, unless it reads one file the
    /// repository holds; so are the names of a listing where a step takes one
    /// value.
    pub(super) fn engine_steps(
        &self,
        line: &str,
        autos: &Autos,
        what: &str,
        earlier: &[Step],
        read: &dyn Fn(&str) -> Vec<Step>,
    ) -> Vec<Step> {
        // An engine is given no value by a run but the folder of a file it makes something
        // from, and what the test of an `if` reads: any other parameter stands at its default.
        let target = autos.target().unwrap_or("");
        let expanded = self.marked_as_ignored(self.expand_with(line, autos), target);
        let expanded = self.settled_but_for_folders(&expanded, &self.read_in_tests(&expanded, target, read), &|| {
            super::gate::Structural::engine_recipe(what)
        });
        let mut parked = park(&expanded, target, Listed::Text);
        if parked.is_blank() {
            return Vec::new();
        }
        let mut steps = read(&parked.line);
        if self.refuse_held(&parked, what) {
            return Vec::new();
        }
        if !parked.held.is_empty() {
            self.name_the_files_read(&mut parked, &steps, earlier, true);
            let is_a_command = |(held, by_file): (&(Held, Quoting), &bool)| !by_file && held.0.kind != HeldKind::Param;
            if parked.held.iter().zip(&parked.by_file).any(is_a_command) {
                steps = vec![super::robot::whole_line(&parked.line)];
            }
            let mut captures = Captures { by_an_engine: true, ..Captures::default() };
            steps = self.carried(target, &steps, &parked, &mut captures).unwrap_or_else(|e| {
                self.uncarried.borrow_mut().insert(format!("{e:#}"));
                Vec::new()
            });
        }
        for (field, text) in names_outside_lists(&steps, target) {
            self.uncarried.borrow_mut().insert(format!(
                "`{}` in the `{field}` of a step of {what}: it holds the names of a listing, and the step \
                 takes one value there",
                crate::plan::listing::shown(&text)
            ));
        }
        steps
    }
}

/// Whether `text` holds a variable another recipe may have given a value.
fn takes_a_variable(text: &str) -> bool {
    pieces(text).iter().any(|piece| matches!(piece, Piece::Held(h) if h.kind == HeldKind::Given))
}

impl Held {
    /// The value of a variable no recipe has given one ([`HeldKind::Given`]), with the
    /// blank that follows it where it has one.
    fn with_its_blank(&self) -> String {
        match self.key.ends_with(' ') && !self.command.is_empty() {
            true => format!("{} ", self.command),
            false => self.command.clone(),
        }
    }

    /// The kind `settle` answers this command as: one between backticks is a
    /// command like any other once a step names a path with it.
    fn kind_settled(&self) -> HeldKind {
        match self.kind {
            HeldKind::Backticks => HeldKind::Expanded,
            kind => kind,
        }
    }
}


/// The words of a shell command that may name a file: what stands between its
/// blanks, operators and quotes, without a leading `./`, and without those
/// that are patterns over file names.
fn shell_words(cmd: &str) -> impl Iterator<Item = &str> {
    cmd.split(|c: char| c.is_whitespace() || "<>|;&()'\"`=".contains(c))
        .map(|w| w.strip_prefix("./").unwrap_or(w))
        .filter(|w| !w.is_empty() && !w.contains(['*', '?', '[']))
}

/// The file `cmd` reads, if reading that one file is all it does: `cat FILE`.
///
/// Only a bare read qualifies. A substitution that computes something from a file
/// is not a reference to the file's contents: it is a command the build runs.
/// Nor is one whose path holds a brace, because a reference to a file ends at
/// the first one.
pub(crate) fn read_file_command(cmd: &str) -> Option<&str> {
    let mut words = cmd.split_whitespace();
    if words.next() != Some("cat") {
        return None;
    }
    let path = words.next()?.trim_matches(['\'', '"']);
    // `cat a b` concatenates two files; that is not a reference to either.
    (words.next().is_none() && !path.is_empty() && !path.contains(['{', '}'])).then_some(path)
}

/// The file whose text is all that the held command `cmd` gives: `$(file <FILE)`, or a
/// command that prints it ([`read_file_command`]).
fn file_read(cmd: &str) -> Option<&str> {
    let named = cmd.strip_prefix(TEXT_OF).filter(|file| !file.contains(char::is_whitespace) && !file.contains(['{', '}']));
    named.or_else(|| read_file_command(cmd))
}

/// The format `cmd` prints the time in, if printing it is all `cmd` does:
/// `date +FORMAT`, in any of the quotings a Makefile writes it in.
///
/// A format holding a brace is not taken, because a reference to the clock ends
/// at the first one.
fn date_format(cmd: &str) -> Option<String> {
    let arg = cmd.trim().strip_prefix("date")?;
    if !arg.starts_with(char::is_whitespace) {
        return None;
    }
    let word = shell_word(arg.trim())?;
    let format = word.strip_prefix('+')?;
    (!format.contains(['{', '}'])).then(|| format.to_string())
}

/// `text` as the one shell word it is, its quotes removed — `+'%d %H'`,
/// `"+%d %H"`, `+%d` — when it is one word and nothing in it expands.
fn shell_word(text: &str) -> Option<String> {
    let mut word = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => loop {
                match chars.next()? {
                    '\'' => break,
                    c => word.push(c),
                }
            },
            '"' => loop {
                match chars.next()? {
                    '"' => break,
                    '$' | '`' | '\\' => return None,
                    c => word.push(c),
                }
            },
            c if c.is_whitespace() || "$`\\;&|<>()*?[]#~".contains(c) => return None,
            c => word.push(c),
        }
    }
    Some(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_only_a_test_compares_is_told_by_what_it_is_compared_with() {
        let of = |line: &str| {
            let found = super::compared_in_tests(line);
            let said = |(name, text, without_blanks): &(String, String, bool)| match without_blanks {
                true => format!("{name}={text}"),
                false => format!("\"{name}\"={text}"),
            };
            found.iter().map(said).collect::<Vec<_>>().join(" ")
        };
        for (line, compared) in [
            ("if [ $(IMP) = true ]; then echo a > $@; fi", "IMP=true"),
            ("@if [ $(MIR) = true ] && [ \"$(IMP)\" != 'no' ]; then echo a; fi", "MIR=true \"IMP\"=no"),
            ("[ true = ${PAT} ] || echo off", "PAT=true"),
            ("-test $(COMP) == yes; echo b", "COMP=yes"),
            ("[ \"${NAMES}\" ] && [ $(PAT) = true ]", "PAT=true"),
            ("[ $(X) = on -a $(Y) = off ]", "X=on Y=off"),
            // Read as text as well, or compared with what is no text yet.
            ("[ $(IMP) = true ] && echo $(IMP)", ""),
            ("[ $(IMP) = $(OTHER) ]", ""),
            ("[ x$(IMP) = xtrue ]", ""),
            ("[ $(strip $(IMP)) = true ]", ""),
            ("echo $(IMP) = true", ""),
            ("$(MAKE) test IMP=$(IMP)", ""),
            ("[ -n $(IMP) ]", ""),
        ] {
            assert_eq!(of(line), compared, "{line}");
        }
    }

    /// What holding a pattern target to its rule found stands for another reading of the
    /// configuration where the target is stated alike and each variable that was asked for
    /// stands as it did: its value, the lines that give it to a target, and what a run may
    /// give it. One that nothing asked for has no part in it.
    #[test]
    fn a_pattern_target_is_held_again_where_a_variable_it_was_read_with_is_another() {
        const READ: &str = "OUTER = $(INNER)\nINNER = a\nf = $(1)$(CALLED)\nCALLED = b\n";
        let model = |text: &str, first: Option<&MakeModel>| {
            let mut m = MakeModel::with_flags(Path::new("."), &[], Under { first, ..Default::default() });
            m.overlay_text(text).unwrap();
            m
        };
        let first = model(READ, None);
        let held_again = |m: &MakeModel, names: &[&str]| {
            let of = HeldTarget {
                rule: Rule::default(),
                names: names.iter().map(|name| name.to_string()).collect(),
                target: serde_json::json!({}),
                computes: Vec::new(),
            };
            let mut asked = false;
            let otherwise = m.held_once(of, || {
                asked = true;
                m.leaving_no_trace(|| m.expand_inner("$(OUTER) $(call f,x) $(UNSET)", &Autos::default(), 0));
                Some("`a`".to_string())
            });
            assert_eq!(otherwise.as_deref(), Some("`a`"));
            asked
        };
        assert!(held_again(&first, &["x"]));
        assert!(!held_again(&first, &["x"]));
        assert!(held_again(&first, &["y"]), "another name is read");
        for (line, again) in [
            ("", false),
            ("OTHER = c\n", false),
            ("x: OTHER = c\n", false),
            ("INNER = c\n", true),
            ("CALLED = c\n", true),
            ("UNSET = c\n", true),
            ("x: INNER = c\n", true),
            ("private INNER = a\n", true),
            ("override INNER = a\n", true),
        ] {
            let there = model(&format!("{READ}{line}"), Some(&first));
            assert_eq!(held_again(&there, &["x"]), again, "{line}");
            assert!(!held_again(&there, &["x"]), "{line}: a second time");
        }
    }

    /// Text that is not ASCII reads and expands as itself: a message's dash, a
    /// file named in another language, and a `$` before a character of several
    /// bytes, which names a variable as any single character does.
    #[test]
    fn text_that_is_not_ascii_reads_and_expands_as_itself() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "MSG = changes — please normalise\n",
            "café.owl: thé.owl\n",
            "\techo \"$(MSG)\" à\n",
        ))
        .unwrap();
        let r = m.rules.get("café.owl").expect("a rule for a file whose name is not ASCII");
        assert_eq!(r.prereqs, vec!["thé.owl"]);
        assert_eq!(m.expand(&r.recipe[0]), "echo \"changes — please normalise\" à");
        assert_eq!(m.expand("prix: 5$€"), "prix: 5");
    }

    /// Outside a recipe, a backslash-newline and the blanks around it are one
    /// blank, and so are several in a row. The values are the ones GNU Make 4.3
    /// assigns for the same text.
    #[test]
    fn a_continued_assignment_has_one_blank_where_its_lines_join() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "E =\n",
            "A = \\\n  x \\\n  $(E) \\\n   y\n",
            "B = a   \\\n    b\n",
            "C = \\\n  $(E)\n",
            "D := p \\\n\\\n  q\n",
            "MAIN = a.owl $(E)\n",
            "ASSETS = \\\n  $(MAIN) \\\n  r.tsv\n",
        ))
        .unwrap();
        for (name, value) in [("A", "x  y"), ("B", "a b"), ("C", ""), ("D", "p q"), ("ASSETS", "a.owl  r.tsv")] {
            assert_eq!(m.expand(&format!("$({name})")), value, "`{name}`");
        }
    }

    /// What follows the `;` on a rule's own line is the first line of its recipe,
    /// ahead of the lines under it, and an empty one is a recipe that does
    /// nothing. A `;` in a variable reference, in a comment or in the value of a
    /// variable the rule sets for its target is none.
    #[test]
    fn a_rules_own_line_holds_the_first_line_of_its_recipe() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "S = in.txt ; one\n",
            "a: b | c ; one; two # note\n\tthree\n",
            "b:;one\n",
            "c: ;\n",
            "d: $(filter-out ;,x ; y)\n\tone\n",
            "e: x # not ; one\n\ttwo\n",
            "f: $(S)\n\ttwo\n",
            "g: x ; one && \\\n  two # note \\\n  three\n",
            "h: V = p ; q\n",
        ))
        .unwrap();
        let rule = |t: &str| {
            let r = &m.rules[t];
            (r.prereqs.join(" "), r.order_only.join(" "), r.recipe.iter().map(|l| l.trim_end()).collect::<Vec<_>>())
        };
        let read = |needs: &str, after: &str, recipe: &[&'static str]| (needs.to_string(), after.to_string(), recipe.to_vec());
        assert_eq!(rule("a"), read("b", "c", &["one; two", "three"]));
        assert_eq!(rule("b"), read("", "", &["one"]));
        assert_eq!(rule("c"), read("", "", &[""]));
        assert_eq!(rule("d"), read("x y", "", &["one"]));
        assert_eq!(rule("e"), read("x", "", &["two"]));
        assert_eq!(rule("f"), read("in.txt", "", &["one", "two"]));
        assert_eq!(rule("g"), read("x", "", &["one &&  two ; three"]));
        assert!(!m.rules.contains_key("h"), "a line that gives a variable is no rule");
        let _own = m.reading_for("h");
        assert_eq!(m.expand("$(V)"), "p ; q");
    }

    /// A rule that can only say the repository has to write it sends its
    /// reader where the plan file states such a rule: under `imports` for a
    /// module or a mirror, under `targets` for a mapping set or a release
    /// artefact.
    #[test]
    fn a_rule_the_repository_has_to_write_sends_its_reader_to_the_plan_file() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "IMPORTDIR = imports\nMIRRORDIR = mirror\nMAPPINGDIR = ../mappings\n",
            "$(IMPORTDIR)/%_import.owl: $(MIRRORDIR)/%.owl\n",
            "\t@echo \"ERROR: You have configured the default module type to be custom;\"\n",
            "\t@echo \"       This rule needs to be overwritten in tiny.Makefile!\"\n",
            "\t@false\n",
            "$(MIRRORDIR)/ncbitaxon.owl:\n",
            "\techo \"ERROR: You have configured your default mirror type to be custom; this behavior needs to be \
             overwritten in tiny.Makefile!\" && false\n",
            "$(MAPPINGDIR)/maps-custom.sssom.tsv:\n",
            "\t@echo \"ERROR: You have configured maps-custom as a custom mapping set;\"\n",
            "\t@echo \"       This rule needs to be overwritten in tiny.Makefile!\"\n",
            "\t@false\n",
            "tiny-special.owl:\n",
            "\techo \"ERROR: You have configured a custom release artefact ($@); this release artefact needs to be \
             define in tiny.Makefile!\" && false\n",
        ))
        .unwrap();
        let recipe = |target: &str| {
            m.rules
                .get(target)
                .or_else(|| m.pattern_rules.iter().find(|r| r.targets.iter().any(|t| t == target)))
                .unwrap_or_else(|| panic!("no rule for `{target}`"))
                .recipe
                .join("\n")
        };
        for (target, key) in [
            ("imports/%_import.owl", "imports"),
            ("mirror/ncbitaxon.owl", "imports"),
            ("../mappings/maps-custom.sssom.tsv", "targets"),
            ("tiny-special.owl", "targets"),
        ] {
            let said = recipe(target);
            assert!(
                said.contains(&format!("has to be stated under {key}: in owlmake.yaml!")) && !said.contains(".Makefile"),
                "`{target}` says:\n{said}"
            );
        }
    }

    /// `OWLTOOLS` names owlmake's own owltools, which runs no JVM: the heap
    /// size a configuration sets in front of it is no part of its value, so
    /// nothing reads the variable that holds the size.
    #[test]
    fn owltools_is_read_without_the_heap_size_set_in_front_of_it() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "OWLTOOLS_MEMORY = 20G\n",
            "OWLTOOLS = OWLTOOLS_MEMORY=$(OWLTOOLS_MEMORY) owltools --use-catalog\n",
            "HEAPED = OWLTOOLS_MEMORY=$(OWLTOOLS_MEMORY) owltools\n",
            "out.txt: in.owl\n\t$(OWLTOOLS) $< -u > $@\n",
        ))
        .unwrap();
        assert_eq!(m.expand("$(OWLTOOLS)"), "owltools --use-catalog");
        assert!(!m.reads.borrow().contains("OWLTOOLS_MEMORY"));
        // Another variable's value is its own.
        assert_eq!(m.expand("$(HEAPED)"), "OWLTOOLS_MEMORY=20G owltools");
    }

    /// A generated rule that installs a plugin is read no further: the model holds no rule of
    /// theirs, and nothing such a rule names is read. A jar any other rule makes is a
    /// target, and what provides plugins names the others. The generator's check of the file it wrote against its configuration is
    /// what it says where nothing has changed, and a check of the repository's own is
    /// read as it stands.
    #[test]
    fn a_rule_for_plugins_is_read_no_further() {
        let rules = concat!(
            "HASH = abc\n",
            "ROBOT_PLUGINS_DIRECTORY = tmp/plugins\n",
            "HAD_FROM = jars\n",
            "config_check:\n\t@if [ x = \"$(HASH)\" ]; then echo \"In step.\" ; else echo \"Out.\" ; fi\n",
            "all_robot_plugins: $(ROBOT_PLUGINS_DIRECTORY)/a.jar\n",
            "$(ROBOT_PLUGINS_DIRECTORY)/%.jar:\n\t@touch $@\n",
            "$(ROBOT_PLUGINS_DIRECTORY)/b.jar: $(HAD_FROM)\n\t@touch $@\n",
            "tools/x.jar:\n\ttouch $@\n",
            "all: config_check a.owl\n",
        );
        for by_the_generator in [true, false] {
            let mut m = MakeModel::default();
            let opens = if by_the_generator { "ODK_VERSION_MAKEFILE = v1.6\n" } else { "" };
            m.ingest(&format!("{opens}{rules}")).unwrap();
            m.state_plugins();
            let (needs, recipe) = (&m.rules["all_robot_plugins"].prereqs, &m.rules["all_robot_plugins"].recipe);
            match by_the_generator {
                true => assert!(needs.is_empty() && *recipe == ["@om plugins a.jar"], "{needs:?} {recipe:?}"),
                false => assert!(*needs == ["tmp/plugins/a.jar"] && recipe.is_empty(), "{needs:?} {recipe:?}"),
            }
            assert_eq!(m.pattern_rules.is_empty(), by_the_generator, "{:?}", m.pattern_rules);
            assert!(m.rules.contains_key("tools/x.jar") && !m.is_left_out("tools/x.jar"));
            assert_eq!(m.is_left_out("tmp/plugins/a.jar"), by_the_generator);
            assert_eq!(m.rules["all"].prereqs, ["config_check", "a.owl"]);
            let named = |line: &str| m.rules.values().flat_map(|r| r.recipe.iter()).any(|l| l.contains(line));
            assert_eq!(m.reads.borrow().contains("HAD_FROM"), !by_the_generator);
            assert_eq!((named("HASH"), named("Out.")), (!by_the_generator, !by_the_generator));
            assert!(named("@echo \"In step.\"") == by_the_generator && m.rules.contains_key("config_check"));
        }
    }

    /// Asking whether a variable holds text records what it consults as the
    /// conditional `ifneq ($(Q),)` does: the variable, with the value the plan
    /// is written under.
    #[test]
    fn asking_whether_a_variable_holds_text_records_it_as_its_conditional_does() {
        let text = "C = a b\nQ = $(foreach V,$(C),x/$(V).sparql)\nE =\n";
        let mut read = MakeModel::default();
        read.ingest(&format!("{text}ifneq ($(Q),)\nendif\nifneq ($(E),)\nendif\n")).unwrap();
        let mut asked = MakeModel::default();
        asked.ingest(text).unwrap();
        assert!(asked.holds_text("Q"));
        assert!(!asked.holds_text("E"));
        assert_eq!(asked.cond_vars, read.cond_vars);
        assert_eq!(asked.cond_vars.get("Q").map(String::as_str), Some("x/a.sparql x/b.sparql"));
    }

    /// A recipe's line goes on inside double quotes as the shell reads it:
    /// the backslash-newline and the tab that opens the next line are taken
    /// out, and the blanks after them are quoted text. GNU Make 4.3 prints
    /// `a         b`, `a b`, `" b` and `x y` for these lines.
    #[test]
    fn a_recipe_line_continued_inside_double_quotes_keeps_the_quoted_blanks() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "all:\n",
            "\t@echo \"a \\\n        b\"\n",
            "\t@echo a \\\n\t\tb\n",
            "\t@echo '\"' \\\n\t\tb\n",
            "\t@echo \"x \\\n\ty\"\n",
        ))
        .unwrap();
        let r = m.rules.get("all").expect("the rule");
        assert_eq!(r.recipe, ["@echo \"a         b\"", "@echo a  b", "@echo '\"'  b", "@echo \"x y\""]);
    }

    /// A `#` opens a comment outside of a reference, where no backslash stands before it or
    /// an even number does; half of the backslashes are left, before a comment as before a
    /// `#` that is text. Inside `$(…)` and `${…}` both stay as they are written.
    /// `hash-in-a-reference` holds the same to what GNU Make builds.
    #[test]
    fn a_comment_opens_outside_of_a_reference() {
        for (line, read) in [
            ("A = b # c", "A = b "),
            (r"A = b\#c # d", r"A = b#c "),
            (r"A = b\\#c", r"A = b\"),
            (r"A = b\\\#c", r"A = b\#c"),
            (r"A := $(shell echo a \#b # c) # d", r"A := $(shell echo a \#b # c) "),
            (r"A := ${shell echo (a) \#b}\#c", r"A := ${shell echo (a) \#b}#c"),
            (r"A := $(subst #,$(subst \#,x,a),b)#c", r"A := $(subst #,$(subst \#,x,a),b)"),
            ("A = $$(a # b)", "A = $$(a "),
            ("A = $#b", "A = $"),
            (r"A = é\#ü # é", "A = é#ü "),
            ("A = $(b # c", "A = $(b # c"),
        ] {
            assert_eq!(strip_comment(line), read, "{line}");
        }
    }

    /// A shell comment is no part of a recipe line, and ends with the line it
    /// stands on, a backslash at the end of it included: the shell reads the next
    /// line as a command of its own, or as the rest of a construct that is open.
    /// `a_plan_alone_builds_what_make_builds_after_the_world_changed` holds the
    /// same lines to what GNU Make builds (`comments-in-recipe-lines`).
    #[test]
    fn a_recipe_line_is_read_without_its_comments() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "all:\n",
            "\techo a # && echo b > $@\n",
            "\t@# note \\\n\techo c\n",
            "\techo d # note \\\n\techo e\n",
            "\techo f && # note \\\n\techo g\n",
            "\tfor i in 1 2; do # note \\\n\t\techo $$i; # don't \\\n\tdone # note\n",
            "\tcase $@ in # note \\\n\t\ta) # note \\\n\t\techo h ;; \\\n\tesac\n",
            "\techo $(subst #,x,i # j) k#l\n",
        ))
        .unwrap();
        assert_eq!(
            m.rules.get("all").expect("the rule").recipe,
            [
                "echo a ",
                "@echo c",
                "echo d ; echo e",
                "echo f && echo g",
                "for i in 1 2; do echo $$i; done ",
                "case $@ in a) echo h ;;  esac",
                "echo $(subst #,x,i # j) k#l",
            ]
        );
    }

    #[test]
    fn a_guarded_recipe_does_not_swallow_the_next_conditional() {
        // ODK guards `custom_reports`' body with `ifneq ($(SPARQL_EXPORTS_ARGS),)`.
        // Once that closes, the block that FOLLOWS belongs to the file, and its
        // `else` branch must stay out of the plan.
        let mut m = MakeModel::default();
        m.vars.insert("PAT".into(), Variable::recursive("true"));
        m.ingest(concat!(
            "PAT = true\n",
            "EXPORTS =\n",
            "custom_reports: edit.owl | reports\n",
            "ifneq ($(EXPORTS),)\n",
            "\trobot query $(EXPORTS)\n",
            "endif\n",
            "\n",
            "ifeq ($(PAT),true)\n",
            "tmp/x.txt: a b c\n",
            "\techo true > $@\n",
            "\n",
            "else # PAT=false\n",
            "tmp/x.txt: d\n",
            "\techo false > $@\n",
            "\n",
            "endif\n",
        ))
        .unwrap();
        let r = m.rules.get("tmp/x.txt").expect("the active branch's rule");
        assert_eq!(r.prereqs, vec!["a", "b", "c"]);
        assert_eq!(r.recipe, vec!["echo true > $@"]);
    }

    #[test]
    fn an_inactive_branchs_rules_are_not_ingested() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "X = no\n",
            "ifeq ($(X),yes)\n",
            "only-if-yes: a\n",
            "\techo yes\n",
            "else\n",
            "only-if-no: b\n",
            "\techo no\n",
            "endif\n",
            "after: c\n",
            "\techo after\n",
        ))
        .unwrap();
        assert!(!m.rules.contains_key("only-if-yes"));
        assert_eq!(m.rules.get("only-if-no").unwrap().prereqs, vec!["b"]);
        assert_eq!(m.rules.get("after").unwrap().recipe, vec!["echo after"]);
    }

    #[test]
    fn dollar_dollar_is_literal_dollar() {
        let m = MakeModel::default();
        // `$$` → a single literal `$` for the shell.
        assert_eq!(m.expand("grep -v '^$$'"), "grep -v '^$'");
        assert_eq!(m.expand("echo $$(wc -l < f)"), "echo $(wc -l < f)");
    }

    /// A simply expanded variable (`:=`, `::=`) is expanded once, where it is
    /// assigned, and read as it stands: a `$$` in its value is one `$` wherever
    /// the variable is used, as it reaches a shell in `awk '{print $$1}'`.
    #[test]
    fn a_simply_expanded_variable_is_read_as_it_stands() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "X := a$$b\n",
            "W ::= $$HOME\n",
            "AWK := awk '{print $$1}'\n",
            "out.txt:\n",
            "\techo '$(X)' > $@\n",
        ))
        .unwrap();
        assert_eq!(m.vars["X"], Variable::simple("a$b"));
        assert_eq!(m.expand("$(X)"), "a$b");
        assert_eq!(m.expand("$(W)"), "$HOME");
        assert_eq!(m.expand("$(AWK) f"), "awk '{print $1}' f");
        let recipe = &m.rules["out.txt"].recipe[0];
        let mut autos = Autos::default();
        autos.set("@", "out.txt");
        assert_eq!(m.expand_inner(recipe, &autos, 0), "echo 'a$b' > out.txt");
    }

    /// What a simply expanded variable holds is what its value read where it
    /// was assigned; a recursive one reads its value again at each reference.
    /// Appending keeps the flavour: what `+=` appends to a simply expanded
    /// variable is expanded then, and what it appends to a recursive one, or
    /// to none, is kept as written.
    #[test]
    fn a_variable_keeps_its_flavour_when_appended_to() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "LATER = early\n",
            "X := a$$b\n",
            "Y := $(X)c\n",
            "X += d$$e $(LATER)\n",
            "R = $(LATER)\n",
            "R += $(LATER)\n",
            "N += $(LATER)\n",
            "Z = $(Y)\n",
            "LATER = l\n",
        ))
        .unwrap();
        assert_eq!(m.expand("$(Y)"), "a$bc");
        assert_eq!(m.vars["X"], Variable::simple("a$b d$e early"));
        assert_eq!(m.expand("$(X)"), "a$b d$e early");
        assert_eq!(m.expand("$(R)"), "l l");
        assert_eq!(m.vars["N"], Variable::recursive("$(LATER)"));
        assert_eq!(m.expand("$(N)"), "l");
        assert_eq!(m.expand("$(Z)"), "a$bc");
    }

    /// `$(call NAME,…)` of a simply expanded variable gives its value as it
    /// stands: the parameters it binds reach nothing in it.
    #[test]
    fn calling_a_simply_expanded_variable_gives_its_value() {
        let mut m = MakeModel::default();
        m.ingest("F := <$$1>\nG = <$(1)>\n").unwrap();
        assert_eq!(m.expand("$(call F,x)"), "<$1>");
        assert_eq!(m.expand("$(call G,x)"), "<x>");
    }

    /// A `define` whose header names an operator assigns its body as that
    /// operator assigns a value on one line; with none it is recursive.
    #[test]
    fn a_define_assigns_with_the_operator_its_header_names() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "V = early\n",
            "define S :=\n",
            "a$$b $(V)\n",
            "endef\n",
            "define R\n",
            "a$$b $(V)\n",
            "endef\n",
            "define R +=\n",
            "c\n",
            "endef\n",
            "V = v\n",
        ))
        .unwrap();
        assert_eq!(m.vars["S"], Variable::simple("a$b early"));
        assert_eq!(m.expand("$(S)"), "a$b early");
        assert_eq!(m.vars["R"], Variable::recursive("a$$b $(V) c"));
        assert_eq!(m.expand("$(R)"), "a$b v c");
    }

    /// A line is about a variable whatever the variable is called, and the words it opens
    /// with say how, but where one of them is the name.
    #[test]
    fn a_line_about_a_variable_names_it() {
        let assigned = |name, op, value| Some(Says::Assigned { name, op, value });
        for (line, modifiers, says) in [
            ("V = 1", vec![], assigned("V", "=", "1")),
            ("V=", vec![], assigned("V", "=", "")),
            ("  V::=a = b", vec![], assigned("V", "::=", "a = b")),
            ("V != cat f", vec![], assigned("V", "!=", "cat f")),
            ("V!=cat f", vec![], assigned("V", "!=", "cat f")),
            ("$(N)_A += 1", vec![], assigned("$(N)_A", "+=", "1")),
            ("$(subst a, b:c,$(N))= 1", vec![], assigned("$(subst a, b:c,$(N))", "=", "1")),
            ("a/b,c%d ?= 1", vec![], assigned("a/b,c%d", "?=", "1")),
            ("= 1", vec![], assigned("", "=", "1")),
            ("export override V := 1", vec!["export", "override"], assigned("V", ":=", "1")),
            ("override = 1", vec![], assigned("override", "=", "1")),
            ("export export = 1", vec!["export"], assigned("export", "=", "1")),
            ("define = 1", vec![], assigned("define", "=", "1")),
            ("exportV = 1", vec![], assigned("exportV", "=", "1")),
            ("define V", vec![], Some(Says::Defined("V"))),
            ("override define $(N) :=", vec!["override"], Some(Says::Defined("$(N) :="))),
            ("define", vec![], Some(Says::Defined(""))),
            ("undefine V W ", vec![], Some(Says::Undefined("V W"))),
            ("override undefine V", vec!["override"], Some(Says::Undefined("V"))),
            ("export V", vec![], None),
            ("export", vec![], None),
            ("V W = 1", vec![], None),
            ("x: V = 1", vec![], None),
            ("x:V=1", vec![], None),
            ("x: ; V=1", vec![], None),
            ("ifeq ($(V),a = b)", vec![], None),
            ("include f", vec![], None),
            ("$(call f,a = b)", vec![], None),
        ] {
            assert_eq!(variable_line(line), says.map(|says| (modifiers, says)), "{line}");
        }
    }

    /// A variable is named as what reads it names it: one whose name is made of others by
    /// what that opens with.
    #[test]
    fn a_variable_a_conditional_holds_is_named_as_it_is_read() {
        let mut m = MakeModel::default();
        m.switch_vars.insert("S".to_string());
        m.ingest("S = true\nifeq ($(S),true)\nA_$(N) = 1\ndefine B/C\nx\nendef\nundefine D\nendif\n").unwrap();
        for (name, switched) in [("A_x", true), ("B/C", true), ("D", true), ("A", false), ("S", false)] {
            assert_eq!(m.is_switched(name), switched, "{name}");
        }
    }

    /// A line that says nothing of a build refuses the plan, and the refusal quotes it; so does
    /// a conditional that is not closed, not opened, or cannot be read.
    #[test]
    fn a_line_that_says_nothing_of_a_build_is_refused() {
        const NO_LINE: &str = "a line that is no rule, no variable and no directive";
        const NO_IF: &str = "below no conditional";
        for (text, line, why) in [
            ("no line of a build", "no line of a build", NO_LINE),
            ("x:\n\techo 1\n    echo 2", "echo 2", "a line of a recipe starts with a tab"),
            ("T = some words\n$(T)", "$(T)", NO_LINE),
            ("a b = c", "a b = c", NO_LINE),
            ("override some words", "override some words", NO_LINE),
            ("endef", "endef", NO_LINE),
            ("word ; echo a: b", "word ; echo a: b", NO_LINE),
            ("; echo 1", "; echo 1", NO_LINE),
            ("$$", "$$", NO_LINE),
            ("<<<<<<< HEAD", "<<<<<<< HEAD", NO_LINE),
            ("$(info hello", "$(info hello", NO_LINE),
            ("ifeq(a,a)", "ifeq(a,a)", NO_LINE),
            ("ifeq a b\nendif", "ifeq a b", "does not name the two texts"),
            ("ifeq (a,b)\nelse ifneq (a)\nendif", "else ifneq (a)", "does not name the two texts"),
            ("endif", "endif", NO_IF),
            ("else", "else", NO_IF),
            ("ifeq (a,a)\nelse\nelse\nendif", "else", NO_IF),
            ("ifeq (a,a)\nelse\nelse ifeq (a,b)\nendif", "else ifeq (a,b)", NO_IF),
            ("x:\n\techo 1\nifeq (a,a)\n\techo 2", "endif", "that no `endif` closes"),
        ] {
            let mut m = MakeModel::default();
            m.ingest(&format!("{text}\n")).unwrap();
            let refused = m.uncarried_reads();
            let named = format!("`{line}`");
            assert!(refused.iter().any(|said| said.contains(why) && said.contains(&named)), "{text}: {refused:?}");
        }
    }

    /// The ODK template's release-asset chain is built entirely out of `$(sort)`.
    /// Without it every one of these expanded to the empty string, so UBERON's
    /// `all_main` and `all_subsets` had no prerequisites and its 92 `SUBSET_FILES`
    /// could not be named. `$(sort)` both orders AND de-duplicates.
    #[test]
    fn sort_orders_and_deduplicates() {
        let m = MakeModel::default();
        assert_eq!(m.expand("$(sort c a b a)"), "a b c");
        assert_eq!(m.expand("$(sort b a)"), "a b");
    }

    /// `$(eval …)` expands to the empty string — that IS GNU make's semantics, not
    /// a missing implementation, so it must not be reported as an unimplemented
    /// function. ODK writes `$(eval VAR := …)` as a recipe line, which ingest
    /// resolves separately; reporting it here refused every UBERON plan outright.
    #[test]
    fn eval_expands_empty_and_is_not_an_unknown_function() {
        let mut m = MakeModel::default();
        assert_eq!(m.expand("$(eval X := 1)"), "");
        assert!(
            m.unknown_functions.borrow().is_empty(),
            "`eval` was reported unimplemented: {:?}",
            m.unknown_functions.borrow()
        );
        // A genuinely unknown function still is.
        assert_eq!(m.expand("$(notafunction a b)"), "");
        assert!(m.unknown_functions.borrow().contains("notafunction"));
    }

    #[test]
    fn sort_orders_and_dedups() {
        let mut m = MakeModel::default();
        assert_eq!(m.expand("$(sort  owl obo json owl)"), "json obo owl");
        assert_eq!(m.expand("$(sort b a c a)"), "a b c");
        assert_eq!(m.expand("$(sort)"), "");

        // The ODK chain itself: FORMATS → FORMATS_INCL_TSV → SUBSET_FILES.
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "SUBSETDIR = subsets\n",
            "FORMATS = $(sort  owl obo json owl)\n",
            "FORMATS_INCL_TSV = $(sort $(FORMATS) tsv)\n",
            "SUBSETS = human-view amniote-view\n",
            "SUBSET_ROOTS = $(patsubst %, $(SUBSETDIR)/%, $(SUBSETS))\n",
            "SUBSET_FILES = $(foreach n,$(SUBSET_ROOTS), $(foreach f,$(FORMATS_INCL_TSV), $(n).$(f)))\n",
        ))
        .unwrap();
        assert_eq!(m.expand("$(FORMATS_INCL_TSV)"), "json obo owl tsv");
        assert_eq!(
            m.expand("$(SUBSET_FILES)").split_whitespace().collect::<Vec<_>>(),
            vec![
                "subsets/human-view.json",
                "subsets/human-view.obo",
                "subsets/human-view.owl",
                "subsets/human-view.tsv",
                "subsets/amniote-view.json",
                "subsets/amniote-view.obo",
                "subsets/amniote-view.owl",
                "subsets/amniote-view.tsv",
            ]
        );
    }

    #[test]
    fn a_reference_is_told_from_a_longer_name() {
        assert!(refers_to("$(ONT).owl", "ONT"));
        assert!(refers_to("${ONT}-base.owl", "ONT"));
        assert!(refers_to("$(patsubst %,%.owl,$(ONT:x=y))", "ONT"));
        assert!(!refers_to("$(ONTBASE)/releases", "ONT"));
        assert!(!refers_to("ONT = slim", "ONT"));
        assert!(refers_to("$V.txt", "V") && !refers_to("$$V", "V") && refers_to("$$(V)", "V"));
        assert!(refers_to("$(call ONT,a)", "ONT") && !refers_to("$(subst ONT,a,b)", "ONT"));
        assert!(refers_to("$(foreach k,a b,$(k-of) $(ID_$(k)))", "k-of"));
        let switched = std::collections::HashSet::from(["ID_a".to_string()]);
        assert!(may_refer_to("$(ID_$(k))", &switched) && may_refer_to("$($(k)_a)", &switched));
        assert!(!may_refer_to("$(NAME_$(k)) $(ID_b)", &switched));
    }

    #[test]
    fn auto_vars_caret_and_first() {
        let mut autos = Autos::default();
        autos.set("@", "imports/mondo_terms.txt");
        autos.set("<", "iri_dependencies/mondo_terms.txt");
        autos.set("^", "iri_dependencies/mondo_terms.txt iri_dependencies/efo-relations.txt");
        let m = MakeModel::default();
        assert_eq!(
            m.expand_with("cat $^ > $@", &autos),
            "cat iri_dependencies/mondo_terms.txt iri_dependencies/efo-relations.txt > imports/mondo_terms.txt"
        );
    }

    /// A listing answered while the configuration is read is answered with
    /// its patterns, one stand-in for the names of each, and no reading of any
    /// directory: the names are the files there are when the plan is resolved.
    /// And backticks outside a recipe line are text, since no shell reads them.
    #[test]
    fn a_listing_is_answered_with_its_patterns() {
        let m = MakeModel::default();
        let patterns = |text: &str| -> Vec<String> {
            crate::plan::listing::marks(&m.expand(text)).into_iter().map(|mark| mark.each.pattern).collect()
        };
        assert_eq!(patterns("$(shell ls *.txt)"), ["*.txt"]);
        assert_eq!(patterns("$(wildcard ../patterns/data/default/*.tsv)"), ["../patterns/data/default/*.tsv"]);
        // A stand-in is a name of the pattern's own shape, so that a rule's
        // pattern and a function over names read it as they read a name.
        let name = m.expand("$(wildcard ../patterns/data/default/*.tsv)");
        assert!(name.starts_with("../patterns/data/default/") && name.ends_with(".tsv"), "{name}");
        assert!(!name.contains(char::is_whitespace), "{name}");
        // Each reading of a pattern is its own.
        assert_ne!(m.expand("$(wildcard a/*.txt)"), m.expand("$(wildcard a/*.txt)"));
        assert_eq!(m.expand("v`cat version.txt suffix.txt`"), "v`cat version.txt suffix.txt`");
    }

    /// What a file the repository holds is stated as a reference to that file where
    /// a step takes it as one word, never as what it holds at plan time, and each
    /// file is its own reference. EFO reads two: `` v`cat version.txt` `` in six
    /// release strings, and the address of the MONDO release its import is cut
    /// from, `` curl -sfL `cat $<` `` over `mondo_mirror_version.txt`. A curator
    /// edits either and the next build stamps the new version, or fetches the new
    /// release; and the address is not the version.
    ///
    /// Anywhere else the command is the line's shell's to run, and so it is where a
    /// step before it may write the file, which holds something else by then.
    #[test]
    fn a_file_read_is_a_reference_to_that_file_not_a_value() {
        let dir = crate::scratch::dir().join("vf");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("version.txt"), "3.92.0\n").unwrap();
        std::fs::write(dir.join("mondo_mirror_version.txt"), "http://example.org/mondo-base.owl\n").unwrap();
        let main = dir.join("Makefile");
        std::fs::write(
            &main,
            "NOW := $(shell cat version.txt)\n\
             mirror/mondo.owl: mondo_mirror_version.txt\n\
             \tcurl -sfL `cat $<` -o $@\n\
             tmp/id.txt:\n\
             \techo 7 > $@\n",
        )
        .unwrap();

        let mut m = MakeModel::parse_file(&main).unwrap();
        m.base_dir = Some(dir.clone());
        let mut autos = Autos::default();
        autos.set("<", "mondo_mirror_version.txt");
        autos.set("@", "mirror/mondo.owl");
        // The steps of a line as a plan states them, or nothing where its shell runs it.
        let stated = |line: &str, earlier: &str| {
            let parse = |line: &str| super::super::robot::parse_recipe_line(line, "robot");
            let ontology = |line: &str| line.starts_with("robot");
            let (mut parked, read) = m.recipe_line(line, &autos, "mirror/mondo.owl", &parse, &ontology);
            m.name_the_files_read(&mut parked, &read, &parse(earlier), false);
            if parked.runs_backticks() || parked.needs_its_shell(&read, ontology(line)) {
                return String::new();
            }
            let steps = m.carry("mirror/mondo.owl", &read, &parked, &mut Captures::default()).unwrap();
            let steps: Vec<_> = steps.iter().map(crate::spec::StepSpec::from_step).collect();
            serde_json::to_string(&steps).unwrap()
        };
        let fetch = "curl -sfL `cat $<` -o $@";
        for (line, earlier, holds) in [
            (fetch, "", r#""url":"{file:mondo_mirror_version.txt}""#),
            (fetch, "mkdir -p mirror", r#""url":"{file:mondo_mirror_version.txt}""#),
            ("robot annotate -i a -O http://x.org/v`cat version.txt`/x", "", "http://x.org/v{file:version.txt}/x"),
            ("robot annotate -i a -V \"http://x.org/v`cat version.txt`/x\"", "", "http://x.org/v{file:version.txt}/x"),
            ("robot annotate -i a -V http://x.org/v$(NOW)/x", "", "http://x.org/v{file:version.txt}/x"),
            ("robot annotate -i a -V http://x.org/v$(shell cat 'version.txt')/x", "./tag.sh", "http://x.org/v{file:version.txt}/x"),
            // One any other command of the configuration is written as.
            ("robot annotate -i a -O http://x.org/v$(shell cat version.txt)/x", "", "http://x.org/v{capture:1}/x"),
            ("robot annotate -i a -O http://x.org/v$(NOW)/x", "", "http://x.org/v{capture:NOW}/x"),
        ] {
            assert!(stated(line, earlier).contains(holds), "`{line}`: {}", stated(line, earlier));
        }
        for (line, earlier) in [
            (fetch, "echo http://x.org/y > mondo_mirror_version.txt"),
            (fetch, "./tag.sh"),
            ("echo a > version.txt && curl -sfL `cat version.txt` -o $@", ""),
            ("echo `cat version.txt` > $@", ""),
            ("cp `cat version.txt` $@", ""),
            ("robot annotate -i a -a rdfs:comment \"`cat version.txt`\"", ""),
            ("robot merge -i `cat version.txt` -o $@", ""),
            ("robot merge -i $(shell cat version.txt) -o $@", ""),
            (fetch.replace("$<", "tmp/id.txt").as_str(), ""),
        ] {
            assert_eq!(stated(line, earlier), "", "`{line}` after `{earlier}`");
        }
        // A file a rule makes holds nothing until the build has made it: the
        // build runs the command, as any other.
        assert_eq!(
            written(&m, "echo releases/$(shell cat tmp/id.txt)/assets"),
            ("echo releases/{capture:1}/assets".to_string(), vec!["cat tmp/id.txt".to_string()])
        );
        assert_eq!(
            written(&m, "echo releases/`cat tmp/id.txt`/assets"),
            ("echo releases/`cat tmp/id.txt`/assets".to_string(), Vec::new())
        );
        // Neither read says which file holds the release version.
        assert_eq!(m.version_file, None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A configuration whose `VERSION` is what one file holds names that file
    /// as the one the release version is read from, and `$(VERSION)` is a
    /// reference to the version as it is for any configuration.
    #[test]
    fn a_version_variable_read_from_a_file_names_the_version_file() {
        let dir = crate::scratch::dir().join("vv");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("version.txt"), "3.92.0\n").unwrap();
        let main = dir.join("Makefile");
        std::fs::write(&main, "VERSION = $(shell cat version.txt)\nNOTES = notes-$(VERSION).txt\n").unwrap();

        let mut m = MakeModel::parse_file(&main).unwrap();
        m.base_dir = Some(dir.clone());
        m.bind_release_version();
        assert_eq!(m.version_file.as_deref(), Some("version.txt"));
        assert_eq!(m.expand("$(NOTES)"), format!("notes-{}.txt", crate::plan::VERSION_REF));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A robot line that opens over `--input-iri` names a remote input, and the
    /// plan carries it: the local `--input` scan skips anything beginning `http`,
    /// so an IRI is the separate answer. A rule with no prerequisites has no
    /// other input, and a query over the previous release is exactly that shape.
    #[test]
    fn a_remote_input_is_an_input() {
        let iri = "https://github.com/EBISPOT/efo/releases/download/current/efo.owl";
        let line = format!("robot query --input-iri {iri} --select q.sparql out.tmp");
        assert_eq!(super::super::planner::first_robot_iri_input(&line, "robot"), Some(iri.into()));
        assert_eq!(
            super::super::planner::first_robot_iri_input(
                &format!("robot query --input-iri={iri} --select q.sparql out.tmp"),
                "robot"
            ),
            Some(iri.into())
        );
        // A local input is not an IRI input, and vice versa: the two answers are
        // used differently, one as `$<` and one as a pipeline boundary.
        assert_eq!(
            super::super::planner::first_robot_iri_input("robot query -i build/efo.owl", "robot"),
            None
        );
        assert_eq!(super::super::planner::first_robot_input(&line, "robot"), None);
        // A command reads its files before its IRIs, and the chain opens over
        // what its first command to name an input reads.
        for (line, opens_with) in [
            (format!("robot merge -I {iri} -i a.owl -o out.owl"), "a.owl"),
            (format!("robot unmerge --input-iri={iri} --input=a.owl -o out.owl"), "a.owl"),
            (format!("robot merge -i a.owl -I {iri} -o out.owl"), "a.owl"),
            (format!("robot merge -I {iri} -I http://x.org/b.owl -o out.owl"), iri),
            (format!("robot merge -I {iri} merge -i a.owl -o out.owl"), iri),
        ] {
            assert_eq!(super::super::planner::opening_robot_input(&line, "robot").as_deref(), Some(opens_with), "{line}");
        }
    }

    /// A command that prints the time is a reference to the clock, in the format
    /// it prints: the day as `{clock}`, any other format as `{clock:FORMAT}`,
    /// however the format is quoted. A command that does anything more is not.
    #[test]
    fn a_date_command_refers_to_the_clock() {
        let mut m = MakeModel::default();
        m.ingest(concat!(
            "TODAY ?= $(shell date +%Y-%m-%d)\n",
            "OBODATE ?= $(shell date +'%d:%m:%Y %H:%M')\n",
        ))
        .unwrap();
        assert_eq!(m.expand("releases/$(TODAY)/x.owl"), "releases/{today}/x.owl");
        assert_eq!(m.expand("\"$(OBODATE)\""), "\"{clock:%d:%m:%Y %H:%M}\"");

        assert_eq!(date_format("date '+%d:%m:%Y %H:%M'").as_deref(), Some("%d:%m:%Y %H:%M"));
        assert_eq!(date_format("date \"+%H\"%M").as_deref(), Some("%H%M"));
        assert_eq!(date_format("date -u +%Y"), None);
        assert_eq!(date_format("date +%Y | tr -d 0"), None);
        assert_eq!(date_format("date \"+%Y $X\""), None);
        assert_eq!(date_format("dates +%Y"), None);
        assert_eq!(date_format("date"), None);
        assert_eq!(date_format("date +{%Y}"), None);
    }

    /// A recipe line as a plan writes it when a shell runs the whole of it,
    /// and the commands the target captures for it.
    fn written(m: &MakeModel, text: &str) -> (String, Vec<String>) {
        let parked = park(&m.expand_with(text, &Autos::default()), "t", Listed::Words);
        let mut captures = Captures::default();
        let line = Step::Shell { command: parked.line.clone(), requires: Vec::new(), not_started_in_dry_run: false };
        let steps = m.carry("t", &[line], &parked, &mut captures).unwrap();
        let [Step::Shell { command, .. }] = steps.as_slice() else { panic!("{steps:?}") };
        (command.clone(), captures.commands.iter().map(|c| c.command.clone()).collect())
    }

    /// No command a recipe line names runs while the configuration is read,
    /// whatever it reads: a file a rule makes, a file the repository holds, or
    /// nothing at all. Each `$(shell …)` becomes a capture of the target, run
    /// before the recipe's first step, and the line refers to what it prints;
    /// backticks stay in the line, for the shell that runs it. A command is
    /// answered while the configuration is read only where the plan's shape
    /// depends on the answer, and one that reads a file the build makes has no
    /// answer then: it is refused by name.
    #[test]
    fn a_command_of_a_recipe_line_is_carried_and_one_the_plan_depends_on_is_answered() {
        let dir = crate::scratch::dir().join("made");
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join("version.txt"), "3.92.0\nrc1\n").unwrap();
        std::fs::write(dir.join("in/a.src"), "a\n").unwrap();
        let main = dir.join("Makefile");
        std::fs::write(
            &main,
            "V := $(shell touch ran-assignment; echo v)\n\
             W := <$(V)>\n\
             tmp/id.txt:\n\techo 7 > $@\n\
             out/%.txt: in/%.src\n\tcp $< $@\n\
             .PHONY: test\n\
             test:\n\techo checked\n\
             all: tmp/id.txt\n",
        )
        .unwrap();
        let mut m = MakeModel::parse_file(&main).unwrap();
        m.base_dir = Some(dir.clone());

        let none: Vec<String> = Vec::new();
        for (line, run, captured) in [
            // Over a file a rule makes, a file the repository holds, and no file.
            ("echo $(shell head -1 tmp/id.txt) > x", "echo {capture:1} > x", vec!["head -1 tmp/id.txt"]),
            ("echo $(shell head -1 version.txt)", "echo {capture:1}", vec!["head -1 version.txt"]),
            ("echo $(shell touch ran-recipe; echo hi)", "echo {capture:1}", vec!["touch ran-recipe; echo hi"]),
            ("echo \"id $(shell wc -l < ./tmp/id.txt)\"", "echo \"id {capture:1}\"", vec!["wc -l < ./tmp/id.txt"]),
            // Each `$(shell …)` is its own command, run in the order written.
            ("echo $(shell echo a) $(shell echo a)", "echo {capture:1} {capture:2}", vec!["echo a", "echo a"]),
            // A command inside a command is run first, and its output is part
            // of the command that holds it.
            (
                "echo $(shell echo $(shell cat tmp/id.txt))",
                "echo {capture:2}",
                vec!["cat tmp/id.txt", "echo {capture:1}"],
            ),
            // An immediate assignment's command runs once for the build, and
            // is referred to by the variable's name wherever its value went.
            ("echo $(V) $(W)", "echo {capture:V} <{capture:V}>", vec![]),
            // Backticks are the shell's, and stay in its line.
            ("echo `touch ran-backticks; head -1 tmp/id.txt`", "echo `touch ran-backticks; head -1 tmp/id.txt`", vec![]),
            ("echo `echo $(shell echo a)`", "echo `echo {capture:1}`", vec!["echo a"]),
            // A backtick after a backslash, or inside single quotes, opens nothing.
            (r#"echo "\`\`\`" >> f; cat version.txt >> f; echo "\`\`\`" >> f"#, r#"echo "\`\`\`" >> f; cat version.txt >> f; echo "\`\`\`" >> f"#, vec![]),
            ("sed 's/a`touch ran-quoted`b/c/' f", "sed 's/a`touch ran-quoted`b/c/' f", vec![]),
            ("echo `unclosed", "echo `unclosed", vec![]),
        ] {
            assert_eq!(written(&m, line), (run.to_string(), captured.iter().map(|c| c.to_string()).collect()), "{line}");
        }
        let plan_captures: Vec<(String, String)> =
            m.plan_captures().into_iter().map(|(name, c)| (name, c.command)).collect();
        assert_eq!(plan_captures, [("V".to_string(), "touch ran-assignment; echo v".to_string())]);
        // Nothing above ran anything.
        for marker in ["ran-assignment", "ran-recipe", "ran-backticks", "ran-quoted"] {
            assert!(!dir.join(marker).exists(), "{marker} was written while the configuration was read");
        }

        // What a capture's command needs is told with the capture.
        let mut captures = Captures::default();
        let parked = park(
            &m.expand_with("echo \"$(shell git log -1 --format=%h tmp/id.txt)\" > b", &Autos::default()),
            "t",
            Listed::Words,
        );
        m.carry("t", &[Step::Shell { command: parked.line.clone(), requires: none.clone(), not_started_in_dry_run: false }], &parked, &mut captures)
            .unwrap();
        assert_eq!(captures.commands[0].requires, ["git"]);

        // Where the plan states the value, a listing is answered with its
        // patterns, in the order their names sort in, and with what it
        // leaves names out by; nothing is read.
        let patterns = |text: &str| -> Vec<(String, Vec<String>)> {
            crate::plan::listing::marks(&m.expand(text))
                .into_iter()
                .map(|mark| (mark.each.pattern, mark.each.excluding))
                .collect()
        };
        let texts = |t: &[&str]| t.iter().map(|t| t.to_string()).collect::<Vec<String>>();
        assert_eq!(
            patterns("$(shell ls version.txt in/*.src | grep -v 'vers.on')"),
            [("in/*.src".to_string(), texts(&["vers.on"])), ("version.txt".to_string(), texts(&["vers.on"]))]
        );
        assert_eq!(patterns("$(shell ls nothing/*.src)"), [("nothing/*.src".to_string(), texts(&[]))]);
        // The other spelling of a pattern is the same pattern.
        assert_eq!(patterns("$(wildcard nothing/*.src)"), [("nothing/*.src".to_string(), texts(&[]))]);
        assert!(m.uncarried_reads().is_empty(), "{:?}", m.uncarried_reads());
        // Any other command there is refused by name, and still is not run.
        assert_eq!(m.expand("$(shell head -1 version.txt)"), "");
        assert_eq!(m.expand("$(V)"), "");
        let refused = m.uncarried_reads();
        assert!(refused.iter().any(|r| r.contains("`head -1 version.txt` is no listing")), "{refused:?}");
        assert!(refused.iter().any(|r| r.contains("`touch ran-assignment; echo v` is no listing")), "{refused:?}");
        assert!(!dir.join("ran-assignment").exists());

        // A function cannot compute on, nor a conditional test, what a file
        // the build has yet to make will hold: each is named.
        m.expand("$(word 1,$(shell cat tmp/id.txt))");
        m.eval_cond(&CondKind::Eq("$(shell head -1 tmp/id.txt)".into(), "7".into()));
        let refused = m.uncarried_reads();
        assert!(refused.iter().any(|r| r.contains("$(word 1,$(shell cat tmp/id.txt))")), "{refused:?}");
        assert!(refused.iter().any(|r| r.contains("conditional") && r.contains("head -1 tmp/id.txt")), "{refused:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Only a BARE read is a reference to a file. `cat a b` concatenates two
    /// files and `wc -l < f` computes from one; neither is "what this file
    /// holds", so each is a command the build runs.
    #[test]
    fn a_computed_substitution_is_still_a_value() {
        assert_eq!(read_file_command("cat version.txt"), Some("version.txt"));
        assert_eq!(read_file_command("cat 'version.txt'"), Some("version.txt"));
        assert_eq!(read_file_command("cat a.txt b.txt"), None);
        assert_eq!(read_file_command("wc -l < version.txt"), None);
        assert_eq!(read_file_command("date +%Y-%m-%d"), None);
        assert_eq!(read_file_command("cat ${F}"), None);
    }


    /// The variables a command line may give another value without changing
    /// the plan's shape are the ones it could replace and nothing has read:
    /// not one marked `override`, one left to the run, one made of something
    /// else or of what a command prints, one a conditional tests or one a
    /// rule is named by.
    #[test]
    fn a_recipe_only_candidate_is_plain_text_a_command_line_could_replace() {
        let mut m = MakeModel::default();
        m.ingest(
            "QUICK = false\n\
             override PINNED = false\n\
             export override BOTH = false\n\
             export SHOWN = false\n\
             LEFT ?= false\n\
             MADE = $(shell date)\n\
             MADE_ONCE := $(shell date)\n\
             OF_ANOTHER = $(QUICK)\n\
             NAMED = part\n\
             TESTED = yes\n\
             ROBOT = robot\n\
             ifeq ($(TESTED),yes)\n\
             endif\n\
             $(NAMED).txt:\n\
             \ttouch $@\n",
        )
        .unwrap();
        assert_eq!(m.recipe_only_candidates().into_keys().collect::<Vec<_>>(), ["QUICK", "SHOWN"]);
    }

    /// A simply expanded variable holding plain text is one of them, and the
    /// variable its assignment read is not. Its value as it stands names
    /// nothing, whatever it spells.
    #[test]
    fn a_simply_expanded_variable_is_a_recipe_only_candidate_and_names_nothing() {
        let read = |recipe: &str| -> Vec<String> {
            let mut m = MakeModel::default();
            m.ingest(&format!(
                "QUICK = false\n\
                 TAKEN = on\n\
                 ONCE := $(TAKEN)\n\
                 SPELLED := $$(QUICK)\n\
                 LATER = $(QUICK)\n\
                 out.txt:\n\
                 \t{recipe}\n"
            ))
            .unwrap();
            assert_eq!(m.recipe_only_candidates().into_iter().collect::<Vec<_>>(), [("ONCE", "on"), ("QUICK", "false")]);
            assert_eq!(m.vars["SPELLED"].value, "$(QUICK)");
            m.named_by_recipes_alone().into_keys().collect()
        };
        assert_eq!(read("echo $(ONCE) > $@"), ["ONCE"]);
        assert_eq!(read("echo $(LATER) > $@"), ["QUICK"]);
        assert_eq!(read("echo $(SPELLED) > $@"), Vec::<String>::new());
    }

    /// A recipe names a variable in the test of its `if`, as a word of a
    /// command, in text a step writes, under a function, itself or through
    /// another variable. One a rule's name or a prerequisite reads, one left
    /// to the run and one no recipe names is none that only recipes read.
    #[test]
    fn a_variable_only_recipes_name_is_told() {
        let told = |text: &str| -> Vec<String> {
            let mut m = MakeModel::default();
            m.ingest(text).unwrap();
            m.named_by_recipes_alone().into_keys().collect()
        };
        let none: Vec<String> = Vec::new();
        assert_eq!(told("QUICK = false\nout.txt:\n\tif [ $(QUICK) = false ]; then echo slow > $@; fi\n"), ["QUICK"]);
        assert_eq!(told("CLEANFILES = a.tmp\nclean:\n\trm -f $(CLEANFILES)\n"), ["CLEANFILES"]);
        assert_eq!(told("WHO = alice\nout.txt:\n\techo ${WHO} > $@\n"), ["WHO"]);
        assert_eq!(told("DIR = tmp\nout.txt:\n\tif [ -f $(DIR)/in.txt ]; then cp $(DIR)/in.txt $@; fi\n"), ["DIR"]);
        assert_eq!(told("N = a b\nout.txt:\n\techo $(words $(N)) > $@\n"), ["N"]);
        // A switch of every run and the ontology command are declared as what they are.
        assert_eq!(
            told("ALL = true\nROBOT = robot\nout.txt:\n\tif [ $(IMP) = true ] && [ $(ALL) = true ]; then $(ROBOT) merge -o $@; fi\n"),
            ["ALL"]
        );
        assert_eq!(
            told("QUICK = false\nUNLESS_QUICK = [ $(QUICK) = false ]\nout.txt:\n\tif $(UNLESS_QUICK); then touch $@; fi\n"),
            ["QUICK"]
        );
        assert_eq!(told("QUICK = false\nout.txt:\n\ttouch $@\n"), none);
        assert_eq!(told("SET = a\nout.txt: $(SET).txt\n\tcp $(SET).txt $@\n"), none);
        assert_eq!(told("QUICK ?= false\nout.txt:\n\tif [ $(QUICK) = false ]; then touch $@; fi\n"), none);
    }

    /// An assignment carrying `export`/`override` modifiers must still define the
    /// variable. The ODK exports its plugin directory this way
    /// (`export ROBOT_PLUGINS_DIRECTORY=$(TMPDIR)/plugins`); ignore the line and
    /// it stays empty, so `$(ROBOT_PLUGINS_DIRECTORY)/flybase.jar` resolves to
    /// `/flybase.jar` at the filesystem root and the plugin install has nowhere
    /// writable to go. A bare `export FOO` defines nothing, and a variable whose
    /// own name merely starts with `export`/`override` is untouched.
    #[test]
    fn export_and_override_modifiers_still_assign() {
        let mut m = MakeModel::default();
        m.ingest(
            "TMPDIR = tmp\n\
             export ROBOT_PLUGINS_DIRECTORY=$(TMPDIR)/plugins\n\
             override FOO := bar\n\
             export override BAZ := qux\n\
             exported = kept\n\
             overridden = kept-too\n\
             export ALREADY\n",
        )
        .unwrap();
        assert_eq!(m.expand("$(ROBOT_PLUGINS_DIRECTORY)/flybase.jar"), "tmp/plugins/flybase.jar");
        assert_eq!(m.expand("$(FOO)"), "bar");
        assert_eq!(m.expand("$(BAZ)"), "qux");
        assert_eq!(m.expand("$(exported)"), "kept");
        assert_eq!(m.expand("$(overridden)"), "kept-too");
        assert_eq!(m.expand("$(ALREADY)"), "");
    }

    /// `target: normal… | order-only…` — the `|` is a separator, never a file.
    /// Left in `prereqs` it would be the rule's first prerequisite, so `$<` (the
    /// pipeline input) would be the literal string `|` — CL's
    /// `component-download-%.owl: | $(TMPDIR)` offers nothing else there, and the
    /// step has no resolvable input. Order-only prerequisites are still
    /// dependencies, so they are kept — just separately.
    #[test]
    fn order_only_prereqs_are_split_out() {
        let mut m = MakeModel::default();
        m.ingest("out.owl: in.owl extra.owl | tmp plugins\n\techo hi\n").unwrap();
        let (rule, _) = m.rule_for("out.owl").unwrap();
        assert_eq!(rule.prereqs, vec!["in.owl", "extra.owl"]);
        assert_eq!(rule.order_only, vec!["tmp", "plugins"]);
    }

    /// The names `mirror-<id>` rules need are read from the prerequisites as they are
    /// held. What a second expansion gives a pattern rule depends on the target, and
    /// asking for the names reads no variable for it.
    #[test]
    fn asking_which_mirror_names_are_needed_reads_no_variable_of_a_pattern_rule() {
        let dir = crate::scratch::dir().join("mirror_names");
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("Makefile");
        std::fs::write(
            &main,
            ".SECONDEXPANSION:\nNAMES = mirror-ro\nPARTS_a_ALL = one two\nall: $$(NAMES)\nmirrors: mirror-go\n\
             get-x.%: mirror-x.%\n%.out: $$(PARTS_$$*_ALL)\n\tcat $^ > $@\n\
             mirror/%.owl: mirror-%\n\tcp tmp/$<.owl $@\nmirror-ro mirror-go mirror-cl mirror-x.y: src\n\tcp $< tmp/$@.owl\n\
             mirror/cl.owl: mirror-cl\n.PHONY: mirror-ro mirror-go mirror-cl\n",
        )
        .unwrap();
        let m = MakeModel::parse_file(&main).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let mut names: Vec<&String> = m.mirrors_others_need().iter().collect();
        names.sort();
        assert_eq!(names, ["mirror-go", "mirror-ro", "mirror-x.y"]);
        assert_eq!(m.parameters().keys().collect::<Vec<_>>(), Vec::<&String>::new());
    }
}

#[cfg(test)]
mod oba_shape_tests {
    use super::*;

    /// Prerequisites ACCUMULATE across every explicit rule for a target. Every
    /// ODK Makefile ends with `include <ont>.Makefile`, and those override files
    /// extend `test:` — OBA's adds `check_children_oba`. Replacing instead of
    /// merging would delete the ODK QC pipeline from the plan.
    #[test]
    fn an_included_rule_extends_rather_than_replaces() {
        let dir = crate::scratch::dir().join("mk");
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("Makefile");
        std::fs::write(
            &main,
            "test: odkversion reason_test sparql_test\n\techo done\n\n.PHONY: test\n",
        )
        .unwrap();
        let ovr = dir.join("ont.Makefile");
        std::fs::write(&ovr, "test: check_children\n").unwrap();

        let mut m = MakeModel::parse_file(&main).unwrap();
        m.overlay_file(&ovr).unwrap();
        let r = m.rules.get("test").expect("test rule");
        for want in ["odkversion", "reason_test", "sparql_test", "check_children"] {
            assert!(r.prereqs.iter().any(|p| p == want), "lost `{want}`: {:?}", r.prereqs);
        }
        assert_eq!(r.recipe, vec!["echo done".to_string()], "the base recipe must survive");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ODK puts the body of `sparql_test` and `custom_reports` inside an
    /// `ifneq (…)` that opens on the line directly beneath the target. A recipe
    /// collector that stops at the first non-tab line records `steps: []` and the
    /// recipe's only command line is silently dropped.
    #[test]
    fn a_recipe_guarded_by_a_conditional_is_collected() {
        let dir = crate::scratch::dir().join("mk2");
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("Makefile");
        std::fs::write(
            &main,
            "QUERIES = a.sparql b.sparql\n\
             sparql_test: src.owl\n\
             ifneq ($(QUERIES),)\n  \n\trobot verify -i src.owl --queries $(QUERIES)\n\
             endif\n",
        )
        .unwrap();
        let m = MakeModel::parse_file(&main).unwrap();
        let r = m.rules.get("sparql_test").expect("sparql_test rule");
        assert_eq!(
            r.recipe,
            vec!["robot verify -i src.owl --queries $(QUERIES)".to_string()],
            "the guarded recipe line was dropped"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `sort` orders AND de-duplicates, and a format list depends on both:
    /// `$(sort owl obo json owl)` names `owl` twice and must yield three formats.
    /// A nested `foreach` over that list is how a release artefact set is built,
    /// so an empty result there names no artefact at all.
    #[test]
    fn sort_orders_and_deduplicates_so_the_release_products_expand() {
        let dir = crate::scratch::dir().join("mk3");
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("Makefile");
        std::fs::write(
            &main,
            "FORMATS = $(sort  owl obo json owl)\n\
             PRODUCTS = $(sort b a)\n\
             MAIN_FILES = $(foreach n,$(PRODUCTS), $(foreach f,$(FORMATS), $(n).$(f)))\n",
        )
        .unwrap();
        let m = MakeModel::parse_file(&main).unwrap();
        assert_eq!(m.expand("$(FORMATS)"), "json obo owl");
        assert_eq!(
            m.expand("$(MAIN_FILES)").split_whitespace().collect::<Vec<_>>(),
            vec!["a.json", "a.obo", "a.owl", "b.json", "b.obo", "b.owl"],
        );
        assert!(m.unknown_functions.borrow().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `$(call NAME,…)` is NAME's value with `$(1)`, `$(2)`, … bound to the
    /// arguments. EFO's release is written this way: one `define` for the
    /// reasoning command line, called for the ELK and for the HermiT build.
    #[test]
    fn call_expands_a_define_with_its_arguments() {
        let dir = crate::scratch::dir().join("mk_call");
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("Makefile");
        std::fs::write(
            &main,
            "SRC = efo-edit.owl\n\
             define reason_release\n\
             robot merge -i $(SRC) \\\n\
             \treason -r $(1) \\\n\
             \t$(3) \\\n\
             \tannotate -o $(2)\n\
             endef\n\
             pair = $(1)-$(2)\n\
             nested = $(call pair,$(1),x)[$(2)]\n\
             define two_lines\n\
             echo $(1)\n\
             echo again\n\
             endef\n"
        )
        .unwrap();
        let m = MakeModel::parse_file(&main).unwrap();
        let mut autos = Autos::default();
        autos.set("@", "build/efo.owl");
        // the arguments are expanded where the call is written: `$@` is the target
        assert_eq!(
            m.expand_with("$(call reason_release,ELK,$@,unmerge -i pruned.owl)", &autos)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            "robot merge -i efo-edit.owl reason -r ELK unmerge -i pruned.owl annotate -o build/efo.owl",
        );
        // an argument that is not given is empty, and so is an empty one
        assert_eq!(
            m.expand_with("$(call reason_release,hermit,$@,)", &autos)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            "robot merge -i efo-edit.owl reason -r hermit annotate -o build/efo.owl",
        );
        // a call inside a call has its own parameters: the inner `$(2)` is `x`,
        // and the outer one is still `b` after it
        assert_eq!(m.expand("$(call nested,a,b)"), "a-x[b]");
        assert_eq!(m.expand("$(call pair,a)"), "a-");
        // a built-in function can be called by name
        assert_eq!(m.expand("$(call addprefix,p/,a b)"), "p/a p/b");
        assert!(m.unknown_functions.borrow().is_empty(), "{:?}", m.unknown_functions.borrow());
        // a value of several lines would be several commands: refused, not joined
        assert_eq!(m.expand("$(call two_lines,a)"), "");
        assert!(m.unknown_functions.borrow().iter().any(|f| f.contains("two_lines")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A `$(…)` holding a space is a function call; if the parser does not know
    /// the name it expands to nothing, which is indistinguishable from an unset
    /// variable. Record it so ingest can refuse rather than plan a build that
    /// quietly computes less.
    #[test]
    fn an_unimplemented_function_is_recorded_rather_than_silently_empty() {
        let dir = crate::scratch::dir().join("mk4");
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("Makefile");
        std::fs::write(&main, "X = $(guess a,b)\n").unwrap();
        let m = MakeModel::parse_file(&main).unwrap();
        assert_eq!(m.expand("$(X)"), "");
        assert!(m.unknown_functions.borrow().contains("guess"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Only the whitespace BEFORE a function's first argument is stripped, so an
    /// affix keeps its trailing space. `merge $(addprefix -i , $^)` depends on it:
    /// the prefix is `-i `, and the expansion is a list of flags and their values.
    /// Trimmed, it would read `-ia -ib`, which is not `-i <file>`.
    #[test]
    fn addprefix_keeps_the_trailing_space_that_separates_a_flag_from_its_value() {
        let dir = crate::scratch::dir().join("mk5");
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("Makefile");
        std::fs::write(&main, "SRCS = a.owl b.owl\nARGS = $(addprefix -i , $(SRCS))\nSUF = $(addsuffix .owl, a b)\n").unwrap();
        let m = MakeModel::parse_file(&main).unwrap();
        assert_eq!(m.expand("$(ARGS)"), "-i a.owl -i b.owl");
        assert_eq!(m.expand("$(SUF)"), "a.owl b.owl");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The variables make defines itself that a plan has no value for: what was
/// asked of this run of make, the files it read, the commands of its own
/// rules for compiling programs. One the configuration assigns is the
/// configuration's own variable; `MAKE` and `SHELL` are bound, and `CURDIR`
/// is the directory the build runs in. `MAKELEVEL` is a parameter.
const MAKES_OWN: [&str; 48] = [
    ".FEATURES", ".INCLUDE_DIRS", ".LIBPATTERNS", ".LOADED", ".SHELLSTATUS", ".VARIABLES",
    "MAKECMDGOALS", "MAKEFILE_LIST", "MAKEFLAGS", "MFLAGS", "GNUMAKEFLAGS", "MAKEOVERRIDES",
    "MAKEFILES", "MAKE_VERSION", "MAKE_HOST", "MAKE_COMMAND", "MAKE_RESTARTS", "MAKE_TERMOUT",
    "MAKE_TERMERR", "VPATH", "SUFFIXES", "OUTPUT_OPTION", "AR", "ARFLAGS", "AS", "CC", "CXX", "CPP", "FC",
    "F77", "PC", "CO", "GET", "LEX", "YACC", "LINT", "M2C", "MAKEINFO", "TEX", "TEXI2DVI", "WEAVE",
    "CWEAVE", "TANGLE", "CTANGLE", "RM", "LD", "OBJC", "COFLAGS",
];

/// What a plan refers to the release version and the day of a run by.
const REFERENCES_TO_THE_RELEASE: [(&str, &str); 2] =
    [("VERSION", crate::plan::VERSION_REF), ("TODAY", crate::plan::VERSION_TODAY)];

/// How a conditional whose operands hold the release version or the day is answered
/// ([`MakeModel::by_the_release`]).
enum ByTheRelease {
    /// So for every value of either.
    Always(bool),
    /// The operands are the same for one value of the input named, and for no other.
    OnlyFor(&'static str, String),
}

/// Each character of `text`, and the name of the input of a run that it refers to in the
/// place of each reference to the release version or the day.
fn parts_of_the_release(text: &str) -> Vec<Result<char, &'static str>> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        match REFERENCES_TO_THE_RELEASE.into_iter().find(|(_, reference)| rest.starts_with(reference)) {
            Some((name, reference)) => {
                parts.push(Err(name));
                rest = &rest[reference.len()..];
            }
            None => {
                parts.push(Ok(first));
                rest = &rest[first.len_utf8()..];
            }
        }
    }
    parts
}

/// Whether `text` is known to begin with `before` and end with `after`, or not to: the release
/// version or the day, which only a run knows, stands in neither part of it.
fn shows_beside(before: &str, text: &str, after: &str) -> bool {
    let parts = parts_of_the_release(text);
    let known = |beside: &mut dyn Iterator<Item = char>, parts: &mut dyn Iterator<Item = &Result<char, &'static str>>| {
        beside.zip(parts).find(|(c, part)| **part != Ok(*c)).is_none_or(|(_, part)| part.is_ok())
    };
    known(&mut before.chars(), &mut parts.iter()) && known(&mut after.chars().rev(), &mut parts.iter().rev())
}

/// Whether `text` refers to the release version or the day.
fn refers_to_the_release(text: &str) -> bool {
    REFERENCES_TO_THE_RELEASE.iter().any(|(_, reference)| text.contains(reference))
}

/// The variable `name`, the release version or the day, as a plan refers to it: the run's, and
/// after it the blank that `value`, what the configuration gives it, ends with
/// (`VERSION = 2026-01-01 # the release`).
fn the_runs(name: &str, value: &str) -> Variable {
    let refers = if name == "TODAY" { crate::plan::VERSION_TODAY } else { crate::plan::VERSION_REF };
    Variable::recursive(format!("{refers}{}", &value[value.trim_end_matches([' ', '\t']).len()..]))
}

/// What stands for the output of a command in a text that is read before the command runs
/// ([`MakeModel::run_options`]).
const HELD_WORD: char = '\u{fffc}';

/// Whether the recipe line `line` may start a make.
fn names_a_make(line: &str) -> bool {
    line.contains("MAKE") || line.contains("make")
}

/// The variable make sets to the directory it runs in.
const CURDIR: &str = "CURDIR";

/// The parameters of a build: the variables its configuration reads and
/// leaves to whoever runs it.
///
/// A variable no assignment of the configuration gives a value is one, and
/// so is one whose only assignment is a default (`NAME ?= VALUE`). Its value
/// belongs to each run, so a reading of the configuration holds a read of it
/// as it holds a command, and where the held read lands decides what the plan
/// says. In a command line a shell reads, and in text a step takes as it
/// stands, the step refers to the parameter and is given the run's value. In
/// anything the plan's shape is made of — a target's name, a prerequisite, a
/// conditional, a list a function walks, a path a step names — the plan is
/// written under the default and says so, and a run that gives another value
/// is refused.
impl MakeModel {
    /// Read `rest`, what a line has after the colon of `targets`, as a variable
    /// the line gives them, where it is one: `x: V = 1`. Whether it was.
    fn give_targets_a_variable(&mut self, targets: &str, rest: &str) -> bool {
        let Some((mut how, name, op, value)) = parse_target_variable(rest) else { return false };
        // The make of the other builds has no such word there: the line names what the target needs.
        if how.export == Some(false) && !self.keeps_what_is_said_of_exports() {
            return false;
        }
        let targets = self.expand_targets_for(targets);
        for of in targets.split_whitespace().map(name_written).collect::<Vec<_>>() {
            // What is read now is read with what the lines before gave this target
            // by name: those for a pattern, and one's own, are the recipe's.
            let so_far = match is_pattern(&of) {
                true => Default::default(),
                false => self.as_lines_give(self.target_variables.iter().filter(|line| line.of == of)),
            };
            // A name may be made of other variables, those the target has among them.
            let before = self.own.replace(so_far.clone());
            let name = self.expand_for(name, &|| super::gate::Structural::variable_of(&format!("{of}: {}", rest.trim())));
            *self.own.borrow_mut() = before;
            let name = name.as_str();
            if self.is_named_by_a_listing(name, &format!("{of}: {}", rest.trim())) {
                continue;
            }
            if name.is_empty() {
                self.refuse(format!("a variable of `{of}` whose name is empty (`{of}: {}`)", rest.trim()));
                continue;
            }
            let undefined = self.undefined.contains(name);
            how.yields &= !undefined;
            let says_how = op == "?=" && so_far.contains_key(name);
            // One a line above keeps from the targets has no value for the target's lines
            // below it, and a default among them gives it one, whatever the run does.
            let is_hidden = !is_pattern(&of) && self.has_a_value_for_all(name) && self.private.contains(name);
            how.yields &= !is_hidden;
            if op == "?=" && !says_how && !is_hidden {
                let has_a_value = self.has_a_value_for_all(name);
                self.note_a_targets_default(&of, name, how);
                if !is_pattern(&of) && has_a_value {
                    continue;
                }
            }
            // What is added to a variable the target was given expanded is
            // expanded when it is read too.
            let simple = so_far.get(name).and_then(|own| own.parts.last()).is_some_and(|part| part.simple);
            let before = self.own.replace(so_far);
            self.reads_for_a_target.set(!is_pattern(&of));
            let value = match op {
                "!=" => self.printed_variable(name, value),
                ":=" | "::=" => self.expanded_variable(name, value),
                "+=" if simple => self.expanded_variable(name, value),
                _ => Variable::recursive(value),
            };
            self.reads_for_a_target.set(false);
            *self.own.borrow_mut() = before;
            self.target_variables.push(TargetVariable { of, name: name.to_string(), adds: op == "+=", says_how, value, how });
        }
        true
    }

    /// The variables lines of the configuration give `target`, by name: those for
    /// a pattern its name fits, the longer pattern after the shorter, and then its
    /// own.
    pub fn own_variables(&self, target: &str) -> std::collections::BTreeMap<String, OwnVariable> {
        if self.target_variables.is_empty() {
            return Default::default();
        }
        let fits = |line: &&TargetVariable| match is_pattern(&line.of) {
            true => self.fits_a_variables_pattern(&line.of, target),
            false => line.of == target,
        };
        let mut lines: Vec<&TargetVariable> = self.target_variables.iter().filter(fits).collect();
        lines.sort_by_key(|line| if is_pattern(&line.of) { line.of.len() } else { usize::MAX });
        self.as_lines_give(lines.into_iter())
    }

    /// The variables `lines` give one target, by name, each line after those
    /// before it. A line marked `override` keeps its variable from those after it that
    /// are not, among the lines for patterns and among the target's own: the second give
    /// the target its variables whatever the first do.
    fn as_lines_give<'a>(
        &self,
        lines: impl Iterator<Item = &'a TargetVariable>,
    ) -> std::collections::BTreeMap<String, OwnVariable> {
        let mut out: std::collections::BTreeMap<String, OwnVariable> = Default::default();
        // Whether the line that keeps one gives it only where the run does not (`?=`).
        let mut kept: std::collections::BTreeMap<(&str, bool), bool> = Default::default();
        let keeps = self.keeps_what_is_said_of_exports();
        for line in lines {
            if self.command_line_vars.contains(&line.name) && !line.how.overriding && !Self::is_run_input(&line.name) {
                self.give_what_the_run_does(line, &mut out);
                continue;
            }
            // A default for the names of one pattern gives nothing where a line for another
            // has, but says whether the variable is exported and `private`. A target's own
            // lines give it its variables whatever those for patterns do.
            if let Some(own) = out.get_mut(&line.name).filter(|_| line.how.yields && is_pattern(&line.of)) {
                (own.how.private, own.how.export) = (line.how.private, line.how.export);
                continue;
            }
            // One for the names of a pattern gives nothing where the build has the variable.
            if line.how.yields && is_pattern(&line.of) && !line.adds && self.has_a_value_for_all(&line.name) {
                continue;
            }
            // What is said of the environment once this line is read, of a variable that had
            // `own` to it.
            let export = |own: Option<&OwnVariable>| {
                let of_the_target = own.filter(|own| !own.of_patterns && !is_pattern(&line.of) && keeps);
                line.how.export.or(of_the_target.and_then(|own| own.how.export))
            };
            if let Some(own) = out.get_mut(&line.name).filter(|_| line.says_how) {
                (own.how.private, own.how.export) = (line.how.private, export(Some(own)));
                continue;
            }
            let among = (line.name.as_str(), is_pattern(&line.of));
            if line.how.overriding {
                kept.insert(among, line.how.yields);
            } else if let (Some(by_default), Some(own)) = (kept.get(&among), out.get_mut(&line.name)) {
                if *by_default && !line.how.yields {
                    self.refuse(format!(
                        "the variable `{0}` of `{1}`, which a line assigns below `override {0} ?= …`: it counts only where \
                         the environment of a run gives `{0}` a value",
                        line.name, line.of
                    ));
                }
                // How the target has it is said by the last line, and every line says whether
                // it is in the place of the build's.
                (own.how.private, own.how.export) = (line.how.private, export(Some(own)));
                own.after_the_builds &= line.adds || line.how.yields;
                continue;
            }
            let (after_the_builds, how) = (line.adds, line.how);
            let before = out.get(&line.name);
            let otherwise = before.filter(|_| how.yields).cloned().map(Box::new);
            let export = export(before);
            let left_to_patterns = match before.filter(|_| !is_pattern(&line.of) && keeps) {
                Some(before) if before.of_patterns => before.how.export.filter(|_| !before.how.private),
                before => before.and_then(|before| before.left_to_patterns),
            };
            let (exported_by_patterns, exported_whole) = match before.filter(|_| !is_pattern(&line.of) && !keeps) {
                Some(before) if before.of_patterns && before.after_the_builds => (None, before.how.export == Some(true)),
                Some(before) if before.of_patterns => {
                    ((before.how.export == Some(true)).then(|| Box::new(before.clone())), false)
                }
                Some(before) => (before.exported_by_patterns.clone(), before.exported_whole),
                None => (None, false),
            };
            let new = OwnVariable {
                after_the_builds,
                parts: Vec::new(),
                added_by_a_pattern: false,
                of_patterns: false,
                plain: false,
                added_to_the_runs: false,
                otherwise,
                exported_by_patterns: None,
                exported_whole: false,
                left_to_patterns: None,
                how,
            };
            let own = match line.adds {
                true => out.entry(line.name.clone()).or_insert(new),
                false => {
                    out.insert(line.name.clone(), new);
                    out.get_mut(&line.name).expect("inserted above")
                }
            };
            // Among the lines for patterns, and among the target's own, the last says how the
            // target has it. What a line of the target's own adds to is had as before too.
            let of_the_same = own.parts.is_empty() || own.of_patterns == is_pattern(&line.of);
            own.how.private = line.how.private || (own.how.private && !of_the_same);
            own.how.export = export;
            (own.exported_by_patterns, own.exported_whole) = (exported_by_patterns, exported_whole);
            own.left_to_patterns = left_to_patterns;
            own.how.overriding |= line.how.overriding;
            own.of_patterns = is_pattern(&line.of);
            own.parts.push(line.value.clone());
            // A line of the target's own gives it what a command line gives, once.
            own.added_by_a_pattern = is_pattern(&line.of) && (own.added_by_a_pattern || line.adds);
            own.plain |= !line.how.overriding;
        }
        out
    }

    /// Take in `line`, one for the target `own` is of, where the command line gives its
    /// variable a value. That value is the target's own, in the place of the line's. So a
    /// line that hides the variable from every target (`x: private V ?= 1`) hides it from
    /// none that has one, and one that has it exported no more (`x: V ?= 1`) keeps it from
    /// the processes of none.
    fn give_what_the_run_does(&self, line: &TargetVariable, own: &mut std::collections::BTreeMap<String, OwnVariable>) {
        let adds = line.adds && is_pattern(&line.of);
        let Some(given) = self.vars.get(&line.name).filter(|_| !line.how.yields) else { return };
        let is_hidden = self.private.contains(&line.name);
        let is_in_no_process = self.own_defaults.given_alone.contains(&line.name);
        let of_the_target = |there: &&OwnVariable| !there.of_patterns && !is_pattern(&line.of);
        let said = own.get(&line.name).filter(of_the_target).and_then(|there| there.how.export);
        let export = line.how.export.or(said.filter(|_| self.keeps_what_is_said_of_exports()));
        let new = OwnVariable {
            after_the_builds: false,
            parts: vec![given.clone()],
            added_by_a_pattern: false,
            of_patterns: is_pattern(&line.of),
            plain: true,
            added_to_the_runs: adds && !is_hidden,
            otherwise: None,
            exported_by_patterns: None,
            exported_whole: false,
            left_to_patterns: None,
            how: Given { yields: false, overriding: false, export: export.or(is_in_no_process.then_some(true)), ..line.how },
        };
        match own.get_mut(&line.name) {
            // One marked `override` keeps the variable from the lines below it, among those
            // for patterns and among the target's own.
            Some(there) if there.how.overriding && there.of_patterns == new.of_patterns => {}
            Some(there) if adds => there.added_to_the_runs = true,
            // The target has it as every target does.
            None if !(adds || is_hidden || is_in_no_process || new.is_withheld()) => {}
            _ => {
                own.insert(line.name.clone(), new);
            }
        }
    }

    /// Whether the pattern of a line that gives a variable fits `target`. For a
    /// pattern target, named with [`crate::plan::stems::MARK`], it does where it
    /// fits every name of the target's shape; where it may fit some of them, the
    /// target is no one target for all ([`MakeModel::stem_uses`]).
    fn fits_a_variables_pattern(&self, pattern: &str, target: &str) -> bool {
        use crate::plan::stems::MARK;
        let (Some((before, after)), Some((opens, closes))) = (around_the_percent(pattern), target.split_once(MARK)) else {
            return match_pattern(pattern, target).is_some();
        };
        let fits = opens.starts_with(before) && closes.ends_with(after);
        let may = (opens.starts_with(before) || before.starts_with(opens))
            && (closes.ends_with(after) || after.ends_with(closes));
        if may && !fits {
            self.stem_use(format!("decides whether the variables given for `{pattern}` are its own"));
        }
        fits
    }

    /// Read for `target` until what this returns is dropped: a variable a line
    /// gives the target is read as that value, and which others are read is kept
    /// ([`MakeModel::read_for`]).
    pub fn reading_for(&self, target: &str) -> ReadingFor<'_> {
        let before = self.own.replace(self.own_variables(target));
        self.own_read.take();
        self.read.take();
        ReadingFor { make: self, target: target.to_string(), before }
    }

    /// The variables of the build that were read for `target`, where it was read
    /// for: those no line gives it a value of its own for.
    pub fn read_for(&self, target: &str) -> Option<std::collections::BTreeSet<String>> {
        self.read_by.borrow().get(target).cloned()
    }

    /// The variables of its own that have been read for the target last read for.
    pub fn read_of_its_own(&self) -> std::collections::BTreeSet<String> {
        self.own_read.borrow().clone()
    }

    /// The variables of its own that have been read for the target being read
    /// for, each with the value a command line may give it and change nothing.
    pub fn own_variables_read(&self) -> std::collections::BTreeMap<String, Option<String>> {
        let own = self.own.borrow().clone();
        self.read_of_its_own()
            .into_iter()
            .filter(|name| own.get(name).is_some_and(|own| (!own.how.overriding || own.plain) && !own.yields_alone()))
            .map(|name| {
                let value = self.stated_value(&self.read_bare(|| self.own_value(&name, &Autos::bound(), 0)).unwrap_or_default());
                (name, value)
            })
            .collect()
    }

    /// Whether `target` is given a value of the variable `name` that differs from
    /// the one every other target has.
    pub fn gives_another_value(&self, target: &str, name: &str) -> bool {
        // Asking reads neither for the build.
        let reads = self.reads.borrow().clone();
        let before = self.own.replace(self.own_variables(target));
        let autos = Autos::bound();
        let own = self.own_value(name, &autos, 0);
        let differs = own.is_some_and(|own| own.trim() != self.value_of_the_builds(name, &autos, 0).trim());
        *self.own.borrow_mut() = before;
        *self.reads.borrow_mut() = reads;
        differs
    }

    /// The targets a line gives a variable by name.
    pub fn given_variables(&self) -> impl Iterator<Item = &String> {
        self.target_variables.iter().map(|line| &line.of).filter(|of| !is_pattern(of)).chain(&self.own_defaults.named)
    }

    /// `value`, a variable's, where a command line can spell it: `None` for one
    /// made of what a command prints, of the files a pattern names, of the run's
    /// version or clock, of the target being built, or of several lines. The blank it ends
    /// with is no part of it but where it is nothing else, and it is read without those of
    /// the values it is made of ([`MakeModel::read_bare`]).
    fn stated_value(&self, value: &str) -> Option<String> {
        use crate::plan::{step::CAPTURE_REF_OPEN, BUILD_DIR_REF, PARAM_REF_OPEN, VERSION_CLOCK, VERSION_REF, VERSION_TODAY};
        let references = [VERSION_REF, VERSION_TODAY, VERSION_CLOCK, BUILD_DIR_REF, PARAM_REF_OPEN, CAPTURE_REF_OPEN];
        let spelled = !holds_command(value)
            && !value.trim().contains('\n')
            && !crate::plan::listing::holds_stand_in(value)
            && !value.contains(NO_TARGET)
            && !references.iter().any(|r| value.contains(r));
        let text = value.trim();
        spelled.then(|| build_files::as_plain_names(if text.is_empty() { value } else { text }))
    }

    /// [`MakeModel::stated_value`], and after it the blank `value` ends with.
    fn stated_with_its_blank(&self, value: &str) -> Option<String> {
        let blank = &value[value.trim_end_matches([' ', '\t']).len()..];
        self.stated_value(value).map(|stated| if stated.trim().is_empty() { stated } else { stated + blank })
    }

    /// What `$(origin name)` gives: where the variable has the value it is read with. For one
    /// that a run may give a value, that is asked of the run
    /// ([`crate::plan::asked`]).
    fn origin(&self, name: &str, autos: &Autos) -> String {
        /// The variables make gives a value itself, as `file` for some of them.
        const OF_THE_FILE: [&str; 4] = ["CURDIR", "MAKEFLAGS", "MAKEFILE_LIST", crate::plan::DEFAULT_GOAL];
        const AUTOMATIC: [&str; 8] = ["@", "<", "^", "+", "?", "*", "%", "|"];
        let is_automatic = || {
            let of = name.strip_suffix(['D', 'F']).filter(|of| !of.is_empty()).unwrap_or(name);
            autos.is_a_recipes() && AUTOMATIC.contains(&of) || (name.bytes().all(|b| b.is_ascii_digit()) && autos.get(name).is_some())
        };
        if name.is_empty() || (!is_automatic() && name.contains(char::is_whitespace)) {
            return "undefined".to_string();
        }
        if is_automatic() {
            return "automatic".to_string();
        }
        if self.overriding.contains(name) || autos.overrides(name) {
            return "override".to_string();
        }
        if name == "MAKE" {
            return "default".to_string();
        }
        self.ask(name);
        let own = self.own.borrow().get(name).cloned();
        let by_a_line = autos.given(name).is_some() || own.as_ref().is_some_and(|own| !own.how.yields);
        // One only a default gives a value takes the one a run's environment has.
        let is_a_default = own.is_some() || (self.defaulted.contains(name)
                && !self.replaced_defaults.contains_key(name)
                && !self.stated_additions.contains_key(name));
        let (assigned, default) = match by_a_line {
            true => (true, "file"),
            false if name == "SHELL" && !self.assigns(name) => (false, "default"),
            false if is_a_default => (false, "file"),
            false if self.vars.contains_key(name) => (true, "file"),
            false if OF_THE_FILE.contains(&name) => return "file".to_string(),
            false if MAKES_OWN.contains(&name) && name.starts_with(['M', '.']) && name != crate::plan::asked::GOALS => {
                return "default".to_string()
            }
            false if name == crate::plan::MAKELEVEL => return "environment".to_string(),
            false if MAKES_OWN.contains(&name) && name != crate::plan::asked::GOALS => (false, "default"),
            false => (false, "undefined"),
        };
        self.read_parameter(&crate::plan::asked::origin(name, assigned), default.to_string(), None)
    }

    /// `text`, an operand of a conditional, with the text of each parameter in it that is asked of
    /// the run ([`MakeModel::text_asked`]), where it holds more than one of them alone.
    fn with_what_is_asked(&self, text: String) -> String {
        let all = pieces(&text);
        let is_asked = |piece: &Piece| matches!(piece, Piece::Held(held) if held.kind == HeldKind::Param && crate::plan::asked::is_asked(&held.key));
        let is_blank = |piece: &Piece| matches!(piece, Piece::Text(text) if text.trim().is_empty());
        if !all.iter().any(is_asked) || all.iter().filter(|piece| !is_blank(piece)).count() < 2 {
            return text;
        }
        let told = |piece: Piece| match piece {
            Piece::Held(held) if held.kind == HeldKind::Param => {
                let default = self.defaults.borrow().get(&held.key).cloned().unwrap_or_default();
                let told = self.text_asked(&held.key, &default);
                told.unwrap_or_else(|| hold(held.kind, &held.key, &held.command))
            }
            Piece::Held(held) => hold(held.kind, &held.key, &held.command),
            Piece::Text(text) => text.to_string(),
        };
        all.into_iter().map(told).collect()
    }

    /// The text that the parameter `name`, one that is asked of the run, is in the runs this
    /// resolution is of, where every text it may be is known: the configuration is then resolved
    /// for each of them. It is `default` in a run that says nothing of it.
    fn text_asked(&self, name: &str, default: &str) -> Option<String> {
        use crate::plan::Case;
        let texts = crate::plan::asked::texts(name, default)?;
        let mut tests = self.tests.borrow_mut();
        let compared = tests.entry(name.to_string()).or_default();
        texts.into_iter().for_each(|text| compared.add(text, false));
        self.taken_in_these_runs.borrow_mut().insert(name.to_string());
        Some(match self.assumed.get(name) {
            Some(Case::Is(text)) => text.clone(),
            _ => default.to_string(),
        })
    }

    /// What a reference to `name` expands to when no assignment of the
    /// configuration gives it a value.
    fn unassigned(&self, name: &str) -> String {
        if name == build_files::NAMED_BY {
            return self.build_files();
        }
        if name == crate::plan::asked::GOALS {
            return self.read_parameter(name, String::new(), None);
        }
        if MAKES_OWN.contains(&name) {
            self.uncarried.borrow_mut().insert(format!(
                "`$({name})`, a variable make sets itself and the configuration does not: a plan has no \
                 value for it"
            ));
            return String::new();
        }
        if let Some((named, given)) = &*self.named_after_a_text.borrow() {
            let texts = named.iter().filter_map(|named| crate::plan::stem_values::named_after(named, name));
            if let Some(longest) = texts.map(str::len).max() {
                return if longest == 0 { String::new() } else { given.clone() };
            }
        }
        // A name no command line can assign is no parameter, and the run's
        // own inputs are bound where the configuration is resolved.
        if !crate::plan::is_parameter_name(name) {
            return String::new();
        }
        self.read_unassigned.borrow_mut().insert(name.to_string());
        self.read_parameter(name, String::new(), None)
    }

    /// What the prerequisites `text` of a rule for `targets` expand to where
    /// they are one variable that the configuration assigns no text to, or does
    /// not assign (`validate-tsv: $(TSV)` under `TSV =`, or with no `TSV` at
    /// all), or gives the name of one file (`merge: $(TABLE)` under `TABLE = NOFILE`),
    /// and that a step can be given the names of
    /// ([`MakeModel::named_by_recipes_alone`]): a list left for a run to fill
    /// (`make TSV=my.tsv validate-tsv`). They are the names a run gives, which the
    /// plan states as a pattern whose names are the parameter's value
    /// ([`crate::plan::Each::of_parameter`]), without the ones a `filter-out` with texts of
    /// its own leaves out (`$(filter-out b.txt,$(TSV))`). `None` for any other list, which is
    /// read as every prerequisite is.
    ///
    /// One that gives the name of one file may stand among others, each a name in plain
    /// text (`merge: update.ru $(TABLE)`). A run then gives it one name as well
    /// ([`crate::plan::Parameter::one_file`]).
    ///
    /// Which of the lists of the kind this resolution takes for one is what it is made
    /// under ([`Lists`]).
    pub(super) fn list_left_to_a_run(&mut self, text: &str, targets: &[String]) -> Option<String> {
        let (list, order_only) = match text.split_once('|') {
            Some((list, order_only)) => (list.trim(), Some(order_only)),
            None => (text.trim(), None),
        };
        let of_a_filter = referred_to(list).and_then(|call| names_taken(call, &|words| self.expand(words)));
        let (left_out, matching, list) = of_a_filter.unwrap_or((Vec::new(), Vec::new(), list));
        let is_read = |word: &str| referred_to(word).filter(|name| crate::plan::is_parameter_name(name)).map(str::to_string);
        // One among others, each a name in plain text, is the one file it names.
        let words: Vec<&str> = list.split_whitespace().collect();
        let (beside, name) = match &words[..] {
            [word] => (false, is_read(word)?),
            _ => {
                let mut read = words.iter().filter_map(|word| is_read(word));
                let name = read.next().filter(|_| read.next().is_none())?;
                let others = words.iter().filter(|word| is_read(word).is_none());
                (others.into_iter().all(|word| is_a_name_and_no_more(word)).then_some(true)?, name)
            }
        };
        let name = &*name;
        let [target] = targets else { return None };
        let told = self.every_list
            || (self.recipe_only.contains(name)
                && self.lists_told.as_ref().is_none_or(|told| told.get(target).is_some_and(|list| list == name)));
        // A blank a value ends with is part of it, so a name with one is no name alone.
        let given = self.vars.get(name).map(|var| var.value.clone()).unwrap_or_default();
        if !told
            || !((given.trim().is_empty() && !beside) || is_a_name_and_no_more(&given))
            || is_pattern(target)
            || declares_about_targets(target)
            || matches!(name, crate::plan::LAUNCHER | "MAKE" | "SHELL")
            || MAKES_OWN.contains(&name)
            || Self::is_run_input(name)
            || self.defaulted.contains(name)
            || self.overriding.contains(name)
            || self.private.contains(name)
            || self.command_line_vars.contains(name)
        {
            return None;
        }
        self.lists_left.insert(target.clone(), name.to_string());
        if !self.vars.contains_key(name) {
            self.lists_unassigned.insert(name.to_string());
        }
        let given = given.trim();
        {
            let mut params = self.params.borrow_mut();
            let parameter = params.entry(name.to_string()).or_default();
            parameter.default = given.to_string();
            parameter.one_file |= beside;
        }
        self.lists_named.entry(name.to_string()).or_insert(given.to_string());
        let each = crate::plan::Each { except: left_out, matching, ..crate::plan::Each::of_parameter(name) };
        let names = each.stand_in(self.next_reading());
        let words: Vec<&str> = words.iter().map(|word| if is_read(word).is_some() { &names } else { *word }).collect();
        let mut needs = words.join(" ");
        if let Some(order_only) = order_only {
            let why = || super::gate::Structural::prerequisites(target);
            needs.push_str(&format!(" | {}", self.expand_needs_for(order_only, true, &why)));
        }
        Some(needs)
    }

    /// Whether the variable `name` is a list left for a run to fill
    /// ([`MakeModel::list_left_to_a_run`]) that the configuration gives the name of one file:
    /// a step names that file, or the one a run gives.
    pub(super) fn names_the_file_of_a_list(&self, name: &str) -> bool {
        self.lists_named.get(name).is_some_and(|named| !named.is_empty())
    }

    /// The lists this resolution leaves for a run to fill
    /// ([`MakeModel::list_left_to_a_run`]): the variable of each, by the target.
    pub(super) fn lists_left(&self) -> &std::collections::BTreeMap<String, String> {
        &self.lists_left
    }

    /// Give `name` the value `value` unless it has one, as `NAME ?= VALUE`
    /// does: a parameter of the build, with its default.
    pub(super) fn assign_default(&mut self, name: &str, value: &str) {
        self.in_conditionals.insert(name.to_string());
        self.apply_assignment(name, "?=", value);
    }

    /// What the parameter `name` is when a run names no value: what the readings of it
    /// gave, or the default the configuration gives one nothing has read, or nothing. One
    /// it assigns only after it was read (`PATH := tools:$(PATH)`) was unset where it
    /// was read.
    fn parameter_default(&self, name: &str, why: &dyn Fn() -> super::gate::Structural) -> String {
        let known = self.defaults.borrow().get(name).filter(|_| !self.bare.get()).cloned();
        if let Some(default) = known {
            let has_a_blank = |var: &Variable| var.value.contains('$') || var.bare.is_some();
            if [self.vars.get(name), self.replaced_defaults.get(name)].into_iter().flatten().any(has_a_blank)
                && self.read_bare(|| self.parameter_default(name, why)) != self.at_defaults(&default)
            {
                self.blanks_read.set(self.blanks_read.get() + 1);
            }
            return self.at_defaults(&default);
        }
        let default = self.vars.get(name).filter(|_| self.left_to_the_run(name) || self.run_switches.contains_key(name));
        match default.or_else(|| self.replaced_defaults.get(name)) {
            Some(var) if self.stops_by_default(name, var) => String::new(),
            Some(var) => {
                let value = self.value_anywhere(var);
                match holds_command(&value) {
                    true if self.recipe_only.contains(name) && made_of_parameters(&value) => self.at_defaults(&value),
                    true if self.computed(name) => String::new(),
                    _ => self.settle(&value, why),
                }
            }
            None => String::new(),
        }
    }

    /// The default of the parameter `name`, one only recipes read, where it is made of
    /// other parameters: with what stands for each of them in it.
    fn default_made_of_parameters(&self, name: &str) -> Option<String> {
        if !self.recipe_only.contains(name) {
            return None;
        }
        let known = self.defaults.borrow().get(name).cloned();
        let default = known.or_else(|| self.vars.get(name).map(|var| self.value_anywhere(var)))?;
        (holds_command(&default) && made_of_parameters(&default)).then_some(default)
    }

    /// The default of the parameter `name` as a plan states it, which refers to the
    /// parameters it is made of.
    fn stated_default(&self, name: &str) -> String {
        let why = || super::gate::Structural::plan_value(&format!("$({name})"));
        match self.default_made_of_parameters(name).filter(|_| !self.holds_to_its_default(name)) {
            Some(default) => pieces(&default)
                .into_iter()
                .map(|piece| match piece {
                    Piece::Text(text) => text.to_string(),
                    Piece::Held(held) => self.carried_parameter(&held.key, Quoting::Quoted),
                })
                .collect(),
            None => self.parameter_default(name, &why),
        }
    }

    /// The default of the parameter `name`, where the plan's shape depends
    /// on its value in the way `why` says: the plan is written under the
    /// default and records that it was.
    fn fixed_parameter(&self, name: &str, why: &super::gate::Structural) -> String {
        if name == CURDIR {
            self.uncarried.borrow_mut().insert(format!(
                "`$(CURDIR)` where {}: the directory a build runs in is known only to the run",
                why.decides()
            ));
            return String::new();
        }
        if crate::plan::asked::is_asked(name) {
            let default = self.defaults.borrow().get(name).cloned().unwrap_or_default();
            if let Some(text) = self.text_asked(name, &default) {
                return text;
            }
        }
        if crate::plan::asked::is_of_the_goals(name) {
            self.uncarried.borrow_mut().insert(format!(
                "the targets a run is asked for (`$({})`), where {}: that is known only to the run",
                crate::plan::asked::GOALS,
                why.decides()
            ));
            return String::new();
        }
        self.taken_in_these_runs.borrow_mut().insert(name.to_string());
        // A run that names no value has the default, and this resolution is of one.
        let is_named_in_needs = self.named_in_needs.borrow().contains(name) && !self.holds_to_its_default(name);
        if is_named_in_needs && self.only_looked_at.get() {
            return self.default_of(name);
        }
        if is_named_in_needs && !self.is_assumed_named(name) {
            return self.with_its_blanks(name, || self.default_of(name));
        }
        if let Some(default) = self.default_made_of_parameters(name) {
            self.settle_parameters(&default, &|| super::gate::Structural::plan_value(&format!("$({name})")));
        }
        let default = || self.parameter_default(name, &|| super::gate::Structural::plan_value(&format!("$({name})")));
        let value = self.with_its_blanks(name, default);
        if let Some(held) = &self.held_by_its_steps {
            held.borrow_mut().insert(name.to_string(), default());
            return value;
        }
        let default = default();
        let mut params = self.params.borrow_mut();
        let parameter = params.entry(name.to_string()).or_default();
        parameter.default = default;
        parameter.fixed = true;
        value
    }

    /// The reference a step writes for `h`, a parameter: to its value, to the words of it, or
    /// to it as it opens the name of a file.
    fn carried_as_read(&self, h: &Held, quoting: Quoting) -> String {
        let reference = self.carried_parameter(&h.key, quoting);
        match h.command.as_str() {
            WORDS => crate::plan::param_words_ref(&h.key),
            OPENS_A_PATH if h.key != CURDIR => crate::plan::param_path_ref(&h.key),
            _ => reference,
        }
    }

    /// The reference a step writes for the parameter `name`.
    fn carried_parameter(&self, name: &str, quoting: Quoting) -> String {
        if name == CURDIR {
            return crate::plan::BUILD_DIR_REF.to_string();
        }
        let default = self.stated_default(name);
        let mut params = self.params.borrow_mut();
        let parameter = params.entry(name.to_string()).or_default();
        parameter.default = default;
        parameter.word |= quoting == Quoting::Bare;
        crate::plan::param_ref(name)
    }

    /// The value `h`, a variable another recipe may have given one, has where none
    /// has, for a place of the plan's shape: the recipe being read holds it.
    fn as_none_has_given_it(&self, h: &Held) -> String {
        self.taking.borrow_mut().variables.holds.insert(h.key.trim_end().to_string());
        h.with_its_blank()
    }

    /// The reference a step of `target` writes for `h`, a variable another recipe may
    /// have given a value. One whose value is made of what a command prints or a
    /// folder holds, where none has, is held as that.
    fn carried_variable(&self, h: &Held, quoting: Quoting, captures: &mut Captures, target: &str) -> String {
        let name = h.key.trim_end();
        let states = |piece: &Piece| match piece {
            Piece::Text(text) => !names_a_listing_for(text, target),
            Piece::Held(held) => held.kind.is_the_runs(),
        };
        if !pieces(&h.command).iter().all(states) {
            return self.written(&self.as_none_has_given_it(h), captures, Some(target));
        }
        let default = self.written(&h.command, captures, Some(target));
        let one_value = {
            let mut taking = self.taking.borrow_mut();
            let taken = taking.variables.takes.entry(name.to_string()).or_insert_with(|| crate::plan::Taken { default: default.clone(), word: false });
            taken.word |= quoting == Quoting::Bare;
            taken.default == default
        };
        match one_value {
            true => crate::plan::given_ref(name, h.key != name),
            // The automatic variables of two lines give it two.
            false => self.written(&self.as_none_has_given_it(h), captures, Some(target)),
        }
    }

    /// `text` with each parameter it holds at its default, for the reason
    /// `why` gives; a command it holds stays held.
    fn settle_parameters(&self, text: &str, why: &dyn Fn() -> super::gate::Structural) -> String {
        if !holds_command(text) {
            return text.to_string();
        }
        pieces(text)
            .into_iter()
            .map(|p| match p {
                Piece::Text(t) => t.to_string(),
                Piece::Held(h) if h.kind == HeldKind::Param => h.as_read(self.fixed_parameter(&h.key, &why())),
                Piece::Held(h) if h.kind == HeldKind::Given => self.settle_parameters(&self.as_none_has_given_it(&h), why),
                Piece::Held(h) => hold(h.kind, &h.key, &h.command),
            })
            .collect()
    }

    /// `text` with each parameter it holds at its default and nothing said
    /// of it: for a reading that decides nothing a plan states.
    fn at_defaults(&self, text: &str) -> String {
        if !holds_command(text) {
            return text.to_string();
        }
        pieces(text)
            .into_iter()
            .map(|p| match p {
                Piece::Text(t) => t.to_string(),
                Piece::Held(h) if h.kind == HeldKind::Param => h.as_read(self.parameter_default(&h.key, &|| {
                    super::gate::Structural::plan_value(&format!("$({})", h.key))
                })),
                Piece::Held(h) if h.kind == HeldKind::Given => self.at_defaults(&h.with_its_blank()),
                Piece::Held(h) => hold(h.kind, &h.key, &h.command),
            })
            .collect()
    }

    /// Keep which parameters the rules of this resolution were read under
    /// ([`MakeModel::read_under`]), before they are shared with another.
    pub(super) fn note_what_it_was_read_under(&mut self) {
        let held = self.params.borrow().iter().filter(|(_, p)| p.fixed).map(|(n, p)| (n.clone(), p.default.clone())).collect();
        self.read_under = held;
    }

    /// The parameters that decided something of this resolution while its rules
    /// were read — a prerequisite, a target's name, which half of a conditional it
    /// takes — each with the default it had.
    pub(super) fn read_under(&self) -> &std::collections::BTreeMap<String, String> {
        &self.read_under
    }

    /// The parameters that decided something of a step of this resolution, one the
    /// configuration is read under the other value of a switch for: each with the
    /// default it had. They are held in the runs of that value alone.
    pub(super) fn held_by_its_steps(&self) -> std::collections::BTreeMap<String, String> {
        self.held_by_its_steps.as_ref().map(|held| held.borrow().clone()).unwrap_or_default()
    }

    /// Hold the parameters of `first`, another resolution of the same
    /// configuration, as this one's own: what either reads from here on is
    /// declared once, and a text a conditional of this one compares a
    /// parameter with joins those `first` has. With `read_so_far`, so does a
    /// parameter this one read while its rules were read — one a rule's name
    /// is made of.
    pub(super) fn share_parameters(&mut self, first: &MakeModel, read_so_far: bool) {
        self.held_by_its_steps = (!read_so_far).then(Default::default);
        if read_so_far {
            let mut params = first.params.borrow_mut();
            for (name, mine) in self.params.borrow().iter() {
                let parameter = params.entry(name.clone()).or_default();
                parameter.fixed |= mine.fixed;
                parameter.word |= mine.word;
                parameter.defined |= mine.defined;
                parameter.one_file |= mine.one_file;
                if parameter.default.is_empty() {
                    parameter.default = mine.default.clone();
                }
            }
        }
        // A conditional on a parameter is one wherever it was read. A variable
        // `first` assigns is a parameter only where this resolution leaves the
        // assignment out, and is held to its default there.
        {
            let mut tests = first.tests.borrow_mut();
            for (name, texts) in self.tests.borrow().iter() {
                match &self.held_by_its_steps {
                    Some(held) if first.assigns(name) => {
                        held.borrow_mut().insert(name.clone(), self.default_of(name));
                    }
                    _ => tests.entry(name.clone()).or_default().extend(texts),
                }
            }
        }
        self.params = first.params.share();
        self.tests = first.tests.share();
        let left_out = self.left_out.borrow().clone();
        first.left_out.borrow_mut().extend(left_out);
        self.left_out = first.left_out.share();
        first.inputs_held.borrow_mut().extend(self.inputs_held.borrow().iter().cloned());
        self.inputs_held = first.inputs_held.share();
        // A variable only this resolution read is read by the build.
        first.reads.borrow_mut().extend(self.reads.borrow().iter().cloned());
        self.reads = first.reads.share();
        for (name, values) in self.held.borrow().iter() {
            first.held.borrow_mut().entry(name.clone()).or_default().extend(values.iter().cloned());
        }
        self.held = first.held.share();
        if self.assumed == first.assumed {
            first.taken_in_these_runs.borrow_mut().extend(self.taken_in_these_runs.borrow().iter().cloned());
            self.taken_in_these_runs = first.taken_in_these_runs.share();
        }
        for (name, compared) in self.tested_with.borrow().iter() {
            first.tested_with.borrow_mut().entry(name.clone()).or_default().extend(compared);
        }
        self.tested_with = first.tested_with.share();
    }

    /// Have the cells that another resolution is given from its first line on
    /// ([`Under::first`]) hold what they did when `before`, a copy of this one, was made.
    pub(super) fn note_again_as(&self, before: &MakeModel) {
        self.ending_blanks.replace(before.ending_blanks.borrow().clone());
        self.defaults.replace(before.defaults.borrow().clone());
        self.computed.replace(before.computed.borrow().clone());
        self.untold.replace(before.untold.borrow().clone());
        self.holdings.replace(before.holdings.borrow().clone());
        self.replaced_by_command_line.replace(before.replaced_by_command_line.borrow().clone());
    }

    /// Hold what the recipes of `first`, another resolution of the same configuration,
    /// assign and read as this one's own, and read this one's under the variables that
    /// pass between recipes there: which recipe a run runs before another is for the
    /// run to say.
    pub(super) fn share_recipe_variables(&mut self, first: &MakeModel) {
        self.by_recipes = first.by_recipes.share();
        self.handed = first.handed.clone();
    }

    /// Whether the parameter `name` is the text `text`, as a conditional of
    /// the configuration asks it ([`MakeModel::compared`]).
    pub(super) fn parameter_is(&self, name: &str, text: &str) -> bool {
        self.compared(&Operand::from(format!("$({name})").as_str()), &Operand::from(text))
    }

    /// The texts the conditionals of the configuration, in every resolution
    /// of it made so far, compare each parameter with: for each parameter a
    /// conditional tests and nothing fixes, the cases its values fall in.
    pub fn tested_parameters(&self) -> std::collections::BTreeMap<String, Compared> {
        let params = self.params.borrow();
        self.tests
            .borrow()
            .iter()
            .filter(|(name, _)| !params.get(*name).is_some_and(|p| p.fixed))
            .map(|(name, texts)| (name.clone(), texts.clone()))
            .collect()
    }

    /// The default of each parameter a conditional tests, read with nothing
    /// said of it.
    pub fn default_of(&self, name: &str) -> String {
        self.parameter_default(name, &|| super::gate::Structural::plan_value(&format!("$({name})")))
    }

    /// Whether something of this resolution reads the variable `name`.
    pub(super) fn looks_up(&self, name: &str) -> bool {
        self.looked_up.borrow().contains(name)
    }

    /// How the conditionals tell the values of the variable `name` apart in the runs this
    /// resolution is for, where that is all it is read for: `None` where something takes its
    /// text, or a line adds to it.
    pub(super) fn told_by_conditionals_alone(&self, name: &str) -> Option<crate::plan::SwitchWords> {
        let is_taken = self.taken_in_these_runs.borrow().contains(name);
        let mut compared = self.compared_with.get(name).cloned().unwrap_or_default();
        [&self.tests, &self.tested_with].into_iter().filter_map(|by| by.borrow().get(name).cloned()).for_each(|by| compared.extend(&by));
        let is_the_value = !is_taken && !compared.beside_others && !self.adds_to_the_runs(name);
        (is_the_value && !compared.by_no_conditional()).then(|| crate::plan::SwitchWords::of(compared, Default::default()))
    }

    /// Whether the variable `name` is what a line marked `override` assigns it, whatever a run
    /// gives it.
    pub(super) fn keeps_its_own(&self, name: &str) -> bool {
        self.overriding.contains(name) && self.settled.contains(name)
    }

    /// Whether this resolution reads the variable `name` where nothing assigns it.
    pub(super) fn reads_unassigned(&self, name: &str) -> bool {
        self.read_unassigned.borrow().contains(name)
    }

    /// What the configuration assigns the variable `name`, with each parameter in it at
    /// its default and nothing said of them.
    pub(super) fn default_of_assigned(&self, name: &str) -> String {
        self.vars.get(name).map_or(String::new(), |var| self.at_defaults(&self.value_anywhere(var)))
    }

    /// The default of the parameter `name` read so ([`MakeModel::read_bare`]).
    pub(super) fn bare_parameter_default(&self, name: &str) -> String {
        let why = || super::gate::Structural::plan_value(&format!("$({name})"));
        self.read_bare(|| self.parameter_default(name, &why))
    }

    /// [`MakeModel::default_of_assigned`], without the blank it or a value it is made of ends
    /// with.
    pub(super) fn bare_default_of_assigned(&self, name: &str) -> String {
        self.read_bare(|| self.default_of_assigned(name)).trim().to_string()
    }

    /// Whether this resolution of the configuration assigns `name` a value
    /// of its own, other than a default a run may replace.
    pub fn assigns(&self, name: &str) -> bool {
        self.vars.contains_key(name) && !self.defaulted.contains(name) && !self.recipe_only.contains(name)
    }

    /// The variables this resolution assigns a value of its own ([`MakeModel::assigns`]).
    pub(super) fn all_it_assigns(&self) -> std::collections::BTreeSet<String> {
        self.vars.keys().filter(|name| self.assigns(name)).cloned().collect()
    }

    /// Hold the parameter `name` to its default: part of the plan is decided
    /// under it in a way no case of it records.
    pub fn fix_parameter(&self, name: &str) {
        let default = self.default_of(name);
        let mut params = self.params.borrow_mut();
        let parameter = params.entry(name.to_string()).or_default();
        parameter.default = default;
        parameter.fixed = true;
    }

    /// Whether the parameter `name` is held to its default ([`MakeModel::fix_parameter`]).
    pub(super) fn holds_to_its_default(&self, name: &str) -> bool {
        self.params.borrow().get(name).is_some_and(|parameter| parameter.fixed)
    }

    /// Whether the variable `name` has a default and nothing else, in whichever half of a
    /// conditional, and that is text whoever reads it.
    pub(crate) fn has_text_by_default(&self, name: &str) -> bool {
        let is_text = |var: &Variable| !var.value.contains('$') && !holds_command(&var.value) && !runs_between_backticks(&var.value);
        self.defaulted.contains(name)
            && !self.in_conditionals.contains(name)
            && !self.replaced_defaults.contains_key(name)
            && !self.stated_additions.contains_key(name)
            && self.vars.get(name).is_some_and(|var| is_text(var) && !var.value.ends_with([' ', '\t']))
    }

    /// The parameters of the build this configuration describes.
    pub fn parameters(&self) -> std::collections::BTreeMap<String, crate::plan::Parameter> {
        let mut parameters = self.params.borrow().clone();
        for (name, parameter) in parameters.iter_mut() {
            if let Some(added) = self.stated_additions.get(name) {
                parameter.added = added.clone();
            }
            // One that is held to its default decides no file's name but by that, and one whose
            // default is text is what a run that gives that text has.
            let is_held_to_text = parameter.fixed && self.has_text_by_default(name);
            let is_computed = self.computed.borrow().contains(name) || (self.computed(name) && !parameter.fixed);
            parameter.computed = is_computed && !is_held_to_text;
            parameter.replaced_by_command_line = self.replaced_by_command_line(name);
            // One the configuration assigns, and reads nowhere else, has its value there.
            let assigned = parameter.replaced_by_command_line
                && self.assigns(name)
                && !self.read_unassigned.borrow().contains(name);
            // The environment gives an input of every run a value where the configuration
            // gives it only a default, and where it is read above the line that assigns it.
            let is_given_one = Self::is_run_input(name)
                && (self.vars.contains_key(name) || self.assigned_inputs.contains_key(name))
                && self.assigned_inputs.get(name) != Some(&true);
            let read_above = self.inputs_read_above.borrow().contains(name);
            parameter.replaced_by_command_line |= is_given_one && read_above;
            parameter.overrides = self.overrides_every_run(name);
            // The environment gives a value to a list that no line assigns.
            let of_its_recipes = self.recipe_only.contains(name) && self.vars.contains_key(name);
            let is_left = self.left_to_some.contains(name) || self.left_by_another.borrow().contains(name);
            let assigned = assigned && !is_left;
            let by_command_line = assigned || of_its_recipes || (is_given_one && !read_above);
            parameter.command_line_only = by_command_line && !parameter.overrides;
            parameter.no_pattern = self.read_before_a_stem.borrow().contains(name);
            // One made of the names of the files the configuration is read from gives them.
            parameter.default = build_files::as_plain_names(&parameter.default);
        }
        // A command line gives a variable one value, where a line reads it above the last
        // that assigns it too (`W := $(V)` between `V = 0` and `V = 2`).
        for name in self.read_under_another_value() {
            let decided = crate::plan::Parameter { computed: true, fixed: true, command_line_only: true, ..Default::default() };
            parameters.entry(name).or_insert(decided);
        }
        let held = self.own_defaults.held_in_environment.borrow().clone();
        for (name, of_what) in &held {
            let parameter = parameters.entry(name.clone()).or_insert_with(|| match self.vars.contains_key(name) {
                true => crate::plan::Parameter {
                    default: self.default_of_assigned(name),
                    command_line_only: true,
                    ..Default::default()
                },
                false => Default::default(),
            });
            parameter.held_in_environment = Some(*of_what);
        }
        parameters
    }

    /// The variables the configuration assigns that a line read under another value than the
    /// one each has in the end, where that makes another build of it.
    fn read_under_another_value(&self) -> std::collections::BTreeSet<String> {
        // What each has in the end is read here, which notes readings of its own.
        let is_another = |name: &String, read: &str| {
            let in_the_end = self.assigned_among(&|wanted| wanted == name).get(name).cloned().flatten();
            in_the_end.is_some_and(|value| read != value.trim())
        };
        let read_early = self.read_early.borrow().clone();
        let of_lines = read_early.into_iter().filter(|(name, read)| read.iter().any(|read| is_another(name, read)));
        let mut names: std::collections::BTreeSet<String> = of_lines.map(|(name, _)| name).collect();
        // One that a conditional reads decides which lines are read, and nothing else.
        let asked = self.asked_as_read.borrow().clone();
        for asked in &asked {
            let others = asked.read.iter().filter(|(name, read)| is_another(name, read)).map(|(name, _)| name.clone());
            let others: Vec<String> = others.collect();
            if !others.is_empty() && self.is_answered_otherwise(asked) {
                names.extend(others);
            }
        }
        names
    }

    /// The variables this resolution reads as parameters only a command line
    /// gives a value ([`Under::recipe_only`]).
    pub fn recipe_only(&self) -> Vec<String> {
        self.recipe_only.iter().cloned().collect()
    }

    /// The variables that a conditional on a parameter assigns for some runs and leaves to the
    /// environment of the others, or gives a default there (`V = 1` and `V ?= 2` in its two
    /// halves). A run's environment gives one a value where the others have it, and its command
    /// line gives it one in every run, so what is made of it is told by which of the two does
    /// ([`crate::plan::Parameter::replaced_by_command_line`]). These are the ones that only
    /// recipes read, which are read again so.
    pub(super) fn left_to_some_runs(&self) -> std::collections::BTreeSet<String> {
        let left = self.left_by_another.borrow();
        self.left_to_some.iter().chain(left.iter().filter(|name| self.recipe_only.contains(*name))).cloned().collect()
    }

    /// Note which variables that this resolution assigns `other` takes from the environment of
    /// a run: another resolution of the configuration, for the runs of another case of a
    /// parameter.
    pub(super) fn note_left_to_the_run_by(&self, other: &MakeModel) {
        let params = self.params.borrow();
        let left = params.keys().filter(|name| self.assigns_alone(name) && !other.assigns_alone(name));
        self.left_by_another.borrow_mut().extend(left.cloned());
    }

    /// Whether what the variable `name` is, wherever this resolution reads it, is what the
    /// configuration assigns it, and nothing a run's environment gives is in it: no default,
    /// none that a line reads above the one that assigns it, and none that a line adds to
    /// (`V += 1`).
    pub(super) fn assigns_alone(&self, name: &str) -> bool {
        !Self::is_run_input(name)
            && self.vars.contains_key(name)
            && !self.adds_to_the_runs(name)
            && !self.defaulted.contains(name)
            && !self.read_unassigned.borrow().contains(name)
    }

    /// Whether a line adds to what a run gives the variable `name`, or to its default.
    fn adds_to_the_runs(&self, name: &str) -> bool {
        let given = [hold(HeldKind::Param, name, ""), format!("$({name}{ADDED_TO})")];
        self.vars.get(name).is_some_and(|var| given.iter().any(|given| var.value.contains(given.as_str())))
    }

    /// The parameters that this resolution assigns no value, and that decide nothing of the
    /// plan's shape.
    pub(super) fn left_unassigned(&self) -> impl Iterator<Item = String> + '_ {
        let params = self.params.borrow();
        let names: Vec<String> = params.iter().filter(|(_, p)| !p.fixed).map(|(name, _)| name.clone()).collect();
        let tested = |name: &String| self.tests.borrow().contains_key(name);
        names.into_iter().filter(move |name| {
            !self.vars.contains_key(name) && !tested(name) && !Self::is_run_input(name) && name != CURDIR
        })
    }

    /// Those of [`MakeModel::recipe_only`] that no list of a rule is.
    pub(super) fn recipe_only_but_for_lists(&self) -> Vec<String> {
        self.recipe_only.iter().filter(|name| !self.lists_left.values().any(|list| list == *name)).cloned().collect()
    }

    /// The variables only recipes may read: those the configuration assigns
    /// plain text that a command line could replace, and that nothing has
    /// read so far. A resolution asks once it is read whole, so one a rule's
    /// name, a prerequisite, a conditional or an immediate assignment took
    /// the value of is none of them: that part of the plan is written under
    /// the value. Nor is one read before it was assigned, which the
    /// environment gives a value there and nowhere else.
    ///
    /// A switch, a parameter, an input of every run and the ontology command
    /// are declared as what they are. Nor is one whose value a switch decides
    /// any of them: a parameter has one default, whatever the run's switches.
    ///
    /// None is one where a half of a conditional includes a file only another resolution
    /// reads: that may assign any of them.
    fn recipe_only_candidates(&self) -> std::collections::BTreeMap<&str, &str> {
        if self.leaves_a_file_unread {
            return Default::default();
        }
        let lists: std::collections::BTreeSet<&String> = self.lists_left.values().collect();
        let never_assigned = lists.iter().filter(|name| !self.vars.contains_key(**name) && self.is_a_list_everywhere(name));
        self.vars
            .iter()
            .filter(|(_, value)| !value.value.contains(['$', '`', '\n']) && !holds_command(&value.value))
            .filter(|(_, value)| !build_files::names_one(&value.value))
            .filter(|(name, _)| self.may_be_read_by_recipes_alone(name))
            .filter(|(name, _)| !lists.contains(name) || self.is_a_list_everywhere(name))
            .map(|(name, value)| (name.as_str(), value.value.as_str()))
            .chain(never_assigned.map(|name| (name.as_str(), "")))
            .collect()
    }

    /// Whether the configuration assigns the variable `name` plain text and nothing in it reads
    /// it, a recipe line or any other.
    pub(super) fn assigns_and_never_reads(&self, name: &str) -> bool {
        self.recipe_only_candidates().contains_key(name) && !self.named_by_recipes_alone().contains_key(name)
    }

    /// The switches whose conditionals have a line around them that names the variable `name`,
    /// in either half.
    pub(super) fn switches_around<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        let around = self.inside_conditionals.iter().filter(move |(tested, names)| *tested != name && names.contains(name));
        around.map(|(tested, _)| tested.as_str()).filter(|tested| self.switch_vars.contains(*tested))
    }

    /// Whether nothing but a recipe has read the variable `name`, which the configuration
    /// assigns, and a command line gives it another value: what
    /// [`MakeModel::recipe_only_candidates`] asks of one besides its text. One a line calls
    /// (`$(call NAME,…)`) is none: what it gives is for its arguments.
    fn may_be_read_by_recipes_alone(&self, name: &str) -> bool {
        self.has_one_value_but_a_command_lines(name) && !self.reads.borrow().contains(name)
    }

    /// Whether the variable `name`, which the configuration assigns, is read nowhere above
    /// the line that does, tested nowhere and called nowhere, and is none a plan states as
    /// another kind of variable: a command line that gives it a value gives every line that
    /// reads it that one.
    fn has_one_value_but_a_command_lines(&self, name: &str) -> bool {
        crate::plan::is_parameter_name(name)
            && !matches!(name, crate::plan::LAUNCHER | "MAKE" | "SHELL")
            && !MAKES_OWN.contains(&name)
            && !Self::is_run_input(name)
            && !self.defaulted.contains(name)
            && !self.overriding.contains(name)
            && !self.private.contains(name)
            && !self.command_line_vars.contains(name)
            && !self.cond_vars.contains_key(name)
            && !self.switch_vars.contains(name)
            && !self.is_switched(name)
            && !self.read_unassigned.borrow().contains(name)
            && !self.is_called(name)
    }

    /// Whether the variable `name` is what one command prints (`TAG := $(shell git describe)`)
    /// wherever the configuration reads it. Each step that does then refers to the capture of
    /// that name, and a command line that gives the variable a value gives them that
    /// ([`crate::plan::step::Capture::given_by_command_line`]). It is not where a line inside a
    /// conditional names it, a line gives a single target one of its own, or the command only
    /// reads a file, which a step may name in its place. Nor is it where the capture stands for
    /// more than the variable, or where a line is the variable alone, which a value would make
    /// a line no build reads.
    pub(super) fn is_what_a_command_prints(&self, name: &str) -> bool {
        let is_its_own = |var: &Variable| {
            matches!(&pieces(&var.value)[..], [Piece::Held(held)] if held.kind == HeldKind::Named && held.key == name && self.read_by(held).is_none())
        };
        self.vars.get(name).is_some_and(is_its_own)
            && self.has_one_value_but_a_command_lines(name)
            && !self.leaves_a_file_unread
            && !self.more_than_a_variable.borrow().contains(name)
            && !self.named.borrow().iter().any(|made| made.name == name && made.prints_nothing)
            && !Self::names_it(&self.in_conditionals, name)
            && !self.target_variables.iter().any(|line| line.name == name)
            && !self.read_under_another_value().contains(name)
    }

    /// Whether the variable `name` may be one only recipes read whose value is made of
    /// others (`CLEANFILES = $(MAIN_FILES) tmp.owl`), so that what a plan states as its
    /// default refers to those of them a run gives a value ([`MakeModel::mark_made`]).
    fn may_be_made_of_others(&self, name: &str) -> bool {
        let Some(var) = self.vars.get(name).filter(|var| !var.simple && var.value.contains('$')) else { return false };
        !self.leaves_a_file_unread
            && !var.value.contains(['`', '\n'])
            && !holds_command(&var.value)
            && !self.lists_left.values().any(|list| list == name)
            && self.may_be_read_by_recipes_alone(name)
    }

    /// Record that a line calls the variable `name` (`$(call NAME,…)`). What it gives is
    /// made of the arguments, so the plan is written under the text it has and a run that
    /// gives it another is refused.
    fn called(&self, name: &str) {
        if !crate::plan::is_parameter_name(name) || Self::is_run_input(name) || self.command_line_vars.contains(name) {
            return;
        }
        match self.vars.contains_key(name) && !self.left_to_the_run(name) {
            true => {
                self.reads.borrow_mut().insert(name.to_string());
                self.looked_up.borrow_mut().insert(name.to_string());
            }
            false => self.fix_parameter(name),
        }
    }

    /// Whether the value of the variable `name` refers to the arguments of a call.
    fn takes_arguments(&self, name: &str) -> bool {
        let Some(var) = self.vars.get(name).filter(|var| !var.simple) else { return false };
        references(&var.value).any(|read| matches!(read, Reference::Variable(n) if n.starts_with(|c: char| c.is_ascii_digit())))
    }

    /// Whether a recipe or the value of a variable calls the variable `name`.
    fn is_called(&self, name: &str) -> bool {
        let recipes = self.rules.values().chain(&self.pattern_rules).flat_map(|rule| &rule.recipe);
        let mut texts = recipes.chain(self.vars.values().map(|var| &var.value));
        texts.any(|text| {
            text.match_indices("call").any(|(at, call)| {
                let called = &text[at + call.len()..];
                let rest = called.trim_start().strip_prefix(name);
                called.starts_with(char::is_whitespace) && rest.is_some_and(|rest| rest.starts_with([')', '}', ',', ' ', '\t']))
            })
        })
    }

    /// Whether the variable `name` of a list left to a run
    /// ([`MakeModel::list_left_to_a_run`]) holds what the run gives it wherever the
    /// configuration reads it, and what the rule has where the run gives none. It does not
    /// where a line gives it another text below the rule, or, with none above, assigns it at
    /// all, which the run's environment does not replace; where a conditional tests it or decides what
    /// it is; and where another part of the plan is decided under it. Nor does one that a
    /// line assigns and another names by a text it works out (`$(LIST_$*)`): a pattern
    /// target states what the configuration gives each variable its name may look up.
    fn is_a_list_everywhere(&self, name: &str) -> bool {
        let value = self.vars.get(name);
        let as_at_the_rule = |text: &str| self.lists_named.get(name).is_none_or(|named| named == text || (named.is_empty() && text.trim().is_empty()));
        value.is_none_or(|var| as_at_the_rule(&var.value) && !self.lists_unassigned.contains(name))
            && (value.is_none() || !self.is_looked_up(name))
            && !Self::names_it(&self.assigned_in_conditionals, name)
            && !self.cond_vars.contains_key(name)
            && !self.tests.borrow().contains_key(name)
            && !self.holds_to_its_default(name)
    }

    /// Whether a line may name the variable `name` by a text it works out: the value of
    /// another variable, or what the `%` of a pattern rule stands for.
    fn is_looked_up(&self, name: &str) -> bool {
        let needs = self.pattern_rules.iter().flat_map(|rule| rule.prereqs.iter().chain(&rule.order_only));
        let named: std::collections::BTreeSet<String> =
            self.read_by_lines.iter().cloned().chain(needs.flat_map(|need| read_in(need))).filter(|read| read.ends_with('*')).collect();
        Self::names_it(&named, name)
    }

    /// Whether an assignment inside a conditional on a switch may give `name` a value
    /// ([`MakeModel::switched`]).
    fn is_switched(&self, name: &str) -> bool {
        Self::names_it(&self.switched, name)
    }

    /// Whether one of `assigned`, the names lines give a value as they are read, may be
    /// `name`: one made of another variable is what it opens with and a `*`.
    fn names_it(assigned: &std::collections::BTreeSet<String>, name: &str) -> bool {
        assigned.iter().any(|assigned| match assigned.strip_suffix('*') {
            Some(opens) => name.starts_with(opens),
            None => assigned == name,
        })
    }

    /// The variables the configuration assigns that only its recipes read,
    /// each with its value: each of [`MakeModel::recipe_only_candidates`]
    /// that a recipe line or the value of an exported variable names, itself or
    /// through a variable whose value, as it is written, names it. A simply
    /// expanded variable holds its value as it stands, which names nothing.
    pub fn named_by_recipes_alone(&self) -> std::collections::BTreeMap<String, String> {
        self.read_by_recipes_alone().0
    }

    /// [`MakeModel::named_by_recipes_alone`], and the variables met on the way that may be
    /// made of others ([`MakeModel::may_be_made_of_others`]).
    pub(super) fn read_by_recipes_alone(&self) -> (std::collections::BTreeMap<String, String>, Vec<String>) {
        fn variables(text: &str) -> impl Iterator<Item = &str> {
            references(text).filter_map(|reference| match reference {
                Reference::Variable(name) => Some(name),
                _ => None,
            })
        }
        let candidates = self.recipe_only_candidates();
        let mut named: Vec<&str> = self
            .rules
            .values()
            .chain(self.pattern_rules.iter())
            .flat_map(|rule| rule.recipe.iter())
            .flat_map(|line| variables(line))
            .collect();
        let exported = self.names_in_environments();
        named.extend(exported.iter().map(|name| &self.vars[*name]).filter(|var| !var.simple).flat_map(|var| variables(&var.value)));
        let mut seen = std::collections::HashSet::new();
        let mut found = std::collections::BTreeMap::new();
        let mut made = Vec::new();
        while let Some(name) = named.pop() {
            if !seen.insert(name) {
                continue;
            }
            if let Some(value) = candidates.get(name) {
                found.insert(name.to_string(), value.to_string());
            } else if let Some(var) = self.vars.get(name).filter(|var| !var.simple) {
                made.extend(self.may_be_made_of_others(name).then(|| name.to_string()));
                named.extend(variables(&var.value));
            }
        }
        // The recipe of a target whose prerequisites are such a variable reads it
        // as `$<` and `$^`.
        for name in self.lists_left.values() {
            if let Some(value) = candidates.get(name.as_str()) {
                found.insert(name.clone(), value.to_string());
            }
        }
        made.sort();
        (found, made)
    }

    /// The variables the value of `name` is read from here, itself or through another, or
    /// `None` where no plan states that value as a default: where it holds what a command
    /// prints, the names a listing gives, the target or the arguments of a call, or where
    /// the value of a switch may change one of them.
    fn made_from(&self, name: &str) -> Option<(String, std::collections::BTreeSet<String>)> {
        let var = self.vars.get(name).filter(|_| !self.takes_arguments(name))?;
        let refused = self.uncarried.borrow().clone();
        let unknown = self.unknown_functions.borrow().clone();
        let before = self.read.take();
        let value = self.read_whole(|| self.value_of(var, &Autos::bound(), 0));
        let from = self.read.replace(before);
        let is_known = *self.uncarried.borrow() == refused && *self.unknown_functions.borrow() == unknown;
        *self.uncarried.borrow_mut() = refused;
        *self.unknown_functions.borrow_mut() = unknown;
        let is_text = pieces(&value).iter().all(|piece| match piece {
            Piece::Text(text) => {
                !text.contains(['$', '`', '\n', NO_TARGET]) && !crate::plan::listing::holds_stand_in(text)
            }
            Piece::Held(held) => held.kind == HeldKind::Param && held.key != CURDIR,
        });
        let is_of_a_switch = |name: &String| {
            self.is_switched(name)
                || self.cond_vars.contains_key(name)
                || self.switch_vars.contains(name)
                || self.run_switches.contains_key(name)
                || Self::WORKFLOW_FLAGS.contains(&name.as_str())
        };
        (is_known && is_text && !from.iter().any(|name| is_of_a_switch(name) || self.takes_arguments(name))).then_some((value, from))
    }

    /// Read those of the variables `made` ([`MakeModel::read_by_recipes_alone`]) whose value
    /// a plan can state as a default as [`MakeModel::mark_recipe_only`] reads the others,
    /// which are marked already. Each is given with its value, `mark`s in it for the
    /// variables it is made of, and with all of those.
    ///
    /// One made of another of them is read once that one is marked, so that a function that
    /// takes the value of one shows that it does.
    pub(super) fn mark_made(&mut self, made: Vec<String>, mark: &dyn Fn(&str) -> String) -> Vec<Made> {
        let mut found: Vec<(String, std::collections::BTreeSet<String>)> =
            made.into_iter().filter_map(|name| self.made_from(&name).map(|(_, from)| (name, from))).collect();
        found.sort_by_key(|(_, from)| from.len());
        let mut marked = Vec::new();
        for (name, of) in found {
            let Some((value, _)) = self.made_from(&name) else { continue };
            let value = self.at_defaults(&value);
            self.vars.insert(name.clone(), Variable::recursive(mark(&name)));
            self.recipe_only.insert(name.clone());
            marked.push(Made { name, value, of });
        }
        marked
    }

    /// Read each variable named in `names` as a parameter only a command line
    /// gives a value, with the text `mark` makes of its name as its default:
    /// a reading shows where the variable came to stand, and one the plan
    /// states holds the parameter to its default as it would any. The
    /// resolution is good for nothing else afterwards.
    pub fn mark_recipe_only(&mut self, names: &std::collections::BTreeSet<String>, mark: &dyn Fn(&str) -> String) {
        for name in names {
            self.vars.insert(name.clone(), Variable::recursive(mark(name)));
        }
        self.recipe_only = names.clone();
    }

    /// Export the variable `name`, as `export NAME` does.
    pub(super) fn export(&mut self, name: &str) {
        self.exports.insert(name.to_string(), true);
    }

    /// The variables the configuration exports, by name: the ones an `export`
    /// names, or every one with a name a shell can read where it exports them
    /// all, that it gives a value and does not `unexport`.
    pub(super) fn exported_names(&self) -> std::collections::BTreeSet<&str> {
        let all = self.exports_all || self.rules.contains_key(".EXPORT_ALL_VARIABLES");
        self.vars
            .keys()
            .map(String::as_str)
            .filter(|name| match self.exports.get(*name) {
                Some(exported) => *exported,
                // A switch the configuration gives no value is no variable of it.
                None => {
                    all && crate::plan::is_shell_name(name)
                        && !matches!(*name, "MAKE" | "SHELL")
                        && self.run_switches.get(*name) != Some(&false)
                }
            })
            // Whatever the configuration says of it, a process has the number of makes
            // it is under.
            .filter(|name| *name != crate::plan::MAKELEVEL)
            .collect()
    }

    /// The variables a process a step starts has with the configuration's value: the
    /// ones it exports, and the ones it assigns and does not export that a run's
    /// environment may have, which the configuration's value stands in the place
    /// of there.
    fn names_in_environments(&self) -> std::collections::BTreeSet<&str> {
        let mut names = self.exported_names();
        names.extend(self.replacing_names());
        names
    }

    /// The variables the configuration assigns and does not export that a process
    /// is known to read from its environment: one a recipe has its shell read
    /// (`$$NAME`), and the ones a shell, a text tool, an interpreter or a download
    /// reads by itself. A default the configuration gives (`?=`) yields to the
    /// environment, and stands in the place of nothing there, unless a line adds to it. One no
    /// command line
    /// replaces (`override`) is among them whatever reads it: a run's assignment is in
    /// the environment of every process, and this one's is not.
    fn replacing_names(&self) -> std::collections::BTreeSet<&str> {
        let exported = self.exported_names();
        let read = self.vars.keys().filter(|name| self.reads_from_an_environment(name) || self.settled.contains(*name));
        read.map(String::as_str).filter(|name| self.replaces_one_of_an_environment(name, &exported)).collect()
    }

    /// Whether the configuration, which exports `exported`, gives the variable `name` a value
    /// that stands in the place of the one the run's environment has.
    fn replaces_one_of_an_environment(&self, name: &str, exported: &std::collections::BTreeSet<&str>) -> bool {
        !exported.contains(name)
            && self.exports.get(name) != Some(&false)
            && !self.own_defaults.given_alone.contains(name)
            && (!self.defaulted.contains(name) || self.stated_additions.contains_key(name))
            && !self.run_switches.contains_key(name)
            && !matches!(name, "MAKE" | "SHELL" | "MAKEFLAGS")
    }

    /// Whether a process is known to read the variable `name` from its environment.
    pub(super) fn reads_from_an_environment(&self, name: &str) -> bool {
        self.read_from_environments().contains(name) || self.is_read_by_a_make(name)
    }

    /// Whether a make that a recipe starts reads the variable `name`, which the
    /// configuration assigns, from its environment: one it reads above the line that
    /// assigns it, and one a line adds to.
    fn is_read_by_a_make(&self, name: &str) -> bool {
        let is_assigned = || self.assigns(name) && self.read_unassigned.borrow().contains(name);
        self.starts_a_make && (self.stated_additions.contains_key(name) || is_assigned())
    }

    /// The variables a process is known to read from its environment.
    fn read_from_environments(&self) -> &std::collections::HashSet<String> {
        self.environment_reads.get_or_init(|| {
            let lines = self.rules.values().chain(&self.pattern_rules).flat_map(|rule| &rule.recipe);
            let texts = lines.chain(self.vars.values().map(|var| &var.value));
            let read = texts.flat_map(|text| environment_references(text));
            read.chain(READ_BY_PROGRAMS.iter().map(|name| name.to_string())).collect()
        })
    }

    /// The variables a process may read in its environment that the configuration gives
    /// a value there: the ones it exports, and the ones a process is known to read.
    fn names_a_process_has(&self) -> &std::collections::BTreeSet<String> {
        self.names_a_process_has.get_or_init(|| {
            let mut names: std::collections::BTreeSet<String> = self.read_from_environments().iter().cloned().collect();
            names.extend(self.exported_names().into_iter().map(str::to_string));
            names
        })
    }

    /// The targets that one run of a recipe makes together (`a b &: c`), in the order the
    /// rule lists them, where `target` is one.
    pub(super) fn grouped_with(&self, target: &str) -> Vec<&String> {
        let lead = self.made_by.get(target).map_or(target, String::as_str);
        let Some(rule) = self.rules.get(lead).filter(|rule| rule.grouped) else { return Vec::new() };
        let is_one = |name: &&String| *name == lead || self.made_by.get(*name).is_some_and(|by| by == lead);
        rule.targets.iter().filter(is_one).collect()
    }

    /// The others that one run of a recipe makes with `target` (`a b &: c`), where that
    /// recipe is another for each of them: it reads the name of its target, or a variable
    /// that a line gives one of them alone, or what a target is made from where a line gives
    /// one of them more of it. Empty where it is the same for all.
    pub(super) fn made_together(&self, target: &str) -> Vec<String> {
        const NAMES: [&str; 3] = ["@", "@D", "@F"];
        const MADE_FROM: [&str; 14] = ["<", "<D", "<F", "^", "^D", "^F", "+", "+D", "+F", "?", "?D", "?F", "|", "*"];
        let all = self.grouped_with(target);
        let Some(rule) = all.first().and_then(|lead| self.rules.get(*lead)) else { return Vec::new() };
        let reads = |names: &[&str]| {
            let is_read = |read: &String| names.iter().any(|name| read == name || self.made_of(read, name));
            rule.recipe.iter().any(|line| read_in(line).iter().any(is_read))
        };
        let made_from = |name: &String| self.rules.get(name).map(|rule| (&rule.prereqs, &rule.order_only));
        let is_another = reads(&NAMES)
            || all.iter().any(|name| !self.own_variables(name).is_empty())
            || (all.iter().any(|name| made_from(name) != made_from(all[0])) && reads(&MADE_FROM));
        match is_another {
            true => all.into_iter().filter(|name| *name != target).cloned().collect(),
            false => Vec::new(),
        }
    }

    /// Whether the value of the variable `made` reads `name` where it is used, itself or
    /// through another it reads.
    fn made_of(&self, made: &str, name: &str) -> bool {
        if let Some(makings) = self.makings.borrow().get(made) {
            return makings.contains(name);
        }
        let mut makings = std::collections::HashSet::new();
        let mut todo = vec![made];
        while let Some(next) = todo.pop() {
            let Some(variable) = self.vars.get(next).filter(|variable| !variable.simple) else { continue };
            for read in references(&variable.value).filter_map(|read| match read {
                Reference::Variable(read) => Some(read),
                _ => None,
            }) {
                if makings.insert(read.to_string()) {
                    todo.push(read);
                }
            }
        }
        let holds = makings.contains(name);
        self.makings.borrow_mut().insert(made.to_string(), makings);
        holds
    }

    /// Whether the configuration exports the variable `name` wherever it has a value: by
    /// an `export` that names it, or with every other of a name a shell can read.
    fn exports_where_assigned(&self, name: &str) -> bool {
        let all = self.exports_all || self.rules.contains_key(".EXPORT_ALL_VARIABLES");
        self.exports.get(name).copied().unwrap_or(all && crate::plan::is_shell_name(name))
    }

    /// Whether a recipe that fails takes the file it was making with it.
    pub(super) fn deletes_on_error(&self) -> bool {
        self.rules.contains_key(".DELETE_ON_ERROR")
    }

    /// The values of `SHELL` and `.SHELLFLAGS` as the configuration stands.
    pub(super) fn shell_texts(&self) -> [String; 2] {
        [shell::PROGRAM_NAME, shell::FLAGS_NAME].map(|name| {
            self.vars.get(name).map(|variable| self.value_of(variable, &Autos::bound(), 0)).unwrap_or_default()
        })
    }

    /// The shell they name.
    fn shell_so_far(&self) -> crate::plan::RecipeShell {
        let [program, flags] = self.shell_texts();
        crate::plan::RecipeShell::of(&program, &flags)
    }

    /// The shell the command lines of the build run in ([`crate::plan::Plan::shell`]).
    ///
    /// The plan states one for them all, in plain words. So it is refused where the
    /// words hold what is known when the build runs, where a line gives one target a
    /// shell of its own, and where a command the build runs once, as it starts, is
    /// read under another than the recipes.
    pub(super) fn recipe_shell(&self) -> crate::plan::RecipeShell {
        let known_later = |text: &&String| holds_command(text) || crate::plan::listing::holds_stand_in(text);
        let texts = self.shell_texts();
        if let Some(text) = texts.iter().find(known_later) {
            // A program that is no shell is one whatever folder a run says it is in, and
            // no run has its lines read by it.
            let named = texts[0].rsplit('/').next().is_some_and(|name| !holds_command(name));
            let only_parameters = texts.iter().flat_map(|text| pieces(text)).all(|piece| match piece {
                Piece::Text(_) => true,
                Piece::Held(held) => held.kind == HeldKind::Param,
            });
            if named && only_parameters {
                let [program, flags] = texts.clone().map(|text| self.at_defaults(&text));
                let shell = crate::plan::RecipeShell::of(&program, &flags);
                if shell.refused().is_some() {
                    return shell;
                }
            }
            self.refuse(format!(
                "the shell the recipes run in (`SHELL`, `.SHELLFLAGS`), which `{}` is part of: it is known when the \
                 build runs",
                held_commands(text).join(" ")
            ));
            return Default::default();
        }
        if self.rules.contains_key(".ONESHELL") {
            self.refuse("`.ONESHELL`, under which one shell runs every line of a recipe".to_string());
        }
        let shell = self.shell_so_far();
        for of in self.target_variables.iter().filter(|v| matches!(v.name.as_str(), shell::PROGRAM_NAME | shell::FLAGS_NAME)) {
            self.refuse(format!("`{}: {} = …`, a shell for the recipe of one target alone", of.of, of.name));
        }
        for command in self.named.borrow().iter().filter(|command| command.shell != shell) {
            self.refuse(format!(
                "`{}` in the value of `{}`: it stands above the line that names the shell of the recipes (`SHELL`, \
                 `.SHELLFLAGS`), and runs in another",
                shown(&command.command), command.name
            ));
        }
        shell
    }

    /// Whether the build exports the variable `name` to the commands of its
    /// recipes.
    pub(super) fn exports(&self, name: &str) -> bool {
        self.exported_names().contains(name)
    }

    /// What the plan states of the environment of the commands its recipes run
    /// ([`crate::plan::Plan::exported`]): each variable the build exports, or puts
    /// in the place of one the run's environment has, with its value, which is what
    /// a reference to it gives when a recipe is about to run; and each it withholds.
    /// A value made of the target being built is that target's to state
    /// ([`MakeModel::own_exports`]), and one made of the names a listing gives the
    /// plan is none a plan states.
    pub(super) fn exported(&self) -> std::collections::BTreeMap<String, crate::plan::Exported> {
        use crate::plan::Exported;
        let autos = Autos::bound();
        self.refuse_what_is_taken_away();
        let mut out: std::collections::BTreeMap<String, Exported> = Default::default();
        let withheld = self.withheld.iter().filter(|name| self.exports.get(*name) == Some(&false));
        out.extend(withheld.map(|name| (name.clone(), Exported::Withheld(crate::plan::Withheld))));
        let exports = self.exported_names();
        let given_alone = self.own_defaults.given_alone.iter();
        let is_read = |name: &&String| !exports.contains(name.as_str()) && self.read_from_environments().contains(*name);
        out.extend(given_alone.filter(is_read).map(|name| (name.clone(), Exported::Given { command_line_only: true })));
        // One that a line keeps from every target is in no process of a recipe, whoever gives it.
        let hidden = self.private.iter().filter(|_| self.keeps_what_is_said_of_exports());
        out.extend(hidden.map(|name| (name.clone(), Exported::Withheld(crate::plan::Withheld))));
        for name in self.names_in_environments() {
            if out.get(name).is_some_and(Exported::is_withheld) {
                continue;
            }
            let (value, commands) = self.value_in_an_environment(name, &autos);
            let holds = |held: &dyn Fn(&str) -> bool| held(&value) || commands.iter().any(|c| c.texts().any(|text| held(text)));
            if holds(&|text| text.contains(NO_TARGET)) {
                continue;
            }
            match holds(&crate::plan::listing::holds_stand_in) {
                // It stands in the place of one a make alone reads, where the run's
                // environment has it.
                true if !exports.contains(name) && !self.read_from_environments().contains(name) => {}
                true => self.refuse(format!(
                    "the exported variable `{name}`, whose value is made of the names of the files a pattern names"
                )),
                false => {
                    let exported = self.exported_as(name, value, commands, !exports.contains(name));
                    out.insert(name.to_string(), exported);
                }
            }
        }
        // One an `export` names and nothing gives a value is the run's, or empty.
        let unset = self.exports.iter().filter(|(name, exported)| {
            **exported && !self.vars.contains_key(*name) && !MAKES_OWN.contains(&name.as_str())
        });
        for name in unset.map(|(name, _)| name).filter(|name| crate::plan::is_parameter_name(name)) {
            if out.get(name).is_some_and(Exported::is_withheld) {
                continue;
            }
            let value = self.value_of_the_builds(name, &autos, 0);
            out.insert(name.clone(), Exported::Text(self.written(&value, &mut Captures::default(), Some(""))));
        }
        out
    }

    /// The value of the variable `name` in the environment of a process, as a plan writes it,
    /// and the commands that make it.
    fn value_in_an_environment(&self, name: &str, autos: &Autos) -> (String, Vec<crate::plan::step::Capture>) {
        let mut captures = Captures::default();
        (self.written(&self.value_for_a_process(name, autos), &mut captures, Some("")), captures.commands)
    }

    /// What a reference to the variable `name` gives in the environment of a process. One the
    /// configuration only gives a default is the run's.
    fn value_for_a_process(&self, name: &str, autos: &Autos) -> String {
        match self.defaulted.contains(name) || self.run_switches.contains_key(name) {
            true if self.run_switches.contains_key(name) => hold(HeldKind::Param, name, ""),
            true => self.value_of_the_builds(name, autos, 0),
            false => self.value_of(&self.vars[name], autos, 0),
        }
    }

    /// How a plan states the variable `name` with this value: exported, or in the place of the
    /// one the run's environment has where it only `replaces` that.
    fn exported_as(
        &self,
        name: &str,
        value: String,
        commands: Vec<crate::plan::step::Capture>,
        replaces: bool,
    ) -> crate::plan::Exported {
        use crate::plan::Exported;
        let overrides = self.overriding.contains(name);
        match commands.is_empty() && !overrides && !replaces {
            true => Exported::Text(value),
            false => Exported::Made { value, commands, overrides, replaces },
        }
    }

    /// Whether the make the build follows takes what is said of a target's exports as that of
    /// ODK 1.7 does: a target's lines, of which one says that the variable is exported to it or is
    /// not, leave that said where a line below gives the variable and says neither
    /// (`x: export V = 1`, then `x: V = 2`), and where none of them says it leave it to the lines
    /// for patterns. With that of the others the last line says it, with a word or without, and
    /// an environment has a value of the lines that export it.
    fn keeps_what_is_said_of_exports(&self) -> bool {
        self.may_follow_odk_1_7()
    }

    /// Whether the build may run as the image of ODK 1.7 runs one, whose make gives a command
    /// it runs for what that prints the environment of a recipe.
    fn may_follow_odk_1_7(&self) -> bool {
        let dir = || self.base_dir.as_deref().is_some_and(|dir| super::may_follow_odk_1_7(dir));
        *self.may_follow_odk_1_7.get_or_init(dir)
    }

    /// What the lines read so far export to `command`, which the line being read has run: each
    /// variable of theirs that it may read ([`super::robot::may_read`]), with its value there.
    /// Beside them, those they assign and do not export that it may read and does not name.
    /// Where the line gives a variable to a target, what the lines above give that one stands
    /// over what they give all.
    /// None of either is one whose value is `made_by_it`.
    /// Nothing in a build whose commands see none ([`MakeModel::may_follow_odk_1_7`]).
    #[allow(clippy::type_complexity)]
    fn exported_so_far(
        &self,
        command: &str,
        made_by_it: &std::collections::BTreeSet<String>,
    ) -> (std::collections::BTreeMap<String, crate::plan::Exported>, std::collections::BTreeMap<String, Variable>) {
        use crate::plan::Exported;
        if !self.may_follow_odk_1_7() {
            return Default::default();
        }
        let exports = self.exported_names();
        let own = self.own.borrow().clone();
        let mut assigned: std::collections::BTreeMap<String, Variable> = Default::default();
        let mut out: std::collections::BTreeMap<String, Exported> = Default::default();
        // The commands that make the value of a variable run in that environment too.
        let mut commands = vec![command.to_string()];
        while let Some(command) = commands.pop() {
            let is_new = |name: &&String| {
                !out.contains_key(*name) && !made_by_it.contains(*name) && super::robot::may_read(&command, name)
            };
            let names = self.withheld.iter().chain(self.vars.keys()).chain(own.keys()).filter(is_new);
            for name in names.cloned().collect::<std::collections::BTreeSet<String>>() {
                if let Some(of_the_target) = own.get(&name) {
                    if of_the_target.is_withheld() {
                        out.insert(name, Exported::Withheld(crate::plan::Withheld));
                        continue;
                    }
                    let mut captures = Captures::default();
                    let value = self.own_value(&name, &Autos::default(), 0).unwrap_or_default();
                    let value = self.written(&value, &mut captures, Some(""));
                    commands.extend(captures.commands.iter().map(|made_by| made_by.command.clone()));
                    let is_exported = of_the_target.is_exported() || self.exports_where_assigned(&name);
                    let exported = self.exported_as(&name, value, captures.commands, !is_exported);
                    out.insert(name, exported);
                    continue;
                }
                if self.withheld.contains(&name) && self.exports.get(&name) == Some(&false) {
                    out.insert(name, Exported::Withheld(crate::plan::Withheld));
                    continue;
                }
                // One with no value is the run's.
                if !self.vars.contains_key(&name) {
                    continue;
                }
                let is_exported = exports.contains(name.as_str());
                if !is_exported && !self.replaces_one_of_an_environment(&name, &exports) {
                    continue;
                }
                if !is_exported && !super::robot::names(&command, &name) {
                    assigned.insert(name.clone(), self.vars[&name].clone());
                    continue;
                }
                // No target is being built where the line stands.
                let (value, made_by) = self.value_in_an_environment(&name, &Autos::default());
                if crate::plan::listing::holds_stand_in(&value) {
                    self.refuse(format!(
                        "the variable `{name}` in the environment of `{}`, whose value is made of the names of the \
                         files a pattern names",
                        shown(&command)
                    ));
                    continue;
                }
                commands.extend(made_by.iter().map(|made_by| made_by.command.clone()));
                let exported = self.exported_as(&name, value, made_by, !is_exported);
                out.insert(name, exported);
            }
        }
        assigned.retain(|name, _| !out.contains_key(name));
        (out, assigned)
    }

    /// What the configuration exports to every recipe, where the commands it has run once see
    /// what stands above their lines, and nothing where they see none of it.
    fn exported_to_a_command(&self) -> Option<std::collections::BTreeMap<String, crate::plan::Exported>> {
        let runs_one = || self.named.borrow().iter().any(|named| named.message.is_none() && !named.chooses);
        (self.may_follow_odk_1_7() && runs_one()).then(|| {
            // What is refused of them is the plan's to say.
            let refused = self.uncarried.borrow().clone();
            let exported = self.exported();
            *self.uncarried.borrow_mut() = refused;
            exported
        })
    }

    /// What is in the environment of `command` otherwise than in a recipe's, which has what is
    /// `exported` at the end of the configuration
    /// ([`crate::plan::step::Capture::environment`]).
    fn exported_otherwise(
        &self,
        command: &NamedCommand,
        exported: &Option<std::collections::BTreeMap<String, crate::plan::Exported>>,
    ) -> std::collections::BTreeMap<String, Option<crate::plan::Exported>> {
        let Some(exported) = exported else { return Default::default() };
        let there = command.exported.iter().filter(|(name, value)| exported.get(*name) != Some(value));
        let commands = command.exported.values().flat_map(crate::plan::Exported::commands).map(|made_by| &made_by.command);
        let commands: Vec<&String> = commands.chain([&command.command]).collect();
        let below = exported.keys().filter(|name| !command.exported.contains_key(*name));
        // One the configuration gives no value has the run's in both.
        let below = below.filter(|name| self.vars.contains_key(*name) || self.withheld.contains(*name));
        let below = below.filter(|name| commands.iter().any(|command| super::robot::may_read(command, name)));
        let below = below.filter_map(|name| match command.assigned.get(name) {
            None => Some((name.clone(), None)),
            Some(variable) if self.vars.get(name) == Some(variable) && exported[name].replaces() => None,
            Some(variable) => {
                let mut captures = Captures::default();
                let value = self.written(&self.value_of(variable, &Autos::default(), 0), &mut captures, Some(""));
                Some((name.clone(), Some(self.exported_as(name, value, captures.commands, true))))
            }
        });
        there.map(|(name, value)| (name.clone(), Some(value.clone()))).chain(below).collect()
    }

    /// The variables whose value in the environment of a recipe is made of its
    /// target (`export AT = $@`).
    fn exports_of_the_target(&self) -> &std::collections::BTreeSet<String> {
        self.exports_of_the_target.get_or_init(|| {
            let autos = Autos::bound();
            let made_of_it = |name: &&str| {
                let var = &self.vars[*name];
                !var.simple && var.value.contains('$') && self.value_for_a_process(name, &autos).contains(NO_TARGET)
            };
            self.names_in_environments().into_iter().filter(made_of_it).map(str::to_string).collect()
        })
    }

    /// What the environment of the recipe of `target`, the target being read for,
    /// holds that no other's does ([`Step::Export`]): each variable
    /// exported with a value made of the target, which `autos` are bound for, and
    /// each a line gives the target a value of its own for that is exported, or that
    /// stands in the place of one the run's environment has. The commands that make one are
    /// stated with it: they run for each environment that has it.
    pub(super) fn own_exports(
        &self,
        target: &str,
        autos: &Autos,
    ) -> std::collections::BTreeMap<String, crate::plan::Exported> {
        use crate::plan::Exported;
        let mut own = self.own.borrow().clone();
        if self.keeps_what_is_said_of_exports() {
            // One a line for a pattern keeps to the target (`private`) is read by its recipe, and
            // the environment has what every target's has.
            own.retain(|_, own| !(own.of_patterns && own.how.private));
        }
        // What a command line gives a variable the target has a value of its own of is that value,
        // which no line for another target hides. A default of the target's is no such value.
        let of_a_command_line = |name: &str| {
            self.command_line_vars.contains(name) || matches!(self.assumed.get(name), Some(crate::plan::Case::Replaced(_)))
        };
        let keeps = self.keeps_what_is_said_of_exports();
        let is_replaced = |name: &str| of_a_command_line(name) && own.get(name).is_some_and(|own| !own.how.yields);
        let is_hidden = |name: &str| keeps && self.private.contains(name) && !is_replaced(name);
        // An `export` that names a variable only its targets are given a value of is of
        // those values.
        let exports = |name: &str| match self.vars.contains_key(name) {
            _ if is_hidden(name) => false,
            true => self.exports(name),
            false => self.exports_where_assigned(name),
        };
        let mut names = self.exports_of_the_target().clone();
        names.retain(|name| !is_hidden(name));
        // One that is made of a variable the target has a value of its own of is another here.
        let of_all = self.names_in_environments().into_iter().filter(|name| !is_hidden(name));
        let is_another = |name: &&str| own.keys().any(|own| own != name && self.made_of(name, own));
        names.extend(of_all.filter(is_another).map(str::to_string));
        if !own.is_empty() {
            // A make its recipe starts reads there each variable the configuration does
            // not assign.
            let starts_a_make =
                self.rule_for(target).is_some_and(|(rule, _)| rule.recipe.iter().any(|line| names_a_make(line)));
            let may_be_read = |name: &String| {
                let by_a_make = starts_a_make && (!self.vars.contains_key(name) || self.defaulted.contains(name));
                !is_hidden(name) && (self.reads_from_an_environment(name) || by_a_make)
            };
            let stated = |name: &String, own: &OwnVariable| {
                own.is_exported()
                    || own.is_withheld()
                    || exports(name)
                    || (may_be_read(name)
                        && self.exports.get(name) != Some(&false)
                        // A target's own value that a command line gives is in its processes, though a
                        // line for the targets has the variable exported no more.
                        && (!self.own_defaults.given_alone.contains(name) || of_a_command_line(name)))
            };
            names.extend(own.iter().filter(|(name, own)| stated(name, own)).map(|(name, _)| name.clone()));
        }
        // One that the lines for patterns export, and neither the target's own nor the
        // configuration does, is in its processes as those lines give it. What a command
        // line gives is over both. A variable the run's environment has is exported, so there
        // the target's own value is.
        let by_patterns = |name: &String| {
            let own = own.get(name).filter(|own| !own.is_exported() && !exports(name))?;
            own.exported_by_patterns.as_ref()
        };
        for name in own.keys().filter(|name| by_patterns(name).is_some()) {
            names.insert(name.clone());
            self.hold_in_environment(name, crate::plan::HeldInEnvironment::Value);
        }
        // What a command line gives one of these stands in the environment by
        // itself, so stating it asks nothing of the run.
        let read = self.own_read.borrow().clone();
        let exported = names.into_iter().map(|name| {
            self.ask(&name);
            let of_its_own = own.get(&name);
            if of_its_own.is_some_and(OwnVariable::is_withheld) {
                return (name, Exported::Withheld(crate::plan::Withheld));
            }
            let value = match (by_patterns(&name), of_its_own) {
                (Some(of_patterns), _) => self.as_the_lines_give_it(&name, of_patterns, autos, 0),
                (None, Some(_)) => self.own_value(&name, autos, 0).unwrap_or_default(),
                (None, None) => self.value_for_a_process(&name, autos),
            };
            let mut captures = Captures::default();
            let value = self.written(&value, &mut captures, Some(target));
            let commands = captures.commands;
            let is_of_patterns = by_patterns(&name).is_some();
            let overrides = of_its_own.map_or(self.overriding.contains(&name), |own| own.how.overriding);
            let replaces = !of_its_own.is_some_and(OwnVariable::is_exported) && !exports(&name);
            let (overrides, replaces) = (overrides && !is_of_patterns, replaces && !is_of_patterns);
            let exported = match overrides || replaces || !commands.is_empty() {
                false => Exported::Text(value),
                true => Exported::Made { value, commands, overrides, replaces },
            };
            (name, exported)
        });
        let exported = exported.collect();
        *self.own_read.borrow_mut() = read;
        exported
    }

    /// The value of each variable [`MakeModel::exported`] states one of, as text, for a
    /// reader that only looks at what it holds.
    pub(super) fn exported_text(&self) -> Vec<String> {
        let autos = Autos::bound();
        let names = self.names_in_environments();
        names.iter().map(|name| self.at_defaults(&self.value_of(&self.vars[*name], &autos, 0))).collect()
    }

    /// The variables the configuration assigns that the build reads, each
    /// with the value the plan is written under ([`crate::plan::Plan::assigned`]).
    /// One the configuration assigns and nothing reads is none of the
    /// build's: whatever a run names it as changes nothing.
    ///
    /// A switch, a parameter and an input of every run are declared as what
    /// they are and are none of these. A variable read where it is not assigned
    /// — before its assignment, or under a switch that leaves the assignment
    /// out — is a parameter there and one of these elsewhere. A value made of
    /// what a command prints, of the files a pattern names, of the run's version
    /// or clock, of the target being built, or of several lines, is none a
    /// command line spells.
    pub fn assigned(&self) -> std::collections::BTreeMap<String, Option<String>> {
        self.assigned_among(&|_| true)
    }

    /// Whether the variable `name` is, to a plan, the same kind of thing in this
    /// resolution as in `other`: a default a run may replace, a variable a conditional
    /// tests, or neither.
    pub(super) fn declares_as(&self, other: &MakeModel, name: &str) -> bool {
        self.defaulted.contains(name) == other.defaulted.contains(name)
            && self.cond_vars.contains_key(name) == other.cond_vars.contains_key(name)
    }

    /// Those of [`MakeModel::assigned`] that `wanted` says.
    pub(super) fn assigned_among(&self, wanted: &dyn Fn(&str) -> bool) -> std::collections::BTreeMap<String, Option<String>> {
        let autos = Autos::bound();
        let names: Vec<String> = self.reads.borrow().iter().filter(|name| wanted(name)).cloned().collect();
        let mut out = std::collections::BTreeMap::new();
        for name in names {
            let declared_otherwise = !crate::plan::is_parameter_name(&name)
                || Self::is_run_input(&name)
                || self.defaulted.contains(&name)
                || self.settled.contains(&name)
                || self.recipe_only.contains(&name);
            if declared_otherwise {
                continue;
            }
            // One this resolution does not assign is read from the run here.
            let Some(var) = self.vars.get(&name) else { continue };
            // One a conditional tests has the value it had there, but where a line below gives
            // it another.
            if let Some(tested) = self.cond_vars.get(&name) {
                let is_text = |value: &str| !holds_command(value) && !value.contains('$');
                let in_the_end = self.met_by(|| self.read_bare(|| self.value_of(var, &autos, 0))).0;
                if !is_text(tested) || !is_text(&in_the_end) || tested.trim() == in_the_end.trim() {
                    continue;
                }
            }
            if self.defined_by_their_text.contains(&name) {
                continue;
            }
            // Of one no plan can say the value of, each recipe that reads it says so.
            // What one that a line calls comes to is made of the arguments.
            if self.takes_arguments(&name) {
                out.insert(name, None);
                continue;
            }
            let read = || self.value_of(var, &autos, 0);
            let is_left_with_a_blank = self.left_with_a_blank.borrow().contains(&name);
            // What the value prints is printed by the lines that read it.
            let prints = self.messages.replace(Some(Vec::new()));
            let (value, met) = self.met_by(|| match is_left_with_a_blank {
                true => self.stated_with_its_blank(&read()),
                false => self.stated_value(&self.read_bare(read)),
            });
            let prints = !self.messages.replace(prints).unwrap_or_default().is_empty();
            let value = value.filter(|_| met.unstated.is_empty() && met.stops_with.is_none() && !prints);
            out.insert(name, value);
        }
        out.extend(self.defined_by_their_text.iter().filter(|name| wanted(name)).map(|name| (name.clone(), None)));
        // The goal is one where something reads it, with the value it has everywhere it
        // is read. One the configuration keeps from a command line is another.
        let goals = self.goals_read.borrow();
        if (!goals.is_empty() || self.overriding.contains(crate::plan::DEFAULT_GOAL)) && wanted(crate::plan::DEFAULT_GOAL) {
            let everywhere = self.default_goal().filter(|goal| goals.iter().all(|read| read == goal));
            out.insert(crate::plan::DEFAULT_GOAL.to_string(), everywhere);
        }
        // One a recipe assigns holds that in the recipe, and would hold a command
        // line's in its place. Of one that passes between recipes each target says so.
        let by_recipes = self.by_recipes.borrow();
        for name in by_recipes.yield_to_a_command_line.iter().filter(|name| !self.handed.contains_key(*name)) {
            let declared_otherwise =
                !crate::plan::is_parameter_name(name) || Self::is_run_input(name) || self.cond_vars.contains_key(name);
            if !declared_otherwise {
                out.insert(name.clone(), None);
            }
        }
        out
    }

    /// The recipe line `expanded` of `target` with each parameter that is a
    /// whole word of a step owlmake runs itself at its default: any such word
    /// of an ontology command (`ontology` says whether a line is one) but in a
    /// test, whose steps only owlmake runs, and of another line the words its steps, as
    /// `read` makes them, take as they stand. A line its shell reads whole
    /// keeps every parameter.
    fn word_parameters_fixed(
        &self,
        expanded: &str,
        target: &str,
        read: &dyn Fn(&str) -> Vec<Step>,
        ontology: &dyn Fn(&str) -> bool,
    ) -> String {
        let mut text = expanded.to_string();
        if !pieces(expanded).iter().any(|p| matches!(p, Piece::Held(h) if h.kind.is_the_runs())) {
            return text;
        }
        let mut parked = self.park_as(&text, target, Listed::Words);
        if ontology(&parked.line) {
            if let Some(fixed) = self.with_word_parameters_fixed(target, &text, &parked, None, &read(&parked.line)) {
                text = fixed;
                parked = self.park_as(&text, target, Listed::Words);
            }
        }
        let steps = read(&parked.line);
        if !(parked.runs_backticks() || parked.needs_its_shell(&steps, ontology(&parked.line))) {
            if let Some(fixed) = self.with_word_parameters_fixed(target, &text, &parked, Some(&steps), &steps) {
                text = fixed;
            }
        }
        text
    }

    /// The line `expanded`, which `parked` was read from, with each parameter
    /// that is a whole word of a step owlmake runs itself at its default, when
    /// it holds one:
    /// every such word of the line, or, given the `steps` read from the line,
    /// the ones that stand in text a step takes as it stands.
    ///
    /// Such a step is made of the words of its line. A parameter inside a
    /// word leaves the word a word whatever its value; one that is a word by
    /// itself decides whether the word is there at all, and so which words
    /// the step has.
    ///
    /// One that says how an ontology command does its work (`report --fail-on $(LEVEL)`)
    /// stays: the option takes one word, and a run that gives none or several is refused.
    /// So does the file a list left to a run names ([`MakeModel::names_the_file_of_a_list`]),
    /// where the command reads it, or a shell the whole line.
    ///
    /// What another recipe gives a variable is known when the target is made. A word
    /// that is such a variable alone stays where it is text of a step `read` makes: the
    /// target is made where the value is one word there, and fails where it is none or
    /// several ([`crate::spec::bind_given_variables`]).
    fn with_word_parameters_fixed(
        &self,
        target: &str,
        expanded: &str,
        parked: &Parked,
        steps: Option<&[Step]>,
        read: &[Step],
    ) -> Option<String> {
        let word = |n: usize| {
            let (held, _) = &parked.held[n];
            let is_a_file = held.kind == HeldKind::Param && self.is_a_file_needed(&crate::plan::param_ref(&held.key));
            held.kind.is_the_runs() && held.key != CURDIR && parked.alone[n] && !is_a_file
        };
        let one_word = |text: &str| !text.contains(|c| crate::spec::read_as_more(c, true, ""));
        let mut stays: Vec<bool> = (0..parked.held.len())
            .map(|n| word(n) && parked.held[n].0.kind == HeldKind::Given && one_word(&self.at_defaults(&parked.held[n].0.command)))
            .collect();
        let (mut stands, mut names_a_file) = (vec![0; parked.held.len()], vec![0; parked.held.len()]);
        let _ = crate::spec::rewrite_step_strings(read, &mut |position, field, text| {
            for n in (0..stays.len()).filter(|n| text.contains(&parked_word(*n))) {
                stands[n] += 1;
                let is_the_file = is_a_file_read(position, field) && text == parked_word(n);
                names_a_file[n] += usize::from(is_the_file || position == crate::spec::StepText::ShellLine);
                stays[n] &= position == crate::spec::StepText::Data;
            }
            Ok(None)
        });
        for n in (0..stays.len()).filter(|n| word(*n) && stands[*n] > 0 && parked.held[*n].0.kind == HeldKind::Param) {
            let name = &parked.held[n].0.key;
            stays[n] = (names_a_file[n] == stands[n] && self.names_the_file_of_a_list(name))
                || (super::robot::settings_that_are(read, &parked_word(n)) == stands[n]
                    && is_one_word_of_a_command(&self.default_of(name)));
        }
        let stands: Vec<bool> = stands.into_iter().map(|places| places > 0).collect();
        let word = |n: usize| word(n) && !(stays[n] && stands[n]);
        let mut fixed = vec![false; parked.held.len()];
        match steps {
            None => {
                // A test is its shell's to run, whatever the commands beside it are:
                // `if [ $(MIR) = true ]; then curl … && robot …; fi`.
                let in_a_test = |n: usize| stands_in_tests(&parked.line, &parked_word(n));
                (0..fixed.len()).for_each(|n| fixed[n] = word(n) && !in_a_test(n));
            }
            Some(steps) => {
                // The address of a fetch is one word whatever a run gives it:
                // an empty one is a fetch that fails, as its tool's would. Not
                // where the default is more than an address, an option before
                // it, say.
                let address = |n: usize| {
                    let (held, _) = &parked.held[n];
                    let default = match held.kind {
                        HeldKind::Given => self.at_defaults(&held.command),
                        _ => self.default_of(&held.key),
                    };
                    !default.contains(|c| crate::spec::read_as_more(c, true, "url"))
                };
                let _ = crate::spec::rewrite_step_strings(steps, &mut |position, field, text| {
                    if position == crate::spec::StepText::Data {
                        for n in 0..parked.held.len() {
                            fixed[n] |= word(n) && text.contains(&parked_word(n)) && !(field == "url" && address(n));
                        }
                    }
                    Ok(None)
                });
            }
        }
        if !fixed.contains(&true) {
            return None;
        }
        // Everything else the line holds stays held, as it was: the pieces
        // are met in the order the parked line numbers them.
        let mut line = String::with_capacity(expanded.len());
        let mut n = 0;
        for piece in pieces(expanded) {
            match piece {
                Piece::Text(t) => line.push_str(t),
                Piece::Held(h) if h.kind == HeldKind::Computed => line.push_str(&hold(h.kind, &h.key, &h.command)),
                Piece::Held(h) => {
                    if fixed[n] {
                        let why = || super::gate::Structural::step_words(target);
                        line.push_str(&self.settle_parameters(&hold(h.kind, &h.key, &h.command), &why));
                    } else {
                        line.push_str(&hold(h.kind, &h.key, &h.command));
                    }
                    n += 1;
                }
            }
        }
        Some(line)
    }
}
