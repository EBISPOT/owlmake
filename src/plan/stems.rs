//! Targets a plan states once for every name of one shape.
//!
//! A pattern target is a target whose name holds [`STEM`] where any text may
//! stand: `diffr-{stem}` is the target `diffr-uberon.owl` and the target
//! `diffr-human-view.obo`, and every other name that opens with `diffr-`.
//! What it needs and what its steps do hold the same word wherever they hold
//! that text, so the target made for one name is the pattern target with that
//! name's text in place of the word, in every text it has ([`made_for`]). What it
//! computes from that text it states beside them ([`super::stem_values`]).
//!
//! A pattern target whose name has no `/` is one for the names of its shape in
//! every folder: `diffr-{stem}` is the target `reports/diffr-x` too. The folder
//! stands in front of the target's name and of each name it needs that holds
//! the text, wherever its steps name them, and the text itself is then the
//! folder and what follows it ([`Stem`]).
//!
//! A plan holds them in [`Plan::pattern_targets`], in the order the build
//! defines them. A run that names a target the plan states nowhere else
//! builds it from them ([`add_targets_for`]), choosing as make chooses a
//! pattern rule for a name:
//!
//! * a pattern target applies to a name it fits only where each prerequisite
//!   it gives that name is there to build from — a file the repository
//!   holds, a target of the plan, a name a target of the plan needs, a path
//!   owlmake builds itself — or, failing that, is a name another pattern
//!   target builds in turn, no pattern target used twice on the way;
//! * of those that apply, the one whose stem is the shortest is used, and of
//!   those with stems of one length, the first.
//!
//! A target made only to build another from is an intermediate of that
//! chain: it is built only when the target that needs it is out of date, and
//! it is removed once the chain is done unless the pattern target it was made
//! from is kept ([`Plan::transient_targets`]). Of the files one recipe makes together,
//! the first the run comes to is one and the others are kept.
//!
//! A plan also states, each as a target of its own, the targets its build asks for
//! by name and a pattern target makes, as the first pattern target the name fits
//! makes it. Whether there is a rule for one of those, and whether it is that one,
//! is the same question, and it too is put to the tree when a build runs
//! ([`PatternMade`], [`choose_for_the_files`]). So no name the build asks for is
//! missing from a plan, whatever files there were when it was written.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};

use super::stem_values::{self, StemValue};
use super::step::Step;
use super::{ArtefactPlan, Branch, OwnRule, Plan};

/// What a plan writes where the text a pattern target stands for goes.
pub const STEM: &str = "{stem}";

/// What stands for the text while the build configuration is planned: one
/// character no name, command or path is written with, so that the planner
/// reads a pattern target's name as it reads any other name. A plan writes
/// [`STEM`] in its place ([`spelled`]).
pub const MARK: &str = "\u{F8F0}";

/// Whether `text` holds the text of a pattern target's name.
pub fn holds_stem(text: &str) -> bool {
    text.contains(STEM)
}

/// `text` as a plan writes it: [`STEM`] where the planner held [`MARK`], and the
/// reference to a value where it held that ([`stem_values::mark`]).
pub fn spelled(text: &str) -> String {
    stem_values::spelled_values(&text.replace(MARK, STEM), &stem_values::reference)
}

/// What a pattern stands for in a name of its shape.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stem {
    /// The folder of the name, with the `/` that ends it, where the pattern
    /// has none: it is matched against what follows. Empty otherwise.
    pub folder: String,
    /// The text that stands where the pattern's word does.
    pub text: String,
}

/// `pattern` around the word `any`: `%` in a rule, [`STEM`] in a plan.
fn around<'p>(pattern: &'p str, any: &str) -> Option<(&'p str, &'p str)> {
    match any {
        "%" => crate::plan::around_the_percent(pattern),
        _ => pattern.split_once(any),
    }
}

impl Stem {
    /// The stem of `name` under `pattern`, in which `any` is the word any text
    /// stands for: `%` in a rule, [`STEM`] in a plan. The text is what is left
    /// once the text around the word is taken off each end, and is never empty.
    pub fn of(pattern: &str, any: &str, name: &str) -> Option<Stem> {
        // Asked of every pattern for every name, and most end another way.
        let last = |text: &str| text.bytes().next_back();
        if last(pattern) != last(any) && last(pattern) != last(name) {
            return None;
        }
        let (opens, closes) = around(pattern, any)?;
        let within = if pattern.contains('/') { 0 } else { name.rfind('/').map_or(0, |slash| slash + 1) };
        let (folder, last) = name.split_at(within);
        let fits = last.len() > opens.len() + closes.len() && last.starts_with(opens) && last.ends_with(closes);
        fits.then(|| Stem {
            folder: folder.to_string(),
            text: last[opens.len()..last.len() - closes.len()].to_string(),
        })
    }

    /// Whether `name` fits `pattern` by its last part alone, the pattern being
    /// one for names in no folder: `sub/diffr-x` and `diffr-%`.
    pub fn by_the_last_part(pattern: &str, any: &str, name: &str) -> bool {
        !pattern.starts_with(any) && Stem::of(pattern, any, name).is_some_and(|stem| !stem.folder.is_empty())
    }

    /// The whole of it: the folder and the text. Its length is what decides
    /// between two patterns a name fits, and it is what a rule's `$*` gives.
    pub fn whole(&self) -> String {
        format!("{}{}", self.folder, self.text)
    }

    /// The name `pattern`, a prerequisite, gives for it: the text in place of
    /// the word `any`, and the folder in front. One without the word is a name.
    pub fn names(&self, pattern: &str, any: &str) -> String {
        match around(pattern, any) {
            Some((opens, closes)) => format!("{}{opens}{}{closes}", self.folder, self.text),
            None => pattern.to_string(),
        }
    }
}

/// The target `pattern` makes for `stem`: every text of it with the stem's
/// where [`STEM`] stands, and the folder in front of each name that holds it; what it
/// computes from the text ([`ArtefactPlan::stem_values`]) worked out, and put where the
/// target refers to it. For the stem [`MARK`], which stands for any text, those stay
/// stated.
///
/// One of the names `pattern` needs for every name may be the target's own
/// (`{stem}.y` that needs `a.y`, for `a.y`). A target is not made from itself, and
/// the steps `pattern` states read that name, so there are none to state for it
/// here: the plan states such a target itself where its build names it.
///
/// Two of them may be one file (`a.in` and `{stem}.in`, for `a`), which the target
/// needs once. Steps that name both may read a list of what the target needs,
/// where the file stands once, or each for itself: there are none to state either.
pub fn made_for(pattern: &ArtefactPlan, stem: &Stem) -> Result<ArtefactPlan> {
    let mut made = made_one_way(&ArtefactPlan { branches: Vec::new(), ..pattern.clone() }, stem)?;
    for branch in &pattern.branches {
        let mut there = ArtefactPlan { branches: Vec::new(), ..pattern.clone() };
        there.take(branch.clone());
        made.branches.push(Branch::of(branch.of.clone(), &made_one_way(&there, stem)?));
    }
    Ok(made)
}

/// What a text of `pattern` is for the name of `stem`, but for the values it refers to.
fn text_for<'p>(pattern: &'p ArtefactPlan, stem: &'p Stem) -> impl Fn(&str) -> String + 'p {
    let mut names: Vec<&str> = std::iter::once(&pattern.target)
        .chain(&pattern.needs)
        .map(String::as_str)
        .filter(|name| holds_stem(name))
        .collect();
    // Where one name is part of another, the longer is the one that is meant.
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    move |text: &str| {
        // Each of the names holds the text.
        if !text.contains(STEM) {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(next) = rest.chars().next() {
            let named = names.iter().find(|name| rest.starts_with(**name)).copied();
            let (made, read) = match named.or_else(|| rest.starts_with(STEM).then_some(STEM)) {
                Some(held) => (stem.names(held, STEM), held.len()),
                None => (next.to_string(), next.len_utf8()),
            };
            out.push_str(&made);
            rest = &rest[read..];
        }
        out
    }
}

/// `pattern`, a pattern target with no branches, in a run that gives each variable it looks
/// up for the name of `stem`, and says nothing of, the value `given`.
pub(crate) fn given_for(pattern: &ArtefactPlan, stem: &Stem, given: &str) -> ArtefactPlan {
    let of_the_name = text_for(pattern, stem);
    let mut stated = pattern.stem_values.clone();
    let mut values: Vec<String> = Vec::new();
    for value in &mut stated {
        let mut here = value.read(&|text| stem_values::put_in(&of_the_name(text), &values));
        if let (StemValue::LookUp { of, values: said, .. }, StemValue::LookUp { values: all, .. }) = (&mut here, &mut *value) {
            if !of.is_empty() && !said.contains_key(of) {
                said.insert(of.clone(), given.to_string());
                all.insert(of.clone(), given.to_string());
            }
        }
        values.push(here.worked_out());
    }
    ArtefactPlan { stem_values: stated, ..pattern.clone() }
}

/// [`made_for`], of a pattern target that has no branches.
fn made_one_way(pattern: &ArtefactPlan, stem: &Stem) -> Result<ArtefactPlan> {
    let of_the_name = text_for(pattern, stem);
    let mut values: Vec<String> = Vec::new();
    let mut stated: Vec<StemValue> = pattern.stem_values.clone();
    if stem.text != MARK {
        for value in stated.drain(..) {
            values.push(value.read(&|text| stem_values::put_in(&of_the_name(text), &values)).worked_out());
        }
    }
    let read = |text: &str| stem_values::put_in(&of_the_name(text), &values);
    let words = |text: &str| -> Option<Vec<String>> {
        let value = values.get(stem_values::sole_reference(text)?.checked_sub(1)?)?;
        Some(value.split_whitespace().map(str::to_string).collect())
    };
    let mut made = retext(&ArtefactPlan { stem_values: stated, ..pattern.clone() }, &read, &words)?;
    // A file a value names may be one the target needs besides: it needs it once, and as an
    // order-only one where it is no other.
    if !values.is_empty() {
        let is_normal = |name: &&String| !pattern.order_only.contains(*name);
        let names = pattern.needs.iter().filter(is_normal);
        let mut normal: HashSet<String> = names.flat_map(|name| words(name).unwrap_or_else(|| vec![read(name)])).collect();
        let mut seen = HashSet::new();
        made.needs.retain(|name| seen.insert(name.clone()));
        made.order_only.retain(|name| normal.insert(name.clone()));
    }
    // What it is made from is computed for some names and nothing for others.
    made.input = made.input.filter(|input| !input.is_empty() && *input != made.target);
    if pattern.needs.contains(&made.target) && !is_refused(pattern) && names_in_steps(&pattern.steps, &made.target) {
        made.steps = vec![Step::Refused {
            message: format!(
                "`{0}` is made from `{0}` by `{1}`, whose steps read it: the plan states them for the other names \
                 of that shape",
                made.target, pattern.target
            ),
        }];
        made.gaps.clear();
    }
    let of_steps = |steps: &[Step], file: String, first: &str, second: &str| -> Option<Vec<Step>> {
        (!is_refused(pattern) && names_in_steps(steps, first) && names_in_steps(steps, second)).then(|| {
            vec![Step::Refused {
                message: format!(
                    "`{}` is made by `{}`, which needs `{first}` and `{second}`, and for it both are `{file}`, which \
                     it needs once: the plan states the steps for names where they are two files",
                    made.target, pattern.target
                ),
            }]
        })
    };
    let steps = needed_once(&mut made.needs, &mut made.order_only, &pattern.needs, &pattern.order_only, stem)
        .and_then(|(file, first, second)| of_steps(&pattern.steps, file, first, second));
    if let Some(steps) = steps {
        made.steps = steps;
        made.gaps.clear();
    }
    // Which names a pattern target is used for is no fact about one of them. The stem
    // [`MARK`] stands for them all.
    if stem.text != MARK {
        (made.terminal, made.only_for, made.made_with, made.not_for) = (false, None, Vec::new(), Vec::new());
    }
    Ok(made)
}

/// Name each file once among what the target made for `stem` needs: at the place
/// its pattern target, which needs `by`, gives it first, and as an order-only one
/// (one of `by_order_only`) where it is no other. Gives the first two names of
/// `by` that are one file for `stem`, after that file.
fn needed_once<'a>(
    needs: &mut Vec<String>,
    order_only: &mut Vec<String>,
    by: &'a [String],
    by_order_only: &[String],
    stem: &Stem,
) -> Option<(String, &'a str, &'a str)> {
    let mut named: HashMap<String, &str> = HashMap::new();
    let mut normal: HashSet<String> = HashSet::new();
    let mut twice = None;
    for name in by {
        let file = stem.names(name, STEM);
        if !by_order_only.contains(name) {
            normal.insert(file.clone());
        }
        match named.get(&file) {
            Some(first) => twice = twice.or(Some((file, *first, name.as_str()))),
            None => {
                named.insert(file, name);
            }
        }
    }
    twice.as_ref()?;
    let mut seen = HashSet::new();
    needs.retain(|name| seen.insert(name.clone()));
    seen = normal;
    order_only.retain(|name| seen.insert(name.clone()));
    twice
}

/// Whether one of `steps` holds `name` as a word: a file it reads or writes, or
/// one of a command's.
fn names_in_steps(steps: &[Step], name: &str) -> bool {
    let part_of_a_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | '/' | '{' | '}');
    let holds = |text: &str| {
        text.match_indices(name).any(|(at, _)| {
            !text[..at].ends_with(part_of_a_name) && !text[at + name.len()..].starts_with(part_of_a_name)
        })
    };
    let found = std::cell::Cell::new(false);
    let steps: Vec<crate::spec::StepSpec> = steps.iter().map(crate::spec::StepSpec::from_step).collect();
    let mut steps = serde_json::to_value(steps).unwrap_or_default();
    let read = |text: &str| {
        found.set(found.get() || holds(text));
        String::new()
    };
    read_in(&mut steps, &read, &|_| None);
    found.get()
}

/// The pattern target the planner held as `planned`, with [`MARK`] where its
/// text stands, as a plan writes it.
pub fn spelled_target(planned: &ArtefactPlan) -> Result<ArtefactPlan> {
    retext(planned, &spelled, &|_| None)
}

/// `planned`, a pattern target the planner made, with those of the values computed
/// for it (`stem_values`) that it refers to, itself or through another, in the order
/// they were computed.
pub(crate) fn with_the_values_it_has(planned: ArtefactPlan, computed: Vec<StemValue>) -> Result<ArtefactPlan> {
    let (planned, computed) = told_by_hand(planned, computed)?;
    let referred = std::cell::RefCell::new(std::collections::BTreeSet::new());
    let find = |text: &str| {
        referred.borrow_mut().extend(stem_values::values_in(text));
        text.to_string()
    };
    retext(&planned, &find, &|_| None)?;
    // Each is made of those before it.
    for (n, value) in computed.iter().enumerate().rev() {
        if referred.borrow().contains(&(n + 1)) {
            value.read(&find);
        }
    }
    let referred: Vec<usize> = referred.into_inner().into_iter().collect();
    let numbered = |text: &str| {
        stem_values::spelled_values(text, &|n| {
            stem_values::mark(1 + referred.iter().position(|m| *m == n).expect("a value referred to")).to_string()
        })
    };
    let stem_values = referred.iter().map(|n| computed[n - 1].read(&numbered)).collect();
    Ok(ArtefactPlan { stem_values, ..retext(&planned, &numbered, &|_| None)? })
}

/// `planned` and what was computed for it, with [`MARK`] wherever `$*` gave the text but in
/// a name that is spelled by hand ([`stem_values::told_from_names`]).
fn told_by_hand(planned: ArtefactPlan, computed: Vec<StemValue>) -> Result<(ArtefactPlan, Vec<StemValue>)> {
    if !matches!(computed.first(), Some(StemValue::AsItIs { .. })) {
        return Ok((planned, computed));
    }
    let given = stem_values::mark(1);
    // What a prerequisite spells by hand is a name in no folder but its own. Where the text
    // is what it begins with, the two are one.
    let as_a_name = |name: &String| match name.starts_with(given) {
        true => name.replace(given, MARK),
        false => name.clone(),
    };
    let needs: Vec<String> = planned.needs.iter().map(as_a_name).collect();
    let order_only: Vec<String> = planned.order_only.iter().map(as_a_name).collect();
    let input = planned.input.as_ref().map(as_a_name);
    let names = std::iter::once(&planned.target).chain(&needs);
    // A name that begins with the text is the same in either way.
    let mut names: Vec<String> =
        names.filter(|name| name.contains(MARK) && !name.starts_with(MARK) && !name.contains(given)).cloned().collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let told = |text: &str| stem_values::told_from_names(text, &names);
    let values = computed.iter().map(|value| value.read(&told)).collect();
    let planned = retext(&planned, &told, &|_| None)?;
    Ok((ArtefactPlan { needs, order_only, input, ..planned }, values))
}

/// `target` with what `read` makes of every text it has, as a plan states it
/// and reads it back; an element of a list for which `words` gives some is those.
fn retext(
    target: &ArtefactPlan,
    read: &dyn Fn(&str) -> String,
    words: &dyn Fn(&str) -> Option<Vec<String>>,
) -> Result<ArtefactPlan> {
    let mut value = serde_json::to_value(crate::spec::ArtefactSpec::from_plan(target))
        .context("internal: a pattern target did not serialize")?;
    read_in(&mut value, read, words);
    let made: crate::spec::ArtefactSpec = serde_json::from_value(value)
        .with_context(|| format!("internal: a target made from `{}` did not read back", target.target))?;
    Ok(made.into_plan())
}

fn read_in(
    value: &mut serde_json::Value,
    read: &dyn Fn(&str) -> String,
    words: &dyn Fn(&str) -> Option<Vec<String>>,
) {
    use serde_json::Value;
    match value {
        Value::String(text) => *text = read(text),
        Value::Array(items) => {
            let elements = std::mem::take(items).into_iter().flat_map(|mut item| match item.as_str().and_then(words) {
                Some(words) => words.into_iter().map(Value::String).collect(),
                None => {
                    read_in(&mut item, read, words);
                    vec![item]
                }
            });
            *items = elements.collect();
        }
        Value::Object(fields) => fields.values_mut().for_each(|v| read_in(v, read, words)),
        _ => {}
    }
}

/// Add to `plan` the targets that build `goal` from its pattern targets: the
/// target made for `goal`, and before it each intermediate made to build it
/// from. `dir` is the directory the build runs in, which the repository's
/// files are named from. What one of these needs and is there may be older than
/// what a pattern target makes it from, so that is a target of the build too,
/// looked for as a goal is.
///
/// Returns the names added, or `None` where no pattern target builds `goal`
/// and the plan is as it was. A name the plan already holds a target for,
/// whether or not it has a rule, is the plan's to build and gets none, and no
/// pattern target is for a phony name. `goals` is what the run was asked for by
/// name ([`PatternMade::of`]).
pub fn add_targets_for(plan: &mut Plan, goal: &str, goals: &[String], dir: &Path) -> Result<Option<Vec<String>>> {
    if target_of(plan, goal).is_some() || plan.is_phony(goal) || fits(&plan.pattern_targets, goal).is_empty() {
        return Ok(None);
    }
    let known = PatternMade::of(plan, HashSet::new(), goals)?;
    let mut made: Vec<(ArtefactPlan, usize)> = Vec::new();
    if !(Search { plan, dir, known: &known }).makes(goal, &mut Vec::new(), &mut made)? {
        return Ok(None);
    }
    let mut names: Vec<String> = made.iter().map(|(target, _)| target.target.clone()).collect();
    for (target, from) in made {
        // One the plan states is made of the files there are where the run settles that of
        // each target it states ([`choose_for_the_files`]).
        if target_of(plan, &target.target).is_some() {
            continue;
        }
        // The target that was asked for is a goal, never an intermediate.
        let intermediate = target.target != goal;
        add(plan, target, from, intermediate);
    }
    names.extend(add_files_needed(plan, &names, goals, dir)?);
    Ok(Some(names))
}

/// Add to `plan` the targets that make again, from its pattern targets, the files
/// that are there and that the targets `names`, made in this run, need. Returns the
/// names added.
fn add_files_needed(plan: &mut Plan, names: &[String], goals: &[String], dir: &Path) -> Result<Vec<String>> {
    let needs: Vec<String> = names.iter().filter_map(|n| target_of(plan, n)).flat_map(|t| t.needs.clone()).collect();
    let mut added = Vec::new();
    for need in needs {
        if !built_otherwise(plan, &need) && dir.join(&need).exists() {
            added.extend(add_targets_for(plan, &need, goals, dir)?.into_iter().flatten());
        }
    }
    Ok(added)
}

/// Give each pattern target of `plan` the rule it has in this run, or none, where `on`
/// says which switches the run turns on. A name is made from the pattern targets there
/// are, so this comes before any name is looked for. A switch whose value one of them says
/// something of keeps none of the files of that name. Asked again of the same plan, it
/// changes nothing.
pub fn take_switched(plan: &mut Plan, on: &dyn Fn(&Plan, &str) -> bool) {
    let mut targets = std::mem::take(&mut plan.pattern_targets);
    let mut said: Vec<(String, String)> = Vec::new();
    for target in &mut targets {
        let on = |flag: &str| on(plan, flag);
        let stated = super::stated_under(&target.branches, &on).into_iter().filter(|_| target.only_for.is_none());
        said.extend(stated.map(|flag| (flag.to_string(), target.target.clone())));
        if let Some(branch) = super::chosen_by_switches(&target.branches, |b| &b.of, &on).cloned() {
            target.take(branch);
        }
    }
    for (flag, target) in said {
        plan.refresh_groups.iter_mut().filter(|g| g.flag == flag).for_each(|g| g.targets.retain(|t| *t != target));
    }
    plan.pattern_targets = targets;
    // A target made from one of them is kept where it is.
    let mut transient = std::mem::take(&mut plan.transient_targets);
    super::take_transient_cases(&mut transient, &plan.transient_target_cases, &|flag| on(plan, flag));
    plan.transient_targets = transient;
}

/// Add `target`, which the pattern target at `from` made.
fn add(plan: &mut Plan, mut target: ArtefactPlan, from: usize, intermediate: bool) {
    let pattern = plan.pattern_targets[from].target.clone();
    // One the plan has by its own name among the files it does not keep, a line names
    // (`.INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard *.x))`).
    let intermediate = intermediate && !plan.transient_targets.contains(&target.target);
    // Whichever of the pattern target's rules this run has made it.
    target.intermediate = intermediate;
    target.branches.iter_mut().for_each(|branch| branch.intermediate = intermediate);
    if intermediate && plan.transient_targets.contains(&pattern) {
        plan.transient_targets.push(target.target.clone());
    }
    // A switch that covers the pattern target covers each target made from it.
    for group in plan.refresh_groups.iter_mut().filter(|g| g.targets.contains(&pattern)) {
        group.targets.push(target.target.clone());
    }
    plan.prerequisites.push(target);
}

/// Settle which pattern target makes each target of `plan` that one makes, for
/// the files there are under `dir` and the switches of the run: `ruleless` is what
/// a switch leaves the run no rule for, and `goals` what it was asked for by name
/// ([`PatternMade::of`]).
///
/// A plan states such a target as the first pattern target its name fits makes
/// it. That one is passed over where what it needs is not there, or has to be
/// made by a pattern target in turn while a later one needs nothing that is not
/// there: the target is then what the later one makes, and what that needs is
/// added with it. Where none can be used the target stands as the plan states
/// it, and the build says what is missing ([`PatternMade::missing_for`]). One
/// that `is_refused` is never taken in place of a target the plan states. A target
/// with a rule of its own beside it ([`ArtefactPlan::own_rule`]) needs what that
/// gives whichever makes it, and is that rule alone where none can be used.
///
/// Two that the run has make a name from the same files are one rule given twice
/// ([`given_again`]): the later makes what either would, in its own place, and the
/// plan is left with that one alone.
///
/// A name a target needs and the plan has no target for is made where a pattern
/// target makes it, as a goal is.
pub fn choose_for_the_files(plan: &mut Plan, dir: &Path, ruleless: HashSet<String>, goals: &[String]) -> Result<()> {
    if plan.pattern_targets.is_empty() {
        return Ok(());
    }
    take_recipes_for_rules(plan, dir, &ruleless, goals)?;
    let several = plan.pattern_targets.iter().any(|p| !p.made_with.is_empty());
    let of_the_run = several.then(|| ruleless.clone());
    let known = PatternMade::of(plan, ruleless, goals)?;
    let mut changed: Vec<(String, usize, Vec<(ArtefactPlan, usize)>)> = Vec::new();
    let mut alone: Vec<(String, usize)> = Vec::new();
    let search = Search { plan, dir, known: &known };
    for stated in plan.artefacts.iter().chain(&plan.prerequisites) {
        let Some(&(from, ref needs)) = known.made.get(&stated.target) else { continue };
        match search.choice_for(stated, from, needs)? {
            Choice::Made(made) => changed.push((stated.target.clone(), from, made)),
            Choice::NoneFits if stated.own_rule.is_some() => alone.push((stated.target.clone(), from)),
            Choice::NoneFits | Choice::AsStated => {}
        }
    }
    let mut settled: Vec<String> = known.made.keys().cloned().collect();
    settled.sort();
    for (name, was, made) in changed {
        settled.extend(made.iter().map(|(target, _)| target.target.clone()));
        for (target, from) in made {
            if target.target != name {
                if target_of(plan, &target.target).is_none() {
                    let on_the_way = !known.named.contains(&target.target);
                    add(plan, target, from, on_the_way);
                }
                continue;
            }
            let new = plan.pattern_targets[from].target.clone();
            regroup(plan, &name, was, Some(&new));
            let own = target.own_rule.clone().unwrap_or_default();
            replace(plan, target, &own, dir);
        }
    }
    for (name, was) in alone {
        regroup(plan, &name, was, None);
        let own = target_of(plan, &name).and_then(|a| a.own_rule.clone()).unwrap_or_default();
        let target = crate::spec::ArtefactSpec::named(&name).into_plan().joined_to(&own);
        replace(plan, ArtefactPlan { own_rule: None, ..target }, &own, dir);
    }
    let mut place = 0..;
    plan.pattern_targets.retain(|_| place.next().is_none_or(|i| !known.given_again.contains(&i)));
    add_files_needed(plan, &settled, goals, dir)?;
    // What a target with a rule of its own needs is looked for afresh.
    let mut unstated: Vec<String> = known
        .named
        .iter()
        .filter(|need| !built_otherwise(plan, need) && target_of(plan, need).is_none())
        .filter(|need| {
            let first = fits(&plan.pattern_targets, need).first().map(|(i, _)| *i);
            first.is_some_and(|i| !is_refused(&plan.pattern_targets[i]))
        })
        .cloned()
        .collect();
    unstated.sort();
    for need in unstated {
        add_targets_for(plan, &need, goals, dir)?;
    }
    match of_the_run {
        Some(ruleless) => keep_what_is_made_beside(plan, ruleless, goals),
        None => Ok(()),
    }
}

/// Give each rule of a target of `plan` that has several, and that says a pattern target may
/// give it a recipe ([`Step::Rule`]), that of the one its name is made by for the files there
/// are under `dir`, as [`choose_for_the_files`] does for a target. What that needs and the
/// plan has no target for is added with it. A rule that none makes is left as it is.
fn take_recipes_for_rules(plan: &mut Plan, dir: &Path, ruleless: &HashSet<String>, goals: &[String]) -> Result<()> {
    let takes_one = |a: &&ArtefactPlan| a.steps.iter().any(|step| matches!(step, Step::Rule { by_pattern: true, .. }));
    let targets: Vec<ArtefactPlan> =
        plan.artefacts.iter().chain(&plan.prerequisites).filter(takes_one).cloned().collect();
    for target in targets {
        let known = PatternMade::of(plan, ruleless.clone(), goals)?;
        let mut whole = target.with_no_rules();
        let mut on_the_way: Vec<(ArtefactPlan, usize)> = Vec::new();
        for mut rule in target.rules().unwrap_or_default() {
            let mut made = Vec::new();
            if rule.by_pattern == Some(true) {
                let search = Search { plan, dir, known: &known };
                if search.makes(&target.target, &mut Vec::new(), &mut made)? {
                    let own = OwnRule { needs: rule.needs, order_only: rule.order_only };
                    let by = made.pop().map(|(by, _)| by.joined_to(&own));
                    rule = by.expect("a name that is made is made last");
                }
            }
            whole.and_by(rule);
            on_the_way.extend(made);
        }
        for (needed, from) in on_the_way {
            if target_of(plan, &needed.target).is_none() {
                add(plan, needed, from, true);
            }
        }
        let stated = plan.artefacts.iter_mut().chain(&mut plan.prerequisites).find(|a| a.target == target.target);
        stated.into_iter().for_each(|a| *a = whole.clone());
        add_files_needed(plan, &[target.target.clone()], goals, dir)?;
    }
    Ok(())
}

/// What a run comes to on its way from what it asks for ([`keep_what_is_made_beside`]).
struct OnTheWay<'p> {
    targets: HashMap<&'p str, &'p ArtefactPlan>,
    patterns: &'p [ArtefactPlan],
    known: &'p PatternMade,
    transient: &'p [String],
    /// The names it is told of: those a pattern target it uses needs or makes.
    told: HashSet<String>,
    /// Of these, the ones made with another before anything it had come to needed them.
    beside: HashSet<String>,
}

impl OnTheWay<'_> {
    /// Look at how `name` is made. Where a pattern target makes it, each intermediate it
    /// needs is looked at in turn, before any of them is made, and then what is made with
    /// `name`.
    fn look_at(&mut self, name: &str) {
        if self.known.maker(name).is_none() {
            return;
        }
        let needs = self.targets.get(name).map(|a| a.needs.as_slice()).unwrap_or_default();
        for need in needs {
            if self.is_only_on_the_way(need) && self.told.insert(need.clone()) {
                self.look_at(need);
            }
        }
        for other in self.known.made_with(name, self.patterns) {
            if self.told.insert(other.clone()) {
                self.beside.insert(other);
            }
        }
    }

    /// Whether `name` is an intermediate the build does not name itself: one it is told to
    /// keep is no transient target where the others of its pattern target are.
    fn is_only_on_the_way(&self, name: &str) -> bool {
        let is_transient = |name: &str| self.transient.iter().any(|transient| transient == name);
        let is_kept_by_name =
            || !is_transient(name) && self.known.maker(name).is_some_and(|at| is_transient(&self.patterns[at].target));
        self.targets.get(name).is_some_and(|a| a.intermediate) && !is_kept_by_name()
    }
}

/// Take for no intermediate each target of `plan` that the recipe of another makes with it,
/// where the run comes to that one first on its way from `goals`: a build makes the first
/// for what it asks for and has the others from then on, so they stay when it is done, and
/// one that is missing in a later run is made again.
fn keep_what_is_made_beside(plan: &mut Plan, ruleless: HashSet<String>, goals: &[String]) -> Result<()> {
    let known = PatternMade::of(plan, ruleless, goals)?;
    let mut way = OnTheWay {
        targets: plan.artefacts.iter().chain(&plan.prerequisites).map(|a| (a.target.as_str(), a)).collect(),
        patterns: &plan.pattern_targets,
        known: &known,
        transient: &plan.transient_targets,
        told: HashSet::new(),
        beside: HashSet::new(),
    };
    let mut come_to: HashSet<&str> = HashSet::new();
    let mut waiting: Vec<&str> = goals.iter().rev().map(String::as_str).collect();
    while let Some(name) = waiting.pop() {
        if come_to.insert(name) {
            way.look_at(name);
            waiting.extend(way.targets.get(name).into_iter().flat_map(|a| a.needs.iter()).rev().map(String::as_str));
        }
    }
    let beside = way.beside;
    for a in plan.artefacts.iter_mut().chain(&mut plan.prerequisites).filter(|a| beside.contains(&a.target)) {
        a.intermediate = false;
        a.branches.iter_mut().for_each(|branch| branch.intermediate = false);
    }
    plan.transient_targets.retain(|name| !beside.contains(name));
    Ok(())
}

/// Move `name`, which the pattern target at `was` made, to the switches that cover
/// the pattern target `now` that makes it, or to none.
fn regroup(plan: &mut Plan, name: &str, was: usize, now: Option<&String>) {
    let old = plan.pattern_targets[was].target.clone();
    for group in &mut plan.refresh_groups {
        match (group.targets.contains(&old), now.is_some_and(|now| group.targets.contains(now))) {
            (true, false) => group.targets.retain(|t| t != name),
            (false, true) => group.targets.push(name.to_string()),
            _ => {}
        }
    }
}

/// Put `target` in place of the target of its name `plan` states. It lacks what
/// nothing makes of what `own`, the rule of its own it has, gives it to need.
fn replace(plan: &mut Plan, mut target: ArtefactPlan, own: &OwnRule, dir: &Path) {
    if !own.needs.is_empty() {
        let there: HashSet<String> = plan
            .artefacts
            .iter()
            .chain(&plan.prerequisites)
            .filter(|a| !a.missing_rule)
            .flat_map(|a| std::iter::once(a.target.clone()).chain(super::gaps::recipe_outputs(&a.steps)))
            .chain(own.needs.iter().filter(|n| built_otherwise(plan, n)).cloned())
            .collect();
        let recipes = super::gaps::Recipes::of(plan.artefacts.iter().chain(&plan.prerequisites));
        let absent =
            super::gaps::absent_prerequisites(dir, &target.target, &own.needs, &there, &HashSet::new(), &[], &recipes);
        target.absent.extend(absent);
    }
    if let Some(stated) = plan.artefacts.iter_mut().chain(&mut plan.prerequisites).find(|a| a.target == target.target) {
        // What another run builds it by has the needs of its own rule already.
        if stated.own_rule.is_some() {
            target.branches = std::mem::take(&mut stated.branches);
        }
        *stated = ArtefactPlan { intermediate: stated.intermediate, ..target };
    }
}

/// Whether `pattern` is one the plan cannot state for every name of its shape,
/// and says so.
pub(crate) fn is_refused(pattern: &ArtefactPlan) -> bool {
    matches!(&pattern.steps[..], [Step::Refused { .. }])
}

/// The pattern target of `patterns` that states for every name the rule the one at `at`
/// states, which may be for one name alone ([`ArtefactPlan::only_for`]).
fn for_every_name(patterns: &[ArtefactPlan], at: usize) -> usize {
    let is_it = |p: &ArtefactPlan| p.only_for.is_none() && !p.missing_rule && p.target == patterns[at].target;
    (at..patterns.len()).find(|i| is_it(&patterns[*i])).unwrap_or(at)
}

/// Which of the pattern targets `patterns` `name` fits, in the order they are
/// tried: the shortest stem first, then the first the plan states.
pub(crate) fn fits(patterns: &[ArtefactPlan], name: &str) -> Vec<(usize, Stem)> {
    let mut fits: Vec<(usize, Stem)> = patterns
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.missing_rule)
        .filter(|(_, p)| p.only_for.as_ref().is_none_or(|one| one == name))
        .filter_map(|(i, p)| Stem::of(&p.target, STEM, name).map(|stem| (i, stem)))
        .collect();
    // One for every name is left for the names nothing more particular fits.
    if fits.iter().any(|(i, _)| !is_for_any_name(&patterns[*i])) {
        fits.retain(|(i, _)| !is_for_any_name(&patterns[*i]));
    }
    fits.retain(|(i, _)| !patterns[*i].not_for.iter().any(|kind| Stem::of(kind, STEM, name).is_some()));
    fits.sort_by_key(|(i, stem)| (stem.whole().len(), *i));
    fits
}

/// Which of `patterns` are given again further down: a later one makes the same name from the
/// same files, and is the one there is. One whose recipe makes others with it
/// ([`ArtefactPlan::made_with`]) stands beside a later one, and so does one for a target of
/// its own ([`ArtefactPlan::only_for`]).
fn given_again(patterns: &[ArtefactPlan]) -> HashSet<usize> {
    let is_a_rule = |a: &ArtefactPlan| a.only_for.is_none() && !a.missing_rule;
    let is_the_same = |a: &ArtefactPlan, later: &ArtefactPlan| is_a_rule(later) && a.target == later.target && a.needs == later.needs;
    let given = |i: &usize| {
        let a = &patterns[*i];
        is_a_rule(a) && a.made_with.is_empty() && patterns[i + 1..].iter().any(|later| is_the_same(a, later))
    };
    (0..patterns.len()).filter(given).collect()
}

/// Whether `pattern` is the text alone, and so fits every name.
///
/// Such a pattern target makes what a run asks for, what a rule of its own names
/// and what the repository holds (a file `a.txt` where `a.txt.gen` is there to
/// make it again from), and no name that only a pattern target asks for and that
/// is not there: any name at all could be made on the way to another otherwise. One
/// that is used only where what it needs is there ([`ArtefactPlan::terminal`]) makes
/// none on the way to another, and is a pattern target like any other.
fn is_for_any_name(pattern: &ArtefactPlan) -> bool {
    pattern.target == STEM && !pattern.terminal
}

/// Whether `target` needs each of `needs`, a listing among them being the listing it
/// is whichever list reads it.
fn needs_all_of(target: &ArtefactPlan, needs: &[String]) -> bool {
    needs.iter().all(|n| target.needs.iter().any(|m| super::listing::same_prerequisite(m, n)))
}

/// Which of the pattern targets `patterns` makes `target` as it makes any name of
/// its shape, with what it gives the target to need: the same steps, from the
/// same input. `target` may need more than that.
pub(crate) fn made_as_stated(patterns: &[ArtefactPlan], target: &ArtefactPlan) -> Result<Option<(usize, Vec<String>)>> {
    let text = |a: &ArtefactPlan| -> Result<serde_json::Value> {
        let spec = crate::spec::ArtefactSpec::from_plan(a);
        let mut said = serde_json::to_value((&spec.input, &spec.steps, &spec.side_effect_only, &spec.stdout_file, &spec.made_by))?;
        // A folder both list is one listing, whatever number each reading has.
        super::listing::canonical(&mut said);
        Ok(said)
    };
    let own = text(target)?;
    for (i, stem) in fits(patterns, &target.target) {
        let made = made_for(&patterns[i], &stem)?;
        if needs_all_of(target, &made.needs) && text(&made)? == own {
            return Ok(Some((i, made.needs)));
        }
    }
    Ok(None)
}

/// Whether `target`, one that `plan` states, has a rule of its own in no run: whatever the
/// run, a pattern target makes it or there is no rule for it.
pub(crate) fn has_no_rule_of_its_own(plan: &Plan, target: &ArtefactPlan) -> Result<bool> {
    let is_a_patterns = |way: &ArtefactPlan| -> Result<bool> {
        Ok(way.own_rule.is_none()
            && match way.by_pattern {
                Some(by_pattern) => by_pattern,
                None => way.missing_rule || made_as_stated(&plan.pattern_targets, way)?.is_some(),
            })
    };
    let mut is_so = is_a_patterns(target)?;
    for branch in &target.branches {
        let mut way = target.clone();
        way.take(branch.clone());
        is_so = is_so && is_a_patterns(&way)?;
    }
    Ok(is_so)
}

/// How a target one of the plan's pattern targets makes is made of the files there
/// are ([`Search::choice_for`]).
enum Choice {
    /// As the plan states it.
    AsStated,
    /// By these, each with the pattern target it is made by: what the target needs
    /// and the plan has no target for, then the target itself where another
    /// pattern target makes it.
    Made(Vec<(ArtefactPlan, usize)>),
    /// None of the pattern targets its name fits can be used.
    NoneFits,
}

/// The search for the pattern target that builds a name, over the files there
/// are.
struct Search<'p> {
    plan: &'p Plan,
    dir: &'p Path,
    known: &'p PatternMade,
}

impl Search<'_> {
    /// The pattern targets `name` fits that the run has a rule for ([`fits`]).
    fn fits(&self, name: &str) -> Vec<(usize, Stem)> {
        let mut fits = fits(&self.plan.pattern_targets, name);
        fits.retain(|(i, _)| !self.known.given_again.contains(i));
        fits.retain(|(i, _)| !self.known.ruleless.contains(&self.plan.pattern_targets[*i].target));
        fits
    }

    /// Find the pattern target that builds `name`, pushing onto `made` what it
    /// makes, after what that needs in turn. `chain` is the pattern targets used
    /// on the way to `name`, none of which is used again below it.
    fn makes(&self, name: &str, chain: &mut Vec<usize>, made: &mut Vec<(ArtefactPlan, usize)>) -> Result<bool> {
        let mut fits = self.fits(name);
        if !chain.is_empty() {
            fits.retain(|(i, _)| !is_for_any_name(&self.plan.pattern_targets[*i]));
        }
        fits.retain(|(i, _)| !chain.contains(&for_every_name(&self.plan.pattern_targets, *i)));
        for (i, stem) in &fits {
            let target = made_for(&self.plan.pattern_targets[*i], stem)?;
            if target.needs.iter().all(|n| self.is_there(n, made)) {
                made.push((target, *i));
                return Ok(true);
            }
        }
        for (i, stem) in fits.iter().filter(|(i, _)| !self.plan.pattern_targets[*i].terminal) {
            let target = made_for(&self.plan.pattern_targets[*i], stem)?;
            if self.can_be_made(&target.needs, *i, chain, made)? {
                made.push((target, *i));
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// How `stated`, which the pattern target at `from` makes out of `needs`, is
    /// made of the files there are.
    fn choice_for(&self, stated: &ArtefactPlan, from: usize, needs: &[String]) -> Result<Choice> {
        let mut others = self.fits(&stated.target);
        // One the plan cannot state is passed over, but not in silence where the
        // target might be taken for one that none makes.
        others.retain(|(i, _)| {
            let pattern = &self.plan.pattern_targets[*i];
            *i == from || stated.own_rule.is_some() || pattern.only_for.is_some() || !is_refused(pattern)
        });
        let made_by = |i: usize, stem: &Stem| -> Result<ArtefactPlan> {
            let target = made_for(&self.plan.pattern_targets[i], stem)?;
            Ok(match &stated.own_rule {
                Some(own) => target.joined_to(own),
                None => target,
            })
        };
        let mut made = Vec::new();
        for (i, stem) in &others {
            if *i == from {
                if needs.iter().all(|n| self.is_there(n, &made)) {
                    return Ok(Choice::AsStated);
                }
                continue;
            }
            let target = made_by(*i, stem)?;
            if target.needs.iter().all(|n| self.is_there(n, &made)) {
                return Ok(Choice::Made(vec![(target, *i)]));
            }
        }
        for (i, stem) in others.iter().filter(|(i, _)| !self.plan.pattern_targets[*i].terminal) {
            if *i == from {
                if self.can_be_made(needs, *i, &mut Vec::new(), &mut made)? {
                    return Ok(if made.is_empty() { Choice::AsStated } else { Choice::Made(made) });
                }
                continue;
            }
            let target = made_by(*i, stem)?;
            if self.can_be_made(&target.needs, *i, &mut Vec::new(), &mut made)? {
                made.push((target, *i));
                return Ok(Choice::Made(made));
            }
        }
        Ok(Choice::NoneFits)
    }

    /// Whether each of `needs`, what the pattern target at `by` gives a name, is
    /// there or can be made: by the target the plan states for it, beside
    /// another target, or by another pattern target, pushed onto `made`. Nothing
    /// is pushed where one cannot.
    fn can_be_made(
        &self,
        needs: &[String],
        by: usize,
        chain: &mut Vec<usize>,
        made: &mut Vec<(ArtefactPlan, usize)>,
    ) -> Result<bool> {
        let before = made.len();
        chain.push(for_every_name(&self.plan.pattern_targets, by));
        let mut all = true;
        for need in needs {
            let stated = || {
                let written = self.known.provided.contains(need) || self.known.written.contains_key(need);
                let has_a_rule = target_of(self.plan, need).is_some_and(|target| !target.missing_rule);
                (written || (has_a_rule && !self.known.ruleless.contains(need)))
                    && !self.known.made_for_any_name(need)
                    && self.known.missing_for(need, &|file| self.dir.join(file).exists()).is_none()
            };
            if !self.is_there(need, made) && !stated() && !self.makes(need, chain, made)? {
                all = false;
                break;
            }
        }
        chain.pop();
        if !all {
            made.truncate(before);
        }
        Ok(all)
    }

    /// Whether `name` is there to build from: a file, a name the build spells
    /// out, a path owlmake builds itself, or a target this search has made.
    fn is_there(&self, name: &str, made: &[(ArtefactPlan, usize)]) -> bool {
        self.dir.join(name).exists()
            || self.is_named(name)
            || (built_otherwise(self.plan, name) && !self.known.ruleless.contains(name))
            || made.iter().any(|(t, _)| t.target == name)
    }

    /// Whether the build spells `name` out: a target with a rule of its own, a
    /// prerequisite of one, or a target a pattern target makes that is named
    /// besides. An intermediate is on the way to another name.
    fn is_named(&self, name: &str) -> bool {
        match target_of(self.plan, name) {
            Some(target) if !self.known.ruleless.contains(name) && !target.intermediate && !target.missing_rule => true,
            _ => self.known.named.contains(name),
        }
    }
}

/// The plan's own target `name`.
fn target_of<'p>(plan: &'p Plan, name: &str) -> Option<&'p ArtefactPlan> {
    plan.artefacts.iter().chain(&plan.prerequisites).find(|a| a.target == name)
}

/// Whether `name` is one no pattern target is for: a phony name, or a path
/// owlmake builds itself. An import module the plan states a target for, or that a
/// pattern target makes, is that target's: whether there is a rule for it depends
/// on what the target needs, and one made on the way to another file is an
/// intermediate as any file is.
fn built_otherwise(plan: &Plan, name: &str) -> bool {
    plan.phony.iter().any(|p| p == name)
        || plan.native_targets.iter().any(|t| t == name)
        || (plan.imports.iter().any(|i| i.output == name)
            && target_of(plan, name).is_none()
            && fits(&plan.pattern_targets, name).is_empty())
        || plan.merged_import.as_deref() == Some(name)
}

/// The targets of a plan that its pattern targets make, and what decides whether
/// there is a rule for one.
///
/// A plan states every target its build asks for, those only a pattern target
/// makes among them: MONDO's `p1` needs `dosdp-merge-acute`, which
/// `dosdp-merge-{stem}` makes, by way of three more, from `acute.tsv`. A pattern
/// target applies to a name only where each prerequisite it gives that name is
/// there to build from, so while no `acute.tsv` is there and nothing makes one
/// the build has no rule for any of the four. That is a fact about the files the
/// repository holds and not about the build: the plan states the targets either
/// way, and [`missing_for`](Self::missing_for) reads the tree each time it is
/// asked, so a curator who adds the table has the targets.
pub struct PatternMade {
    /// Each target a pattern target makes, with which of the plan's that is and
    /// what it gives the target to be made from.
    made: HashMap<String, (usize, Vec<String>)>,
    /// What a target with a rule of its own needs. A name the build spells out
    /// is one a pattern target counts on, whether or not anything makes it: a
    /// target made from it has a rule, and fails for want of that file.
    named: HashSet<String>,
    /// What the run was asked for, each of which is named.
    goals: HashSet<String>,
    /// What there is to build from besides: the targets with a rule of their own
    /// and the files their recipes write beside them, and what owlmake builds
    /// itself.
    provided: HashSet<String>,
    /// Each file the recipe of a target a pattern target makes writes beside
    /// that target, with the targets that write it.
    written: HashMap<String, Vec<String>>,
    /// The targets a pattern target that fits every name makes ([`is_for_any_name`]).
    for_any_name: HashSet<String>,
    /// The targets, pattern targets among them, whose rules exist only under a
    /// switch this run has off. Such a target is a file of the repository or
    /// nothing at all, and what its rule names the run does not name.
    ruleless: HashSet<String>,
    /// Which of the plan's pattern targets are [`ArtefactPlan::terminal`].
    terminal: HashSet<usize>,
    /// Which of them a later one stands in the place of ([`given_again`]).
    given_again: HashSet<usize>,
}

impl PatternMade {
    /// The targets of `plan` that are what one of its pattern targets makes for
    /// their name, and what else the plan has to build from, in a run that has no
    /// rule for the targets `ruleless` and was asked for `goals` by name: what a run
    /// is asked for it names, as a rule of the build does, so a pattern target may
    /// count on it.
    ///
    /// A target is told by what it is: made for the name it has, the pattern
    /// target has the same steps, from the same input ([`made_as_stated`]), unless
    /// the plan says it has a rule of its own that does the same. One the plan says
    /// a pattern target makes ([`ArtefactPlan::by_pattern`]) is made by the first
    /// whose needs it has. So is one the plan says has a rule of its own beside the
    /// pattern target's, which is itself named, with what its own rule gives it to
    /// need. Any other has a rule of its own here.
    pub fn of(plan: &Plan, ruleless: HashSet<String>, goals: &[String]) -> Result<PatternMade> {
        let mut found = PatternMade {
            made: HashMap::new(),
            // A line that says a file is on the way to others spells it out too.
            named: goals.iter().chain(&plan.listed_on_the_way).cloned().collect(),
            goals: goals.iter().cloned().collect(),
            provided: HashSet::new(),
            written: HashMap::new(),
            for_any_name: HashSet::new(),
            ruleless,
            terminal: (0..plan.pattern_targets.len()).filter(|i| plan.pattern_targets[*i].terminal).collect(),
            given_again: given_again(&plan.pattern_targets),
        };
        let has_a_rule = |a: &&ArtefactPlan| !a.missing_rule && !found.ruleless.contains(&a.target);
        for a in plan.artefacts.iter().chain(&plan.prerequisites).filter(has_a_rule).collect::<Vec<_>>() {
            let mut needs = made_as_stated(&plan.pattern_targets, a)?.filter(|_| a.by_pattern != Some(false));
            if needs.is_none() && (a.own_rule.is_some() || a.by_pattern == Some(true)) {
                for (i, stem) in fits(&plan.pattern_targets, &a.target) {
                    let made = made_for(&plan.pattern_targets[i], &stem)?;
                    if needs_all_of(a, &made.needs) {
                        // What the plan states for the name is the whole of what
                        // the pattern target gives it, which that may not say.
                        needs = Some((i, if a.own_rule.is_some() { made.needs } else { a.needs.clone() }));
                        break;
                    }
                }
            }
            let beside: Vec<String> = super::gaps::recipe_outputs(&a.steps)
                .into_iter()
                .chain(super::gaps::step_outputs(&a.steps))
                .filter(|f| *f != a.target)
                .collect();
            match needs {
                Some(needs) => {
                    if let Some(own) = &a.own_rule {
                        found.named.insert(a.target.clone());
                        found.named.extend(own.needs.iter().cloned());
                    }
                    if is_for_any_name(&plan.pattern_targets[needs.0]) {
                        found.for_any_name.insert(a.target.clone());
                    }
                    found.made.insert(a.target.clone(), needs);
                    // One the rule is for as well has a pattern target of its own.
                    let with_it = found.made_with(&a.target, &plan.pattern_targets);
                    for file in beside.into_iter().filter(|file| !with_it.contains(file)) {
                        found.written.entry(file).or_default().push(a.target.clone());
                    }
                }
                None => {
                    found.provided.insert(a.target.clone());
                    found.provided.extend(beside);
                    found.named.extend(a.needs.iter().cloned());
                }
            }
        }
        found.provided.extend(plan.phony.iter().chain(&plan.native_targets).chain(&plan.merged_import).cloned());
        // A module a pattern target makes is made while there is a rule for it.
        let by_a_pattern = |o: &str| target_of(plan, o).is_none() && !fits(&plan.pattern_targets, o).is_empty();
        let of_products =
            plan.imports.iter().map(|i| &i.output).filter(|o| !found.made.contains_key(*o) && !by_a_pattern(o));
        found.provided.extend(of_products.cloned().collect::<Vec<_>>());
        found.provided.retain(|name| !found.ruleless.contains(name));
        Ok(found)
    }

    /// Which of the plan's pattern targets makes `target`, by its place among them.
    pub fn maker(&self, target: &str) -> Option<usize> {
        self.made.get(target).map(|(at, _)| *at)
    }

    /// Whether the build spells `name` out, as what a target with a rule of its own needs, or
    /// the run was asked for it.
    pub fn is_named(&self, name: &str) -> bool {
        self.named.contains(name)
    }

    /// The other targets the recipe that makes `target` makes, where a pattern target of
    /// `patterns` does ([`ArtefactPlan::made_with`]).
    pub fn made_with(&self, target: &str, patterns: &[ArtefactPlan]) -> Vec<String> {
        let Some(maker) = self.maker(target).map(|at| &patterns[for_every_name(patterns, at)]) else { return Vec::new() };
        let Some(stem) = Stem::of(&maker.target, STEM, target) else { return Vec::new() };
        maker.made_with.iter().map(|other| stem.names(other, STEM)).collect()
    }

    /// Whether a pattern target that fits every name makes `target`, which is then
    /// not made on the way to a name another pattern target makes.
    fn made_for_any_name(&self, target: &str) -> bool {
        self.for_any_name.contains(target)
    }

    /// The file for want of which the build has no rule for `target`: one that
    /// `exists` does not find and nothing makes, where the pattern target that
    /// makes `target` begins. `None` where there is a rule.
    pub fn missing_for(&self, target: &str, exists: &dyn Fn(&str) -> bool) -> Option<String> {
        let (target, _) = self.made.get_key_value(target)?;
        let mut ways = Ways::default();
        self.look_at(target, exists, &mut ways);
        let given = self.given(&ways);
        // Down from the target, by the first name each lacks, to one that no pattern
        // target makes or that is on the way here already.
        let wanting: HashMap<&str, Vec<&str>> = ways.wanting.into_iter().collect();
        let mut way = vec![target.as_str()];
        loop {
            let last = way[way.len() - 1];
            let outright = self.needs_all_there(last);
            let lacked = *wanting[last].iter().find(|name| outright || !given.contains(*name))?;
            if outright || !self.made.contains_key(lacked) || self.made_for_any_name(lacked) || way.contains(&lacked) {
                return Some(lacked.to_string());
            }
            way.push(lacked);
        }
    }

    /// Whether the pattern target that makes `target` is used only where each name it
    /// needs is there outright.
    fn needs_all_there(&self, target: &str) -> bool {
        self.made.get(target).is_some_and(|(by, _)| self.terminal.contains(by))
    }

    /// Add to `ways` the target `target` and each target it may come to be made from.
    fn look_at<'s>(&'s self, target: &'s str, exists: &dyn Fn(&str) -> bool, ways: &mut Ways<'s>) {
        if !ways.targets.insert(target) {
            return;
        }
        let mut wanting = Vec::new();
        for need in &self.made[target].1 {
            // The data files of the image are owlmake's own.
            let served = crate::build::image::is_served(need);
            if served || self.provided.contains(need) || self.named.contains(need) || exists(need) {
                continue;
            }
            wanting.push(need.as_str());
            if self.needs_all_there(target) || !ways.names.insert(need) {
                continue;
            }
            // Made by a pattern target in turn, or written beside a target one makes.
            for maker in std::iter::once(need).chain(self.written.get(need).into_iter().flatten()) {
                if self.made.contains_key(maker) && !self.made_for_any_name(maker) {
                    ways.gives.entry(maker).or_default().push(need);
                    self.look_at(maker, exists, ways);
                }
            }
        }
        ways.wanting.push((target, wanting));
    }

    /// The names the targets of `ways` give one another, of those among them that have a
    /// rule: each name such a target wants is given by one that has a rule. A target that
    /// comes back to itself on every way to be made has none.
    fn given<'s>(&self, ways: &Ways<'s>) -> HashSet<&'s str> {
        let (mut given, mut have) = (HashSet::new(), HashSet::new());
        loop {
            let before = have.len();
            for (target, wanting) in &ways.wanting {
                let outright = self.needs_all_there(target);
                if !have.contains(target) && wanting.iter().all(|name| !outright && given.contains(name)) {
                    have.insert(*target);
                    given.extend(ways.gives.get(target).into_iter().flatten());
                }
            }
            if have.len() == before {
                return given;
            }
        }
    }
}

/// What a target a pattern target makes may come to be made from, each target and each
/// name looked at once ([`PatternMade::look_at`]).
#[derive(Default)]
struct Ways<'p> {
    /// The targets looked at.
    targets: HashSet<&'p str>,
    /// The names looked at that are not there to build from.
    names: HashSet<&'p str>,
    /// Each target with the names it needs that are not there to build from, after the
    /// targets it is made from where none of them comes back to it.
    wanting: Vec<(&'p str, Vec<&'p str>)>,
    /// The names each target gives: its own, and the files its recipe writes beside it.
    gives: HashMap<&'p str, Vec<&'p str>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(name: &str, needs: &[&str], command: &str) -> ArtefactPlan {
        let mut t = crate::spec::ArtefactSpec::named(name).into_plan();
        t.needs = needs.iter().map(|n| n.to_string()).collect();
        t.steps = vec![Step::Shell { command: command.to_string(), requires: Vec::new(), not_started_in_dry_run: false }];
        t
    }

    fn plan(patterns: Vec<ArtefactPlan>, targets: Vec<ArtefactPlan>) -> Plan {
        Plan { pattern_targets: patterns, prerequisites: targets, ..Default::default() }
    }

    /// What a pattern target computes from the text of a name is worked out for the name,
    /// each value from those before it, in the target and in a branch of it alike. An
    /// element of a list that is a value is each of its words, and none where it has none.
    /// For the stem that stands for every name the values stay stated.
    #[test]
    fn what_a_pattern_target_computes_is_worked_out_for_each_name() {
        use stem_values::StemValue::*;
        let look_up = |values: &[(&str, &str)]| LookUp {
            of: "{stem:1}".into(),
            values: values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            variable: "PARTS_{of}".into(),
        };
        let mut pattern = target("tmp/{stem}.owl", &["{stem:2}", "src/{stem:1}.tsv"], "merge {stem:2} > {stem}");
        pattern.stem_values =
            vec![FileName { of: "{stem}".into() }, look_up(&[("human", "a.owl b.owl"), ("mouse", "c.owl")])];
        let mut there = pattern.clone();
        there.stem_values = vec![FileName { of: "{stem}".into() }, look_up(&[("human", "d.owl")])];
        let of = crate::plan::BranchOf::switch("X", "true");
        pattern.branches = vec![Branch::of(of, &there)];

        let command = |steps: &[Step]| match steps {
            [Step::Shell { command, .. }] => command.clone(),
            other => panic!("{other:?}"),
        };
        let made = |text: &str| made_for(&pattern, &Stem { folder: String::new(), text: text.into() }).unwrap();
        let human = made("x/human");
        assert_eq!(human.needs, ["a.owl", "b.owl", "src/human.tsv"]);
        assert_eq!(command(&human.steps), "merge a.owl b.owl > x/human");
        assert_eq!(human.branches[0].needs, ["d.owl", "src/human.tsv"]);
        assert_eq!(command(&human.branches[0].steps), "merge d.owl > x/human");
        assert!(human.stem_values.is_empty() && human.branches[0].stem_values.is_empty());
        assert_eq!(made("rat").needs, ["src/rat.tsv"]);
        assert_eq!(command(&made("rat").steps), "merge  > rat");
        assert_eq!(made(MARK).stem_values.len(), 2);
        assert_eq!(made(MARK).needs, ["{stem:2}", "src/{stem:1}.tsv"]);
    }

    /// A target keeps the values it refers to, itself or through another, numbered in
    /// the order they stand.
    #[test]
    fn a_pattern_target_states_no_value_it_does_not_refer_to() {
        use stem_values::{mark, StemValue::*};
        let computed = vec![
            FileName { of: "not used".into() },
            Folder { of: MARK.into() },
            FileName { of: mark(2).to_string() },
        ];
        let planned = target(&format!("by-{MARK}"), &[], &format!("echo {}", mark(3)));
        let stated = spelled_target(&with_the_values_it_has(planned, computed).unwrap()).unwrap();
        assert_eq!(stated.stem_values, [Folder { of: STEM.into() }, FileName { of: "{stem:1}".into() }]);
        let [Step::Shell { command, .. }] = &stated.steps[..] else { panic!("{:?}", stated.steps) };
        assert_eq!(command, "echo {stem:2}");
    }

    /// MONDO's chain: `p1` asks for a target three pattern targets make, one from
    /// another, from a table that is not there.
    #[test]
    fn a_target_a_pattern_makes_from_a_file_nothing_makes_has_no_rule_until_the_file_is_there() {
        let patterns = vec![
            target("merge-{stem}", &["data/{stem}.owl", "tmp/{stem}.ru"], "merge {stem}"),
            target("data/{stem}.owl", &["data/{stem}.tsv"], "generate {stem}"),
            target("tmp/{stem}.ru", &["data/{stem}.owl"], "terms > tmp/{stem}.ru"),
        ];
        let mut targets: Vec<ArtefactPlan> = patterns.iter().map(|p| made_for(p, &stem("", "acute")).unwrap()).collect();
        targets.push(target("p1", &["merge-acute"], ""));
        // A rule of its own for a name of the same shape, and what is made from it.
        targets.push(target("data/own.owl", &["data/own.tsv"], "written by hand"));
        targets.push(made_for(&patterns[2], &stem("", "own")).unwrap());
        let p = plan(patterns, targets);
        let made = PatternMade::of(&p, HashSet::new(), &[]).unwrap();
        let none = |_: &str| false;
        for name in ["merge-acute", "data/acute.owl", "tmp/acute.ru"] {
            assert_eq!(made.missing_for(name, &none).as_deref(), Some("data/acute.tsv"), "{name}");
            assert_eq!(made.missing_for(name, &|f| f == "data/acute.tsv"), None, "{name}");
        }
        // `p1` and `data/own.owl` have rules of their own, whatever is missing.
        for name in ["p1", "data/own.owl", "tmp/own.ru"] {
            assert_eq!(made.missing_for(name, &none), None, "{name}");
        }
    }

    /// A name a rule of its own needs is one a pattern target counts on, and so is
    /// a file a recipe writes beside its target, while that target has a rule.
    #[test]
    fn a_name_the_build_spells_out_or_writes_is_there_to_build_from() {
        let patterns =
            vec![target("x-{stem}", &["foo-{stem}"], "x"), target("fix-{stem}", &["raw-{stem}"], "fix > foo-{stem}")];
        let targets = |more: Vec<ArtefactPlan>| {
            let mut t = vec![made_for(&patterns[0], &stem("", "a")).unwrap()];
            t.extend(more);
            plan(patterns.clone(), t)
        };
        let missing = |p: &Plan, exists: &dyn Fn(&str) -> bool| PatternMade::of(p, HashSet::new(), &[]).unwrap().missing_for("x-a", exists);
        let none = |_: &str| false;
        assert_eq!(missing(&targets(vec![]), &none).as_deref(), Some("foo-a"));
        assert_eq!(missing(&targets(vec![target("all", &["foo-a"], "")]), &none), None);
        assert_eq!(missing(&targets(vec![target("all", &[], "gen > foo-a")]), &none), None);
        let written = targets(vec![made_for(&patterns[1], &stem("", "a")).unwrap()]);
        assert_eq!(missing(&written, &none).as_deref(), Some("foo-a"));
        assert_eq!(missing(&written, &|f| f == "raw-a"), None);
    }

    /// A target with a rule of its own beside a pattern target's is a name the
    /// build spells out: what a pattern target makes from it has a rule, though
    /// nothing makes that target for the files there are.
    #[test]
    fn a_name_with_a_rule_of_its_own_beside_a_pattern_targets_is_there_to_build_from() {
        let patterns = vec![target("x-{stem}", &["foo-{stem}"], "x"), target("foo-{stem}", &["raw-{stem}"], "foo")];
        let stated = |own: Option<OwnRule>| {
            let foo = ArtefactPlan { own_rule: own, ..made_for(&patterns[1], &stem("", "a")).unwrap() };
            plan(patterns.clone(), vec![made_for(&patterns[0], &stem("", "a")).unwrap(), foo])
        };
        let missing = |own| PatternMade::of(&stated(own), HashSet::new(), &[]).unwrap().missing_for("x-a", &|_| false);
        assert_eq!(missing(None).as_deref(), Some("raw-a"));
        assert_eq!(missing(Some(OwnRule::default())), None);
    }

    /// A pattern target for every name makes a name the run asks for, one the build
    /// spells out and a file that is there. It makes nothing on the way to a name
    /// another pattern target makes, which has no rule where that is all there is.
    #[test]
    fn a_pattern_target_for_every_name_makes_nothing_on_the_way_to_another() {
        let dir = empty_dir("every_name");
        std::fs::write(dir.join("a.mid.gen"), "").unwrap();
        let patterns = vec![target("{stem}", &["{stem}.gen"], "gen {stem}"), target("{stem}.out", &["{stem}.mid"], "out {stem}")];
        let mut p = plan(patterns.clone(), vec![]);
        assert_eq!(add_targets_for(&mut p, "a.out", &[], &dir).unwrap(), None);
        assert!(add_targets_for(&mut p, "a.mid", &[], &dir).unwrap().is_some());

        // Stated by the plan, as every target its build asks for is.
        let stated = |more: Vec<ArtefactPlan>| {
            let mut t = vec![made_for(&patterns[1], &stem("", "a")).unwrap(), made_for(&patterns[0], &stem("", "a.mid")).unwrap()];
            t.iter_mut().for_each(|t| t.intermediate = t.target == "a.mid");
            t.extend(more);
            plan(patterns.clone(), t)
        };
        let missing = |p: &Plan, there: &[&str]| {
            PatternMade::of(p, HashSet::new(), &[]).unwrap().missing_for("a.out", &|f| f == "a.mid.gen" || there.contains(&f))
        };
        assert_eq!(missing(&stated(vec![]), &[]).as_deref(), Some("a.mid"));
        assert_eq!(missing(&stated(vec![]), &["a.mid"]), None);
        assert_eq!(missing(&stated(vec![target("all", &["a.mid"], "")]), &[]), None);
    }

    /// A target the plan says a pattern target makes is one, though that pattern
    /// target cannot be stated for every name and the steps do not tell. A target
    /// the plan says nothing of has a rule of its own, and so has one with the steps
    /// of a pattern target where the plan says that it has.
    #[test]
    fn a_target_a_refused_pattern_target_makes_has_no_rule_until_what_it_needs_is_there() {
        let mut pattern = target("{stem}", &["{stem}.gen"], "");
        pattern.steps = vec![Step::Refused { message: "no".into() }];
        let missing = |by_pattern: Option<bool>| {
            let a = ArtefactPlan { by_pattern, ..target("a.txt", &["a.txt.gen", "more"], "cat a.txt.gen > a.txt") };
            PatternMade::of(&plan(vec![pattern.clone()], vec![a]), HashSet::new(), &[]).unwrap().missing_for("a.txt", &|_| false)
        };
        assert_eq!(missing(Some(true)).as_deref(), Some("a.txt.gen"));
        assert_eq!(missing(None), None);

        let copy = target("{stem}.txt", &["{stem}.src"], "cp {stem}.src {stem}.txt");
        let missing = |by_pattern: Option<bool>| {
            let a = ArtefactPlan { by_pattern, ..made_for(&copy, &stem("", "a")).unwrap() };
            PatternMade::of(&plan(vec![copy.clone()], vec![a]), HashSet::new(), &[]).unwrap().missing_for("a.txt", &|_| false)
        };
        assert_eq!(missing(None).as_deref(), Some("a.src"));
        assert_eq!(missing(Some(false)), None);
    }

    /// A pattern target that needs one file for every name makes that file itself only
    /// where it is there or something names it, and without itself: a target it makes
    /// on the way to another has no rule otherwise. What a run is asked for it names.
    #[test]
    fn a_pattern_target_that_needs_its_own_target_counts_on_it_where_it_is_named() {
        let dir = empty_dir("own_target");
        let patterns = vec![target("{stem}.z", &["{stem}.y"], "z {stem}"), target("{stem}.y", &["a.y"], "y {stem}")];
        let goals = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let mut p = plan(patterns.clone(), vec![]);
        for unasked in ["a.z", "b.y"] {
            assert_eq!(add_targets_for(&mut p, unasked, &goals(&[unasked]), &dir).unwrap(), None, "{unasked}");
        }
        assert!(add_targets_for(&mut p, "a.y", &goals(&["a.y"]), &dir).unwrap().is_some());
        assert!(add_targets_for(&mut p, "b.y", &goals(&["a.y", "b.y"]), &dir).unwrap().is_some());

        // As the plan states them, with and without a rule that names `a.y`.
        let chain = |more: Vec<ArtefactPlan>| {
            let mut t = vec![made_for(&patterns[0], &stem("", "a")).unwrap(), made_for(&patterns[1], &stem("", "a")).unwrap()];
            t.extend(more);
            plan(patterns.clone(), t)
        };
        let missing = |p: &Plan, asked: &[&str]| {
            PatternMade::of(p, HashSet::new(), &goals(asked)).unwrap().missing_for("a.z", &|_| false)
        };
        assert_eq!(missing(&chain(vec![]), &["a.z"]).as_deref(), Some("a.y"));
        assert_eq!(missing(&chain(vec![]), &["a.z", "a.y"]), None);
        assert_eq!(missing(&chain(vec![target("all", &["a.y"], "")]), &[]), None);
    }

    /// The steps of a pattern target that read the file it needs for every name read
    /// something else for the target of that name, which the plan states itself.
    #[test]
    fn a_target_is_not_made_by_steps_that_read_it_as_what_it_is_made_from() {
        let reads = target("{stem}.y", &["a.y", "s"], "cat a.y s > {stem}.y");
        assert!(is_refused(&made_for(&reads, &stem("", "a")).unwrap()));
        assert!(!is_refused(&made_for(&reads, &stem("", "data")).unwrap()));
        let mut plain = target("{stem}.y", &["a.y", "s"], "cat s data.y > {stem}.y");
        plain.input = Some("a.y".into());
        let made = made_for(&plain, &stem("", "a")).unwrap();
        assert!(!is_refused(&made));
        assert_eq!(made.input, None);
    }

    /// Two names a pattern target needs may be one file for a name: the target needs it
    /// once, as an order-only one where it is no other, and steps that name both are
    /// none of that target's.
    #[test]
    fn two_names_a_pattern_target_needs_may_be_one_file() {
        let both = target("{stem}.o", &["a.y", "{stem}.y", "s"], "cat a.y {stem}.y s > {stem}.o");
        assert!(is_refused(&made_for(&both, &stem("", "a")).unwrap()));
        assert!(!is_refused(&made_for(&both, &stem("", "b")).unwrap()));
        let mut one = target("{stem}.o", &["{stem}.y", "s", "a.y", "b.y"], "cat {stem}.y s > {stem}.o");
        one.order_only = vec!["a.y".into(), "b.y".into()];
        let made = made_for(&one, &stem("", "a")).unwrap();
        assert!(!is_refused(&made));
        assert_eq!((made.needs, made.order_only), (vec!["a.y".to_string(), "s".into(), "b.y".into()], vec!["b.y".to_string()]));
        let named = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let mut under = target("{stem}.o", &["s"], "cat s > {stem}.o");
        under.branches = vec![crate::plan::Branch::of(crate::plan::BranchOf::switch("X", "false"), &both)];
        let made = made_for(&under, &stem("", "a")).unwrap();
        assert!(!is_refused(&made));
        assert_eq!(made.branches[0].needs, named(&["a.y", "s"]));
        assert!(matches!(&made.branches[0].steps[..], [Step::Refused { .. }]));
    }

    /// A target whose rule stands under a switch the run has off is no target of the
    /// run, and what its rule names the run does not name. A rule the run has may
    /// name it all the same: a pattern target then counts on it, and what it makes
    /// fails for want of that file.
    #[test]
    fn a_target_a_run_has_no_rule_for_is_there_to_build_from_where_the_run_names_it() {
        let patterns = vec![target("made/{stem}", &["mirror/{stem}"], "made"), target("note/{stem}", &["list-{stem}"], "note")];
        let targets = |more: Vec<ArtefactPlan>| {
            let mut t: Vec<ArtefactPlan> = patterns.iter().map(|p| made_for(p, &stem("", "a")).unwrap()).collect();
            t.push(target("mirror/a", &["list-a"], "fetch"));
            t.extend(more);
            plan(patterns.clone(), t)
        };
        let missing = |p: &Plan, off: &[&str], name: &str| {
            let ruleless = off.iter().map(|t| t.to_string()).collect();
            PatternMade::of(p, ruleless, &[]).unwrap().missing_for(name, &|_| false)
        };
        let guarded = targets(vec![]);
        assert_eq!(missing(&guarded, &[], "made/a"), None);
        assert_eq!(missing(&guarded, &[], "note/a"), None);
        assert_eq!(missing(&guarded, &["mirror/a"], "made/a").as_deref(), Some("mirror/a"));
        assert_eq!(missing(&guarded, &["mirror/a"], "note/a").as_deref(), Some("list-a"));
        let named = targets(vec![target("all", &["mirror/a"], "")]);
        assert_eq!(missing(&named, &["mirror/a"], "made/a"), None);
    }

    fn empty_dir(test: &str) -> std::path::PathBuf {
        let dir = crate::scratch::dir().join(test);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn stem(folder: &str, text: &str) -> Stem {
        Stem { folder: folder.to_string(), text: text.to_string() }
    }

    #[test]
    fn a_name_fits_a_pattern_target_by_the_text_around_the_stem() {
        let of = |pattern: &str, name: &str| Stem::of(pattern, STEM, name);
        assert_eq!(of("diffr-{stem}", "diffr-uberon.owl"), Some(stem("", "uberon.owl")));
        assert_eq!(of("update-{stem}-mappings", "update-doid-mappings"), Some(stem("", "doid")));
        assert_eq!(of("{stem}", "anything"), Some(stem("", "anything")));
        // The stem is never empty, and the text around it is the name's own.
        assert_eq!(of("diffr-{stem}", "diffr-"), None);
        assert_eq!(of("note-{stem}.txt", "note-x.obo"), None);
        // A pattern in no folder fits a name in any, by its last part.
        assert_eq!(of("diffr-{stem}", "a/b/diffr-x"), Some(stem("a/b/", "x")));
        assert_eq!(of("diffr-{stem}", "diffr-a/x"), None);
        assert_eq!(of("tmp/{stem}.txt", "tmp/a/x.txt"), Some(stem("", "a/x")));
        assert_eq!(of("tmp/{stem}.txt", "sub/tmp/x.txt"), None);
    }

    #[test]
    fn the_target_made_for_a_name_holds_its_text_wherever_the_stem_stands() {
        let pattern = target(
            "note-{stem}.txt",
            &["base-{stem}.txt", "all.txt"],
            "cat base-{stem}.txt all.txt > note-{stem}.txt && echo {stem}",
        );
        let command = |made: &ArtefactPlan| match &made.steps[..] {
            [Step::Shell { command, .. }] => command.clone(),
            other => panic!("{other:?}"),
        };
        let made = made_for(&pattern, &stem("", "x")).unwrap();
        assert_eq!(made.target, "note-x.txt");
        assert_eq!(made.needs, ["base-x.txt", "all.txt"]);
        assert_eq!(command(&made), "cat base-x.txt all.txt > note-x.txt && echo x");
        // In a folder, the folder is in front of each name that holds the text.
        let made = made_for(&pattern, &stem("sub/", "x")).unwrap();
        assert_eq!(made.target, "sub/note-x.txt");
        assert_eq!(made.needs, ["sub/base-x.txt", "all.txt"]);
        assert_eq!(command(&made), "cat sub/base-x.txt all.txt > sub/note-x.txt && echo sub/x");
    }

    #[test]
    fn a_name_a_target_needs_is_built_from_the_pattern_target_its_files_are_there_for() {
        let dir = empty_dir("needed");
        std::fs::write(dir.join("a.here"), "").unwrap();
        let mut p = plan(
            vec![target("{stem}.res", &["{stem}.nowhere"], "first"), target("{stem}.res", &["{stem}.here"], "second")],
            vec![target("all", &["a.res", "b.res", "source.txt"], "")],
        );
        choose_for_the_files(&mut p, &dir, HashSet::new(), &[]).unwrap();
        let made: Vec<(&str, &[String])> =
            p.prerequisites[1..].iter().map(|t| (t.target.as_str(), t.needs.as_slice())).collect();
        assert_eq!(made, [("a.res", &["a.here".to_string()][..])]);
    }

    /// A goal the plan does not state may need a target it does, made by a pattern target whose
    /// files are not there. The plan has one target of that name still, and it is made by the
    /// pattern target whose files are.
    #[test]
    fn a_goal_that_needs_a_target_the_plan_states_leaves_that_one_to_the_files() {
        let dir = empty_dir("goal-needs-stated");
        std::fs::write(dir.join("a.here"), "").unwrap();
        let patterns = vec![
            target("{stem}.mid", &["{stem}.nowhere"], "first"),
            target("{stem}.mid", &["{stem}.here"], "second"),
            target("{stem}.end", &["{stem}.mid"], "end"),
            target("{stem}.goal", &["{stem}.mid"], "goal"),
        ];
        let stated = ArtefactPlan { intermediate: true, ..target("a.mid", &["a.nowhere"], "first") };
        let mut p = plan(patterns, vec![target("all", &["a.end"], ""), target("a.end", &["a.mid"], "end"), stated]);
        let goals = ["a.goal".to_string()];
        assert!(add_targets_for(&mut p, "a.goal", &goals, &dir).unwrap().is_some());
        choose_for_the_files(&mut p, &dir, HashSet::new(), &goals).unwrap();
        let made: Vec<(&str, &str)> =
            p.prerequisites[2..].iter().map(|t| (t.target.as_str(), t.needs[0].as_str())).collect();
        assert_eq!(made, [("a.mid", "a.here"), ("a.goal", "a.mid")]);
    }

    /// A target with a rule of its own that gives it no steps needs what that rule
    /// says whichever pattern target makes it, and is that rule alone where the
    /// files there are let none make it.
    #[test]
    fn a_target_with_a_rule_of_its_own_beside_a_pattern_targets_follows_the_files() {
        let own = OwnRule {
            needs: vec!["extra".to_string(), "dir".to_string()],
            order_only: vec!["dir".to_string()],
        };
        let patterns =
            vec![target("{stem}.res", &["{stem}.one"], "one {stem}"), target("{stem}.res", &["{stem}.two"], "two {stem}")];
        // The recipe of the first names every prerequisite it has.
        let mut stated = made_for(&patterns[0], &stem("", "a")).unwrap().joined_to(&own);
        stated.steps = vec![Step::Shell { command: "one a.one extra".into(), requires: Vec::new(), not_started_in_dry_run: false }];
        let chosen = |stated: &ArtefactPlan, files: &[&str]| {
            let dir = empty_dir("beside");
            files.iter().for_each(|f| std::fs::write(dir.join(f), "").unwrap());
            let mut p = plan(patterns.clone(), vec![stated.clone()]);
            choose_for_the_files(&mut p, &dir, HashSet::new(), &[]).unwrap();
            let made = p.prerequisites.remove(0);
            let command = match &made.steps[..] {
                [Step::Shell { command, .. }] => command.clone(),
                [Step::Refused { .. }] => "refused".to_string(),
                _ => String::new(),
            };
            (command, made.needs.join(" "), made.order_only.join(" "), made.absent.len())
        };
        let is = |command: &str, needs: &str, absent: usize| (command.to_string(), needs.to_string(), "dir".to_string(), absent);
        assert_eq!(chosen(&stated, &["a.one", "extra", "dir"]), is("one a.one extra", "a.one extra dir", 0));
        assert_eq!(chosen(&stated, &["a.two", "extra", "dir"]), is("two a", "a.two extra dir", 0));
        assert_eq!(chosen(&stated, &["extra", "dir"]), is("", "extra dir", 0));
        // What its own rule names and nothing makes is missing all the same.
        assert_eq!(chosen(&stated, &["dir"]), is("", "extra dir", 1));
        // What a run with a switch turned builds it by stays with it.
        let of = crate::plan::BranchOf::switch("MIR", "false");
        let branches = vec![crate::plan::Branch::of(of, &target("a.res", &["extra"], "kept"))];
        for files in [&["extra", "dir"][..], &["a.two", "extra", "dir"][..]] {
            let dir = empty_dir("beside-switch");
            files.iter().for_each(|f| std::fs::write(dir.join(f), "").unwrap());
            let mut p = plan(patterns.clone(), vec![ArtefactPlan { branches: branches.clone(), ..stated.clone() }]);
            choose_for_the_files(&mut p, &dir, HashSet::new(), &[]).unwrap();
            assert_eq!(p.prerequisites[0].branches.len(), 1, "{files:?}");
        }
    }

    /// A pattern target for one name makes that name and no other, by what it says of it, and
    /// the next with the same target makes the others.
    #[test]
    fn a_pattern_target_for_one_name_makes_that_name_alone() {
        let one = |name: &str, needs: &[&str], command: &str| ArtefactPlan {
            only_for: Some(name.to_string()),
            ..target("{stem}.res", needs, command)
        };
        let refused = |name: &str, needs: &[&str]| ArtefactPlan {
            steps: vec![Step::Refused { message: "no".into() }],
            ..one(name, needs, "")
        };
        let patterns = vec![
            target("{stem}.res", &["{stem}.one"], "one {stem}"),
            one("a.res", &["a.two"], "two a, its own way"),
            refused("b.res", &["b.two"]),
            target("{stem}.res", &["{stem}.two"], "two {stem}"),
            target("{stem}.res", &[], "any {stem}"),
        ];
        let made = |name: &str, stated: Option<ArtefactPlan>, files: &[&str]| {
            let dir = empty_dir("one-name");
            files.iter().for_each(|f| std::fs::write(dir.join(f), "").unwrap());
            let mut p = plan(patterns.clone(), stated.into_iter().collect());
            match p.prerequisites.is_empty() {
                true => drop(add_targets_for(&mut p, name, &[], &dir).unwrap()),
                false => choose_for_the_files(&mut p, &dir, HashSet::new(), &[]).unwrap(),
            }
            let made = p.prerequisites.iter().find(|t| t.target == name).expect("the target is made");
            assert_eq!(made.only_for, None);
            match &made.steps[..] {
                [Step::Shell { command, .. }] => command.clone(),
                _ => "refused".to_string(),
            }
        };
        let first = |text: &str| made_for(&patterns[0], &stem("", text)).unwrap();
        for stated in [false, true] {
            let made = |name: &str, files: &[&str]| made(&format!("{name}.res"), stated.then(|| first(name)), files);
            assert_eq!(made("a", &["a.one", "a.two"]), "one a");
            assert_eq!(made("a", &["a.two"]), "two a, its own way");
            assert_eq!(made("c", &["c.two"]), "two c");
            // One the plan cannot state is no reason to make the name by a later one, and
            // is passed over where what it needs is not there.
            assert_eq!(made("b", &["b.two"]), "refused");
            assert_eq!(made("b", &[]), "any b");
        }
    }

    /// Of the files one recipe makes, a run takes the one it comes to first for an
    /// intermediate and no other, whichever way it comes to them.
    #[test]
    fn what_a_recipe_makes_beside_the_first_file_asked_for_is_no_intermediate() {
        let of_one_rule = |name: &str, others: &[&str]| ArtefactPlan {
            made_with: others.iter().map(|other| other.to_string()).collect(),
            ..target(name, &["{stem}.src"], "make both of {stem}")
        };
        let kept = |goals: &[&str], first: [&str; 2]| {
            let dir = empty_dir("beside-first");
            std::fs::write(dir.join("a.src"), "").unwrap();
            let on_the_way = |name: &str| ArtefactPlan {
                intermediate: true,
                ..target(name, &["a.src"], "make both of a")
            };
            let needs = first.map(|need| need.replace("a.", "{stem}."));
            let joined = target("{stem}.out", &needs.each_ref().map(String::as_str), "join {stem}");
            let mut p = plan(
                vec![joined, of_one_rule("{stem}.one", &["{stem}.two"]), of_one_rule("{stem}.two", &["{stem}.one"])],
                vec![target("a.out", &first, "join a"), on_the_way("a.one"), on_the_way("a.two")],
            );
            p.transient_targets = vec!["a.one".to_string(), "a.two".to_string()];
            let goals: Vec<String> = goals.iter().map(|goal| goal.to_string()).collect();
            choose_for_the_files(&mut p, &dir, HashSet::new(), &goals).unwrap();
            let on_the_way = p.prerequisites.iter().filter(|a| a.intermediate).map(|a| a.target.clone()).collect::<Vec<_>>();
            assert_eq!(on_the_way, p.transient_targets);
            on_the_way.join(" ")
        };
        assert_eq!(kept(&["a.out"], ["a.one", "a.two"]), "a.one");
        assert_eq!(kept(&["a.out"], ["a.two", "a.one"]), "a.two");
        // A run that does not come to them leaves both as they are.
        assert_eq!(kept(&["other"], ["a.one", "a.two"]), "a.one a.two");
    }

    #[test]
    fn the_shortest_stem_wins_and_then_the_first_pattern_target() {
        let dir = empty_dir("shortest");
        let mut p = plan(
            vec![
                target("a{stem}.out", &[], "first"),
                target("ab{stem}.out", &[], "second"),
                target("c{stem}.res", &[], "first c"),
                target("{stem}d.res", &[], "second c"),
            ],
            Vec::new(),
        );
        add_targets_for(&mut p, "abc.out", &[], &dir).unwrap().expect("a pattern target builds abc.out");
        add_targets_for(&mut p, "cxd.res", &[], &dir).unwrap().expect("a pattern target builds cxd.res");
        let command = |name: &str| match &p.prerequisites.iter().find(|t| t.target == name).unwrap().steps[0] {
            Step::Shell { command, .. } => command.clone(),
            _ => unreachable!(),
        };
        assert_eq!(command("abc.out"), "second");
        assert_eq!(command("cxd.res"), "first c");
    }

    #[test]
    fn a_missing_prerequisite_is_built_by_another_pattern_target_as_an_intermediate() {
        let dir = empty_dir("chain");
        let mut p = plan(
            vec![
                target("update-{stem}-mappings", &["tmp/new-{stem}.owl"], "merge"),
                target("tmp/new-{stem}.owl", &["tmp/new-{stem}.tsv"], "template"),
                target("tmp/new-{stem}.tsv", &[], "wget"),
            ],
            Vec::new(),
        );
        p.transient_targets = vec!["tmp/new-{stem}.owl".to_string(), "tmp/new-{stem}.tsv".to_string()];
        let added = add_targets_for(&mut p, "update-doid-mappings", &[], &dir).unwrap().expect("a chain builds it");
        assert_eq!(added, ["tmp/new-doid.tsv", "tmp/new-doid.owl", "update-doid-mappings"]);
        let intermediate: Vec<bool> = p.prerequisites.iter().map(|t| t.intermediate).collect();
        assert_eq!(intermediate, [true, true, false]);
        assert!(p.transient_targets.contains(&"tmp/new-doid.owl".to_string()));
        assert!(p.transient_targets.contains(&"tmp/new-doid.tsv".to_string()));
        assert!(!p.transient_targets.contains(&"update-doid-mappings".to_string()));
    }

    #[test]
    fn no_pattern_target_builds_a_name_whose_prerequisites_nothing_builds() {
        let dir = empty_dir("unbuildable");
        let mut p = plan(vec![target("x-{stem}", &["foo-{stem}"], "x")], Vec::new());
        assert_eq!(add_targets_for(&mut p, "x-a", &[], &dir).unwrap(), None);
        assert!(p.prerequisites.is_empty());
        // A prerequisite the repository holds, or one a target of the plan
        // needs, is there to build from.
        std::fs::write(dir.join("foo-a"), "").unwrap();
        assert!(add_targets_for(&mut p, "x-a", &[], &dir).unwrap().is_some());
        let mut p = plan(vec![target("x-{stem}", &["foo-{stem}"], "x")], vec![target("all", &["foo-b"], "")]);
        assert!(add_targets_for(&mut p, "x-b", &[], &dir).unwrap().is_some());
    }

    #[test]
    fn a_name_the_plan_holds_a_target_for_is_not_made_again() {
        let dir = empty_dir("held");
        let mut p = plan(vec![target("note-{stem}.txt", &[], "pattern")], vec![target("note-a.txt", &[], "own")]);
        assert_eq!(add_targets_for(&mut p, "note-a.txt", &[], &dir).unwrap(), None);
        assert_eq!(p.prerequisites.len(), 1);
    }
}
