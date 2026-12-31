//! The blank a variable's value ends with (`SRC = a.owl # the edit file`).
//!
//! It is part of the value: a recipe that writes `"[$(SRC)]"` writes it. A run whose
//! command line gives the variable the same value has none there (`SRC=a.owl`), so where a
//! plan holds such a blank it says whose it is ([`crate::plan::blank_ref`]), and each run
//! has it or not.
//!
//! A value that stands as a word of a command shows no blank, and one in quotes or read by
//! a function does. Where one shows is what differs in the build planned again with the
//! variable read without its blank.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use serde_json::{json, Value};

use super::orders;
use super::super::makefile::MakeModel;
use super::OdkRepo;
use crate::plan::{bind_params, blank_ref, param_ref, param_refs, read_blank_ref, BranchOf, Plan, PARAM_REF_OPEN};
use crate::spec::OwlmakeSpec;

/// The most variables whose blank decides more than steps that a plan describes the builds
/// of: it holds one for each choice of them that a run may name.
const MOST_DESCRIBED: usize = 3;

/// `plan`, the build of `repo` spelled as a file states it, with each blank it holds
/// because the value of a variable ends with one said to be that variable's.
///
/// Where a step is another one without the blank (`if [ "$(SRC)" = a.owl ]`), it is a branch
/// on it. Where something besides steps differs (a file a target needs, `$(SRC).gz`), the
/// build of a run that gives the variable the value without the blank is one of the sets of
/// values the plan describes ([`Plan::recipe_assignments`]). Where the plan cannot hold both
/// builds, it holds the one with the blank, and a run that names the variable without it is
/// refused. Where the blank is one of the release version or the day
/// (`out-$(VERSION).owl`), it holds the one without it for every run.
pub(super) fn state_whose_each_is(repo: &OdkRepo, only: &[String], plan: Plan) -> Result<Plan> {
    let (mut plan, unsaid) = say(repo, only, plan)?;
    // A run may give a variable the value the plan is written under for it, and that has none
    // of the blanks which the values the variable is made of end with.
    for (name, parameter) in plan.parameters.iter_mut().filter(|(_, parameter)| parameter.fixed) {
        let bare = repo.make.bare_parameter_default(name);
        if bare.trim() != parameter.default.trim() {
            let said = Blank { of: name }.taken_from_a_text(&parameter.default, &bare);
            parameter.default = said.unwrap_or_else(|| parameter.default.clone());
        }
    }
    // The release version and the day have another value in each run, so no set of values is
    // the build of the runs that name one: that build is every run's.
    let of_every_run: Vec<String> = unsaid.iter().filter(|name| MakeModel::is_run_input(name)).cloned().collect();
    if !of_every_run.is_empty() {
        return super::build(&read_without(repo, &of_every_run)?, only);
    }
    // A variable whose blank each step says to be its own may be named without it in the runs of a
    // case of the parameters too. Any other is stated there with the blank its value has
    // ([`super::variables::state_by_case`]).
    let said: Vec<String> = ending(repo, &plan).into_iter().filter(|name| !unsaid.contains(name)).collect();
    let without_its_blank = |value: &mut String| value.truncate(value.trim_end().len());
    for case in &mut plan.assigned_cases {
        let assigned = case.assigned.iter_mut().filter_map(|(name, value)| Some((name, value.as_mut()?)));
        assigned.filter(|(name, _)| said.contains(name)).for_each(|(_, value)| without_its_blank(value));
    }
    // One that the halves tell apart by that blank alone is then the same in every run.
    let Plan { assigned, assigned_cases, .. } = &mut plan;
    let is_another = |name: &String| assigned_cases.iter().any(|case| case.assigned.get(name).is_some_and(|value| assigned.get(name) != Some(value)));
    let alike: Vec<String> = said.iter().filter(|name| !is_another(name)).cloned().collect();
    for case in assigned_cases.iter_mut() {
        case.assigned.retain(|name, _| !alike.contains(name));
    }
    assigned_cases.retain(|case| *case != crate::plan::AssignedCase::of(case.of.clone()));
    // One that a case of the parameters gives another value is another one in the runs of that
    // case, and what a command line gives it is the same in all.
    let is_in_a_case = |name: &String| plan.assigned_cases.iter().any(|case| case.assigned.contains_key(name) || case.fixed.contains_key(name));
    let decide = unsaid.clone();
    // Nor is one that lines add to what a run's environment gives it (`V += 2`): a command line
    // gives it a value in place of all of that.
    let is_both = |name: &String| plan.parameters.contains_key(name) && repo.make.assigns(name);
    let (mut held, unsaid): (Vec<String>, Vec<String>) = unsaid.into_iter().partition(|name| is_in_a_case(name) || is_both(name));
    held.retain(|name| !plan.parameters.contains_key(name) || repo.make.assigns(name));
    if !unsaid.is_empty() && !describe(repo, only, &mut plan, &unsaid)? {
        held.extend(unsaid);
    }
    // The plan holds no build without them but what it states next: a run that names one is
    // refused.
    plan.assigned.extend(held.into_iter().map(|name| (name.clone(), Some(repo.make.default_of_assigned(&name)))));
    describe_in_cases(repo, only, &mut plan)?;
    // One whose default the plan is held to in a case may be named without its blank there, but
    // where the build of such a run is another one, which the plan has just described, or which a
    // conditional tells by the blank.
    let Plan { assigned_cases, recipe_assignments, parameters, .. } = &mut plan;
    let is_described = |name: &String, value: &str| recipe_assignments.contains(&[(name.clone(), value.trim_end().to_string())].into());
    for case in assigned_cases.iter_mut() {
        let told_by = &case.told_by;
        let is_told_apart = |name: &String, value: &str| told_by.get(name).is_some_and(|words| !words.alike(value, value.trim_end()));
        let is_the_same = |name: &String, value: &str| !is_described(name, value) && !is_told_apart(name, value);
        let of_these = case.fixed.iter_mut().filter(|(name, value)| said.contains(name) && is_the_same(name, value));
        of_these.for_each(|(_, value)| without_its_blank(value));
    }
    // Nor is one that decides something the value of a run whose environment gives the text alone,
    // where no case says so of the runs in which it does.
    let is_in_a_case = |name: &String| assigned_cases.iter().any(|case| case.fixed.contains_key(name));
    for (name, parameter) in parameters.iter_mut().filter(|(name, parameter)| parameter.fixed && decide.contains(name) && !is_in_a_case(name)) {
        parameter.computed |= parameter.default.ends_with([' ', '\t']) && !is_described(name, &parameter.default);
    }
    Ok(plan)
}

/// The variables whose value ends with a blank that may show in what `plan` builds, but for
/// those it says so of in another way.
fn ending(repo: &OdkRepo, plan: &Plan) -> Vec<String> {
    let mut ending: Vec<String> = repo.make.ending_blanks.borrow().iter().cloned().collect();
    // Each target says how it is built in a run that names one of these.
    ending.retain(|name| !plan.parameters.get(name).is_some_and(crate::plan::Parameter::is_told_by_name));
    // So does the other half of a switch that the value without its blank selects.
    ending.retain(|name| !plan.gating_flags.get(name).is_some_and(|value| plan.selects_the_other_half(name, value.trim())));
    ending
}

/// `plan` with each blank that decides a text or a step said to be a variable's, and the
/// variables whose blank decides something else.
fn say(repo: &OdkRepo, only: &[String], mut plan: Plan) -> Result<(Plan, Vec<String>)> {
    let ending = ending(repo, &plan);
    if ending.is_empty() {
        return Ok((plan, Vec::new()));
    }
    let with = stated(&plan)?;
    let mut said = with.clone();
    // The variables whose blank decides something alone, and those of which it does not.
    let (mut shown, mut quiet): (Vec<String>, Vec<String>) = Default::default();
    let mut unsaid: Vec<String> = Vec::new();
    for name in &ending {
        let read_so = read_without(repo, std::slice::from_ref(name))?;
        let Ok(without) = super::planned_from_the_rules(&read_so, only) else {
            unsaid.push(name.clone());
            continue;
        };
        let bare = stated(&without)?;
        if !differ(&with, &bare) {
            quiet.push(name.clone());
            continue;
        }
        let blank = Blank { of: name };
        // Where another variable's blank decides the same step, what is made without this
        // one has to say that too.
        let whose = match blank.taken_from(&with, &said, &bare) {
            None if said != with && repo.make.without_blanks.len() < MOST_DESCRIBED => {
                let (without, _) = say(&read_so, only, without)?;
                blank.taken_from(&said, &said, &stated(&without)?)
            }
            whose => whose,
        };
        match whose {
            Some(whose) => {
                said = whose;
                shown.push(name.clone());
            }
            None => unsaid.push(name.clone()),
        }
    }
    // What several decide together that none does alone (`[ "$(A)" = a ] || [ "$(B)" = b ]`):
    // a run may name them all. One has a part in that where something comes out right as soon
    // as it keeps its blank.
    let all: Vec<String> = shown.into_iter().chain(quiet).collect();
    if all.len() > 1 {
        let wrong_without = |names: &[String]| -> Result<BTreeSet<Place>> {
            Ok(match super::planned_from_the_rules(&read_without(repo, names)?, only) {
                Ok(bare) => places_that_differ(&as_named(&said, names), &stated(&bare)?),
                Err(_) => BTreeSet::from([(None, None)]),
            })
        };
        let wrong = wrong_without(&all)?;
        for name in all.iter().filter(|_| !wrong.is_empty()) {
            let others: Vec<String> = all.iter().filter(|other| *other != name).cloned().collect();
            if !wrong_without(&others)?.is_superset(&wrong) {
                unsaid.push(name.clone());
            }
        }
    }
    let read_back: OwlmakeSpec =
        serde_json::from_value(said).context("internal: a plan did not read back while its blanks were stated")?;
    plan = read_back.into_plan(&repo.dir);
    unsaid.sort();
    Ok((plan, unsaid))
}

/// Describe the build of each run that gives some of the variables `names` their value
/// without the blank it ends with, as a set of values of `plan`. `false` where the plan
/// cannot: it comes out as it was.
fn describe(repo: &OdkRepo, only: &[String], plan: &mut Plan, names: &[String]) -> Result<bool> {
    // A make that a recipe gives other values as well has a set of its own.
    if names.len() > MOST_DESCRIBED || !plan.recipe_assignments.is_empty() {
        return Ok(false);
    }
    let mut described = Vec::new();
    for chosen in 1..1usize << names.len() {
        let some: Vec<String> = names.iter().enumerate().filter(|(n, _)| chosen & (1 << n) != 0).map(|(_, name)| name.clone()).collect();
        let read_so = read_without(repo, &some)?;
        let Ok(without) = super::planned_from_the_rules(&read_so, only) else { return Ok(false) };
        let (without, _) = say(&read_so, only, without)?;
        let values: BTreeMap<String, String> = some.iter().map(|name| (name.clone(), repo.make.bare_default_of_assigned(name))).collect();
        let Some(there) = Described::between(plan, &without, values)? else { return Ok(false) };
        described.push(there);
    }
    described.into_iter().for_each(|there| there.state_in(plan));
    plan.recipe_assignments.sort();
    // The value a run that names none has of each, which one that names it does not give.
    let assigned = names.iter().filter(|name| !plan.parameters.contains_key(*name)).cloned().collect::<Vec<_>>();
    plan.assigned.extend(assigned.into_iter().map(|name| (name.clone(), Some(repo.make.default_of_assigned(&name)))));
    Ok(true)
}

/// How the build of the runs that give a set of values differs from the one a plan describes.
struct Described {
    values: BTreeMap<String, String>,
    #[allow(clippy::type_complexity)]
    differs: (Vec<(super::Told, crate::plan::Branch)>, Vec<crate::plan::GoalCase>, Option<crate::plan::ExportCase>),
    of_the_set: super::OfTheSet,
}

impl Described {
    /// The build `without`, of the runs that give `values`, beside `plan`. `None` where that
    /// cannot say how it is built.
    fn between(plan: &Plan, without: &Plan, values: BTreeMap<String, String>) -> Result<Option<Described>> {
        let mut of_the_set = super::OfTheSet::default();
        let (order, places) = orders::in_one_order(&[orders::patterns_of(plan), orders::patterns_of(without)]);
        // Which pattern targets there are is the same with a blank and without it.
        if order.len() != places[0].len() || order.len() != places[1].len() {
            return Ok(None);
        }
        let of = BranchOf::Assigned(values.clone());
        let differs = super::recipe_assignment_branches(plan, without, &places, &of, &mut of_the_set)?;
        Ok(differs.map(|differs| Described { values, differs, of_the_set }))
    }

    /// Have `plan` state it.
    fn state_in(self, plan: &mut Plan) {
        let (branches, goal, exported) = self.differs;
        super::remove_also(plan, &self.of_the_set.removed);
        for (name, default) in self.of_the_set.defaults {
            plan.parameters.entry(name).or_default().defaults_given.push(default);
        }
        super::add_branches(plan, branches, &self.of_the_set.covered);
        plan.default_target_cases.extend(goal);
        plan.exported_cases.extend(exported);
        plan.recipe_assignments.push(self.values);
    }
}

/// Describe the build of each run that gives a variable the value it has in the runs of a case of
/// the parameters without the blank that one ends with (`V = 1 # one` inside
/// `ifeq ($(X),a)`), as [`describe`] does for the ones it has in every run. A run that names a
/// variable the plan cannot say that of is refused.
fn describe_in_cases(repo: &OdkRepo, only: &[String], plan: &mut Plan) -> Result<()> {
    if !plan.recipe_assignments.is_empty() {
        return Ok(());
    }
    let mut sets: BTreeSet<(String, String)> = BTreeSet::new();
    let is_in_a_case = |name: &String| plan.assigned_cases.iter().any(|case| case.assigned.contains_key(name) || case.fixed.contains_key(name));
    for (name, value) in plan.assigned.iter().filter(|(name, _)| is_in_a_case(name)) {
        sets.extend(value.iter().filter(|value| value.ends_with([' ', '\t'])).map(|value| (name.clone(), value.trim_end().to_string())));
    }
    for (name, parameter) in plan.parameters.iter().filter(|(name, parameter)| parameter.fixed && is_in_a_case(name)) {
        sets.extend(parameter.default.ends_with([' ', '\t']).then(|| (name.clone(), parameter.default.trim_end().to_string())));
    }
    for case in plan.assigned_cases.iter().filter(|case| case.of.cases().is_some()) {
        let assigned = case.assigned.iter().filter_map(|(name, value)| Some((name, value.as_ref()?)));
        for (name, value) in assigned.chain(&case.fixed).filter(|(_, value)| value.ends_with([' ', '\t'])) {
            sets.insert((name.clone(), value.trim_end().to_string()));
        }
    }
    for (name, value) in sets.into_iter().take(MOST_DESCRIBED) {
        let values: BTreeMap<String, String> = [(name, value)].into();
        let Some(there) = super::plan_given(repo, only, &values) else { continue };
        let variables = super::variables::of_a_set(
            &BranchOf::Assigned(values.clone()),
            &values,
            (plan, &super::variables::with_blanks(&repo.make)),
            &there,
        );
        if let Some(there) = Described::between(plan, &there, values)? {
            there.state_in(plan);
            plan.assigned_cases.extend(variables);
        }
    }
    plan.recipe_assignments.sort();
    Ok(())
}

/// `repo` with the variables `names` read without the blank their value ends with, beside
/// those it reads so.
fn read_without(repo: &OdkRepo, names: &[String]) -> Result<OdkRepo> {
    let all: BTreeSet<String> = repo.make.without_blanks.iter().chain(names).cloned().collect();
    repo.read_again(&all).context("internal: a configuration that was read could not be read again")
}

/// Whether two plans as a file states them differ in more than what they say of their
/// variables.
fn differ(one: &Value, other: &Value) -> bool {
    Blank { of: "" }.taken_from(one, one, other).as_ref() != Some(one)
}

/// Where two plans differ: a target and a step of it, by their numbers, or no step where the
/// target does besides them, and no target where the plan does.
type Place = (Option<usize>, Option<usize>);

/// The places where two plans as a file states them [`differ`].
fn places_that_differ(one: &Value, other: &Value) -> BTreeSet<Place> {
    let targets = items_that_differ("targets", one, other);
    let mut places = BTreeSet::new();
    for target in targets {
        let Some(n) = target else {
            places.insert((None, None));
            continue;
        };
        let steps = items_that_differ("steps", &one["targets"][n], &other["targets"][n]);
        places.extend(steps.into_iter().map(|step| (Some(n), step)));
    }
    places
}

/// The items of the list `field` that differ between `one` and `other`, by their numbers, and
/// `None` where the two differ in something else or in how many there are.
fn items_that_differ(field: &str, one: &Value, other: &Value) -> Vec<Option<usize>> {
    if !differ(one, other) {
        return Vec::new();
    }
    let items = |of: &Value| of[field].as_array().cloned().unwrap_or_default();
    let (items, others) = (items(one), items(other));
    let besides = |of: &Value| {
        let mut of = of.clone();
        of[field] = Value::Null;
        of
    };
    if items.len() != others.len() || differ(&besides(one), &besides(other)) {
        return vec![None];
    }
    (0..items.len()).filter(|n| differ(&items[*n], &others[*n])).map(Some).collect()
}

/// The step that is `then` where the blank of the variables `names` is there and `other`
/// where it is not.
fn branch_on(names: &str, then: &[Value], other: &[Value]) -> Value {
    let is_there = json!({ "condition": "shell", "command": format!("[ -n \"{}\" ]", blank_ref(names, " ")) });
    json!({ "op": "branch", "if": is_there, "then": then, "else": other })
}

/// The variables whose blank decides `step`, where it is a [`branch_on`] one.
fn whose_branch(step: &Value) -> Option<&str> {
    let test = step["if"]["command"].as_str()?.strip_prefix("[ -n \"")?.strip_suffix("\" ]")?;
    let reference = param_refs(test).first().copied().filter(|reference| param_ref(reference) == test)?;
    read_blank_ref(reference).map(|(names, _)| names)
}

/// `said` as a run builds it that gives each of the variables `names` its value without the
/// blank.
fn as_named(said: &Value, names: &[String]) -> Value {
    let is_named = |whose: &str| whose.split(',').any(|name| names.iter().any(|named| named == name));
    match said {
        Value::String(text) => {
            let none = |reference: &str| {
                let named = read_blank_ref(reference).is_some_and(|(whose, _)| is_named(whose));
                Ok(if named { String::new() } else { param_ref(reference) })
            };
            Value::String(bind_params(text, &none).unwrap_or_else(|_| text.to_string()))
        }
        Value::Array(items) => {
            let steps = |item: &Value| match whose_branch(item).is_some_and(is_named) {
                true => as_named(&item["else"], names).as_array().cloned().unwrap_or_default(),
                false => vec![as_named(item, names)],
            };
            Value::Array(items.iter().flat_map(steps).collect())
        }
        Value::Object(fields) => {
            Value::Object(fields.iter().map(|(key, value)| (key.clone(), as_named(value, names))).collect())
        }
        other => other.clone(),
    }
}

fn stated(plan: &Plan) -> Result<Value> {
    serde_json::to_value(OwlmakeSpec::from_plan(plan)).context("internal: a plan did not serialize while its blanks were stated")
}

/// The blank the value of one variable ends with.
struct Blank<'a> {
    of: &'a str,
}

/// What a plan says of its variables, whatever a run gives them.
const OF_VARIABLES: [&str; 6] =
    ["assigned", "assigned_cases", "own_variables", "gating_flags", "switch_words", "switch_variables"];

impl Blank<'_> {
    /// `said`, a plan as a file states it, with each blank that `without` lacks, the plan
    /// with the variable read without this one, said to be the variable's. `with` is the
    /// plan with no blank said to be a variable's. `None` where something besides a text or
    /// a step differs, or a step does in which one is said to be another variable's.
    fn taken_from(&self, with: &Value, said: &Value, without: &Value) -> Option<Value> {
        if with == without {
            return Some(said.clone());
        }
        match (with, said, without) {
            (_, Value::String(said), Value::String(without)) => self.taken_from_a_text(said, without).map(Value::String),
            (Value::Array(with), Value::Array(said), Value::Array(without)) => {
                let as_many = with.len() == said.len() && said.len() == without.len();
                let each = || with.iter().zip(said).zip(without);
                as_many.then(|| each().map(|((with, said), without)| self.taken_from(with, said, without)).collect())?
            }
            (Value::Object(with), Value::Object(all), Value::Object(others)) => {
                let of_variables = |key: &str| OF_VARIABLES.contains(&key) || key == "parameters";
                let missing = |key: &String| !of_variables(key) && !(all.contains_key(key) && others.contains_key(key));
                if all.keys().chain(others.keys()).any(missing) {
                    return None;
                }
                let field = |(key, said): (&String, &Value)| {
                    let said = match (with.get(key), others.get(key)) {
                        (_, Some(without)) if key == "parameters" => self.taken_from_defaults(said, without)?,
                        _ if of_variables(key) => said.clone(),
                        // A choice between two texts has a text under each of the last two.
                        (Some(with), Some(without)) if said.is_array() && matches!(key.as_str(), "steps" | "then" | "else") => {
                            self.taken_from_steps(with, said, without)?
                        }
                        (Some(with), Some(without)) => self.taken_from(with, said, without)?,
                        _ => return None,
                    };
                    Some((key.clone(), said))
                };
                all.iter().map(field).collect()
            }
            _ => None,
        }
    }

    /// [`Blank::taken_from`] for the parameters of a plan: the blank is said where the
    /// default of one that is made of the variable holds it. `None` where such a default is
    /// other text without it (`I := $(subst b ,c,$(V))`).
    fn taken_from_defaults(&self, said: &Value, without: &Value) -> Option<Value> {
        let mut said = said.clone();
        for (name, parameter) in said.as_object_mut().into_iter().flatten().filter(|(name, _)| *name != self.of) {
            let default = |of: &Value| of.get("default").cloned().unwrap_or_default();
            let Some(without) = without.get(name) else { continue };
            let said = default(parameter);
            let taken = self.taken_from(&said, &said, &default(without))?;
            if let Some(default) = parameter.get_mut("default") {
                *default = taken;
            }
        }
        Some(said)
    }

    /// [`Blank::taken_from`] for a list of steps: one that is another without the blank is
    /// a branch on it, and so is the whole list where that is.
    fn taken_from_steps(&self, with: &Value, said: &Value, without: &Value) -> Option<Value> {
        let (Value::Array(each_with), Value::Array(each_said), Value::Array(others)) = (with, said, without) else {
            return None;
        };
        let op = |step: &Value| step["op"].as_str().unwrap_or_default().to_string();
        // A step that stands alone: no other goes on from what it makes.
        let alone = |step: &Value| matches!(op(step).as_str(), "print" | "append" | "shell" | "branch");
        let branch = |then: &[Value], other: &[Value]| branch_on(self.of, then, other);
        // Another variable's blank decides between the same two: either does.
        let either = |said: &Value, then: &[Value], other: &[Value]| {
            let names = whose_branch(said)?;
            (*said == branch_on(names, then, other)).then(|| branch_on(&format!("{names},{}", self.of), then, other))
        };
        let one = |((with, said), without): ((&Value, &Value), &Value)| {
            let (then, other) = (std::slice::from_ref(with), std::slice::from_ref(without));
            let by_it = || (said == with && alone(said) && alone(without)).then(|| branch(then, other));
            self.taken_from(with, said, without).or_else(|| either(said, then, other)).or_else(by_it)
        };
        let as_many = each_with.len() == each_said.len() && each_said.len() == others.len();
        let each = as_many.then(|| each_with.iter().zip(each_said).zip(others).map(one).collect::<Option<Value>>()).flatten();
        // What leads a recipe is no part of a branch.
        let leads = |step: &Value| matches!(op(step).as_str(), "capture" | "export");
        let whole = || said == with && !each_said.iter().chain(others).any(leads);
        let either = || Some(json!([either(each_said.first().filter(|_| each_said.len() == 1)?, each_with, others)?]));
        each.or_else(either).or_else(|| whole().then(|| json!([branch(each_said, others)])))
    }

    /// [`Blank::taken_from`] for one text.
    fn taken_from_a_text(&self, said: &str, without: &str) -> Option<String> {
        let mut out = String::with_capacity(said.len());
        let (mut said, mut without) = (said, without);
        // The blanks in a row that `without` lacks.
        let mut lacks = String::new();
        while let Some(c) = said.chars().next() {
            // One already said to be another variable's.
            let reference = said.starts_with(PARAM_REF_OPEN).then(|| param_refs(said).first().copied()).flatten();
            let another = reference.and_then(read_blank_ref);
            let length = another.map_or(c.len_utf8(), |(names, blank)| blank_ref(names, blank).len());
            let (piece, after) = said.split_at(length);
            let there = without.strip_prefix(another.map_or(piece, |(_, blank)| blank));
            if there.is_none() && another.is_none() {
                if !matches!(c, ' ' | '\t') {
                    return None;
                }
                lacks.push(c);
                said = after;
                continue;
            }
            if !lacks.is_empty() {
                out.push_str(&blank_ref(self.of, &std::mem::take(&mut lacks)));
            }
            match (there, another) {
                // A variable made of the other ends with the same blank.
                (None, Some((names, blank))) => out.push_str(&blank_ref(&format!("{names},{}", self.of), blank)),
                (rest, _) => {
                    out.push_str(piece);
                    without = rest.unwrap_or(without);
                }
            }
            said = after;
        }
        if !lacks.is_empty() {
            out.push_str(&blank_ref(self.of, &lacks));
        }
        without.is_empty().then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(of: &str, said: &str, without: &str) -> Option<String> {
        Blank { of }.taken_from_a_text(said, without)
    }

    #[test]
    fn a_blank_is_said_to_be_the_variables_whose_value_ends_with_it() {
        assert_eq!(taken("A", "[a ] [a \t]", "[a] [a]").as_deref(), Some("[a{param:A }] [a{param:A \t}]"));
        // One that is there without the variable's is none of its.
        assert_eq!(taken("A", "a b", "a b").as_deref(), Some("a b"));
        assert_eq!(taken("A", "a b", "a c"), None);
        assert_eq!(taken("A", "a", "a "), None);
        // A reference that is not closed is text.
        assert_eq!(taken("A", "{param:B a ", "{param:B a").as_deref(), Some("{param:B a{param:A }"));
    }

    #[test]
    fn a_blank_said_to_be_one_variables_stays_that_and_may_be_anothers_too() {
        let said = taken("A", "a b ", "ab ").unwrap();
        assert_eq!(said, "a{param:A }b ");
        assert_eq!(taken("B", &said, "a b").as_deref(), Some("a{param:A }b{param:B }"));
        // `B` is made of `A`, and either names a value without the blank for both.
        assert_eq!(taken("B", "[a{param:A }]", "[a]").as_deref(), Some("[a{param:A,B }]"));
    }
}
