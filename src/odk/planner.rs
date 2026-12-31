//! Derive a [`Plan`] from an ingested ODK repository.
//!
//! This is where a `<id>-odk.yaml`, the generated `Makefile` and the project
//! override become the plan: rules are resolved to their effective recipe,
//! prerequisites and `$(eval)` assignments are expanded, and each `$(ROBOT)`
//! invocation is mapped to a plan step. Everything make-shaped is resolved HERE,
//! at plan time, because the executor cannot read a Makefile.

use std::path::Path;

use anyhow::{Context, Result};

use crate::plan::listing::first_prerequisite;
use crate::plan::one_file::{self, OneFile};
use crate::plan::stems::Stem;
use crate::plan::step::{Capture, Condition, Op, Step};
use crate::plan::{ArtefactPlan, ImportPlan, Plan};

use super::elsewhere::Build;
use super::makefile::{Autos, Made, MakeModel, Needed};
use super::robot;
use super::workflows::Version;
use super::OdkRepo;

mod blanks;
mod halves;
mod lines_alone;
mod orders;
mod patterns;
mod stops;
mod turned;
mod variables;

pub fn build(repo: &OdkRepo, only: &[String]) -> Result<Plan> {
    let plan = match repo.edit_file {
        Some(_) => spelled(build_edit_only(repo, only), repo)?,
        None => planned_from_the_rules(repo, only)?,
    };
    blanks::state_whose_each_is(repo, only, plan)
}

/// The plan the rules of `repo` give, spelled as a file states it.
fn planned_from_the_rules(repo: &OdkRepo, only: &[String]) -> Result<Plan> {
    spelled(build_from_the_rules(repo, only)?, repo)
}

/// `plan` with each path and each command line spelled one way, whatever the rules
/// spelled, and its targets listed by the names that gives them.
fn spelled(plan: Plan, repo: &OdkRepo) -> Result<Plan> {
    let mut plan = crate::spec::spell_one_way(&plan, &repo.dir, &super::makefile::with_percents)?;
    by_name(&mut plan.artefacts);
    by_name(&mut plan.prerequisites);
    Ok(plan)
}

/// Whether the build of `repo` makes something with an engine of owlmake's own: a
/// mirror, an import module or the pattern products. One no plan can be written of
/// without its switches is taken for one that does.
pub(super) fn makes_with_an_engine(repo: &OdkRepo) -> bool {
    let mirrors = mirror_dir(&repo.make);
    let a_mirror = |target: &str| {
        target.starts_with("mirror-") || Path::new(target).parent().is_some_and(|folder| folder == Path::new(&mirrors))
    };
    let of_an_engine = |plan: Plan| {
        let mut targets = plan.artefacts.iter().chain(&plan.prerequisites).chain(&plan.pattern_targets);
        !plan.imports.is_empty() || plan.dosdp.is_some() || targets.any(|a| a_mirror(&a.target))
    };
    build_as_resolved(repo, &[]).map_or(true, of_an_engine)
}

/// State each switch the configuration leaves to the run among the parameters, so
/// that a run's environment gives it a value ([`crate::plan::Parameter::switch`]). One
/// the plan describes a single half of is held to the value it has there.
fn state_run_switches(make: &MakeModel, plan: &mut Plan) {
    for (name, default) in make.run_switches() {
        let varies = plan.switches().contains(name.as_str());
        if !varies && !plan.gating_flags.contains_key(&name) {
            continue;
        }
        let parameter = plan.parameters.entry(name).or_default();
        parameter.default = default;
        parameter.switch = varies;
        parameter.fixed |= !varies;
    }
}

/// State how the conditionals of the configuration tell the values of the release version
/// and of the day apart, where that is all either decides of the plan's shape
/// ([`crate::plan::Plan::switch_words`]). `make` has been resolved in every way it is.
fn state_input_words(make: &MakeModel, plan: &mut Plan) {
    for name in MakeModel::RELEASE_VERSION_VARS.iter().filter(|name| plan.gating_flags.contains_key(**name)) {
        plan.switch_words.extend(make.input_words(name).map(|words| (name.to_string(), words)));
    }
}

/// Leave out of the parameters the release version and the day where nothing of the plan
/// reads them: a value the environment gives one is then no value of the build's. So is the
/// command that reads the file one of them is in (`VERSION := v$(shell cat version.txt)`),
/// where the plan names that file and refers to nothing the command prints, and so is what a
/// switch makes of either ([`crate::plan::SwitchVariables::inputs`]).
fn drop_unread_inputs(plan: &mut Plan) -> Result<()> {
    use crate::plan::{param_ref, step::capture_ref, VERSION_REF, VERSION_TODAY};
    let stated = |plan: &Plan| {
        serde_json::to_string(&crate::spec::OwlmakeSpec::from_plan(plan))
            .context("internal: a plan did not serialize while looking for what it reads")
    };
    for (name, reference) in [("VERSION", VERSION_REF), ("TODAY", VERSION_TODAY)] {
        let parameter = plan.parameters.remove(name);
        let of_switches: Vec<_> = plan.switch_variables.iter_mut().map(|case| case.inputs.remove(name)).collect();
        if parameter.is_some() || of_switches.iter().any(Option::is_some) {
            let text = stated(plan)?;
            let is_read = text.contains(reference) || text.contains(&param_ref(name));
            let decides = |p: &crate::plan::Parameter| p.fixed || p.defined || !p.cases.is_empty() || plan.gating_flags.contains_key(name);
            if let Some(parameter) = parameter.filter(|p| is_read || decides(p)) {
                plan.parameters.insert(name.to_string(), parameter);
            }
            for (case, input) in plan.switch_variables.iter_mut().zip(of_switches).filter(|_| is_read) {
                case.inputs.extend(input.map(|input| (name.to_string(), input)));
            }
        }
        let reads_a_file = |command: &str| super::makefile::read_file_command(command).is_some();
        if plan.captures.iter().any(|(of, c)| of == name && reads_a_file(&c.command)) && !stated(plan)?.contains(&capture_ref(name)) {
            plan.captures.retain(|(of, _)| of != name);
        }
    }
    // A case that says nothing now is one only where it stands over what one of fewer
    // switches says.
    let before: std::collections::BTreeSet<String> = plan.switches().into_iter().map(str::to_string).collect();
    let cases = plan.switch_variables.clone();
    let says = |case: &crate::plan::SwitchVariables| !(case.assigned.is_empty() && case.fixed.is_empty() && case.inputs.is_empty());
    let over_another = |case: &crate::plan::SwitchVariables| {
        let within = |other: &crate::plan::SwitchVariables| match (other.of.switches(), case.of.switches()) {
            (Some(fewer), Some(more)) => fewer.len() < more.len() && fewer.iter().all(|(flag, value)| more.get(flag) == Some(value)),
            _ => false,
        };
        cases.iter().any(|other| says(other) && within(other))
    };
    plan.switch_variables.retain(|case| says(case) || over_another(case));
    // A switch only those cases were of decides nothing either.
    let left: std::collections::BTreeSet<String> = plan.switches().into_iter().map(str::to_string).collect();
    for flag in before.difference(&left) {
        plan.gating_flags.remove(flag);
        plan.switch_words.remove(flag);
    }
    Ok(())
}

/// The plan the rules of `repo` give under every value a run may give.
///
/// Which variables pass from one recipe to another ([`MakeModel::handed_over`]) is
/// known once every recipe has been read, in every resolution of the configuration, and
/// each recipe has to be read knowing it: where one does, the configuration is resolved
/// and planned again.
///
/// So is one whose plan holds a parameter to its default that may be a switch
/// ([`MakeModel::may_be_switches_of_the_run`]): taken for one, a run may give it either
/// value. Where no plan can be written of it then, the one there is stands.
fn build_from_the_rules(repo: &OdkRepo, only: &[String]) -> Result<Plan> {
    let mut knowing: Option<OdkRepo> = None;
    loop {
        let repo = knowing.as_ref().unwrap_or(repo);
        let mut prevent = std::collections::BTreeSet::new();
        let plan = build_as_resolved(repo, only).and_then(|mut plan| {
            record_parameter_cases(repo, only, &mut plan)?;
            // A file that states every rule states the values its recipes give as well.
            if !repo.own_build() {
                prevent = record_recipe_assignments(repo, only, &mut plan)?;
            }
            for (name, capture) in &mut plan.captures {
                capture.given_by_command_line |= repo.make.is_what_a_command_prints(name);
            }
            state_input_words(&repo.make, &mut plan);
            drop_unread_inputs(&mut plan)?;
            state_run_switches(&repo.make, &mut plan);
            Ok(plan)
        });
        let handed = repo.make.handed_over();
        if handed == repo.make.handed {
            let Ok(plan) = plan else { return plan };
            let is_held = |name: &&&String| plan.parameters.get(**name).is_some_and(|parameter| parameter.fixed);
            let switches: std::collections::BTreeSet<String> =
                repo.make.may_be_switches_of_the_run().iter().filter(is_held).map(|name| name.to_string()).collect();
            if !switches.is_empty() {
                let switches = switches.union(repo.make.switches_of_the_run()).cloned().collect();
                let with_switches = repo.with_switches_of_the_run(&switches).map(|repo| build_from_the_rules(&repo, only));
                if let Some(Ok(plan)) = with_switches {
                    return Ok(plan);
                }
            }
            // One that a conditional assigns for some runs and leaves to the environment of the
            // others is told by where a run gives it its value.
            let left = repo.make.left_to_some_runs();
            if left != repo.make.left_to_some {
                let telling = repo.telling_what_the_environment_gives(&left);
                return build_from_the_rules(&telling.context("internal: a configuration that was read could not be read again")?, only);
            }
            if prevent.is_empty() {
                return Ok(plan);
            }
            // A make the build starts comes before a value only a run's command line gives:
            // the variables that keep the plan from stating one hold what the configuration
            // makes them, where that has the plan state it.
            let holding = repo.holding_to_the_configuration(&prevent).and_then(|repo| build_from_the_rules(&repo, only).ok());
            let states_more = |other: &Plan| other.recipe_assignments.len() > plan.recipe_assignments.len();
            return Ok(holding.filter(states_more).unwrap_or(plan));
        }
        let again = repo.handing_over(handed);
        knowing = Some(again.ok_or_else(|| anyhow::anyhow!("internal: a configuration that was read could not be read again"))?);
    }
}

/// The most resolutions of one configuration a plan is written from: the
/// combinations of the cases of the parameters its conditionals test.
pub(super) const MOST_CASE_COMBINATIONS: usize = 32;

/// The most resolutions of one configuration a plan is written from where defaults it
/// makes of something else are among its parameters
/// ([`crate::plan::Parameter::computed`]): under each combination of the cases its
/// conditionals tell apart, one for each such default a run may name, and one more for
/// each choice of several that a target reads together.
const MOST_READINGS: usize = 128;

/// Record how each target is built under every case of the parameters the
/// configuration's conditionals test.
///
/// `plan` is the build with every parameter at its default. A conditional on
/// a parameter has an outcome for each case of it, and a run's value selects
/// one, so the configuration is resolved again under each combination of
/// cases and planned whole. A target that comes out differently carries the
/// other outcome as a branch ([`crate::plan::BranchOf::Parameters`]), named
/// by the case of each parameter it depends on; one that exists under some
/// case only is a target with no rule under the others. A parameter no target
/// depends on decides nothing, and a run gives it any value.
///
/// A parameter whose default the configuration makes of something else
/// ([`crate::plan::Parameter::computed`]) has a case more, the one of a run that names
/// no value: the steps then hold what makes the default, and refer to the parameter in
/// a run that names one. One the configuration gives a value of its own somewhere
/// ([`crate::plan::Parameter::replaced_by_command_line`]) has each case once more, for a
/// value a command line gives, which stands there too.
///
/// A parameter stays held to its default where the plan cannot say what
/// another case of it builds: where something other than a target or the default
/// goal differs — an import, a listing, what a switch makes of what is
/// exported — where the configuration cannot be planned under the case,
/// and where there are more combinations than [`MOST_CASE_COMBINATIONS`], or, of the
/// ones with a default the configuration makes, than [`MOST_READINGS`].
fn record_parameter_cases(repo: &OdkRepo, only: &[String], plan: &mut Plan) -> Result<()> {
    tell_parameters_apart(repo, only, plan)?;
    // Where a run's value stands in the place of the one a target has of its own, no run is
    // held to that.
    let told: std::collections::BTreeSet<&String> =
        plan.parameters.iter().filter(|(_, p)| p.is_told_by_name()).map(|(name, _)| name).collect();
    for a in plan.artefacts.iter_mut().chain(&mut plan.prerequisites).chain(&mut plan.pattern_targets) {
        let own = repo.make.own_variables(a.name());
        let is_told = |name: &String| told.contains(name) && own.get(name).is_some_and(|own| repo.make.yields_to_a_command_line(name, own));
        a.own_variables.retain(|name, _| !is_told(name));
        a.branches.iter_mut().for_each(|b| b.own_variables.retain(|name, _| !is_told(name)));
    }
    Ok(())
}

/// [`record_parameter_cases`], for the parameters as `plan` comes to state them.
fn tell_parameters_apart(repo: &OdkRepo, only: &[String], plan: &mut Plan) -> Result<()> {
    use crate::plan::{Branch, BranchOf, Case};
    let make = &repo.make;
    // What a plan says besides its targets and its parameters, and each target
    // as the plan file would write it.
    let rest = |plan: &Plan| -> Result<serde_json::Value> {
        let mut value = serde_json::to_value(crate::spec::OwlmakeSpec::from_plan(plan))?;
        let artefacts: Vec<&str> = plan.artefacts.iter().map(|a| a.target.as_str()).collect();
        if let Some(fields) = value.as_object_mut() {
            fields.remove("targets");
            fields.remove("parameters");
            fields.remove("default_targets");
            fields.remove("default_target_cases");
            fields.remove("gating_flags");
            fields.remove("switch_words");
            // The values of the variables a value of a switch assigns are compared as such.
            fields.remove("switch_variables");
            let others = plan.switch_variables.iter().map(|case| (&case.of, &case.fixed, &case.inputs));
            let others: Vec<_> = others.filter(|(_, fixed, inputs)| !(fixed.is_empty() && inputs.is_empty())).collect();
            fields.insert("held under a switch".to_string(), serde_json::json!(format!("{others:?}")));
            fields.remove("exported");
            fields.remove("shell");
            fields.remove("transient_targets");
            fields.remove("captures");
            fields.insert("captures".to_string(), serde_json::to_value(lines_alone::of_assignments(plan, make))?);
            fields.insert("artefacts in order".to_string(), serde_json::json!(artefacts));
            fields.insert("refresh_groups".to_string(), serde_json::to_value(groups_of_no_target(plan))?);
            fields.insert("imports".to_string(), of_no_target(plan, fields.get("imports")));
        }
        Ok(value)
    };
    // Which groups keep a target is said with what its switches make of it.
    let written = |plan: &Plan, a: &ArtefactPlan| -> Result<(String, String)> {
        let mut alone = a.clone();
        alone.branches.clear();
        let switches: Vec<Branch> = a.branches.iter().filter(|b| b.switches().is_some()).cloned().collect();
        let switches = ArtefactPlan { branches: switches, ..crate::spec::ArtefactSpec::named(&a.target).into_plan() };
        Ok((
            serde_json::to_string(&crate::spec::ArtefactSpec::from_plan(&alone))?,
            serde_json::to_string(&(crate::spec::ArtefactSpec::from_plan(&switches), halves::keeping(plan, a)))?,
        ))
    };
    let first = make.parameters();
    let stops = stops::Stops::of(repo, plan)?;
    'cases: loop {
        // Where the plan cannot tell a value a command line gives a variable the
        // configuration gives one of its own, it still tells one of the environment.
        for name in make.all_replaced_by_command_line().iter().filter(|name| make.holds_to_its_default(name)) {
            make.leave_to_the_configuration(name, first.get(name));
        }
        let tested = make.tested_parameters();
        if tested.is_empty() {
            break;
        }
        let names: Vec<&String> = tested.keys().collect();
        // Whether a run that names no value is a case of its own for each, and one whose command
        // line does.
        let told = |make: &MakeModel| -> Vec<(bool, bool)> {
            names.iter().map(|name| (make.computed(name), make.replaced_by_command_line(name))).collect()
        };
        let told_before = told(make);
        // The cases of each parameter, the one of its default first.
        let cases: Vec<Vec<Case>> = names
            .iter()
            .map(|name| {
                let texts = &tested[*name];
                let default = match (make.assumed_case(name), make.computed(name)) {
                    // One the build does not stop under, where it does under its default.
                    (Some(case), _) => case,
                    (None, true) => Case::Unnamed,
                    (None, false) => make.case_of(name, texts),
                };
                let told = texts.cases();
                let replaced = told.iter().filter_map(|case| match case {
                    Case::Is(text) => Some(Case::Replaced(Some(text.clone()))),
                    _ => None,
                });
                let replaced: Vec<Case> = replaced.chain([Case::Replaced(None)]).collect();
                let unnamed = make.computed(name).then_some(Case::Unnamed);
                let others = told.into_iter().chain([Case::Other]).chain(unnamed).filter(|c| *c != default);
                let replaced = replaced.into_iter().filter(|_| make.replaced_by_command_line(name));
                std::iter::once(default.clone()).chain(others).chain(replaced).collect()
            })
            .collect();
        let stopped = stops.table(&names, &cases)?;
        // A parameter no conditional tests is told apart by whether a run names it, and by
        // whether that is any text where a line adds to it. That changes the text of what
        // reads it and nothing else, so what it comes to with another such parameter is for
        // the targets that read both to say.
        let (named, compared): (Vec<usize>, Vec<usize>) =
            (0..names.len()).partition(|p| tested[names[*p]].by_no_conditional());
        let hold = |which: &[usize]| which.iter().for_each(|p| make.fix_parameter(names[*p]));
        let Some(mut wanted) = choices_among(&cases, &compared) else {
            // Of those a conditional compares together, one held leaves fewer cases to the
            // others, and there may then be few enough.
            let together = compared.iter().copied().filter(|p| tested[names[*p]].beside_others);
            match together.max_by_key(|p| cases[*p].len()) {
                Some(most) => hold(&[most]),
                None => hold(&compared),
            }
            continue;
        };
        let with_one_named: Vec<Vec<usize>> = wanted
            .iter()
            .flat_map(|choice| {
                let each = named.iter().flat_map(|p| (1..cases[*p].len()).map(move |case| (*p, case)));
                each.map(|(p, case)| {
                    let mut choice = choice.clone();
                    choice[p] = case;
                    choice
                })
            })
            .collect();
        wanted.extend(with_one_named);
        let mut readings: Vec<Reading> = Vec::new();
        // The choices whose cases are those of no run that a line of the configuration does not
        // stop.
        let mut stopping: Vec<Vec<usize>> = Vec::new();
        // What is told apart by the cases, and the pattern targets of all of them in one order.
        let (told_apart, patterns) = loop {
            if readings.len() + wanted.len() > MOST_READINGS {
                hold(&named);
                continue 'cases;
            }
            let assumed = |choice: &[usize]| -> Vec<(String, Case)> {
                choice.iter().enumerate().map(|(p, case)| (names[p].clone(), cases[p][*case].clone())).collect()
            };
            let of_a_half = |half: &OdkRepo| Reading::of(Vec::new(), &build_as_resolved(half, only)?, &half.make, &rest, &written);
            for choice in wanted {
                if !choice.iter().all(|case| *case == 0) && !stopped.leaves(&|p| choice[p] != 0, &choice) {
                    stopping.push(choice);
                    continue;
                }
                // The cases it is read under: those of `choice`, or others that build the same
                // where a run of `choice` goes on.
                let read_as = stops.instead_of(&stopped, &choice, &assumed, &|here, there| Ok(of_a_half(here)?.builds_as(&of_a_half(there)?)));
                let reading = if read_as.iter().all(|case| *case == 0) {
                    Reading::of(choice, plan, make, &rest, &written)?
                } else {
                    let alt = repo.assuming(&assumed(&read_as));
                    let planned = alt.and_then(|alt| Some((build_as_resolved(&alt, only).ok()?, alt)));
                    let Some((planned, alt)) = planned else {
                        (0..names.len()).filter(|p| choice[*p] != 0).for_each(|p| make.fix_parameter(names[p]));
                        continue 'cases;
                    };
                    // A switch the configuration gives another value there may be all that the case
                    // decides.
                    let mut copy = crate::spec::OwlmakeSpec::from_plan(&planned).into_plan(&repo.dir);
                    copy.assigned = alt.make.assigned();
                    let turned = turned::as_written_under(plan, copy, &|flag| alt.make.assigns_alone(flag));
                    let turned = turned
                        .map(|mut turned| {
                            // What the variables are is stated once every reading is made.
                            let assigned = std::mem::replace(&mut turned.plan.assigned, planned.assigned.clone());
                            let reading = Reading::of(choice.clone(), &turned.plan, &alt.make, &rest, &written)?;
                            Ok::<_, anyhow::Error>((reading, turned, assigned))
                        })
                        .transpose()?;
                    let is_so = |(reading, turned, _): &(Reading, turned::Turned, _)| {
                        let first = readings.iter().find(|reading| reading.choice.iter().all(|case| *case == 0));
                        !turned.has_halves || first.is_some_and(|first| reading.builds_as(first))
                    };
                    let (reading, planned) = match turned.filter(is_so) {
                        Some((reading, turned, assigned)) => {
                            let of_a_half = turned.plan.switch_variables.iter().flat_map(|case| case.assigned.keys());
                            let assigned = of_a_half.filter_map(|name| Some((name.clone(), assigned.get(name)?.clone())));
                            let assigned = if turned.has_halves { assigned.collect() } else { Default::default() };
                            (Reading { given_there: turned.given, assigned_when_turned: assigned, ..reading }, turned.plan)
                        }
                        None => (Reading::of(choice, &planned, &alt.make, &rest, &written)?, planned),
                    };
                    make.note_left_to_the_run_by(&alt.make);
                    Reading { plan: Some(planned), make: Some(alt.make), ..reading }
                };
                readings.push(reading);
            }
            // The pattern targets of every case, in one order.
            let lists: Vec<Vec<String>> = readings.iter().map(|reading| reading.patterns.clone()).collect();
            let (patterns, places) = orders::in_one_order(&lists);
            readings.iter_mut().zip(places).for_each(|(reading, places)| reading.stand(places));
            // A resolution under another case may read a conditional none read
            // before, or decide part of the plan's shape under a parameter.
            if make.tested_parameters() != tested || told(make) != told_before {
                continue 'cases;
            }
            readings.sort_by(|a, b| a.choice.iter().rev().cmp(b.choice.iter().rev()));
            // Another case may have made a variable a parameter that the readings before it
            // did not know for one.
            let parameters = make.parameters();
            // So it may have read a variable that they did not.
            for reading in &mut readings {
                reading.assigned = variables::with_blanks(reading.make.as_ref().unwrap_or(make));
                reading.assigned.extend(reading.assigned_when_turned.clone());
            }
            let told_apart = ToldApart::by(&readings, names.len(), &parameters);
            // What depends on several parameters is built some way under each choice of
            // their cases.
            wanted = Vec::new();
            for depends in told_apart.all() {
                let Some(choices) = choices_among(&cases, depends) else {
                    hold(&named);
                    continue 'cases;
                };
                let known = |choice: &Vec<usize>| {
                    readings.iter().any(|r| r.choice == *choice) || stopping.contains(choice)
                };
                let new = |choice: &Vec<usize>| !known(choice) && !wanted.contains(choice);
                let choices: Vec<Vec<usize>> = choices.into_iter().filter(new).collect();
                wanted.extend(choices);
            }
            if wanted.is_empty() {
                break (told_apart, patterns);
            }
        };
        let plan_of = |i: usize| -> &Plan { readings[i].plan.as_ref().unwrap_or(plan) };
        let combinations = readings.len();
        let at = |i: usize, p: usize| readings[i].choice[p];
        // Whether reading `i` has every parameter but those of `depends` at its default.
        let of_these = |i: usize, depends: &[usize]| (0..names.len()).all(|p| depends.contains(&p) || at(i, p) == 0);
        let of_cases = |i: usize, depends: &[usize]| -> Vec<(String, Case)> {
            depends.iter().map(|p| (names[*p].clone(), cases[*p][at(i, *p)].clone())).collect()
        };
        // The parameters the plan cannot say another case of.
        let mut held: std::collections::BTreeSet<usize> = told_apart.rest.iter().copied().collect();
        // Whether some run of the cases of reading `i` is not stopped, those of `depends` alone.
        let is_run = |i: usize, depends: &[usize]| stopped.leaves(&|p| depends.contains(&p), &readings[i].choice);
        // What a bare build makes is told apart by case as a target is.
        let goal_depends = &told_apart.goal;
        let goals: Vec<crate::plan::GoalCase> = (1..combinations)
            .filter(|i| of_these(*i, goal_depends) && is_run(*i, goal_depends))
            .filter(|i| plan_of(*i).default_targets != plan.default_targets)
            .map(|i| crate::plan::GoalCase {
                of: BranchOf::Parameters(of_cases(i, goal_depends)),
                targets: plan_of(i).default_targets.clone(),
            })
            .collect();
        // So is what the build exports, and the shell its command lines run in.
        let export_depends = &told_apart.exported;
        let exports: Vec<crate::plan::ExportCase> = (1..combinations)
            .filter(|i| of_these(*i, export_depends) && is_run(*i, export_depends))
            .filter_map(|i| {
                let of = BranchOf::Parameters(of_cases(i, export_depends));
                crate::plan::ExportCase::between(of, plan.surroundings(), plan_of(i).surroundings())
            })
            .collect();
        // And the lines alone that a run reads.
        let starts: Vec<(Vec<crate::plan::Given>, &[(String, crate::plan::step::Capture)])> = (0..combinations)
            .filter(|i| of_these(*i, &told_apart.start) && (*i == 0 || is_run(*i, &told_apart.start)))
            .map(|i| (crate::plan::Given::of(&of_cases(i, &told_apart.start)), readings[i].captures.as_slice()))
            .collect();
        let captures = lines_alone::by_case(&starts);
        if !exports.is_empty() && plan.exported_cases.iter().any(|e| e.of.switches().is_some()) {
            held.extend(export_depends.iter().copied());
        }
        // What a switch makes of the goal or of a target is stated once, for every case of the
        // parameters, and where that is not one thing for all of them, for each.
        let goal_of = |i: usize| halves::Ways::of_goal(&plan_of(i).default_targets, &plan_of(i).default_target_cases);
        let mut goals = goals;
        let of_the_goal: Vec<usize> = (1..combinations).filter(|i| of_these(*i, goal_depends)).collect();
        let same = |one: &Vec<String>, other: &Vec<String>| one == other;
        let missing: Option<Vec<_>> = of_the_goal.iter().map(|i| goal_of(0).to_state(&goal_of(*i), &same)).collect();
        let missing = halves::stated_for_all(missing, of_the_goal.iter().map(|i| goal_of(*i)), &same);
        let stated: Vec<(BranchOf, Vec<String>)> = match missing {
            Some(missing) => missing.into_iter().map(|(values, targets)| (BranchOf::Switches(values), targets)).collect(),
            None => {
                goals.clear();
                let runs = of_the_goal.into_iter().filter(|i| is_run(*i, goal_depends));
                let others: Vec<_> = runs.map(|i| (BranchOf::Parameters(of_cases(i, goal_depends)), goal_of(i))).collect();
                halves::run_by_run(&goal_of(0), &others, &Default::default())
            }
        };
        for (of, targets) in stated {
            let goal = crate::plan::GoalCase { of, targets };
            if !goals.contains(&goal) {
                goals.push(goal);
            }
        }
        let mut branches: Vec<(Told, Vec<Branch>)> = Vec::new();
        for (target, depends) in &told_apart.targets {
            let of_reading = |i: usize| {
                Reading::targets(plan_of(i), &readings[i].places).filter(|(name, _)| name == target).last().map(|(_, a)| a)
            };
            let ways = |i: usize| {
                let a = of_reading(i);
                halves::Ways::of_target(a, &a.map(|a| halves::keeping(plan_of(i), a)).unwrap_or_default())
            };
            let switches = |i: usize| readings[i].targets.get(target).map(|written| written.1.as_str());
            // One reading for each choice of cases of the parameters the target
            // depends on, every other parameter at its default, and none where every run of
            // those cases stops.
            let runs: Vec<usize> = (1..combinations).filter(|i| of_these(*i, depends) && is_run(*i, depends)).collect();
            let differ = (0..combinations).filter(|i| switches(*i) != switches(0));
            let missing: Option<Vec<_>> = differ.map(|i| ways(0).to_state(&ways(i), &halves::build_alike)).collect();
            let missing = halves::stated_for_all(missing, runs.iter().map(|i| ways(*i)), &halves::build_alike);
            let mut of_target: Vec<Branch> = Vec::new();
            let Some(missing) = missing else {
                let others: Vec<_> = runs.iter().map(|i| (BranchOf::Parameters(of_cases(*i, depends)), ways(*i))).collect();
                let covering = |i: usize| of_reading(i).map(|a| halves::covering(plan_of(i), a)).unwrap_or_default();
                let stated = halves::run_by_run(&ways(0), &others, &(0..combinations).flat_map(covering).collect());
                branches.push((target.clone(), stated.into_iter().map(|(of, branch)| Branch { of, ..branch }).collect()));
                continue;
            };
            for (values, branch) in missing {
                let of = BranchOf::Switches(values);
                if !of_target.iter().any(|b| b.of == of) {
                    of_target.push(Branch { of, ..branch });
                }
            }
            for i in runs {
                if readings[i].targets.get(target) == readings[0].targets.get(target) {
                    continue;
                }
                let of = BranchOf::Parameters(of_cases(i, depends));
                of_target.push(match of_reading(i) {
                    Some(a) => Branch::of(of, a),
                    None => halves::with_no_rule(of),
                });
            }
            branches.push((target.clone(), of_target));
        }
        if !held.is_empty() {
            held.iter().for_each(|p| make.fix_parameter(names[*p]));
            continue;
        }
        let mut deciding: std::collections::BTreeSet<String> =
            goals.iter().flat_map(|g| g.cases().into_iter().flatten().map(|(name, _)| name.clone())).collect();
        deciding.extend(exports.iter().flat_map(|e| e.of.cases().into_iter().flatten().map(|(name, _)| name.clone())));
        let groups: Vec<crate::plan::RefreshGroup> = (1..combinations).flat_map(|i| plan_of(i).refresh_groups.clone()).collect();
        plan.exported_cases.retain(|e| e.of.switches().is_some());
        plan.exported_cases.extend(exports);
        plan.default_target_cases.retain(|g| g.switches().is_some());
        plan.default_target_cases.extend(goals);
        deciding.extend(told_apart.start.iter().map(|p| names[*p].clone()));
        plan.captures = captures;
        readings.iter().for_each(|reading| remove_also(plan, &reading.transient));
        for (flag, (value, words)) in readings.iter().flat_map(|reading| &reading.switches) {
            plan.gating_flags.entry(flag.clone()).or_insert_with(|| value.clone());
            if let Some(words) = words {
                plan.switch_words.entry(flag.clone()).or_insert_with(|| words.clone());
            }
        }
        groups.iter().for_each(|group| keep_also(plan, group));
        orders::stand_in(plan, &patterns, &readings[0].places);
        for (target, of_target) in branches {
            for b in &of_target {
                deciding.extend(b.cases().into_iter().flatten().map(|(name, _)| name.clone()));
            }
            state_ways(plan, target, of_target);
        }
        orders::drop_those_of_no_run(plan);
        // Which runs stop, by the parameters and the switches that decide it.
        stops.state(plan, &stopped, &names, &cases);
        deciding.extend(stopped.depends.iter().map(|p| names[*p].clone()));
        plan.parameters = make.parameters();
        plan.assigned = make.assigned();
        // What the variables are for the runs of each case, where that differs.
        let cases_of = |i: usize, depends: &[usize]| {
            (of_these(i, depends) && (i == 0 || is_run(i, depends))).then(|| of_cases(i, depends))
        };
        let by_case = variables::state_by_case(make, plan, &readings, &told_apart.variables, &cases_of);
        deciding.extend(by_case.into_iter().map(|p| names[p].clone()));
        for name in deciding {
            // One that is read under the other value of a switch alone, or that decides nothing
            // but which runs stop, is none of what this resolution reads.
            let default = || if make.assigns(&name) { String::new() } else { make.default_of(&name) };
            let read_by_none = || crate::plan::Parameter { default: default(), ..Default::default() };
            let parameter = plan.parameters.entry(name.clone()).or_insert_with(read_by_none);
            parameter.computed |= make.computed(&name) && !(parameter.fixed && make.has_text_by_default(&name));
            parameter.replaced_by_command_line |= make.replaced_by_command_line(&name);
            parameter.cases = tested[&name].as_it_is();
            parameter.stripped_cases = tested[&name].stripped.clone();
        }
        return refuse_what_is_not_stopped(repo, plan);
    }
    stops.state(plan, &stops.table(&[], &[])?, &[], &[]);
    plan.parameters = make.parameters();
    plan.assigned = make.assigned();
    refuse_what_is_not_stopped(repo, plan)
}

/// Refuse the plan where the configuration stops the build of a run that says nothing of its
/// parameters and `plan` does not say so: part of it is decided by one of those that the
/// line which stops it asks about, in a way no case of it records.
fn refuse_what_is_not_stopped(repo: &OdkRepo, plan: &Plan) -> Result<()> {
    let is_stated = |name: &String| {
        plan.stops.iter().any(|stop| stop.of.cases().is_some_and(|cases| cases.iter().any(|(of, _)| of == name)))
    };
    if let Some((name, _)) = repo.assumed.iter().find(|(name, _)| !is_stated(name)) {
        anyhow::bail!("{}", stops::by_a_value_that_decides_more(name));
    }
    // Where a target is named by what every run gives, each run that names no value has to stop.
    let stops_without = |name: &str| {
        let is_it = |cases: &[(String, crate::plan::Case)]| match cases {
            [(of, crate::plan::Case::Unnamed)] => of == name,
            [(of, crate::plan::Case::Is(text))] => of == name && *text == repo.make.default_of(name),
            _ => false,
        };
        plan.stops.iter().any(|stop| stop.under.is_empty() && stop.of.cases().is_some_and(is_it))
    };
    let targets = plan.artefacts.iter().chain(&plan.prerequisites).chain(&plan.pattern_targets);
    let mut names = targets.flat_map(|a| crate::plan::param_refs(&a.target)).filter(|name| repo.make.named_by_every_run.contains(*name));
    match names.find(|name| !stops_without(name)) {
        Some(name) => anyhow::bail!("{}", stops::by_a_value_that_decides_more(name)),
        None => Ok(()),
    }
}

/// Every choice of cases of the parameters `which`, each other at its default: for each
/// parameter, which of its `cases` it is. `None` where there are more than a plan is
/// written from.
fn choices_among(cases: &[Vec<crate::plan::Case>], which: &[usize]) -> Option<Vec<Vec<usize>>> {
    let mut choices = vec![vec![0; cases.len()]];
    for p in which {
        if choices.len() * cases[*p].len() > MOST_CASE_COMBINATIONS {
            return None;
        }
        let with = |case: usize| {
            choices.iter().map(move |choice| {
                let mut choice = choice.clone();
                choice[*p] = case;
                choice
            })
        };
        choices = (0..cases[*p].len()).flat_map(with).collect();
    }
    Some(choices)
}

/// The build under one choice of cases of its parameters ([`record_parameter_cases`]).
struct Reading {
    choice: Vec<usize>,
    /// The plan, and the configuration it is of; `None` where it is the one written under
    /// every default.
    plan: Option<Plan>,
    make: Option<MakeModel>,
    /// The variables the configuration assigns there, and those of them that nothing a run's
    /// environment gives has a part in ([`MakeModel::assigns_alone`]).
    assigns: std::collections::BTreeSet<String>,
    alone: std::collections::BTreeSet<String>,
    /// The variables it assigns that the build reads, with the value of each, and what the plan
    /// states of them under other values of the switches.
    assigned: std::collections::BTreeMap<String, Option<String>>,
    switch_variables: Vec<crate::plan::SwitchVariables>,
    /// The switches something of it depends on, each with the value it is written under and the
    /// texts that tell its values apart.
    switches: std::collections::BTreeMap<String, (String, Option<crate::plan::SwitchWords>)>,
    /// The switches the configuration gives another value there than the plan is written under,
    /// where that is what the plan is turned round for ([`turned`]), and what it assigns then.
    given_there: Values,
    assigned_when_turned: std::collections::BTreeMap<String, Option<String>>,
    /// What the plan says besides its targets and its parameters.
    rest: serde_json::Value,
    goal: Vec<String>,
    /// What a bare build makes under other values of the switches.
    goal_cases: Vec<crate::plan::GoalCase>,
    exported: std::collections::BTreeMap<String, crate::plan::Exported>,
    shell: crate::plan::RecipeShell,
    /// The files the build removes when it is done with them.
    transient: Vec<String>,
    /// What it runs and says as it starts.
    captures: Vec<(String, crate::plan::step::Capture)>,
    /// The names it makes, those of its pattern targets among them.
    makes: std::collections::BTreeSet<String>,
    /// The pattern targets it has, and where they stand in the order of every reading's
    /// ([`orders::in_one_order`]).
    patterns: Vec<String>,
    places: Vec<usize>,
    /// Each target as the plan file would write it, and what it writes of its switches, by
    /// its place in the plan.
    all: Vec<(Told, (String, String))>,
    /// The same, by its place in that order.
    targets: std::collections::BTreeMap<Told, (String, String)>,
}

/// What a plan says of one name: a target of that name, or how the name is made by a
/// pattern target ([`ArtefactPlan::only_for`]), with how many of those for every name
/// come before that one. A pattern target for every name goes by its pattern, with how many
/// come before it. Of several plans, that is how many do in the one order they have theirs
/// in ([`orders::in_one_order`]).
type Told = (String, Option<usize>);

impl Reading {
    fn of(
        choice: Vec<usize>,
        plan: &Plan,
        make: &MakeModel,
        rest: &dyn Fn(&Plan) -> Result<serde_json::Value>,
        written: &dyn Fn(&Plan, &ArtefactPlan) -> Result<(String, String)>,
    ) -> Result<Reading> {
        let patterns = orders::patterns_of(plan);
        let places: Vec<usize> = (0..patterns.len()).collect();
        let all: Vec<(Told, (String, String))> =
            Reading::targets(plan, &places).map(|(name, a)| Ok((name, written(plan, a)?))).collect::<Result<_>>()?;
        let (goal, exported) = (plan.default_targets.clone(), plan.exported.clone());
        let (shell, transient) = (plan.shell.clone(), plan.transient_targets.clone());
        let makes = plan.artefacts.iter().chain(&plan.prerequisites).chain(plan.pattern_targets.iter().filter(|a| !a.missing_rule));
        let makes = makes.map(|a| a.target.clone()).collect();
        let targets = all.iter().cloned().collect();
        let captures = plan.captures.clone();
        let goal_cases = plan.default_target_cases.clone();
        let of_a_switch = |(flag, value): (&String, &String)| (flag.clone(), (value.clone(), plan.switch_words.get(flag).cloned()));
        let switches = plan.gating_flags.iter().map(of_a_switch).collect();
        let assigns = make.all_it_assigns();
        let alone = assigns.iter().filter(|name| make.assigns_alone(name)).cloned().collect();
        let (assigned, switch_variables) = (make.assigned(), plan.switch_variables.clone());
        Ok(Reading {
            choice,
            plan: None,
            make: None,
            rest: rest(plan)?,
            assigns,
            alone,
            assigned,
            switch_variables,
            switches,
            given_there: Values::new(),
            assigned_when_turned: Default::default(),
            goal,
            goal_cases,
            exported,
            shell,
            transient,
            captures,
            makes,
            patterns,
            places,
            all,
            targets,
        })
    }

    /// Take `places` for where its pattern targets stand in the order of every reading's.
    fn stand(&mut self, places: Vec<usize>) {
        let placed = |told: &Told| (told.0.clone(), told.1.map(|by| orders::placed(by, &places)));
        self.targets = self.all.iter().map(|(told, written)| (placed(told), written.clone())).collect();
        self.places = places;
    }

    /// Whether a plan says the same of the build as of the one of `other`.
    fn builds_as(&self, other: &Reading) -> bool {
        self.rest == other.rest
            && self.switches == other.switches
            && self.targets == other.targets
            && (&self.goal, &self.goal_cases) == (&other.goal, &other.goal_cases)
            && (&self.exported, &self.shell, &self.transient) == (&other.exported, &other.shell, &other.transient)
            && self.starts_as(other)
    }

    /// Whether the build runs and says as it starts what it does in `other`.
    fn starts_as(&self, other: &Reading) -> bool {
        lines_alone::told(&self.captures) == lines_alone::told(&other.captures)
    }

    /// Whether each switch that something depends on both here and in `other` is the same one. One
    /// that nothing depends on in either may have any value there.
    fn switches_as(&self, other: &Reading) -> bool {
        self.switches.iter().all(|(flag, said)| other.switches.get(flag).is_none_or(|there| there == said))
    }

    /// What it assigns its variables.
    fn variables(&self) -> variables::Variables<'_> {
        variables::Variables { assigned: &self.assigned, under: &self.switch_variables }
    }

    /// Whether the build removes the files it does in `other` ([`remove_alike`]).
    fn removes_as(&self, other: &Reading) -> bool {
        let makes = |reading: &Reading, name: &String| reading.makes.contains(name);
        remove_alike((&self.transient, &|name| makes(self, name)), (&other.transient, &|name| makes(other, name)))
    }

    /// All `plan` says of one name, or of one pattern, each. Its pattern targets have these
    /// `places` in the order of several plans'.
    fn targets<'p>(plan: &'p Plan, places: &'p [usize]) -> impl Iterator<Item = (Told, &'p ArtefactPlan)> {
        let mut before = 0;
        let of_patterns = plan.pattern_targets.iter().map(move |a| {
            let by = orders::placed(before, places);
            before += usize::from(a.only_for.is_none());
            ((a.only_for.as_ref().unwrap_or(&a.target).clone(), Some(by)), a)
        });
        plan.prerequisites.iter().chain(&plan.artefacts).map(|a| ((a.target.clone(), None), a)).chain(of_patterns)
    }
}

/// What of a plan is told apart by the cases of its parameters, each with the parameters
/// it depends on: those of which another case, every other parameter staying as it is,
/// makes it another.
struct ToldApart {
    rest: Vec<usize>,
    goal: Vec<usize>,
    exported: Vec<usize>,
    /// What it runs and says as it starts.
    start: Vec<usize>,
    targets: Vec<(Told, Vec<usize>)>,
    /// The variables the configuration assigns that have another value, or are left to the run.
    variables: Vec<(String, Vec<usize>)>,
}

impl ToldApart {
    /// `parameters` is how many there are, and `stated` those the plan comes to state.
    fn by(
        readings: &[Reading],
        parameters: usize,
        stated: &std::collections::BTreeMap<String, crate::plan::Parameter>,
    ) -> ToldApart {
        let is_parameter = |name: &String| stated.contains_key(name);
        let is_held = |name: &String| stated.get(name).is_some_and(|parameter| parameter.fixed);
        // The pairs of readings that differ in the case of one parameter alone.
        let mut pairs: Vec<Vec<(usize, usize)>> = vec![Vec::new(); parameters];
        for (i, one) in readings.iter().enumerate() {
            for (j, other) in readings.iter().enumerate().skip(i + 1) {
                let mut differ = (0..parameters).filter(|p| one.choice[*p] != other.choice[*p]);
                if let (Some(p), None) = (differ.next(), differ.next()) {
                    pairs[p].push((i, j));
                }
            }
        }
        let depends = |alike: &dyn Fn(&Reading, &Reading) -> bool| -> Vec<usize> {
            (0..parameters).filter(|p| pairs[*p].iter().any(|(i, j)| !alike(&readings[*i], &readings[*j]))).collect()
        };
        fn among<T: Clone>(
            names: std::collections::BTreeSet<&T>,
            depends: &dyn Fn(&dyn Fn(&Reading, &Reading) -> bool) -> Vec<usize>,
            alike: &dyn Fn(&T, &Reading, &Reading) -> bool,
        ) -> Vec<(T, Vec<usize>)> {
            let each = names.into_iter().map(|name| (name.clone(), depends(&|a, b| alike(name, a, b))));
            each.filter(|(_, depends)| !depends.is_empty()).collect()
        }
        ToldApart {
            rest: depends(&|a, b| a.rest == b.rest && a.switches_as(b) && a.removes_as(b)),
            goal: depends(&|a, b| (&a.goal, &a.goal_cases) == (&b.goal, &b.goal_cases)),
            exported: depends(&|a, b| (&a.exported, &a.shell) == (&b.exported, &b.shell)),
            start: depends(&|a, b| a.starts_as(b)),
            targets: among(readings.iter().flat_map(|r| r.targets.keys()).collect(), &depends, &|target, a, b| {
                a.targets.get(target) == b.targets.get(target)
            }),
            variables: among(
                readings
                    .iter()
                    .flat_map(|r| {
                        let left = r.assigns.iter().filter(|name| is_parameter(name));
                        let switches = r.switches.keys().filter(|name| is_held(name)).chain(r.given_there.keys());
                        r.variables().names().chain(left).chain(switches)
                    })
                    .collect(),
                &depends,
                &|name, a, b| {
                    let is_told = is_parameter(name)
                        && (a.assigns.contains(name) != b.assigns.contains(name) || a.alone.contains(name) != b.alone.contains(name));
                    let is_a_switch = (is_held(name) && a.switches.contains_key(name) != b.switches.contains_key(name))
                        || a.given_there.get(name) != b.given_there.get(name);
                    !is_told && !is_a_switch && a.variables().gives_as(b.variables(), name)
                },
            ),
        }
    }

    /// The parameters each thing that a plan states by case depends on.
    fn all(&self) -> impl Iterator<Item = &[usize]> {
        let targets = self.targets.iter().map(|(_, depends)| depends.as_slice());
        let variables = self.variables.iter().map(|(_, depends)| depends.as_slice());
        targets.chain(variables).chain([self.goal.as_slice(), self.exported.as_slice(), self.start.as_slice()])
    }
}

/// The most sets of values a plan describes the build under for the makes its
/// recipes start, besides the values the configuration assigns.
const MOST_RECIPE_ASSIGNMENTS: usize = 16;

/// Values of variables the configuration assigns, by name.
type Values = std::collections::BTreeMap<String, String>;

/// Record how each target is built under the values the build's own recipes
/// give variables the configuration assigns, when a recipe starts a make
/// (`$(MAKE) check TSV=data.tsv`), and variables it reads and leaves to its
/// caller where part of the plan's shape is decided by the value
/// ([`crate::plan::Parameter::fixed`]), one that a conditional tests among them. A
/// value a recipe gives any other
/// parameter is a run's like any, and the steps that read it are handed it.
///
/// That make reads the configuration with those values in place of what it
/// assigns, as it does for any command line, and with what the make that ran
/// the recipe was given besides. The values are written in the recipe, so
/// the configuration is resolved again under each set of them and planned
/// whole, as it is under the other value of a switch. A target that comes out
/// differently carries the set as a branch ([`crate::plan::BranchOf::Assigned`]),
/// one that exists under the set only is a target with no rule otherwise, and
/// each set planned is one of [`Plan::recipe_assignments`].
///
/// The scripts and the workflows of the repository start makes as well
/// ([`super::lines`]), and the values those lines give are such sets too.
///
/// A run may build any target, so every make a step of the plan starts is
/// followed. A make given a set builds the goals it names, or what a bare
/// build makes, and what those need; the makes their steps start are given
/// the set too, with their own values over it, and are followed in turn.
///
/// A value that is the names of the files a pattern names, as the capture
/// before the step lists them (`TSV="$^"`), is planned with one stand-in for
/// all the names, so the plan states the pattern and the names are read when
/// it is resolved ([`listed_value`]).
///
/// A set is left out where the plan cannot say what the build under it is: a
/// value worked out as the build runs in any other way (what a command prints
/// or a shell expands, a parameter, the directory), something
/// other than a target that differs, a target that under the set also differs by a
/// parameter, a configuration that cannot be planned under the set, or
/// more sets than [`MOST_RECIPE_ASSIGNMENTS`]. A run that gives such a set is
/// refused by name, as it is for any value the configuration does not give.
///
/// Returned are the variables only recipes read that alone kept a set from being stated: what
/// each comes to under the set is no default a plan states.
fn record_recipe_assignments(
    repo: &OdkRepo,
    only: &[String],
    plan: &mut Plan,
) -> Result<std::collections::BTreeSet<String>> {
    use crate::plan::{Branch, BranchOf, GoalCase};
    let mut assigned = plan.assigned.clone();
    for (name, parameter) in plan.parameters.iter().filter(|(_, p)| p.fixed) {
        assigned.entry(name.clone()).or_insert_with(|| Some(parameter.default.clone()));
    }
    // One a conditional tests has the value the plan was resolved under. Where the
    // repository's file states that value, its conditionals are resolved, and the file says
    // what another value builds.
    for (name, value) in plan.tested_as_no_switch().filter(|(name, _)| !repo.states_what_is_tested(name)) {
        assigned.entry(name.to_string()).or_insert_with(|| Some(value.to_string()));
    }
    // A switch whose own text is in what is built has a build for each value, besides the two that
    // the plan states of its halves.
    let mut halves: std::collections::BTreeMap<String, (crate::plan::SwitchWords, Vec<String>)> = Default::default();
    for (flag, value) in &plan.gating_flags {
        let words = plan.words_of(flag).into_owned();
        if !words.held.is_empty() && plan.switches().contains(flag.as_str()) && !assigned.contains_key(flag) {
            halves.insert(flag.clone(), (words, plan.stated_values(flag)));
            assigned.insert(flag.clone(), Some(value.clone()));
        }
    }
    let catalog = plan.catalog_file.clone();
    let parameters = plan.parameters.clone();
    // Whether `value` is what the plan is written under for `name`: also where
    // the configuration reads the variable before it assigns it, if it does.
    let own = |name: &str, value: &str| match assigned.get(name) {
        _ if halves.contains_key(name) => halves[name].1.iter().any(|stated| halves[name].0.alike(stated, value)),
        _ if parameters.get(name).is_some_and(|p| p.fixed && crate::plan::is_another_value(&p.default, value)) => false,
        Some(Some(own)) if crate::plan::same_value(own, value) => true,
        Some(Some(own)) if name == crate::plan::LAUNCHER => {
            crate::plan::same_launcher(own, value, catalog.as_deref())
        }
        _ => false,
    };
    // What a make started with `args` by a make given `under` is given of
    // those variables, where it differs from what the plan is written under,
    // and the goals it names.
    // One the plan says the build of a run that names it for needs no set of its own.
    let told_by_name = |name: &str| {
        parameters.get(name).is_some_and(crate::plan::Parameter::is_told_by_name) || repo.make.is_what_a_command_prints(name)
    };
    let started = |args: &[String], under: &Values| -> (Values, Vec<String>) {
        let mut values = under.clone();
        for (name, value) in args.iter().filter_map(|a| command_line_assignment(a)) {
            if !assigned.contains_key(&name) || told_by_name(&name) {
                continue;
            }
            match own(&name, &value) {
                true => values.remove(&name),
                false => values.insert(name, value.trim_start().to_string()),
            };
        }
        (values, make_goals(args))
    };
    // A run may build any target, so every make a step of the plan starts is
    // one the build starts.
    let mut queue: Vec<(Values, Vec<String>)> = Vec::new();
    let own_build = repo.as_named();
    // So is every one the repository's own scripts and workflows start for it. A file states
    // the sets of those, and is resolved by what it states.
    let mut of_others = match &repo.spec {
        Some(_) => Vec::new(),
        None => own_build.given_by_scripts(),
    };
    // And every one that the recipes of the repository's other builds start for it.
    if repo.spec.is_none() && !assigned.is_empty() {
        of_others.extend(repo.given_by_other_builds(plan).iter().cloned());
    }
    let stated = repo.spec.iter().flat_map(|spec| spec.recipe_assignments.iter().flatten());
    queue.extend(stated.map(|set| (crate::spec::recipe_values(set.clone()), Vec::new())));
    for args in started_makes(plan, None, &own_build).into_iter().chain(of_others) {
        let make = started(&args, &Values::new());
        if !make.0.is_empty() && !queue.contains(&make) {
            queue.push(make);
        }
    }
    // Each set planned, with the build under it and the goals of that build
    // a make given the set has been followed into.
    let mut planned: Vec<(Values, Plan, Vec<String>)> = Vec::new();
    let mut unplanned: Vec<Values> = Vec::new();
    let mut branches: Vec<(Told, Branch)> = Vec::new();
    let mut goals: Vec<GoalCase> = Vec::new();
    let mut exports: Vec<crate::plan::ExportCase> = Vec::new();
    let mut variables: Vec<crate::plan::AssignedCase> = Vec::new();
    let mut defaults: Vec<(String, crate::plan::DefaultGiven)> = Vec::new();
    let mut removed: Vec<String> = Vec::new();
    let mut covered: Vec<(Told, BranchOf, String)> = Vec::new();
    let mut replaced = std::collections::BTreeSet::new();
    let mut prevent = std::collections::BTreeSet::new();
    let mut at = 0;
    while at < queue.len() {
        let (values, named) = queue[at].clone();
        at += 1;
        if unplanned.contains(&values) {
            continue;
        }
        let index = match planned.iter().position(|(v, _, _)| *v == values) {
            Some(index) => index,
            None => {
                let alt_plan = match planned.len() < MOST_RECIPE_ASSIGNMENTS && values.values().all(|v| written_out(v)) {
                    true => plan_given(repo, only, &values),
                    false => None,
                };
                let of = BranchOf::Assigned(values.clone());
                let mut of_the_set = OfTheSet::default();
                // The pattern targets of the set and of the plan, in one order.
                let in_order = alt_plan.as_ref().map(|alt| orders::in_one_order(&[orders::patterns_of(plan), orders::patterns_of(alt)]));
                let differ = match (&alt_plan, &in_order) {
                    (Some(alt_plan), Some((_, places))) => {
                        recipe_assignment_branches(plan, alt_plan, places, &of, &mut of_the_set)?
                    }
                    _ => None,
                };
                prevent.extend(of_the_set.not_stated);
                let (Some(alt_plan), Some((differ, goal, exported))) = (alt_plan, differ) else {
                    unplanned.push(values);
                    continue;
                };
                defaults.extend(of_the_set.defaults);
                removed.extend(of_the_set.removed);
                covered.extend(of_the_set.covered);
                of_the_set.groups.iter().for_each(|group| keep_also(plan, group));
                for (flag, (value, words)) in of_the_set.switches {
                    plan.gating_flags.extend(value.map(|value| (flag.clone(), value)));
                    plan.switch_words.extend(words.map(|words| (flag, words)));
                }
                if let Some((order, places)) = in_order {
                    let placed = |told: &mut Told| told.1 = told.1.map(|by| orders::placed(by, &places[0]));
                    branches.iter_mut().for_each(|(told, _)| placed(told));
                    orders::stand_in(plan, &order, &places[0]);
                }
                branches.extend(differ);
                goals.extend(goal);
                exports.extend(exported);
                variables.extend(variables::of_a_set(&of, &values, (plan, &variables::with_blanks(&repo.make)), &alt_plan));
                planned.push((values.clone(), alt_plan, Vec::new()));
                planned.len() - 1
            }
        };
        // The make builds the goals it names, or what a bare build makes, and
        // what those need; the makes their steps start are followed in turn.
        let (_, alt_plan, followed) = &mut planned[index];
        let named = if named.is_empty() { alt_plan.default_targets.clone() } else { named };
        let new: Vec<String> = named.into_iter().filter(|goal| !followed.contains(goal)).collect();
        if new.is_empty() {
            continue;
        }
        followed.extend(new.iter().cloned());
        let more: Vec<(Values, Vec<String>)> =
            started_makes(alt_plan, Some(&new), &own_build).into_iter().map(|args| started(&args, &values)).collect();
        for make in more {
            if !make.0.is_empty() && !queue.contains(&make) {
                queue.push(make);
            }
        }
    }
    // A make that is given such a set reads its environment for a variable the configuration
    // assigns otherwise and not under the set. There it has the value it has here, where the
    // environment of the run has the variable.
    for (name, default) in defaults.iter().filter(|(_, default)| !default.command_line_only) {
        if !plan.parameters[name].command_line_only || (plan.exported.contains_key(name) && !replaced.contains(name)) {
            continue;
        }
        let value = crate::plan::param_ref(name);
        let exported = crate::plan::Exported::Made { value, commands: Vec::new(), overrides: false, replaces: true };
        plan.exported.insert(name.clone(), exported);
        replaced.insert(name.clone());
        let of = BranchOf::Assigned(default.assigned.clone());
        match exports.iter_mut().find(|case| case.of == of) {
            Some(case) => drop(case.exported.insert(name.clone(), None)),
            None => exports.push(crate::plan::ExportCase { of, exported: [(name.clone(), None)].into(), shell: None }),
        }
    }
    add_branches(plan, branches, &covered);
    orders::drop_those_of_no_run(plan);
    remove_also(plan, &removed);
    plan.default_target_cases.extend(goals);
    plan.exported_cases.extend(exports);
    plan.assigned_cases.extend(variables);
    defaults.sort_by(|(_, a), (_, b)| a.assigned.cmp(&b.assigned));
    for (name, default) in defaults {
        plan.parameters.entry(name).or_default().defaults_given.push(default);
    }
    let mut declared: Vec<Values> = planned.into_iter().map(|(values, _, _)| values).collect();
    declared.sort();
    plan.recipe_assignments = declared;
    prevent.retain(|name: &String| repo.make.recipe_only().contains(name));
    Ok(prevent)
}

/// What the parameters of a plan are under one set of values a recipe gives, where that is
/// not what they are otherwise ([`recipe_assignment_branches`]).
#[derive(Default)]
struct OfTheSet {
    /// The defaults that differ, each by the name of its parameter.
    defaults: Vec<(String, crate::plan::DefaultGiven)>,
    /// The parameters that differ in what no plan states of one.
    not_stated: Vec<String>,
    /// The files the build removes when it is done with them.
    removed: Vec<String>,
    /// What the switches keep the files of.
    groups: Vec<crate::plan::RefreshGroup>,
    /// The targets that differ and are in such a group there, each with the switch of it.
    covered: Vec<(Told, crate::plan::BranchOf, String)>,
    /// The switches something depends on there and nothing does otherwise, each with the value
    /// it is written under and the texts that tell its values apart.
    switches: Vec<(String, (Option<String>, Option<crate::plan::SwitchWords>))>,
}

/// Whether two builds remove the same files when they are done with them, but for those that
/// only one of them has a target for: of each, the files, and whether it has a target of a name.
fn remove_alike(one: (&[String], &dyn Fn(&String) -> bool), other: (&[String], &dyn Fn(&String) -> bool)) -> bool {
    let of_one_alone = |(files, makes): (&[String], &dyn Fn(&String) -> bool), (others, other_makes): (&[String], &dyn Fn(&String) -> bool)| {
        files.iter().filter(|name| !others.contains(name)).all(|name| makes(name) && !other_makes(name))
    };
    of_one_alone(one, other) && of_one_alone(other, one)
}

/// The refresh groups of `plan` that cover something it states no target for, each with that.
fn groups_of_no_target(plan: &Plan) -> Vec<crate::plan::RefreshGroup> {
    let targets = plan.prerequisites.iter().chain(&plan.artefacts).chain(&plan.pattern_targets);
    let stated: std::collections::HashSet<&str> = targets.map(|a| a.target.as_str()).collect();
    let mut groups = plan.refresh_groups.clone();
    groups.iter_mut().for_each(|group| group.targets.retain(|target| !stated.contains(target.as_str())));
    groups.retain(|group| !group.targets.is_empty());
    groups
}

/// `imports`, those of `plan` as its file writes them, without the pipeline of a module that
/// the plan states a target for: a run that has another recipe for that is made by it
/// ([`crate::plan::ImportPlan::by_its_rule`]).
fn of_no_target(plan: &Plan, imports: Option<&serde_json::Value>) -> serde_json::Value {
    let mut imports = imports.cloned().unwrap_or_default();
    let targets = plan.prerequisites.iter().chain(&plan.artefacts);
    let stated: std::collections::HashSet<&str> = targets.map(|a| crate::plan::plain_name(&a.target)).collect();
    for import in imports.as_array_mut().into_iter().flatten().filter_map(|import| import.as_object_mut()) {
        if import.get("output").and_then(|output| output.as_str()).is_some_and(|output| stated.contains(crate::plan::plain_name(output))) {
            import.remove("steps");
        }
    }
    imports
}

/// Have the refresh group of `plan` that `group` is cover what that one covers as well.
fn keep_also(plan: &mut Plan, group: &crate::plan::RefreshGroup) {
    match plan.refresh_groups.iter_mut().find(|own| own.name == group.name) {
        Some(own) => {
            let more: Vec<String> = group.targets.iter().filter(|target| !own.targets.contains(target)).cloned().collect();
            own.targets.extend(more);
        }
        None => plan.refresh_groups.push(group.clone()),
    }
}

/// Have `plan` say that the build removes `files` as well when it is done with them.
fn remove_also(plan: &mut Plan, files: &[String]) {
    for name in files {
        if !plan.transient_targets.contains(name) {
            plan.transient_targets.push(name.clone());
        }
    }
}

/// Give each thing `branches` tells of its branches there, which the sets of values that recipes
/// give have each made alone. One of them may have the plan say of every run what a switch
/// makes of the thing, and one that says nothing of its switches then builds under that switch
/// what it builds otherwise. So does one whose build has a target outside a group that another
/// has it in: the group would keep the file there is, and `covered` are the targets that the
/// build under a set has in one, by its switch.
fn add_branches(plan: &mut Plan, branches: Vec<(Told, crate::plan::Branch)>, covered: &[(Told, crate::plan::BranchOf, String)]) {
    use crate::plan::{Branch, BranchOf};
    let mut of_each: Vec<(Told, Vec<Branch>)> = Vec::new();
    for (told, branch) in branches {
        match of_each.iter_mut().find(|(of, _)| *of == told) {
            Some((_, ways)) if ways.iter().any(|way| way.of == branch.of) => {}
            Some((_, ways)) => ways.push(branch),
            None => of_each.push((told, vec![branch])),
        }
    }
    for (told, mut ways) in of_each {
        let of_every_run: Vec<Values> = ways.iter().filter_map(|way| way.switches().cloned()).collect();
        let says_of_its_switches = |set: &BranchOf| ways.iter().any(|way| way.switches().is_none() && way.of != *set && way.of.run() == Some(set));
        let silent: Vec<Branch> = ways.iter().filter(|way| way.assigned().is_some() && !says_of_its_switches(&way.of)).cloned().collect();
        for (set, switches) in silent.iter().flat_map(|set| of_every_run.iter().map(move |switches| (set, switches.clone()))) {
            ways.push(Branch { of: BranchOf::Together { run: Box::new(set.of.clone()), switches }, ..set.clone() });
        }
        let groups = plan.refresh_groups.iter().filter(|group| group.targets.contains(&told.0));
        let flags: Vec<String> = groups.map(|group| group.flag.clone()).filter(|flag| plan.written_on(flag) == Some(true)).collect();
        for set in ways.iter().filter(|way| way.assigned().is_some()).cloned().collect::<Vec<_>>() {
            let is_outside = |flag: &&String| !covered.iter().any(|(of, by, group)| *of == told && *by == set.of && group == *flag);
            let has_a_value = |flag: &&String| set.assigned().is_some_and(|values| values.contains_key(*flag));
            for flag in flags.iter().filter(|flag| is_outside(flag) && !has_a_value(flag)) {
                let of = BranchOf::Together { run: Box::new(set.of.clone()), switches: [(flag.clone(), "false".to_string())].into() };
                if !ways.iter().any(|way| way.of == of) {
                    ways.push(Branch { of, ..set.clone() });
                }
            }
        }
        state_ways(plan, told, ways);
    }
}

/// Have `plan` say that `told` is also built in the ways `branches` says. A target it has no
/// entry for is one with no rule otherwise.
fn state_ways(plan: &mut Plan, told: Told, branches: Vec<crate::plan::Branch>) {
    let (name, by) = told;
    let named = |target: &str| crate::spec::ArtefactSpec::named(target).into_plan();
    let Some(by) = by else {
        match plan.prerequisites.iter_mut().chain(plan.artefacts.iter_mut()).find(|a| a.target == name) {
            Some(a) => a.branches.extend(branches),
            None => plan.prerequisites.push(ArtefactPlan { missing_rule: true, branches, ..named(&name) }),
        }
        return;
    };
    // The pattern target for every name of its shape, or the one of the names it goes with,
    // and where the entries for one name stand ahead of that one.
    let mut of_every_name = plan.pattern_targets.iter().enumerate().filter(|(_, a)| a.only_for.is_none());
    let Some(at) = of_every_name.nth(by).map(|(at, _)| at) else { return };
    if plan.pattern_targets[at].target == name {
        plan.pattern_targets[at].branches.extend(branches);
        return;
    }
    let own = plan.pattern_targets[..at].iter().rposition(|a| a.only_for.is_none()).map_or(0, |before| before + 1);
    match plan.pattern_targets[own..at].iter_mut().find(|a| a.only_for.as_ref() == Some(&name)) {
        Some(a) => a.branches.extend(branches),
        None => {
            let target = named(&plan.pattern_targets[at].target);
            plan.pattern_targets.insert(at, ArtefactPlan { missing_rule: true, only_for: Some(name), branches, ..target });
        }
    }
}

/// The build a make given `values` makes: the configuration resolved under
/// them and planned whole, every parameter's cases with it, and what it assigns with the blanks
/// that may show ([`variables::with_blanks`]). `None` where it cannot be planned.
fn plan_given(repo: &OdkRepo, only: &[String], values: &Values) -> Option<Plan> {
    let given: Vec<(String, String)> = values.iter().map(|(n, v)| (n.clone(), v.clone())).collect();
    let alt = repo.given(&given)?;
    let mut alt_plan = build_as_resolved(&alt, only).ok()?;
    record_parameter_cases(&alt, only, &mut alt_plan).ok()?;
    let assigned = variables::with_blanks(&alt.make);
    alt_plan.assigned.extend(assigned.into_iter().filter(|(name, _)| alt_plan.assigned.contains_key(name)).collect::<Vec<_>>());
    // One it leaves to the environment of some runs is told so in the build this is one of.
    alt.make.left_to_some_runs().is_subset(&repo.make.left_to_some_runs()).then_some(alt_plan)
}

/// How the build under one set of values a recipe gives (`of`) differs from
/// the build `plan` describes, given `alt`, the configuration planned under
/// them: a branch for each target that comes out differently, and for each of the values of
/// switches it is built otherwise under there ([`halves::run_by_run`]), its place that in the
/// one order the pattern targets of both have these `places` in, and what a bare
/// build makes and what is exported where those differ. `None` where something besides the
/// targets differs, or a target that differs also differs by a parameter, so that one branch
/// cannot say how it is built. A switch the set gives a value
/// has that one, and what the plan says of its other half is no part of the build.
///
/// A parameter may have another default there, which `of_the_set` is given: the
/// configuration gives it its value by one of the variables of the set.
#[allow(clippy::type_complexity)]
fn recipe_assignment_branches(
    plan: &Plan,
    alt: &Plan,
    places: &[Vec<usize>],
    of: &crate::plan::BranchOf,
    of_the_set: &mut OfTheSet,
) -> Result<Option<(Vec<(Told, crate::plan::Branch)>, Vec<crate::plan::GoalCase>, Option<crate::plan::ExportCase>)>> {
    use crate::plan::{Branch, BranchOf};
    let given = |flag: &str| of.assigned().and_then(|given| given.get(flag));
    let is_of_another_half = |of: &crate::plan::BranchOf| {
        let another = |(flag, value): (&String, &String)| {
            given(flag).is_some_and(|given| alt.turned_on(flag, given) != crate::plan::is_on(value))
        };
        of.switches().is_some_and(|values| values.iter().any(another))
    };
    // What a plan says besides its targets, its default goal and the values
    // of the variables the configuration assigns. One given here is no parameter
    // of the build under the set, which has its value.
    let rest = |plan: &Plan| -> Result<serde_json::Value> {
        let mut value = serde_json::to_value(crate::spec::OwlmakeSpec::from_plan(plan))?;
        let artefacts: Vec<&str> = plan.artefacts.iter().map(|a| a.target.as_str()).collect();
        if let Some(fields) = value.as_object_mut() {
            let of_the_set = [
                "targets",
                "assigned",
                "assigned_cases",
                "recipe_assignments",
                "default_targets",
                "default_target_cases",
                "exported",
                "transient_targets",
            ];
            for key in of_the_set {
                fields.remove(key);
            }
            fields.remove("parameters");
            // How the switches are told apart is compared as such, and what the groups of those
            // of the set cover is for the runs that give them another value.
            fields.remove("gating_flags");
            fields.remove("switch_words");
            let mut groups = groups_of_no_target(plan);
            groups.retain(|group| given(&group.flag).is_none());
            fields.insert("refresh_groups".to_string(), serde_json::to_value(groups)?);
            fields.insert("imports".to_string(), of_no_target(plan, fields.get("imports")));
            let mut variables = plan.switch_variables.clone();
            variables.retain(|case| !is_of_another_half(&case.of));
            fields.insert("switch_variables".to_string(), serde_json::json!(format!("{variables:?}")));
            fields.insert("artefacts in order".to_string(), serde_json::json!(artefacts));
        }
        Ok(value)
    };
    let makes = |plan: &Plan, name: &String| {
        let of_patterns = plan.pattern_targets.iter().filter(|a| !a.missing_rule);
        plan.prerequisites.iter().chain(&plan.artefacts).chain(of_patterns).any(|a| a.target == *name)
    };
    let removes = remove_alike((&plan.transient_targets, &|name| makes(plan, name)), (&alt.transient_targets, &|name| makes(alt, name)));
    // A switch that something depends on under the set alone is one of the plan as well, and
    // one of both is told by the same texts in both.
    let told = |plan: &Plan, flag: &String| (plan.gating_flags.get(flag).cloned(), plan.switch_words.get(flag).cloned());
    let of_both = |flag: &&String| given(flag).is_none() && alt.gating_flags.contains_key(*flag);
    let told_alike = plan.gating_flags.keys().filter(of_both).all(|flag| told(plan, flag) == told(alt, flag));
    if rest(plan)? != rest(alt)? || !removes || !told_alike {
        return Ok(None);
    }
    let of_the_set_alone = |flag: &&String| given(flag).is_none() && !plan.gating_flags.contains_key(*flag);
    of_the_set.switches = alt.gating_flags.keys().filter(of_the_set_alone).map(|flag| (flag.clone(), told(alt, flag))).collect();
    of_the_set.removed = alt.transient_targets.clone();
    of_the_set.groups = alt.refresh_groups.iter().filter(|group| given(&group.flag).is_none()).cloned().collect();
    // A value of the set may be made of the version or of files, which are the run's.
    let is_text = |value: &String| crate::plan::listing::marks(value).is_empty() && !value.contains('{');
    let values = of.assigned().filter(|values| values.values().all(is_text));
    let mut names: Vec<&String> = plan.parameters.keys().chain(alt.parameters.keys()).filter(|name| given(name).is_none()).collect();
    names.sort();
    names.dedup();
    for name in names {
        let default = match (plan.parameters.get(name), alt.parameters.get(name)) {
            (Some(here), Some(there)) => here.default_given(there, values.unwrap_or(&Values::new())),
            _ => Err(()),
        };
        match default {
            Ok(None) => {}
            Ok(Some(default)) if values.is_some() => of_the_set.defaults.push((name.clone(), default)),
            _ => of_the_set.not_stated.push(name.clone()),
        }
    }
    if !of_the_set.not_stated.is_empty() {
        return Ok(None);
    }
    // A target as the runs under neither this set nor another have it, in what the set may say
    // otherwise of it.
    let is_of_a_set = |of: &BranchOf| of.set().is_some();
    let without_sets = |a: &ArtefactPlan| -> ArtefactPlan {
        let mut alone = a.clone();
        alone.branches.retain(|b| !is_of_a_set(&b.of) && !is_of_another_half(&b.of));
        alone
    };
    let keeping = |plan: &Plan, a: &ArtefactPlan| -> Vec<String> {
        halves::keeping(plan, a).into_iter().filter(|flag| given(flag).is_none()).collect()
    };
    let written = |plan: &Plan, a: &ArtefactPlan| -> Result<String> {
        let mut alone = a.clone();
        alone.branches.retain(|b| !is_of_a_set(&b.of));
        Ok(serde_json::to_string(&(crate::spec::ArtefactSpec::from_plan(&alone), keeping(plan, a)))?)
    };
    let (here, there): (Vec<_>, Vec<_>) = (Reading::targets(plan, &places[0]).collect(), Reading::targets(alt, &places[1]).collect());
    let find = |among: &[(Told, &ArtefactPlan)], told: &Told| among.iter().find(|(of, _)| of == told).map(|(_, a)| (*a).clone());
    let mut all: Vec<&Told> = Vec::new();
    for (told, _) in here.iter().chain(&there) {
        if !all.contains(&told) {
            all.push(told);
        }
    }
    let by_a_parameter = |of: &BranchOf| of.run().is_some_and(|run| run.cases().is_some());
    // What is built under the set by the cases of the parameters is stated for each of those
    // (`stated`: `None` where it cannot be), where the values of each are told apart by the
    // same texts under the set and without it, and no switch has a part in it.
    let told_alike = |cases: &[(String, crate::plan::Case)]| {
        cases.iter().all(|(name, _)| match (plan.parameters.get(name), alt.parameters.get(name)) {
            (Some(here), Some(there)) => here.is_told_as(there),
            _ => false,
        })
    };
    let in_the_set = |of_a_case: &BranchOf| -> Option<BranchOf> {
        let (cases, values) = (of_a_case.cases().filter(|cases| told_alike(cases))?, of.assigned()?.clone());
        Some(BranchOf::AssignedIn { values, cases: cases.to_vec() })
    };
    let mut out = Vec::new();
    for told in all {
        let (mine, theirs) = (find(&here, told), find(&there, told));
        let is_alike = match (&mine, &theirs) {
            (Some(mine), Some(theirs)) => written(plan, mine)? == written(alt, theirs)?,
            (Some(mine), None) => mine.missing_rule && mine.branches.iter().all(|b| is_of_a_set(&b.of)),
            (None, theirs) => theirs.is_none(),
        };
        if is_alike {
            continue;
        }
        let covered = [(plan, &mine), (alt, &theirs)].into_iter().flat_map(|(plan, a)| a.iter().flat_map(|a| halves::covering(plan, a)));
        let covered = covered.filter(|flag| given(flag).is_none()).collect();
        let of_groups = theirs.iter().flat_map(|a| halves::covering(alt, a));
        of_the_set.covered.extend(of_groups.map(|flag| (told.clone(), of.clone(), flag)));
        let (kept, kept_there) = [(plan, &mine), (alt, &theirs)].map(|(plan, a)| a.as_ref().map(|a| keeping(plan, a)).unwrap_or_default()).into();
        let (mine, theirs) = (mine.as_ref().map(without_sets), theirs.as_ref().map(without_sets));
        if mine.iter().chain(&theirs).flat_map(|a| &a.branches).any(|b| by_a_parameter(&b.of)) {
            let by_a_switch = |a: &ArtefactPlan| a.branches.iter().any(|b| b.of.switches_named().is_some());
            if mine.iter().chain(&theirs).any(by_a_switch) || (mine.is_some() && theirs.is_some() && kept != kept_there) {
                return Ok(None);
            }
            let there = theirs.iter().flat_map(|a| &a.branches).map(|b| Some(Branch { of: in_the_set(&b.of)?, ..b.clone() }));
            let Some(there) = there.collect::<Option<Vec<Branch>>>() else { return Ok(None) };
            let alone = theirs.map_or_else(|| halves::with_no_rule(of.clone()), |a| Branch::of(of.clone(), &a));
            out.extend(std::iter::once(alone).chain(there).map(|branch| (told.clone(), branch)));
            continue;
        }
        let alone = |a: &Option<ArtefactPlan>| a.as_ref().is_none_or(|a| a.branches.is_empty());
        let is_there = mine.is_some() && theirs.is_some();
        if alone(&mine) && alone(&theirs) && (!is_there || kept == kept_there) {
            out.push((told.clone(), theirs.map_or_else(|| halves::with_no_rule(of.clone()), |a| Branch::of(of.clone(), &a))));
            continue;
        }
        let of_the_set = vec![(of.clone(), halves::Ways::of_target(theirs.as_ref(), &kept_there))];
        let stated = halves::run_by_run(&halves::Ways::of_target(mine.as_ref(), &kept), &of_the_set, &covered);
        out.extend(stated.into_iter().map(|(of, branch)| (told.clone(), Branch { of, ..branch })));
    }
    // What a bare build makes, and under the values of switches.
    let mut goals = Vec::new();
    let cases = |plan: &Plan| -> Vec<crate::plan::GoalCase> {
        plan.default_target_cases.iter().filter(|goal| !is_of_a_set(&goal.of) && !is_of_another_half(&goal.of)).cloned().collect()
    };
    let (cases, cases_there) = (cases(plan), cases(alt));
    if cases != cases_there || (alt.default_targets != plan.default_targets && !cases.is_empty()) {
        if cases.iter().chain(&cases_there).any(|goal| by_a_parameter(&goal.of)) {
            if cases.iter().chain(&cases_there).any(|goal| goal.of.switches_named().is_some()) {
                return Ok(None);
            }
            let there = cases_there.iter().map(|goal| Some(crate::plan::GoalCase { of: in_the_set(&goal.of)?, ..goal.clone() }));
            let Some(there) = there.collect::<Option<Vec<_>>>() else { return Ok(None) };
            goals.push(crate::plan::GoalCase { of: of.clone(), targets: alt.default_targets.clone() });
            goals.extend(there);
            let exports = crate::plan::ExportCase::between(of.clone(), plan.surroundings(), alt.surroundings());
            return Ok(Some((out, goals, exports)));
        }
        let there = vec![(of.clone(), halves::Ways::of_goal(&alt.default_targets, &cases_there))];
        let stated = halves::run_by_run(&halves::Ways::of_goal(&plan.default_targets, &cases), &there, &Default::default());
        goals.extend(stated.into_iter().map(|(of, targets)| crate::plan::GoalCase { of, targets }));
    } else if alt.default_targets != plan.default_targets {
        goals.push(crate::plan::GoalCase { of: of.clone(), targets: alt.default_targets.clone() });
    }
    let exports = crate::plan::ExportCase::between(of.clone(), plan.surroundings(), alt.surroundings());
    Ok(Some((out, goals, exports)))
}

/// The arguments of every make a step of `plan` starts, in the order the
/// plan lists its targets and their steps: what it is given besides the
/// command word. With `goals`, only the steps of those targets and of what
/// they need, where the plan names every one of them. A make that is for
/// another build (`-C DIR`, `-f FILE`) is none of this configuration's, and
/// is left out. This one is `own`, as a make names it.
///
/// A value that is what the capture before the step lists, of the names of
/// the files a pattern names (`TSV="$^"`), is given as [`listed_value`] holds
/// it.
fn started_makes(plan: &Plan, goals: Option<&[String]>, own: &Build) -> Vec<Vec<String>> {
    use crate::plan::stems::{Stem, STEM};
    let all: Vec<&ArtefactPlan> = plan.prerequisites.iter().chain(plan.artefacts.iter()).collect();
    let find = |target: &str| all.iter().copied().find(|a| a.target == target);
    let of_patterns = plan.pattern_targets.iter();
    let built: Vec<&ArtefactPlan> = match goals {
        Some(goals) if goals.iter().all(|g| find(g).is_some()) => {
            let mut reached: Vec<&str> = Vec::new();
            let mut stack: Vec<&str> = goals.iter().map(String::as_str).collect();
            while let Some(target) = stack.pop() {
                if reached.contains(&target) {
                    continue;
                }
                reached.push(target);
                let Some(a) = find(target) else { continue };
                let needs = a.needs.iter().chain(&a.order_only).chain(&a.made_by);
                let of_branches = a.branches.iter().flat_map(|b| b.needs.iter().chain(&b.order_only));
                stack.extend(needs.chain(of_branches).map(String::as_str));
            }
            // What no target is named may be made by a pattern target.
            let is_reached = |a: &&ArtefactPlan| {
                let unnamed = reached.iter().filter(|name| find(name).is_none());
                unnamed.into_iter().any(|name| Stem::of(&a.target, STEM, name).is_some())
            };
            let named = all.iter().copied().filter(|a| reached.contains(&a.target.as_str()));
            named.chain(of_patterns.filter(is_reached)).collect()
        }
        _ => all.iter().copied().chain(of_patterns).collect(),
    };
    let mut out = Vec::new();
    for a in built {
        makes_of(&a.steps, own, None, &mut out);
        for b in &a.branches {
            makes_of(&b.steps, own, None, &mut out);
        }
    }
    out
}

/// The arguments of each make `steps` start for the build `own`, added to `out` in the order
/// they stand ([`started_makes`]). `capture` holds the commands of the capture step before them.
fn makes_of<'a>(steps: &'a [Step], own: &Build, mut capture: Option<&'a [Capture]>, out: &mut Vec<Vec<String>>) {
    for step in steps {
        match step {
            Step::Capture { commands } => capture = Some(commands),
            Step::OwlmakeCli { name, args, .. } if name == "make" => {
                if own.is_named_by(args) {
                    let given = |arg: &String| -> Option<String> {
                        let (name, value) = command_line_assignment(arg)?;
                        Some(format!("{name}={}", listed_value(&value, capture)?))
                    };
                    out.push(args.iter().map(|arg| given(arg).unwrap_or_else(|| arg.clone())).collect());
                }
            }
            Step::Branch { then_steps, else_steps, .. } => {
                makes_of(then_steps, own, capture, out);
                makes_of(else_steps, own, capture, out);
            }
            Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => {
                makes_of(steps, own, capture, out)
            }
            _ => {}
        }
    }
}

/// A value a make's command line is given where it is what the `capture`
/// before the step lists, `{capture:N}`, and that capture states the words it
/// lists: those words one blank apart, the word made for each name of a
/// pattern as one stand-in for every name (a reading of its own for each
/// pattern). `None` for any other value, and where more than one word is made
/// for each name.
fn listed_value(value: &str, capture: Option<&[Capture]>) -> Option<String> {
    use crate::plan::step::{CaptureWord, CAPTURE_REF_OPEN};
    let n: usize = value.strip_prefix(CAPTURE_REF_OPEN)?.strip_suffix('}')?.parse().ok()?;
    let words = &capture?.get(n.checked_sub(1)?)?.words;
    if words.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(words.len());
    for (at, word) in words.iter().enumerate() {
        match word {
            // Which they are, the build finds out when it makes the target.
            CaptureWord::Newer { .. } | CaptureWord::Count { .. } | CaptureWord::Choice(_) | CaptureWord::Text { .. } => {
                return None
            }
            CaptureWord::Plain(text) => out.push(text.clone()),
            CaptureWord::Each { each, excluding, except, matching, repeated, required, only, r#as } => {
                let [one] = &r#as[..] else { return None };
                let of = crate::plan::Each::of(each, excluding);
                let each = crate::plan::Each { except: except.clone(), matching: matching.clone(), repeated: *repeated, required: *required, only: *only, ..of };
                out.push(crate::plan::listing::standing_in(one, &each, at + 1));
            }
        }
    }
    Some(out.join(" "))
}

/// The goals a make's command line names: its words that are neither an
/// assignment nor an option, nor the value of an option written apart from
/// it.
fn make_goals(args: &[String]) -> Vec<String> {
    let takes_value = |a: &str| matches!(a, "-W" | "-C" | "-j" | "-o" | "-f" | "-I");
    (0..args.len())
        .filter(|&i| !args[i].starts_with('-') && !args[i].contains('=') && !(i > 0 && takes_value(&args[i - 1])))
        .map(|i| args[i].clone())
        .collect()
}

/// The variable and value a word of a make's command line assigns, when it is an assignment
/// that says the whole value itself: `NAME=value` and `NAME:=value`.
fn command_line_assignment(word: &str) -> Option<(String, String)> {
    let crate::plan::Assignment { name, operator, text } = crate::plan::Assignment::read(word)?;
    (matches!(operator, "=" | ":=") && crate::plan::is_parameter_name(&name)).then_some((name, text))
}

/// Whether `value`, as a plan holds it, is written out in full where the plan
/// is written: it refers to nothing a run works out but the release version
/// and the day, and to the names of the files a pattern names only as all of
/// them (a stand-in, which the plan states as the pattern), and holds nothing
/// a shell would read as more than text.
fn written_out(value: &str) -> bool {
    use crate::plan::{step::CAPTURE_REF_OPEN, BUILD_DIR_REF, PARAM_REF_OPEN, VERSION_CLOCK};
    let opens = [CAPTURE_REF_OPEN, PARAM_REF_OPEN, BUILD_DIR_REF, VERSION_CLOCK, "{clock:", "{file:", "{each:"];
    let text = crate::plan::listing::unmarked(value);
    !opens.iter().any(|o| text.contains(o))
        && crate::plan::listing::marks(value).iter().all(|mark| !mark.first)
        && !super::makefile::holds_command(&text)
        && !text.contains(['$', '`', '\\', '\'', '"', '\n'])
}

/// The variables a plan is made by the value of, whatever the rules read: the lists of
/// what is released, the folders and the names of the standard build.
const READ_FOR_THE_PLAN: [&str; 18] = [
    "ANNOTATE_ONTOLOGY_VERSION", "ASSETS", "CATALOG", "IMPORT_FILES", "IMPORT_OWL_FILES", "IMPORT_ROOTS", "MAIN_FILES",
    "MIRRORDIR", "OBOBASE", "ODK_VERSION_MAKEFILE", "ONT", "ONTBASE", "PATTERNDIR", "REASONER", "REPORT_FILES_RELEASE",
    "SRC", "SUBSET_FILES", "TMPDIR",
];

/// The variables `make` assigns that only its recipes read and that a run's
/// command line may give another value: the plan refers to the run's value
/// where each stands, and the variable is a parameter of the build
/// ([`super::makefile::Under::recipe_only`]). They are of two kinds.
///
/// One whose value would decide the test of a recipe's `if` while the plan
/// is written. The plan keeps the branch, and every other reading of the
/// variable follows a parameter's rules: where the plan's shape takes the
/// value up, the parameter is held to its default.
///
/// One every reading of which is in text the plan can hand a run's value
/// to: a test of a shell, or a line that runs no ontology tool — a command
/// line a shell reads, or one a shell runs as owlmake's own step would
/// ([`as_its_shell_runs_it`]) — or is the one word an option of an ontology
/// command run by its own command line takes to say how it does its work
/// (`report --fail-on $(LEVEL)`). A reading the plan states instead leaves the
/// variable one the plan is written under: anywhere else in a line that runs owlmake's
/// ontology command or its `owltools`, whose options owlmake reads itself;
/// in a step owlmake runs in a way of its own; as the program a step runs,
/// which the plan requires by its path; or taken up while the line is read,
/// by a function or by owlmake's reading of the command.
///
/// `None` where no recipe names a variable it could be, and `make` is as it
/// was. Otherwise the recipes are read with a mark where each such variable
/// stands, which leaves `make` good for nothing else.
pub(super) fn recipe_only(make: &mut MakeModel) -> Option<std::collections::BTreeSet<String>> {
    use std::collections::{BTreeMap, BTreeSet};
    use crate::plan::step::MARKED as MARK;
    /// The names marked in `text`, one for each place it names one.
    fn marked(text: &str) -> impl Iterator<Item = &str> {
        text.split(MARK).skip(1).step_by(2)
    }
    /// Tell `landed` each name marked in the strings of `step`, and whether
    /// `handed` says a run's value can be handed to the step where it stands.
    fn strings(
        step: &Step,
        handed: &dyn Fn(crate::spec::StepText, &str) -> bool,
        named: &dyn Fn(&str) -> bool,
        landed: &mut dyn FnMut(&str, bool),
    ) {
        let _ = crate::spec::rewrite_step_strings(std::slice::from_ref(step), &mut |position, field, text| {
            let is_whole = |name: &str| text.len() == name.len() + 2 * MARK.len_utf8();
            let is_read = super::makefile::is_a_file_read(position, field);
            let in_a_line = position == crate::spec::StepText::ShellLine;
            let is_a_path = |name: &str| ((is_read && is_whole(name)) || in_a_line) && named(name);
            marked(text).for_each(|name| landed(name, handed(position, field) || is_a_path(name)));
            Ok(None)
        });
    }
    /// Tell `landed` each name marked in `steps`, and whether a run's value
    /// can be handed to the step there, and add to `tests` the test of each
    /// `if` a shell reads. In a line that runs an ontology command only the
    /// test of an `if` can be handed a value, in a line left whole to its shell too, and the
    /// name of a file that is all of a variable `names_a_file` says is a list of one: where the
    /// command reads it, or a shell the line.
    ///
    /// `plain` says whether the value the configuration gives a variable is the text a step
    /// that owlmake carries out itself takes it for where it stands.
    fn landings(
        steps: &[Step],
        ontology: bool,
        names_a_file: &dyn Fn(&str) -> bool,
        plain: &dyn Fn(&str, &str) -> bool,
        landed: &mut dyn FnMut(&str, bool),
        tests: &mut Vec<String>,
    ) {
        for step in steps {
            match step {
                Step::Branch { condition, then_steps, else_steps } => {
                    if let Condition::Shell(raw) = condition {
                        tests.push(raw.clone());
                    }
                    let test = Step::Branch { condition: condition.clone(), then_steps: vec![], else_steps: vec![] };
                    strings(&test, &|position, _| position == crate::spec::StepText::ShellLine, &|_| false, landed);
                    landings(then_steps, ontology, names_a_file, plain, landed, tests);
                    landings(else_steps, ontology, names_a_file, plain, landed, tests);
                }
                Step::MayFail(cmd) => landings(cmd, ontology, names_a_file, plain, landed, tests),
                Step::OrElse { steps, command, requires } => {
                    landings(steps, ontology, names_a_file, plain, landed, tests);
                    let answer = Step::OrElse { steps: vec![], command: command.clone(), requires: requires.clone() };
                    strings(&answer, &|_, field| !ontology && field != "requires", &|_| false, landed);
                }
                Step::Shell { .. } if !ontology => {
                    strings(step, &|_, field| field != "requires", &|_| false, landed);
                }
                Step::File(op) if !ontology && as_its_shell_runs_it(op) => {
                    let _ = crate::spec::rewrite_step_strings(std::slice::from_ref(step), &mut |_, field, text| {
                        marked(text).for_each(|name| landed(name, plain(name, field)));
                        Ok(None)
                    });
                }
                // A line left whole to its shell, whose tests take a run's value as any do.
                Step::Shell { command, .. } => {
                    let in_tests = |name: &str| super::makefile::stands_in_tests(command, &format!("{MARK}{name}{MARK}"));
                    let names_a_file = |name: &str| ontology && names_a_file(name);
                    strings(step, &|_, _| false, &names_a_file, &mut |name, can| landed(name, can || in_tests(name)));
                }
                _ => strings(step, &|_, _| false, &|name| ontology && names_a_file(name), landed),
            }
        }
    }
    let (mut named, mut made) = make.read_by_recipes_alone();
    made.retain(|name| !READ_FOR_THE_PLAN.contains(&name.as_str()) && !EXEC_VARS.contains(&name.as_str()));
    if named.is_empty() && made.is_empty() {
        return None;
    }
    let mark = |name: &str| format!("{MARK}{name}{MARK}");
    make.mark_recipe_only(&named.keys().cloned().collect(), &mark);
    let made = make.mark_made(made, &mark);
    if named.is_empty() && made.is_empty() {
        return None;
    }
    // Each with its value in the configuration, those another is made of first.
    for Made { name, value, .. } in &made {
        let value = named.iter().fold(value.clone(), |text, (of, value)| text.replace(&mark(of), value));
        named.insert(name.clone(), value);
    }
    // The ontology command is one the plan states.
    let robot_prefix = ontology_command(make);
    let make = &*make;
    let (mut tested, mut handed, mut stated) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    // The recipe of a target made of the names a run gives is given them, where nothing
    // else of the configuration reads the variable, nor the planner itself.
    let not_taken = lists_not_taken(make);
    for (target, list) in make.lists_left() {
        let is_read = !named.contains_key(list) || READ_FOR_THE_PLAN.contains(&list.as_str());
        match is_read || not_taken.contains(target) {
            true => stated.insert(list.clone()),
            false => handed.insert(list.clone()),
        };
    }
    for rule in make.rules.values().chain(make.pattern_rules.iter()) {
        let target = rule.targets.first().map(String::as_str).unwrap_or_default();
        let _own = make.reading_for(target);
        // A line is read as the rule's recipe reads it: with what it needs.
        let autos = Autos::of_rule(target, &Needed::of(&rule.prereqs, target), &rule.order_only, rule.stem.as_ref());
        for line in &rule.recipe {
            let words = make.line_words(line, &autos, target);
            // What a line of the recipe assigns at once (`$(eval X := $(NAME))`)
            // holds the value as the line was read.
            stated.extend(autos.read_by_assignments());
            if !words.contains(MARK) {
                continue;
            }
            // Where one says how an ontology command does its work, its word is the option's.
            // The others have their values as that is asked, which may be options.
            let is_a_setting = |name: &&String| {
                if !words.contains(&mark(name)) || !super::makefile::is_one_word_of_a_command(&named[*name]) {
                    return false;
                }
                let others = named.iter().filter(|(other, _)| other != name);
                let alone = others.fold(words.clone(), |text, (other, value)| text.replace(&mark(other), value));
                let steps = robot::parse_recipe_line(&alone, &robot_prefix);
                robot::settings_that_are(&steps, &mark(name)) == alone.matches(&mark(name)).count()
            };
            let settings: Vec<&String> = named.keys().filter(is_a_setting).collect();
            handed.extend(settings.iter().map(|name| name.to_string()));
            let words = settings.iter().fold(words.clone(), |text, name| text.replace(&mark(name), &named[*name]));
            let mut unplaced: BTreeMap<&str, usize> = BTreeMap::new();
            marked(&words).for_each(|name| *unplaced.entry(name).or_default() += 1);
            // The text with the configuration's values in it.
            let valued = |text: &str| {
                let mut text = text.to_string();
                for name in named.keys() {
                    text = text.replace(&format!("{MARK}{name}{MARK}"), &named[name]);
                }
                text
            };
            let steps = robot::parse_recipe_line(&words, &robot_prefix);
            let mut tests = Vec::new();
            // A line runs the program its value names, whichever variable
            // names it.
            let ontology = runs_ontology_tools(&valued(&words), &robot_prefix);
            // A value with quotes of its own (`V = "x"`) opens and closes the ones it stands
            // in (`echo "a $(V)"`), and the text of a message has none to say so. One that
            // closes them has its line left to its shell, which is given a run's value too.
            let stands = |name: &str, value: &str| {
                let ahead: Vec<&str> = words.match_indices(&mark(name)).map(|(at, _)| &words[..at]).collect();
                ahead.iter().all(|before| super::makefile::quote_open_after(None, before).is_none())
                    || ahead.iter().any(|before| super::makefile::leaves_its_word(before, value))
            };
            let plain = |name: &str, field: &str| {
                field != "message"
                    || named.get(name).is_none_or(|value| crate::spec::stands_in_quotes(value) || stands(name, value))
            };
            landings(
                &steps,
                ontology,
                &|name| make.names_the_file_of_a_list(name),
                &plain,
                &mut |name, can| {
                    if let Some(left) = unplaced.get_mut(name) {
                        *left = left.saturating_sub(1);
                    }
                    if can {
                        handed.insert(name.to_string());
                    } else {
                        stated.insert(name.to_string());
                    }
                },
                &mut tests,
            );
            // A reading no step holds was taken up while the line was read.
            stated.extend(unplaced.iter().filter(|(_, left)| **left > 0).map(|(name, _)| name.to_string()));
            // A reading that changes which steps owlmake reads the line as —
            // one of its own commands left to a shell — is one the plan states.
            // A list a run fills is empty in the configuration, and is read as the
            // names it will hold.
            let filled = match make.lists_left().get(target) {
                Some(list) => words.replace(&format!("{MARK}{list}{MARK}"), "name"),
                None => words.clone(),
            };
            // One of file commands is left to its shell where a value is more than text there,
            // and the shell reads it, whatever the value is.
            let is_left = !ontology && steps.iter().all(runs_alike) && holds_more_than_text(&words, &named);
            if !is_left && shape(&steps) != shape(&robot::parse_recipe_line(&valued(&filled), &robot_prefix)) {
                stated.extend(unplaced.keys().map(|name| name.to_string()));
            }
            // A test the configuration's values would decide.
            for raw in &tests {
                let names: Vec<&str> = marked(raw).filter(|name| named.contains_key(*name)).collect();
                if !names.is_empty() && decided(&Condition::Shell(valued(raw))).is_some() {
                    tested.extend(names.iter().map(|name| name.to_string()));
                }
            }
        }
    }
    // The shell of the recipes is one the plan names.
    for text in make.shell_texts() {
        stated.extend(marked(&text).map(str::to_string));
    }
    // A run's value can be handed to one an exported variable's is made of.
    for text in make.exported_text() {
        handed.extend(marked(&text).map(str::to_string));
    }
    // So was one a function, or a name made of the value, took up.
    stated.extend(make.parameters().into_iter().filter(|(_, p)| p.fixed).map(|(name, _)| name));
    // Where one made of others stands, so do they.
    for Made { name, of, .. } in &made {
        let of: Vec<String> = of.iter().filter(|name| named.contains_key(*name)).cloned().collect();
        for found in [&mut tested, &mut handed, &mut stated] {
            if found.contains(name) {
                found.extend(of.iter().cloned());
            }
        }
    }
    // The branch of a test that one of those decides refers to the ones it is made of.
    tested.retain(|name| !stated.contains(name) || made.iter().all(|made| made.name != *name));
    Some(tested.into_iter().chain(handed.difference(&stated).cloned()).collect())
}

/// The targets of `make` whose prerequisites are a list left for a run to fill
/// ([`MakeModel::list_left_to_a_run`]) and whose recipe a plan cannot give the names.
///
/// It can where each line states the names as it does those of any pattern, an ontology
/// command among them (`template --template $<`), or counts them (`$(words $^)`), or takes the
/// first or the last. Another function takes none (`$(notdir $^)`), since nothing is known of a
/// name before a run gives it.
/// Nor does a recipe that asks for all a target needs (`$^`) where that is more than the
/// names, since a run may give one of the others among them, which is one prerequisite.
///
/// The recipes are read as they are when a target is planned, so `make` is one that is
/// asked this and nothing else.
pub(super) fn lists_not_taken(make: &MakeModel) -> std::collections::BTreeSet<String> {
    use super::makefile::ALL_IT_NEEDS;
    let robot_prefix = ontology_command(make);
    let takes = |target: &str, list: &str, rule: &super::makefile::Rule| {
        let _own = make.reading_for(target);
        let autos = Autos::of_rule(target, &Needed::of(&rule.prereqs, target), &rule.order_only, None);
        // The names as the value a run gives, which a function takes at its default. Of a list
        // among others a recipe asks for no more than the first.
        let mut asked = autos.apart();
        let (as_given, others): (&[&str], &[&str]) = match rule.prereqs.len() {
            1 => (&["<", "^", "?", "+"], &[]),
            _ => (&[], &["^", "?", "+"]),
        };
        as_given.iter().for_each(|automatic| asked.set_to_parameter(automatic, list));
        others.iter().for_each(|automatic| asked.set(automatic, ALL_IT_NEEDS));
        let as_lines = runs_as_lines(make, &rule.recipe, &autos, target, &robot_prefix);
        let stops = make.recipe_shell().stops_at_a_failure();
        let mut captures = super::makefile::Captures::default();
        rule.recipe.iter().all(|line| {
            let as_a_value = make.line_words_of_a_list(line, &asked, target, list);
            let (parked, read) = make.recipe_line(
                line,
                &autos,
                target,
                &|line| steps_of_line(line, &robot_prefix, as_lines, stops),
                &|line| is_robot_line(line, &robot_prefix),
            );
            let steps = match is_its_shells(&parked, &read, &robot_prefix) {
                true => vec![robot::whole_line(&parked.line)],
                false => read,
            };
            !as_a_value.contains(ALL_IT_NEEDS)
                && !make.holds_to_its_default(list)
                && make.carry(target, &steps, &parked, &mut captures).is_ok()
        })
    };
    let mut not_taken = std::collections::BTreeSet::new();
    for (target, list) in make.lists_left() {
        let refused_before = make.uncarried.borrow().clone();
        let unknown_before = make.unknown_functions.borrow().clone();
        let takes_them = make.rules.get(target).is_some_and(|rule| {
            !rule.prereqs.is_empty() && make.joined_rules(target).is_empty() && takes(target, list, rule)
        });
        let is_stated = *make.uncarried.borrow() == refused_before && *make.unknown_functions.borrow() == unknown_before;
        if !(takes_them && is_stated) {
            not_taken.insert(target.clone());
        }
        *make.uncarried.borrow_mut() = refused_before;
        *make.unknown_functions.borrow_mut() = unknown_before;
    }
    not_taken
}

/// The words the ontology command is run by, `robot` where the configuration names none.
fn ontology_command(make: &MakeModel) -> String {
    match make.expand("$(ROBOT)").trim() {
        "" => "robot".to_string(),
        command => command.to_string(),
    }
}

/// Whether `parked`, a recipe line owlmake reads the steps `read` from, is left to its
/// shell whole. A line whose shell runs a command between backticks runs it when the
/// line runs, after the lines before it. So is a line none of owlmake's own steps can
/// take with the commands it holds (`Parked::needs_its_shell`), and one its shell
/// refuses, which names nothing: a quote it leaves open runs to its end.
fn is_its_shells(parked: &super::makefile::Parked, read: &[Step], robot_prefix: &str) -> bool {
    parked.runs_backticks()
        || parked.needs_its_shell(read, is_robot_line(&parked.line, robot_prefix))
        || robot::is_refused_by_the_shell(&parked.line)
}

/// Which steps `steps` are, without what they hold: how owlmake reads the
/// line they were read from.
fn shape(steps: &[Step]) -> Vec<String> {
    steps
        .iter()
        .map(|step| match step {
            Step::Branch { then_steps, else_steps, .. } => format!("if {:?} else {:?}", shape(then_steps), shape(else_steps)),
            Step::MayFail(cmd) => format!("may fail {:?}", shape(cmd)),
            Step::OrElse { steps, .. } => format!("{:?} or else", shape(steps)),
            Step::Op(op) | Step::Partial { op, .. } => {
                format!("{:?} {:?}", std::mem::discriminant(step), std::mem::discriminant(op))
            }
            Step::File(op) => format!("file {:?}", std::mem::discriminant(op)),
            other => format!("{:?}", std::mem::discriminant(other)),
        })
        .collect()
}

/// Whether `words`, a recipe line with a mark where each of the variables `named` stands,
/// has the value of one where it is more to a shell than text of the word it stands in
/// ([`super::makefile::leaves_its_word`]).
fn holds_more_than_text(words: &str, named: &std::collections::BTreeMap<String, String>) -> bool {
    use crate::plan::step::MARKED as MARK;
    let mut before = String::new();
    words.split(MARK).enumerate().any(|(n, part)| {
        let is_more = n % 2 == 1 && named.get(part).is_some_and(|value| super::makefile::leaves_its_word(&before, value));
        if n % 2 == 0 {
            before.push_str(part);
        }
        is_more
    })
}

/// Whether `step` is a file command that a shell runs as owlmake does ([`as_its_shell_runs_it`]).
fn runs_alike(step: &Step) -> bool {
    matches!(step, Step::File(op) if as_its_shell_runs_it(op))
}

/// Whether a shell running the command line `op` was read from does what
/// owlmake's own step does: a removal, a directory made, a touch, files put
/// together, a message, a download, which the shell of a step makes with owlmake's
/// own client. A plan hands a run's value to such a line by keeping
/// it for its shell, but for the address of a download, which the step can hold a
/// reference in. owlmake copies, moves and sorts in ways of its
/// own — a release it publishes under a second name, a sort by bytes —
/// which a shell's command would not.
fn as_its_shell_runs_it(op: &crate::build::recipe::FileOp) -> bool {
    use crate::build::recipe::FileOp;
    matches!(
        op,
        FileOp::Remove { .. }
            | FileOp::Mkdir { .. }
            | FileOp::Touch { .. }
            | FileOp::Concat { .. }
            | FileOp::Print { .. }
            | FileOp::Fetch { .. }
    )
}

/// Whether the command line `cmd` runs owlmake's ontology command, its
/// `owltools` or its `ontology-release-runner` — bare or by a path, after any
/// assignments ahead of it.
fn runs_ontology_tools(cmd: &str, robot_prefix: &str) -> bool {
    is_robot_line(cmd, robot_prefix)
        || cmd.split(['|', ';', '&']).any(|seg| {
            let toks = robot::tokenize(seg);
            toks.iter()
                .find(|t| !robot::is_env_assignment(t))
                .and_then(|t| t.rsplit('/').next())
                .is_some_and(|program| crate::build::recipe::SERVED_BY_PATH.iter().any(|(served, _)| *served == program))
        })
}

/// The plan of the repository's configuration as it is resolved: every
/// parameter of the case the resolution takes it to be of.
///
/// It is spelled as a file states it, each reading of a pattern numbered by
/// where it stands in its target and not by when the configuration came to
/// read it: two resolutions of one configuration that build a target alike
/// state it alike, and are compared as stated.
fn build_as_resolved(repo: &OdkRepo, only: &[String]) -> Result<Plan> {
    crate::spec::spell_one_way(&rules_as_resolved(repo, only)?, &repo.dir, &super::makefile::with_percents)
}

/// [`build_as_resolved`], as the rules give it.
fn rules_as_resolved(repo: &OdkRepo, only: &[String]) -> Result<Plan> {
    let make = &repo.make;
    let id = repo.yaml.id.clone();
    // Not the version itself — a REFERENCE to the plan's one `version` field, the
    // same thing `$(VERSION)` now expands to. The field carries the default; the
    // run supplies the release date and every string built here picks it up.
    let version = crate::plan::VERSION_REF;
    let ontbase = {
        let v = make.expand("$(ONTBASE)");
        if v.trim().is_empty() {
            format!("http://purl.obolibrary.org/obo/{id}")
        } else {
            v.trim().to_string()
        }
    };

    // --- Imports -----------------------------------------------------------
    let ig = repo.yaml.import_group.as_ref();
    let use_base_merging = ig.map(|g| g.use_base_merging).unwrap_or(false);
    let exclude_iri_patterns = ig.map(|g| g.exclude_iri_patterns.clone()).unwrap_or_default();
    let slme_individuals = ig.and_then(|g| g.slme_individuals.clone());
    // With base-merging, the committed `merged_import.owl` already contains every
    // product, so individual mirrors/modules need not be (re)built for a cached
    // run and their gaps don't block the release.
    let merged_cached = use_base_merging && repo.dir.join("imports/merged_import.owl").exists();
    let merged_natively = use_base_merging && !reads_merged_mirror(make, "imports/merged_import.owl");
    let obobase = {
        let b = make.expand("$(OBOBASE)");
        if b.trim().is_empty() { "http://purl.obolibrary.org/obo".to_string() } else { b.trim().to_string() }
    };
    let mut imports = Vec::new();
    if let Some(g) = ig {
        for p in &g.products {
            let source = mirror_source(repo, p, &obobase);
            let output = format!("imports/{}_import.owl", p.id);
            let cached = repo.dir.join(&output).exists() || merged_cached;
            // Build the mirror→module pipeline. Prefer the repo's own Makefile
            // recipe (so per-import excludes / renames / extra seed terms are
            // captured faithfully); fall back to the canonical BOT/make-base
            // pipeline synthesized from the product's flags.
            // An import the repository records as built its own way is taken as
            // written, as a recorded target is.
            if let Some(own) = repo.own_imports().iter().find(|i| i.id == p.id && !i.extends) {
                let merged_cached =
                    use_base_merging && repo.dir.join("imports/merged_import.owl").exists();
                imports.push(own.clone().into_plan(&repo.dir, &mirror_dir(make), merged_cached));
                continue;
            }
            // A name in the list of imports is no rule. A module the configuration
            // has none for is a file of the repository, as a mirror is, and one
            // whose rule makes nothing of the mirror is a target like any other:
            // RO's `imports/other_import.owl`, which its rule prints a line about
            // and touches. What the plan records of either here is the mirror
            // alone, where there is a rule for it. So it is under a merged import whose
            // rule draws it from the merged mirror: OBA commits an `imports/go_import.owl`
            // of an earlier configuration, which no rule makes. Where owlmake draws the
            // merged module from the products itself, they say what it is drawn from.
            if !merged_natively && !cut_from_its_mirror(repo, &p.id, &output) {
                let steps = mirror_steps(repo, &p.id);
                if !steps.is_empty() {
                    imports.push(mirror_only(repo, &p.id, source, steps));
                }
                continue;
            }
            let mut steps = import_pipeline(repo, p, &obobase);
            // One that only `extends` appends its steps to that standard pipeline.
            if let Some(own) = repo.own_imports().iter().find(|i| i.id == p.id && i.extends) {
                steps.extend(own.steps.clone().into_iter().map(crate::spec::StepSpec::into_step));
            }
            imports.push(ImportPlan {
                id: p.id.clone(),
                source,
                output,
                steps,
                cached,
                // What it lacks is a fact about the checkout, settled where the
                // plan is resolved over it ([`crate::plan::gaps::import_state`]).
                absent: None,
                product: Some(p.clone()),
                mirror_steps: mirror_steps(repo, &p.id),
                mirror_inputs: mirror_inputs(repo, &p.id),
                mirror_order_only: mirror_order_only(repo, &p.id),
                mirror_intermediate: mirror_intermediate(repo, &p.id),
                mirror_outside_its_switch: false,
                mirror_by_its_age: mirror_by_its_age(repo, &p.id),
                mirror_by_pattern: mirror_by_pattern(repo, &p.id),
                mirror_tests_imports: mirror_tests_imports(repo, &p.id),
                mirror_tests_its_switch: mirror_tests_its_switch(repo, &p.id),
                mirror_branches: Vec::new(),
                by_its_rule: false,
            });
        }
    }
    // A mirror with no rule has no recipe that asks for a switch.
    for import in imports.iter_mut().filter(|import| import.has_no_mirror_rule()) {
        import.mirror_tests_imports = false;
        import.mirror_tests_its_switch = false;
    }
    let own = own_mirrors(repo, &imports, merged_cached);
    imports.extend(own);
    let merged_import = use_base_merging.then(|| "imports/merged_import.owl".to_string());

    // --- Release artefacts -------------------------------------------------
    let candidates = release_candidates(repo, make, &id);
    // Every candidate with a rule is planned; `only` selects afterwards, over
    // the planned artefacts and what each of them needs.
    //
    // What an artefact is made from is no artefact: `tmp/<id>-preprocess.owl`,
    // MONDO's `reasoned.owl` beside the `mondo.owl` made from it. The
    // configuration releases neither, so each is a prerequisite, planned with
    // the others below ([`plan_prerequisites`]) and built where an artefact
    // needs it.
    let mut targets = candidates;

    // A target `only` names that is no release product but has a rule of its
    // own is what this plan is asked to make.
    for o in only {
        if !targets.contains(o) && make.rule_for(o).is_some() {
            targets.push(o.clone());
        }
    }

    let robot_prefix = {
        let p = make.expand("$(ROBOT)");
        if p.trim().is_empty() { "robot".to_string() } else { p.trim().to_string() }
    };

    // Each pattern rule as a target for every name of its shape, named with the
    // mark where its `%` stands and planned beside the others — its branches,
    // its switch and whether the build keeps what it makes are found as theirs
    // are — so that a name nothing here asks for is one a run can still build.
    let patterned = pattern_targets_of(repo, make, &robot_prefix);
    // A pattern-rule target (`tmp/collected-%.owl`) is a template, never a concrete
    // release artefact — drop any that slipped in.
    targets.retain(|t| !crate::plan::is_pattern(t));

    let mut artefacts = Vec::new();
    for target in targets {
        match make.rule_for(&target) {
            Some(_) => {
                artefacts.push(
                    plan_rule(repo, make, &robot_prefix, &target, true)
                        .expect("rule_for matched immediately above"),
                );
            }
            None => {
                // No rule for this target. If it is a *defaulted* candidate
                // (`base`/`full`/an export format the repo doesn't actually
                // build — common in minimal pre-ODK Makefiles that only build
                // `<id>.owl`), it is simply not part of this repo's release:
                // drop it rather than flag a phantom gap. Only when the user
                // explicitly named it (`--artefact`) is a missing rule an error.
                if !only.iter().any(|o| {
                    target == *o
                        || (!id.is_empty()
                            && (target == format!("{id}-{o}.owl") || target == format!("{id}.{o}")))
                }) {
                    continue;
                }
                artefacts.push(ArtefactPlan {
                    target,
                    input: None,
                    needs: vec![],
                    order_only: vec![],
                    steps: vec![],
                    gaps: vec![],
                    absent: Vec::new(),
                    missing_rule: true,
                    side_effect_only: false,
                    stdout_file: None,
                    made_by: None,
                    own_rule: None,
                    by_pattern: None,
                    always: false,
                    phony: false,
                    terminal: false,
                    not_for: Vec::new(),
                    made_with: Vec::new(),
                    only_for: None,
                    own_variables: Default::default(),
                    not_written_as: Default::default(),
                    stem_values: Vec::new(),
                    if_one_file: Vec::new(),
                    recipe_variables: Default::default(),
                    intermediate: false,
                    branches: vec![],
                });
            }
        }
    }

    // Everything the artefacts depend on, resolved *now*, at plan time, into
    // ordinary step lists. The Makefile is read here and nowhere else: execution
    // works purely from the plan (and so from `owlmake.json`), which is the whole
    // point of owlmake replacing make rather than driving it. Anything that can
    // only be expressed as a shell command is recorded as one.
    // Pattern products are built natively (see `native_pattern_targets`), so they
    // must not survive as ARTEFACTS either — a repository releases
    // `patterns/definitions.owl` and `patterns/pattern.owl`, and a planned recipe
    // for them competes with the DOSDP engine that `PatternsMode` drives.
    let mut native_patterns = native_patterns(repo, make);
    native_patterns.extend(native_import_targets(make, &imports, merged_import.as_deref()));
    let mut artefacts: Vec<ArtefactPlan> =
        artefacts.into_iter().filter(|a| !native_patterns.contains(&a.target)).collect();

    // The `--artefact` filter: an entry matches by target filename, by
    // `<id>-<entry>.owl`, or by `<id>.<entry>`. Naming a release product names
    // the artefacts it is made from too: `mp.obo` is made from `mp.owl`, an
    // artefact of its own.
    if !only.is_empty() {
        let matches = |target: &str| -> bool {
            only.iter().any(|o| {
                target == o
                    || (!id.is_empty()
                        && (*target == format!("{id}-{o}.owl") || *target == format!("{id}.{o}")))
            })
        };
        let mut keep: std::collections::HashSet<String> =
            artefacts.iter().filter(|a| matches(&a.target)).map(|a| a.target.clone()).collect();
        loop {
            let mut grew = false;
            for a in &artefacts {
                if !keep.contains(&a.target) {
                    continue;
                }
                for n in a.needs.iter().chain(a.inputs()) {
                    if !keep.contains(n) && artefacts.iter().any(|b| b.target == *n) {
                        keep.insert(n.clone());
                        grew = true;
                    }
                }
            }
            if !grew {
                break;
            }
        }
        artefacts.retain(|a| keep.contains(&a.target));
    }

    let (mut prerequisites, files) =
        plan_prerequisites(repo, make, &robot_prefix, &artefacts, &imports, merged_import.as_deref(), &patterned);

    // Term-file gaps, once, over the finished target set — the loader's formula
    // exactly (`crate::plan::gaps`), so the two paths cannot disagree about what
    // a plan can build. That target set is what makes the answer the plan's OWN: a
    // generated seed such as `tmp/simple_seed.txt` is absent on a clean checkout,
    // and a build with nothing but the plan would otherwise have to ask the
    // Makefile whether the seed is buildable — and answer "no" for a file the very
    // same plan builds.

    // For every target a switch guards, what the OTHER branch of that conditional
    // builds it by. Done here, over the finished target set, because a branch is
    // only worth recording for a target the plan actually has.
    let mut under_other_values = attach_branches(repo, make, &robot_prefix, &mut artefacts, &mut prerequisites);
    // And the targets that branch alone has a rule for, which no run of this one
    // makes: the plan names each, so that a run that flips the switch can.
    let mut only_there: Vec<OnlyThere> = under_other_values
        .iter()
        .flat_map(|half| {
            let merged = merged_import.as_deref();
            targets_only_there(repo, make, &robot_prefix, half, &artefacts, &prerequisites, &imports, merged)
        })
        .collect();
    add_only_there(&only_there, &mut prerequisites);
    // A name with no rule that a line has phony under a switch alone, or for a case of a
    // parameter, is a target here as it is there: what it is follows from the run.
    let is_stated = |name: &String, of: &[ArtefactPlan]| of.iter().any(|a| a.target == *name);
    let mut by_a_line: Vec<&String> = make.phony.iter().filter(|name| make.is_phony_by_a_switch(name, None)).collect();
    by_a_line.retain(|name| make.rule_for(name).is_none() && !name.starts_with("mirror-") && !crate::plan::is_pattern(name));
    by_a_line.retain(|name| !is_stated(name, &artefacts) && !is_stated(name, &prerequisites));
    by_a_line.sort();
    prerequisites.extend(by_a_line.into_iter().map(|name| without_a_rule(make, name)));
    let named: Vec<String> = artefacts.iter().chain(&prerequisites).map(|a| a.target.clone()).collect();
    let mut pattern_targets = patterned;
    patterns::state_single_names(repo, make, &robot_prefix, &named, &mut pattern_targets);
    for half in under_other_values.iter_mut().filter(|half| half.described || !half.turns_one_on()) {
        let there = patterns::attach(repo, make, &robot_prefix, half, &[], &named, &mut pattern_targets);
        there.covered.by(half);
        only_there.extend(there.only_there);
    }
    // What a bare build makes is decided over the release in the order the
    // configuration lists its products, and is recorded as that list. The
    // targets themselves then stand by name, as in every plan ([`by_name`]), so
    // that each list derived from them below — the members of a switch group
    // among them — is in an order that follows from the targets alone.
    let default_targets = default_targets(repo, make, &artefacts, &prerequisites, &files);
    let goal = Goal { targets: &default_targets, files: &files, id: &id };
    let (joint, of_files, together) = attach_joint_branches(
        repo,
        make,
        &robot_prefix,
        &under_other_values,
        &goal,
        &mut artefacts,
        &mut prerequisites,
        &mut pattern_targets,
        &imports,
        merged_import.as_deref(),
    );
    under_other_values.extend(joint);
    only_there.extend(together);
    // Where one entry of a target says that it is phony, each says of its own runs whether it is,
    // as those of a plan file do already.
    let of_a_file = repo.spec.is_some();
    let says_so = |a: &&mut ArtefactPlan| !of_a_file && a.says_of_itself_that_it_is_phony();
    for a in artefacts.iter_mut().chain(&mut prerequisites).filter(says_so) {
        a.phony = make.phony.contains(&a.target);
        for branch in &mut a.branches {
            if let Some(half) = under_other_values.iter().find(|half| branch.switches() == Some(&half.values)) {
                branch.phony = half.repo.make.phony.contains(&a.target);
            }
        }
    }
    {
        let mut halves: Vec<&OtherHalf> = under_other_values.iter().chain(&of_files).collect();
        halves.retain(|half| half.described || !half.turns_one_on());
        halves.sort_by_key(|half| half.values.len());
        note_the_switches_of_mirrors(make, &halves, &imports);
        attach_mirror_branches(repo, &halves, &obobase, &mut imports);
    }
    let pattern_targets: Vec<ArtefactPlan> = pattern_targets.into_iter().map(|p| p.target).collect();
    {
        let mut planned: std::collections::HashSet<String> = artefacts
            .iter()
            .chain(prerequisites.iter())
            .filter(|a| !a.missing_rule || !a.branches.is_empty())
            .map(|a| a.target.clone())
            .collect();
        // The pattern products carry no plan rule because owlmake writes them
        // natively (`native_pattern_targets`), but they ARE produced — so a rule
        // that consumes one is not a gap. `$(IMPORTSEED)` names
        // `all_pattern_terms.txt`, and without this the plan cannot run
        // `tmp/seed.txt` at all.
        planned.extend(native_patterns.iter().cloned());
        // Same for the mirrors: `mirror/<id>.owl` carries no rule because the
        // executor builds it from the import's own `source` + `mirror_steps`, but
        // it IS built — and every ODK import rule names it as a prerequisite.
        planned.extend(native_mirror_targets(make, &imports));
        // `.PHONY` names, so a prerequisite that is a marker rather than a file
        // is not read as a missing input.
        let phony: std::collections::HashSet<String> = make.phony.iter().cloned().collect();
        // A file some OTHER rule's recipe writes is produced by the plan even
        // though no rule NAMES it — see `recipe_outputs`.
        for a in artefacts.iter().chain(prerequisites.iter()) {
            planned.extend(crate::plan::gaps::recipe_outputs(&a.steps));
            // Whether a pattern rule makes a name in a folder that fits it by its
            // last part, or it is a file, is known when the plan is run.
            planned.extend(a.needs.iter().filter(|n| make.fits_by_its_last_part(n)).cloned());
            // One the plan keeps no mention of is waited for by nothing.
            planned.extend(a.needs.iter().filter(|n| make.is_left_out(n)).cloned());
        }
        let products: Vec<String> =
            imports.iter().filter(|i| !i.steps.is_empty()).map(|i| i.output.clone()).collect();
        let recipes = crate::plan::gaps::Recipes::of(artefacts.iter().chain(prerequisites.iter()));
        for a in artefacts.iter_mut().chain(prerequisites.iter_mut()) {
            a.absent.extend(crate::plan::gaps::absent_term_files(&repo.dir, &a.steps, &planned, &recipes));
            a.absent.extend(crate::plan::gaps::absent_prerequisites(
                &repo.dir, &a.target, &a.needs, &planned, &phony, &products, &recipes,
            ));
        }
    }

    let default_target_cases =
        switch_goals(&under_other_values, &goal, &artefacts, &prerequisites);
    let exported = make.exported();
    let run_options = make.run_options();
    for half in under_other_values.iter().filter(|half| half.repo.make.run_options() != run_options) {
        make.refuse(format!(
            "options in `MAKEFLAGS`, or a `.IGNORE` that names no target, that a run has under `{}` alone, or has not there",
            half.shown()
        ));
    }
    let shell = make.recipe_shell();
    let delete_on_error = make.deletes_on_error();
    for half in under_other_values.iter().filter(|half| half.repo.make.deletes_on_error() != delete_on_error) {
        make.refuse(format!("`.DELETE_ON_ERROR` under one value of a switch alone (`{}`)", half.shown()));
    }
    let exported_cases = switch_exports(&under_other_values, (&exported, &shell))?;
    let captures = lines_alone::run_as_a_build_starts(make, &under_other_values);
    let switch_variables = switch_variables(make, &under_other_values);
    let made = paths_made(make, &imports, artefacts.iter().chain(&prerequisites).chain(&pattern_targets));
    let halves: Vec<&OtherHalf> = under_other_values.iter().chain(&of_files).collect();
    let of_the_lines = Precious::among(make, &halves, artefacts.iter().chain(&prerequisites), &imports);
    let statements = Statements::of(make);
    let left = LeftBehind::said(&Lines::of(&statements), make, None);
    let mut transient_target_cases = transient_cases(repo, (&statements, &left), &halves, &made, &of_the_lines, &imports);
    let precious = of_the_lines.names(&Lines::of(&statements));
    let listed_on_the_way = left.listed_on_the_way(make, made.iter());
    // The targets whose rule stands under a switch in its other half, with the
    // switch.
    let undescribed: Vec<String> = under_other_values
        .iter()
        .filter(|half| !half.described && half.turns_one_on())
        .flat_map(|half| half.values.keys().cloned())
        .collect();
    // A switch the whole of the configuration was read under the other value of.
    let read_both_ways: Vec<String> = under_other_values
        .iter()
        .filter(|half| half.described && half.values.len() == 1)
        .flat_map(|half| half.values.keys().cloned())
        .collect();
    // A file names a switch as its group is called.
    for flag in &make.switch_vars {
        let name = crate::plan::switch_group_name(flag);
        let other = make.switch_vars.range(..flag.clone()).find(|other| crate::plan::switch_group_name(other) == name);
        if let Some(other) = other {
            make.refuse(format!("the switches `{other}` and `{flag}`, which a plan calls by one name, `{name}`"));
        }
    }
    let guarded_there: Vec<(String, String)> = under_other_values
        .iter()
        .flat_map(|half| half.guarded.iter().flat_map(|t| half.values.keys().map(|flag| (flag.clone(), t.clone()))))
        .chain(only_there.iter().flat_map(|t| t.guards.iter().map(|flag| (flag.clone(), t.target.target.clone()))))
        .chain(under_other_values.iter().flat_map(|half| mirrors_without_a_name(make, half, &imports)))
        .collect();
    // Those whose rule stands under a switch and is the same one in its other half.
    let alike_there: Vec<(String, String)> = under_other_values
        .iter()
        .flat_map(|half| half.values.keys().flat_map(|flag| half.alike.iter().map(move |t| (flag.clone(), t.clone()))))
        .collect();
    let without_patterns: SwitchValues = [("PAT".to_string(), "false".to_string())].into();
    let runs_the_pattern_engine = repo.own_dosdp().is_none() && !repo.own_build() && pattern_pipeline_dir(make).is_some();
    let cached_seed_query = match under_other_values.iter().find(|half| half.values == without_patterns) {
        _ if !runs_the_pattern_engine => None,
        Some(half) => cached_pattern_seed_query(&half.repo.make),
        None => repo.half(&without_patterns).and_then(|half| cached_pattern_seed_query(&half.make)),
    };
    drop(under_other_values);
    by_name(&mut artefacts);
    by_name(&mut prerequisites);

    // Every variable the plan needed has now been expanded, so any Makefile
    // function this parser does not implement has been met by here. Such a
    // reference expands to the empty string, which is indistinguishable from an
    // unset variable and loses whatever it computed WITHOUT failing — a plan that
    // quietly does less is the one thing this must never produce.
    let unknown = make.unknown_functions.borrow();
    if !unknown.is_empty() {
        let names: Vec<&str> = unknown.iter().map(String::as_str).collect();
        anyhow::bail!(
            "unimplemented Makefile function(s): {} — each expands to nothing, so \
             the plan would silently omit whatever they compute",
            names.join(", ")
        );
    }
    drop(unknown);
    make.refuse_what_no_target_says();

    let targets = artefacts.iter().chain(&prerequisites).chain(&pattern_targets);
    refuse_what_an_engine_hands_over(make, &targets.map(|a| a.target.as_str()).collect());
    make.fix_what_recipes_assign();
    make.refuse_a_recipe_ignored_for_some();
    refuse_uncarried(make)?;

    // The paths the plan produces WITHOUT a rule of its own, recorded because
    // nothing downstream can work them out. A rule naming `mirror/cl.owl` or
    // `tmp/all_pattern_terms.txt` as a prerequisite is satisfied — owlmake writes
    // both natively — but a loaded plan sees only a path that no artefact and no
    // prerequisite targets, and would report every one of them as a missing
    // input. They are derived here from the Makefile, so here is where they are
    // written down.
    let native_targets = {
        let mut v: Vec<String> = native_patterns
            .iter()
            .cloned()
            .chain(native_mirror_targets(make, &imports))
            .collect();
        v.sort();
        v.dedup();
        v
    };

    let stated_patterns: Vec<ArtefactPlan> =
        pattern_targets.iter().map(crate::plan::stems::spelled_target).collect::<Result<_>>()?;
    for a in artefacts.iter_mut().chain(&mut prerequisites) {
        a.own_rule = own_rule_beside(repo, make, a);
    }
    say_what_steps_do_not(make, artefacts.iter_mut().chain(&mut prerequisites), &stated_patterns)?;

    // The switches that cover a pattern target, and whether the build keeps
    // what it makes on the way to something else, are found as for the targets
    // made from it.
    let with_patterns: Vec<ArtefactPlan> = prerequisites.iter().chain(&pattern_targets).cloned().collect();
    // What the plan says of the configuration as a whole is read before the plan
    // says which switches, parameters and commands were met on the way: a recipe read
    // for one of these may test a switch nothing else does, as the pattern products'
    // do `PAT` (`if [ $(PAT) = true ]`).
    //
    // `$(SRC)` when the configuration sets it, else the file its rules
    // read under an edit file's name.
    //
    // Any Makefile may call a variable `SRC`. One that names no ontology (`ONT`), of a build
    // that makes no import module and no pattern product, which read the edit file, says
    // nothing of one.
    let edit_file = {
        // One file: a `$(SRC)` that lists several, or the files of a pattern, names no edit file.
        let src = make.expand("$(SRC)").trim().to_string();
        let is_one = src.split_whitespace().count() == 1 && !crate::plan::listing::holds_stand_in(&src);
        let is_an_ontologys = !repo.yaml.id.is_empty() || !imports.is_empty() || pattern_pipeline_dir(make).is_some();
        if is_one && is_an_ontologys {
            Some(src)
        } else if repo.own_build() {
            None
        } else {
            edit_file_in_use(artefacts.iter().chain(&with_patterns))
        }
    };
    // The catalog the rules read, as the configuration names it: in the command
    // `$(ROBOT)` is (`robot --catalog FILE`), or in `CATALOG`, which the standard
    // build sets from the `catalog_file` option. A configuration that names none
    // has the conventional catalog; a build of the repository's own names its own
    // or has none.
    let catalog_file = {
        let of_the_launcher = robot::launcher_catalog(&robot::tokenize(&robot_prefix));
        let named = of_the_launcher.unwrap_or_else(|| make.expand("$(CATALOG)")).trim().to_string();
        if !named.is_empty() {
            Some(named)
        } else if repo.own_build() {
            None
        } else {
            Some(CONVENTIONAL_CATALOG.to_string())
        }
    };
    // What the repo itself states. A repo running the image's own tool names
    // its ODK release and nothing else; one shipping its own names the tool.
    let (emulate_odk_version, emulate_robot_version) = declared_releases(repo, make);
    // The global `--strict` / `-x` flags, as the repo's own `$(ROBOT)` launcher
    // declares them: they change which axioms survive a parse and the bytes
    // of every RDF/XML artefact, so they are recorded rather than left to
    // whoever invokes the build.
    let strict = robot_global_flag(make, &["--strict"]);
    let xml_entities = robot_global_flag(make, &["-x", "--xml-entities"]);
    // The pattern products the repository records as built its own way are
    // taken as written.
    let dosdp = if let Some(own) = repo.own_dosdp() {
        Some(own.clone())
    } else if repo.own_build() {
        None
    } else {
        pattern_pipeline_dir(make)
            .map(|dir| {
                let edit = edit_file.as_deref();
                plan_dosdp(&repo.dir, &dir, Some(make), edit, cached_seed_query, &ontbase, version)
            })
    };
    let variables = exec_variables(repo);
    let transient_targets = transient_targets(make, &left, &made, &only_there, &mut transient_target_cases);
    let gating_flags: std::collections::BTreeMap<String, String> =
        make.engine_switches().into_iter().chain(tested_values(make)).collect();
    let engine_switches = make.engine_switches();
    let switches = make.switch_vars.iter().chain(engine_switches.keys());
    let switch_words = switches.map(|flag| (flag.clone(), make.switch_words(flag)));
    let switch_words = switch_words.filter(|(_, words)| *words != Default::default()).collect();
    let mut plan = Plan {
        emulate_odk_version,
        native_targets,
        // What a bare `owlmake` builds: the repo's default goal, RESOLVED to the
        // targets it names — because after the Makefile is deleted nothing else
        // knows that EFO's `all` meant "…and then run the QC".
        refresh_groups: {
            let mut groups =
                refresh_groups(make, &imports, merged_import.as_deref(), &artefacts, &with_patterns, &guarded_there);
            // A run cannot turn on a switch whose rules the plan does not have.
            groups.retain(|g| !undescribed.contains(&g.flag));
            // Nor is a variable a switch by its name alone: one no conditional compares with a
            // boolean word has one value here, and a run that gives it another is refused.
            groups.retain(|g| !make.is_a_switch_by_name_alone(&g.flag));
            // Nor does a switch cover what is made by one rule under either value.
            for g in &mut groups {
                g.targets.retain(|t| !alike_there.iter().any(|(flag, target)| *flag == g.flag && target == t));
            }
            groups.retain(|g| !g.targets.is_empty());
            for g in &mut groups {
                g.targets.iter_mut().for_each(|t| *t = crate::plan::stems::spelled(t));
            }
            groups
        },
        // Every variable a conditional consulted, with the value that selected
        // the branch whose rules are recorded above.
        gating_flags,
        switch_words,
        assigned: Default::default(),
        recipe_assignments: Vec::new(),
        exported,
        exported_cases,
        run_options,
        shell,
        switch_variables,
        assigned_cases: Vec::new(),
        default_targets,
        stops: Vec::new(),
        default_target_cases,
        phony: {
            // Sorted: a HashSet's iteration order is not stable, and this is
            // serialized into the plan file — an unsorted list would make
            // `owlmake.yaml` differ between two runs over the same repo.
            // One that a switch has a part in, and not in its rule, says of itself in which runs
            // it is phony ([`ArtefactPlan::phony`]).
            let says_so: std::collections::HashSet<&str> = artefacts
                .iter()
                .chain(&prerequisites)
                .filter(|a| a.says_of_itself_that_it_is_phony())
                .map(|a| a.target.as_str())
                .collect();
            // And each name that is phony under a switch's other value alone. A run that has no
            // rule for one, and no line that calls it phony, has it as the plan states the
            // target: with no rule ([`crate::spec::bind_switches`]).
            let there = only_there.iter().filter(|t| t.phony).map(|t| &t.target.target);
            let names = make.phony.iter().chain(there).filter(|name| !says_so.contains(name.as_str()));
            let mut v: Vec<String> = names.cloned().collect();
            v.sort();
            v.dedup();
            v
        },
        delete_on_error,
        precious,
        transient_targets: transient_targets.iter().map(|t| crate::plan::stems::spelled(t)).collect(),
        listed_on_the_way,
        transient_target_cases: transient_target_cases
            .into_iter()
            .map(|case| {
                let spelled = |names: Vec<String>| names.iter().map(|t| crate::plan::stems::spelled(t)).collect();
                crate::plan::TransientCase { targets: spelled(case.targets), kept: spelled(case.kept), ..case }
            })
            .collect(),
        pattern_targets: stated_patterns,
        captures,
        parameters: make.parameters(),
        edit_file,
        catalog_file,
        emulate_robot_version,
        strict,
        xml_entities,
        dosdp,
        id,
        // The DEFAULT release version. Every other string that needs it holds
        // `{version}`, a reference to this field, so the run can supply a
        // different date without the plan being regenerated. A configuration
        // that reads its version out of a file states none: that is settled
        // below, once the plan can say which file that is.
        version: make.version_default.clone(),
        version_file: None,
        ontology_iri: if merged_import.is_some() { format!("{ontbase}.owl") } else { String::new() },
        use_base_merging,
        exclude_iri_patterns,
        slme_individuals,
        imports,
        merged_import,
        merged_import_iri: None,
        merged_import_shards: None,
            merged_import_shard_bytes: None,
        variables,
        component_gaps: Vec::new(),
        prerequisites,
        artefacts,
    };
    // A command that sees nothing the build exports sees the same wherever its line stands.
    if !plan.exports_to_captures() && !repo.built_from_file() {
        plan.captures.iter_mut().for_each(|(_, capture)| capture.environment.clear());
        plan.change_recipes(&mut |steps| {
            for step in steps {
                if let Step::Capture { commands } = step {
                    commands.iter_mut().for_each(|capture| capture.environment.clear());
                }
            }
        });
    }
    // The file the release version is read out of, where the configuration reads
    // it from one: the file its `VERSION` is, or — for a configuration that
    // names no `VERSION` — the file whose contents the build stamps as its
    // version. The plan names it as `version_file`, which a run reads, and
    // states no version beside it; and every reference to what the file holds
    // is a reference to the version, so a run that names a version of its own
    // stamps that one throughout. Path fields are
    // `repo.dir`-relative, as `edit_file` and `catalog_file` are, so the file
    // is carried as the configuration names it.
    // A file a step of the build writes holds one thing when a run starts and
    // another when the version is stamped, and is no such file. Nor is one that a variable has
    // its default from (`DAY ?= $(shell cat day.txt)`): what a run gives that is the variable's.
    let written: std::collections::BTreeSet<String> = plan
        .prerequisites
        .iter()
        .chain(plan.artefacts.iter())
        .flat_map(|a| crate::plan::gaps::recipe_outputs(&a.steps))
        .collect();
    let is_none = |file: &String| written.contains(file) || make.a_default_reads(file);
    let stamped = || crate::spec::stamped_version_file(&plan).filter(|file| !is_none(file));
    let version_file = make.version_file.clone().or_else(stamped);
    if let Some(file) = version_file {
        if let Some(referred) = crate::spec::refer_to_version(&plan, &file, &repo.dir)? {
            plan = referred;
        }
        plan.version = String::new();
        plan.version_file = Some(file);
    }
    read_own_catalog(&mut plan);
    drop_inert_targets(&mut plan, make);
    wait_for_the_plan_file(&mut plan, make, repo);
    drop_unspelled_robot_launcher(&mut plan);
    // A switch that nothing of the plan depends on decides nothing: the build is
    // the same under either value, whichever of them a run gives it. `IMP` is
    // one in a repository that imports nothing.
    let named: std::collections::BTreeSet<String> = plan.switches().into_iter().map(str::to_string).collect();
    plan.gating_flags.retain(|flag, _| named.contains(flag) || !read_both_ways.contains(flag));
    // Nor does one that only recipes test, where nothing owlmake makes by an engine is the
    // switch's: their steps take the value of the run, as they do of any parameter.
    let only_in_steps = |flag: &String| {
        !make.cond_vars.contains_key(flag) && plan.parameters.get(flag).is_some_and(|p| !p.fixed && !p.switch)
    };
    let in_steps: Vec<String> = plan.gating_flags.keys().filter(|f| !named.contains(*f) && only_in_steps(f)).cloned().collect();
    in_steps.iter().for_each(|flag| drop(plan.gating_flags.remove(flag)));
    plan.switch_words.retain(|flag, _| named.contains(flag));
    // Planning the targets expanded their recipes, and may have met more that
    // no plan can state.
    refuse_uncarried(make)?;
    // A name the plan holds outside its steps, a prerequisite's, that is what a
    // file holds is read when a run starts. A file a step of the build writes holds
    // something else by then.
    let read_at_start = crate::spec::files_named_outside_steps(&plan)?;
    let stale: Vec<String> = read_at_start.intersection(&written).map(|f| format!("`{f}`")).collect();
    if !stale.is_empty() {
        anyhow::bail!(
            "the build configuration takes a name from what a file holds, and a step of the build writes that \
             file: {} — a run reads it as it starts, which is before the step has written it",
            stale.join(", ")
        );
    }
    // A command the build runs is written into a plan as a capture a step
    // refers to. One still held in anything the plan says has no step to run
    // it.
    let mut stated = serde_json::to_value(crate::spec::OwlmakeSpec::from_plan(&plan))?;
    if super::makefile::build_files::names_one(&stated.to_string()) {
        name_the_build_files(&mut stated)?;
        let spec: crate::spec::OwlmakeSpec = serde_json::from_value(stated.clone())
            .context("internal: a plan did not read back while the files it is read from were named in it")?;
        plan = spec.into_plan(&repo.dir);
    }
    let mut unrun = std::collections::BTreeSet::new();
    unrun_commands(&stated, &mut unrun);
    if !unrun.is_empty() {
        let commands: Vec<String> = unrun.iter().map(|c| format!("`{c}`")).collect();
        anyhow::bail!(
            "the build configuration uses what a command prints where the plan has no step to run \
             the command: {}",
            commands.join(", ")
        );
    }
    Ok(plan)
}

/// The target a recipe is being expanded for, for a message.
fn autos_target(autos: &Autos) -> String {
    autos.target().unwrap_or("").to_string()
}

/// Refuse a configuration that asks for what no plan can state, naming each
/// thing it asks for ([`MakeModel::uncarried_reads`]).
fn refuse_uncarried(make: &MakeModel) -> Result<()> {
    let uncarried = make.uncarried_reads();
    if !uncarried.is_empty() {
        anyhow::bail!(
            "the build configuration asks for what owlmake does not answer while writing a plan, or \
             cannot state in one: {}",
            uncarried.join("; ")
        );
    }
    Ok(())
}

/// Name in `stated`, a plan, each of the files the configuration is read from as it is. The
/// plan is refused where a command that a build runs as it starts opens one, since a build
/// from the plan has none.
fn name_the_build_files(stated: &mut serde_json::Value) -> Result<()> {
    use super::makefile::build_files::{as_plain_names, names_one};
    fn name(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::String(text) => *text = as_plain_names(text),
            serde_json::Value::Array(values) => values.iter_mut().for_each(name),
            serde_json::Value::Object(fields) => fields.values_mut().for_each(name),
            _ => {}
        }
    }
    // A message prints the names.
    let runs = |capture: &&serde_json::Value| capture.get("message").is_none();
    let captures = stated.get("captures").and_then(serde_json::Value::as_array);
    let captures: String = captures.into_iter().flatten().filter(runs).map(ToString::to_string).collect();
    anyhow::ensure!(
        !names_one(&captures),
        "a command the build configuration has run as it is read opens the files it is read from \
         (`$(MAKEFILE_LIST)`), and a build from the plan has none"
    );
    name(stated);
    Ok(())
}

/// The commands the strings of `value` still hold.
fn unrun_commands(value: &serde_json::Value, found: &mut std::collections::BTreeSet<String>) {
    match value {
        serde_json::Value::String(s) => found.extend(super::makefile::held_commands(s)),
        serde_json::Value::Array(a) => a.iter().for_each(|v| unrun_commands(v, found)),
        serde_json::Value::Object(o) => o.values().for_each(|v| unrun_commands(v, found)),
        _ => {}
    }
}

/// The names of what the build releases: each release artefact `<id>-<art>.owl`, the
/// primary `<id>.owl`, and the configured export formats of the primary — the
/// conventions of the standard build, which a build of the repository's own has none
/// of: its file says which of its targets are artefacts.
fn release_candidates(repo: &OdkRepo, make: &super::makefile::MakeModel, id: &str) -> Vec<String> {
    let mut candidates: Vec<String> = Vec::new();
    if !repo.own_build() {
        conventional_candidates(repo, make, id, &mut candidates);
    }
    for t in repo.own_targets().iter().filter(|t| t.artefact) {
        if !candidates.contains(&t.target) {
            candidates.push(t.target.clone());
        }
    }
    candidates
}

/// The release products a build configuration names by convention, in the order
/// they are planned: each release artefact `<id>-<art>.owl`, the primary
/// `<id>.owl`, each in every export format, everything the configuration's own
/// lists of released files name, and — for a configuration whose products live
/// elsewhere — what its `release` target names.
fn conventional_candidates(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    id: &str,
    candidates: &mut Vec<String>,
) {
    // What a variable of the configuration lists. A repository's file states
    // the value its rules gave a standard variable (`assigned`), and that is
    // the list, as it is where those rules are read.
    let listed = |variable: &str| -> Vec<String> {
        let stated = repo.spec.as_ref().and_then(|s| s.assigned.get(variable)).cloned().flatten();
        let value = stated.unwrap_or_else(|| make.expand(&format!("$({variable})")));
        value.split_whitespace().map(str::to_string).collect()
    };
    // A build with no ontology id has no products named after one: only a
    // `custom-<x>` artefact and the lists below name its release.
    let named = !id.is_empty();
    for art in &repo.yaml.release_artefacts {
        // ODK names a `custom-<x>` artefact as `<x>.owl` (no ontology prefix);
        // ordinary artefacts are `<id>-<x>.owl`.
        match art.strip_prefix("custom-") {
            Some(x) => candidates.push(format!("{x}.owl")),
            None if named => candidates.push(format!("{id}-{art}.owl")),
            None => {}
        }
    }
    if named {
        candidates.push(format!("{id}.owl"));
        for fmt in &repo.yaml.export_formats {
            let t = format!("{id}.{fmt}");
            if !candidates.contains(&t) {
                candidates.push(t);
            }
        }
    }
    // …and every release artefact in every export format. ODK releases each
    // product in each configured format — MONDO's `MAIN_FILES` is
    // `$(foreach n,$(MAIN_PRODUCTS), $(n).owl $(n).obo $(n).json)` — so
    // `mondo-base.obo`, `mondo-simple.json`, … are release artefacts too. Each one
    // has to be a candidate: a format left out falls through to Makefile replay,
    // which rebuilds the prerequisite `.owl` with the plain writer and clobbers the
    // one the plan had just written.
    // A candidate with no Makefile rule is dropped below, so this only ever adds
    // targets the repo really builds.
    for art in &repo.yaml.release_artefacts {
        let base = match art.strip_prefix("custom-") {
            Some(x) => x.to_string(),
            None if named => format!("{id}-{art}"),
            None => continue,
        };
        for fmt in &repo.yaml.export_formats {
            let t = format!("{base}.{fmt}");
            if !candidates.contains(&t) {
                candidates.push(t);
            }
        }
    }
    // …every entry of `$(MAIN_FILES)`, which is not always
    // `$(MAIN_PRODUCTS) × $(FORMATS)`: MONDO appends `$(ONT)_nodes.tsv
    // $(ONT)_edges.tsv` (its kgx graph export) by hand.
    for t in listed("MAIN_FILES") {
        if !candidates.contains(&t) {
            candidates.push(t);
        }
    }

    // …and the RELEASE REPORTS. `$(ASSETS)` / `$(RELEASE_ASSETS)` are the canonical
    // ODK "what gets released" lists, but they also carry `$(IMPORT_FILES)`, which
    // the planner handles through its own import machinery — so take the report
    // variable directly. It expands to nothing in a repo that does not define it.
    for t in listed("REPORT_FILES_RELEASE") {
        if !candidates.contains(&t) {
            candidates.push(t);
        }
    }

    // …and everything else the repo itself calls a release asset. `$(ASSETS)` is
    // the canonical ODK list, and repos put things there that no fixed variable
    // name would find: OBA releases `$(PATTERN_RELEASE_FILES)` (its DOSDP
    // `patterns/definitions.owl` and `patterns/pattern.owl`) and `$(REPORT_FILES)`
    // (`reports/oba.owl-obo-report.tsv`), neither of which is `MAIN_FILES`,
    // `SUBSET_FILES` or MONDO's `REPORT_FILES_RELEASE`. Reading `$(ASSETS)`
    // directly covers any repo's own list. `$(IMPORT_FILES)` is dropped — the
    // planner has its own import machinery for those.
    {
        let imports = listed("IMPORT_FILES");
        for t in listed("ASSETS") {
            if !imports.contains(&t) && !candidates.contains(&t) {
                candidates.push(t);
            }
        }
    }

    // …and the SUBSET products. `SUBSET_ROOTS`/`SUBSET_FILES` are ODK-standard
    // (`SUBSET_FILES = $(foreach n,$(SUBSET_ROOTS), $(foreach f,$(FORMATS_INCL_TSV),
    // $(n).$(f)))` in the ODK Makefile template, driven by `subset_group.products`),
    // and they are part of `$(ASSETS)` — i.e. release artefacts. MONDO declares them
    // by hand (`SUBSETS = mondo-rare mondo-clingen`) because it has no ODK yaml.
    //
    // They have to be PLANNED, not left to Makefile replay: replay rebuilds each
    // prerequisite through the generic path, which does not reproduce the release
    // plan's own output — asking for `subsets/mondo-clingen.owl` alone would rewrite
    // `filtered.owl`, `reasoned.owl` and `mondo-base.owl` at sizes the release plan
    // never produces, clobbering three artefacts the plan had already built.
    for t in listed("SUBSET_FILES") {
        if !candidates.contains(&t) {
            candidates.push(t);
        }
    }

    // Fallback for hand-written (non-ODK) Makefiles. The candidates above are
    // all top-level `<id>.*` / `<id>-<art>.*` names derived from `$(MAIN_PRODUCTS)`
    // (or the `[base, full]` default). A bespoke Makefile like EFO's defines no
    // such rules — it builds its release products under `$(BUILDDIR)` (e.g.
    // `build/efo.owl`, `build/efo-base.owl`) and names them only as the
    // prerequisites of its `release:` target. When *none* of the standard
    // candidates resolves to a rule, take the `release:` prerequisites that do
    // as the authoritative artefact set (the MakeModel keys rules by their
    // expanded path, so `build/efo.owl` resolves directly).
    if !candidates.iter().any(|t| make.rule_for(t).is_some()) {
        if let Some((rel, _)) = make.rule_for("release") {
            let prereqs: Vec<String> = rel
                .prereqs
                .iter()
                .filter(|p| make.rule_for(p).is_some())
                .cloned()
                .collect();
            if !prereqs.is_empty() {
                *candidates = prereqs;
            }
        }
    }
}

/// The pattern products owlmake builds natively, as this repository knows them:
/// enumerated from its pattern directory where a build configuration or the
/// standard build reaches one, and as its file states them.
fn native_patterns(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
) -> std::collections::HashSet<String> {
    let mut out = if repo.own_build() {
        std::collections::HashSet::new()
    } else {
        native_pattern_targets(make)
    };
    // One the file states is made by what it states: a term list of a table that a rule of the
    // repository's own reads, for one.
    out.retain(|target| !states(repo, target));
    out.extend(repo.spec.iter().flat_map(|s| s.native_targets.iter().cloned()));
    out
}

/// Drop every wait for plugins of the ontology command ([`MakeModel::is_left_out`]):
/// owlmake loads none, and a step that runs a command it does not have is refused by the
/// command's name. A plugin is no target of the build either. Those that provide plugins
/// are, and wait for one another as their rules say.
fn drop_inert_targets(plan: &mut Plan, make: &MakeModel) {
    let keep = |t: &String| !make.is_left_out(t);
    let is_a_target = |t: &String| !make.is_a_plugin(t);
    plan.prerequisites.retain(|a| is_a_target(&a.target));
    plan.artefacts.retain(|a| is_a_target(&a.target));
    plan.pattern_targets.retain(|a| is_a_target(&a.target));
    let is_kept = |way: &OneFile| way.names.iter().flatten().all(keep);
    let of_rules = |steps: &mut Vec<Step>| {
        for step in steps {
            if let Step::Rule { needs, order_only, input, if_one_file, .. } = step {
                needs.retain(keep);
                order_only.retain(keep);
                if_one_file.retain(is_kept);
                if input.as_ref().is_some_and(|i| !keep(i)) {
                    *input = needs.iter().find(|n| !order_only.contains(n)).cloned();
                }
            }
        }
    };
    let every = plan.prerequisites.iter_mut().chain(plan.artefacts.iter_mut()).chain(plan.pattern_targets.iter_mut());
    for a in every.filter(|a| !MakeModel::provides_plugins(&a.target)) {
        a.needs.retain(keep);
        a.order_only.retain(keep);
        a.if_one_file.retain(is_kept);
        of_rules(&mut a.steps);
        // The input is the first prerequisite; with that one gone, the next is.
        if a.input.as_ref().is_some_and(|i| !keep(i)) {
            a.input = a.needs.iter().find(|n| !a.order_only.contains(n)).cloned();
        }
        for b in &mut a.branches {
            b.needs.retain(keep);
            b.order_only.retain(keep);
            b.if_one_file.retain(is_kept);
            of_rules(&mut b.steps);
            if b.input.as_ref().is_some_and(|i| !keep(i)) {
                b.input = None;
            }
        }
    }
    plan.default_targets.retain(keep);
    plan.default_target_cases.iter_mut().for_each(|g| g.targets.retain(keep));
    plan.phony.retain(is_a_target);
    plan.transient_targets.retain(keep);
    plan.native_targets.retain(keep);
    for g in &mut plan.refresh_groups {
        g.targets.retain(keep);
    }
}

/// State the plan's own file where a rule needs a file of the build configuration
/// (`x.txt: Makefile`), so that a target made again when the build changes is made again
/// when the plan does. The plan is the configuration once it is written, and the files it
/// was written from may be gone. So it is for the file of another build that a recipe
/// starts (`x.txt: sub.mk`), which has a plan file of its own. What a step reads of such a
/// file is not touched, and a file the build makes is that target's.
fn wait_for_the_plan_file(plan: &mut Plan, make: &super::makefile::MakeModel, repo: &OdkRepo) {
    let place = |name: &str| crate::spec::normalize(&repo.dir.join(name));
    let made: std::collections::HashSet<&str> = plan.prerequisites.iter().map(|a| a.target.as_str()).collect();
    let plan_file = crate::spec::plan_file_of(&repo.root, &repo.build_files);
    let its_own = make
        .files_read()
        .iter()
        .filter(|name| !made.contains(name.as_str()))
        .map(|name| place(name))
        .chain(repo.config_file_name().map(|name| place(&name)));
    let of_another = repo.builds_started(plan).into_iter().flat_map(|build| build.files_from(&repo.dir));
    let of_another = of_another.filter(|(file, _)| !made.contains(file.as_str())).map(|(file, plan_file)| (place(&file), plan_file));
    let mut configuration: std::collections::HashMap<std::path::PathBuf, String> = of_another.collect();
    configuration.extend(its_own.map(|file| (file, plan_file.clone())));
    let restate = |name: &mut String| {
        if let Some(plan_file) = configuration.get(&place(name)) {
            name.clone_from(plan_file);
        }
    };
    let restate_all = |names: &mut Vec<String>| {
        names.iter_mut().for_each(restate);
        let mut seen = std::collections::HashSet::new();
        names.retain(|name| !configuration.values().any(|plan_file| plan_file == name) || seen.insert(name.clone()));
    };
    let restate_ways = |ways: &mut Vec<OneFile>| ways.iter_mut().flat_map(|way| way.names.iter_mut().flatten()).for_each(restate);
    for a in plan.prerequisites.iter_mut().chain(plan.artefacts.iter_mut()).chain(plan.pattern_targets.iter_mut()) {
        restate_all(&mut a.needs);
        restate_all(&mut a.order_only);
        restate_ways(&mut a.if_one_file);
        a.input.iter_mut().for_each(restate);
        for b in &mut a.branches {
            restate_all(&mut b.needs);
            restate_all(&mut b.order_only);
            restate_ways(&mut b.if_one_file);
            b.input.iter_mut().for_each(restate);
        }
    }
}

/// Read the catalog an ontology command names where it is the plan's own
/// (EFO's `merge --catalog catalog-v001.xml`): every ontology command of the
/// plan resolves its imports by that file, so naming it changes nothing a step
/// does, and the option is no longer one the step cannot carry out. Where the
/// target's input is what the command opens, the step that opens it is no longer
/// one either. A chain that opens on another catalog says which.
fn read_own_catalog(plan: &mut Plan) {
    let Some(own) = plan.catalog_file.clone() else { return };
    let path = |p: &str| p.trim().trim_start_matches("./").to_string();
    let own = path(&own);
    let names_own = |option: &str| {
        option
            .split_once(' ')
            .is_some_and(|(name, value)| name == "--catalog" && path(value) == own)
    };
    let is_own = |file: &str| path(file) == own;
    fn read(steps: &mut Vec<Step>, names_own: &dyn Fn(&str) -> bool, is_own: &dyn Fn(&str) -> bool) {
        // Whether the chain opened by the plan's own: what a `merge` or an `unmerge` states
        // is another catalog than its chain's.
        let mut chains_is_own = true;
        steps.retain_mut(|s| match s {
            Step::Boundary { catalog, .. } => {
                *catalog = catalog.take().filter(|file| !is_own(file));
                chains_is_own = catalog.is_none();
                true
            }
            Step::Op(Op::Merge { catalog, .. } | Op::Unmerge { catalog, .. }) => {
                *catalog = catalog.take().filter(|file| !(chains_is_own && is_own(file)));
                true
            }
            Step::UnsupportedOptions { options, .. } => {
                options.retain(|o| !names_own(o));
                !options.is_empty()
            }
            Step::OwlmakeCli { name, args, .. } if name != "make" => {
                if let Some(at) = args.windows(2).position(|w| w[0] == "--catalog" && is_own(&w[1])) {
                    args.drain(at..at + 2);
                }
                true
            }
            Step::Branch { then_steps, else_steps, .. } => {
                read(then_steps, names_own, is_own);
                read(else_steps, names_own, is_own);
                true
            }
            Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => {
                read(steps, names_own, is_own);
                true
            }
            _ => true,
        });
    }
    let targets = plan.prerequisites.iter_mut().chain(plan.artefacts.iter_mut()).chain(plan.pattern_targets.iter_mut());
    targets.for_each(|a| {
        a.change_recipes(&mut |steps, input| {
            let opened_by_own = matches!(steps.first(), Some(Step::Boundary { input: Some(i), catalog: Some(c) })
                if is_own(c) && Some(i) == input);
            if opened_by_own {
                steps.remove(0);
            }
            read(steps, &names_own, &is_own);
        })
    });
}

/// Drop the recorded `ROBOT` launcher when no step in the plan spells it.
///
/// The launcher travels with a plan so that a step which IS a command line can
/// have owlmake put in its place at the command position. A plan whose ontology
/// commands are all ops has no such step, and carrying the launcher there would
/// have the plan name a program the build never runs — and name a path the
/// repository need not contain.
///
/// Decided against the plan's own serialized form, so no step can be missed:
/// whatever container a step sits in, the launcher is kept if the plan says it
/// anywhere, and kept if the question cannot be answered at all.
fn drop_unspelled_robot_launcher(plan: &mut Plan) {
    let Some(launcher) = plan.variables.remove("ROBOT") else { return };
    let spelled = serde_yaml::to_string(&crate::spec::OwlmakeSpec::from_plan(plan))
        .map(|text| text.contains(&launcher))
        .unwrap_or(true);
    if spelled {
        plan.variables.insert("ROBOT".to_string(), launcher);
    }
}

/// Turn one Makefile rule into an [`ArtefactPlan`]: expand the automatic
/// variables (`$@`/`$<`/`$^`/`$*`) against the rule's own target and
/// stem-substituted prerequisites, then map each recipe line to steps. Returns
/// `None` when the target has no rule.
fn plan_rule(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    robot_prefix: &str,
    target: &str,
    on_release_path: bool,
) -> Option<ArtefactPlan> {
    plan_rule_by(repo, make, robot_prefix, target, on_release_path, None)
}

/// One target for each target of each pattern rule the configuration defines,
/// in the order it defines them: named with [`crate::plan::stems::MARK`] where
/// the rule's `%` stands, and planned as any other target is, with the mark as
/// its stem. Two rules for one pattern are two targets of one name, where the
/// files there are tell which makes a name; one that no files can make the rule
/// of any name is not planned ([`MakeModel::never_used`]).
///
/// The target a run makes for a name is this one with the name's text in
/// place of the mark, and what it computes from that text beside it
/// ([`crate::plan::stems::made_for`]). Where that would not be what the rule
/// builds for the name — it computes what no plan does, it makes a name
/// otherwise ([`otherwise_made`]), the rule is one no plan states — the target
/// refuses to run, and says why ([`Patterned::refused`]). A
/// run that names a target of its shape is refused by name, and the plan
/// stands.
fn pattern_targets_of(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    robot_prefix: &str,
) -> Vec<Patterned> {
    use crate::plan::stems::MARK;
    let mark = || Stem { folder: String::new(), text: MARK.to_string() };
    let mut out: Vec<Patterned> = Vec::new();
    for (nth, rule) in make.pattern_rules.iter().enumerate() {
        // A pattern rule with no recipe builds nothing, unless it is a pattern
        // target the repository's file states.
        if rule.recipe.is_empty() && repo.own_pattern_target(rule).is_none() {
            continue;
        }
        for pattern in rule.targets.iter().filter(|t| crate::plan::is_pattern(t)) {
            if make.never_used(nth, pattern) {
                continue;
            }
            let target = crate::plan::percent_replaced(pattern, MARK);
            // What planning it asks for that no plan states is this target's
            // to refuse, not the plan's.
            let refused_before = make.uncarried.borrow().clone();
            let unknown_before = make.unknown_functions.borrow().clone();
            let planned_so = || plan_rule_by(repo, make, robot_prefix, &target, false, Some((rule, Some(mark()))));
            // What the plan computes is all that reading the rule came to, whether a step
            // refers to it or not.
            let otherwise = |planned: &ArtefactPlan| {
                let of_the_stem = crate::plan::stem_values::of_the_stem(&target).len();
                let computes = make.stem_values.borrow().len() > of_the_stem || !planned.stem_values.is_empty();
                (computes && !rule.recipe.is_empty())
                    .then(|| otherwise_made(repo, make, robot_prefix, rule, pattern, planned))
                    .flatten()
            };
            make.stem_uses.borrow_mut().clear();
            let mut planned = planned_so();
            let mut wrong_for = planned.as_ref().and_then(otherwise);
            // Of the two ways a list can stand in a rule, the one that makes each name
            // as the rule does.
            if wrong_for.is_some() && make.stem_uses.borrow().is_empty() {
                make.lists_as_text.set(true);
                let as_text = planned_so();
                make.lists_as_text.set(false);
                if make.stem_uses.borrow().is_empty() && as_text.as_ref().and_then(otherwise).is_none() {
                    (planned, wrong_for) = (as_text, None);
                }
                make.stem_uses.borrow_mut().clear();
            }
            let mut why: Vec<String> =
                make.stem_uses.take().into_iter().map(|what| format!("the part of the name that `%` stands for {what}")).collect();
            why.extend(make.uncarried.borrow().difference(&refused_before).cloned());
            why.extend(
                make.unknown_functions
                    .borrow()
                    .difference(&unknown_before)
                    .map(|f| format!("it calls `{f}`, a function owlmake does not implement")),
            );
            let Some(mut planned) = planned else {
                *make.uncarried.borrow_mut() = refused_before;
                *make.unknown_functions.borrow_mut() = unknown_before;
                continue;
            };
            if why.is_empty() {
                why.extend(wrong_for);
            }
            *make.uncarried.borrow_mut() = refused_before;
            *make.unknown_functions.borrow_mut() = unknown_before;
            // Whether a target made from it is an intermediate is the run's to
            // say: a name the run asks for is a goal.
            planned.intermediate = false;
            let refused = !why.is_empty();
            if refused {
                // Said in the rule's own terms, which no name of its shape
                // changes: `%` in the pattern, and `$*` for the text it
                // stands for.
                use crate::plan::stem_values::{holds_value, spelled_values};
                let of_the_stem = crate::plan::stem_values::of_the_stem(&target).len();
                let why = spelled_values(&why.join("; ").replace(MARK, "$*"), &|n| match n <= of_the_stem {
                    true => "$*".to_string(),
                    false => "$(…)".to_string(),
                });
                let of_the_name = |names: Vec<String>| names.into_iter().filter(|name| !holds_value(name)).collect();
                planned = ArtefactPlan {
                    steps: vec![Step::Refused {
                        message: format!(
                            "the rule for `{pattern}` cannot be stated once for every name of its shape, so no \
                             name of that shape is built from it: {why}"
                        ),
                    }],
                    gaps: Vec::new(),
                    // What it needs says which names it is the rule of.
                    needs: of_the_name(planned.needs),
                    order_only: of_the_name(planned.order_only),
                    made_with: planned.made_with,
                    ..crate::spec::ArtefactSpec::named(&target).into_plan()
                };
            }
            let of_the_file = rule.stated.as_ref().map(|stated| stated.at);
            out.push(Patterned { target: planned, refused, guards: rule.guards.clone(), of_the_file, nth: Some(nth) });
        }
    }
    out
}

/// Whether pattern rules make `name`, and the target of one of them, or of one that makes
/// what `name` is made from, refuses to run ([`Patterned::refused`]). The rules in `using`
/// are on the way to `name`, and none is used again to make what it needs. A name in
/// `seen` has been looked at.
fn refused_by_a_pattern(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    patterned: &[Patterned],
    name: &str,
    using: &[&super::makefile::Rule],
    seen: &mut std::collections::HashSet<String>,
) -> bool {
    if !seen.insert(name.to_string()) || !made_by_a_pattern(make, name) {
        return false;
    }
    let refuses = |rule: &super::makefile::Rule| {
        let targets = rule.targets.iter().map(|t| crate::plan::percent_replaced(t, crate::plan::stems::MARK));
        targets.into_iter().any(|t| patterned.iter().any(|p| p.refused && p.target.target == t))
    };
    make.made_by_patterns_beneath(name, using).into_iter().any(|(pattern, rule, stem)| {
        let in_use: Vec<&super::makefile::Rule> = using.iter().copied().chain([pattern]).collect();
        refuses(pattern)
            || expanded_prereqs(repo, rule, Some(&stem), name)
                .iter()
                .any(|need| refused_by_a_pattern(repo, make, patterned, need, &in_use, seen))
    })
}

/// Which name the pattern rule `rule` makes otherwise than `planned`, the pattern target
/// stated for all the names of `pattern`, and in what run: a name the configuration
/// mentions, or one of the texts what it computes tells apart, in a run that gives the
/// variables it looks up for a name nothing or a value. `None` where it makes each as the
/// plan will.
fn otherwise_made(
    repo: &OdkRepo,
    make: &MakeModel,
    robot_prefix: &str,
    rule: &super::makefile::Rule,
    pattern: &str,
    planned: &ArtefactPlan,
) -> Option<String> {
    use crate::plan::stem_values::StemValue;
    let stated = match crate::plan::stems::spelled_target(planned) {
        Ok(stated) => stated,
        Err(e) => return Some(format!("{e:#}")),
    };
    let computed = make.stem_values.borrow().clone();
    let mut texts: Vec<String> = ["a", "a_b-c.d"].map(str::to_string).to_vec();
    texts.extend(computed.iter().flat_map(StemValue::telling_texts));
    let mut names: Vec<String> = texts.iter().map(|text| crate::plan::percent_replaced(pattern, text)).collect();
    if !pattern.contains('/') {
        names.push(format!("a/{}", crate::plan::percent_replaced(pattern, "b")));
    }
    let mentioned: std::collections::BTreeSet<&String> = make
        .rules
        .values()
        .flat_map(|named| named.prereqs.iter().chain(&named.order_only))
        .filter(|name| Stem::of(pattern, "%", name).is_some())
        .filter(|name| make.rule_for(name).is_some_and(|(by, _)| std::ptr::eq(by, rule)))
        .filter(|name| !crate::plan::listing::holds_stand_in(name))
        .collect();
    names.extend(mentioned.into_iter().cloned());
    names.retain(|name| !make.rules.contains_key(name));
    let looked_up: Vec<String> = computed
        .iter()
        .filter_map(|value| match value {
            StemValue::LookUp { variable, .. } => Some(variable.clone()),
            _ => None,
        })
        .collect();
    // What the variables a run may give are: nothing, a word, a path, and several files, one
    // of which the target needs besides.
    let needed = planned.needs.iter().find(|name| !crate::plan::stem_values::holds_mark(name));
    let several = format!("p/q.r s {} s", needed.map_or("t", String::as_str));
    let given: &[&str] = if looked_up.is_empty() { &[""] } else { &["", "w", "p/q.r", &several] };
    let said = |a: &ArtefactPlan| {
        let spec = crate::spec::ArtefactSpec::from_plan(a);
        let mut said = serde_json::json!([
            spec.input, spec.needs, spec.order_only, spec.steps, spec.side_effect_only, spec.stdout_file,
            spec.made_by, spec.always, spec.phony, spec.own_variables, spec.not_written_as, spec.recipe_variables
        ]);
        crate::plan::listing::canonical(&mut said);
        said
    };
    let made_otherwise = |name: &str, given: &str| {
        let Some(stem) = Stem::of(pattern, "%", name) else { return false };
        make.named_after_a_text.replace(Some((looked_up.clone(), given.to_string())));
        let by = Some((rule, Some(stem.clone())));
        let there = plan_rule_by(repo, make, robot_prefix, name, false, by);
        // A test of what the name holds is decided for each name, and here for this one.
        let stated = crate::plan::stems::given_for(&stated, &stem, given);
        let made = crate::plan::stems::made_for(&stated, &stem).ok().map(|made| ArtefactPlan {
            steps: fold_static_branches(made.steps.clone()),
            ..made
        });
        !there.zip(made).is_some_and(|(there, made)| said(&there) == said(&made))
    };
    let of = super::makefile::HeldTarget { rule: rule.clone(), names: names.clone(), target: said(planned), computes: computed };
    make.held_once(of, || {
        let found = make.leaving_no_trace(|| {
            let mut runs = given.iter().flat_map(|given| names.iter().map(move |name| (name, *given)));
            runs.find(|(name, given)| made_otherwise(name, given))
        });
        make.named_after_a_text.take();
        found.map(|(name, given)| match given {
            "" => format!("`{name}` is made otherwise than by what the plan would compute from its name"),
            _ => format!(
                "`{name}` is made otherwise than by what the plan would compute from its name in a run that gives the \
                 variable named after it a value (`{given}`)"
            ),
        })
    })
}

/// A pattern target of the plan ([`pattern_targets_of`]).
#[derive(Clone)]
struct Patterned {
    target: ArtefactPlan,
    /// It cannot be stated once for every name of its shape, and says why.
    refused: bool,
    /// The switches its rule stands under.
    guards: Vec<String>,
    /// Its place among the targets the repository's file states, where it is one of them.
    of_the_file: Option<usize>,
    /// The place of its rule among the pattern rules of the configuration it was read from.
    nth: Option<usize>,
}

/// What the rule the configuration has for `target` itself gives it to need.
fn own_rule_of(repo: &OdkRepo, make: &super::makefile::MakeModel, target: &str) -> crate::plan::OwnRule {
    let Some(rule) = make.rules.get(target) else { return crate::plan::OwnRule::default() };
    let normal = expanded_prereqs_opt(repo, rule, None, target, false);
    let needs = expanded_prereqs(repo, rule, None, target);
    let order_only = order_only_of(&needs, &normal);
    crate::plan::OwnRule { needs, order_only }
}

/// What the plan says of the rule of its own a target has beside the pattern
/// target that makes it ([`ArtefactPlan::own_rule`]). `None` for a target no
/// pattern rule makes, that has no rule of its own, or that is refused.
///
/// Of a target with several rules, a pattern target makes it by one of them ([`Step::Rule`]).
fn own_rule_beside(repo: &OdkRepo, make: &MakeModel, target: &ArtefactPlan) -> Option<crate::plan::OwnRule> {
    if make.joined_rules(&target.target).is_empty() {
        return target.own_rule.clone();
    }
    // Nothing is made on the way to one that no plan can state.
    let own = own_rule_of(repo, make, &target.target);
    (!crate::plan::stems::is_refused(target) || !target.needs.is_empty()).then_some(own)
}

/// Whether the repository's file states `target` whole, and so says itself what each
/// value of a switch makes it.
fn states(repo: &OdkRepo, target: &str) -> bool {
    repo.own_targets().iter().any(|t| t.target == target && !t.extends)
}

/// Whether a pattern rule of `make` is what makes `target`, alone or beside a rule
/// of the target's own that has no recipe.
fn made_by_a_pattern(make: &MakeModel, target: &str) -> bool {
    make.rule_for(target).is_some_and(|(_, stem)| stem.is_some())
}

/// Say of each of `targets`, and of each branch of one, whether a pattern target of
/// `patterns` makes it, where the steps would tell it wrong
/// ([`ArtefactPlan::by_pattern`]): as the plan is written, or in a run that gives a
/// switch its other value, which may have other pattern targets. Of one with no
/// steps there is nothing to say: no pattern target makes a name by none. Nor is there
/// of one with a rule of its own beside the pattern target's, which says so itself.
fn say_what_steps_do_not<'a>(
    make: &MakeModel,
    targets: impl Iterator<Item = &'a mut ArtefactPlan>,
    patterns: &[ArtefactPlan],
) -> Result<()> {
    use crate::plan::{stems::made_as_stated, BranchOf};
    // The branch a run of the values `of` takes: a switch it does not name is as the
    // plan is written.
    let taken_under = |branches: &[crate::plan::Branch], of: &BranchOf| -> Option<crate::plan::Branch> {
        let on = |flag: &str| {
            let given = of.switches().and_then(|values| values.get(flag));
            given.map_or_else(|| make.has_on(flag), |value| make.turned_on(flag, value))
        };
        crate::plan::chosen_by_switches(branches, |branch| &branch.of, &on).cloned()
    };
    let mut values: Vec<&BranchOf> = Vec::new();
    for of in patterns.iter().flat_map(|p| &p.branches).map(|b| &b.of).filter(|of| of.switches().is_some()) {
        if !values.contains(&of) {
            values.push(of);
        }
    }
    let under = |of: &BranchOf| -> Vec<ArtefactPlan> {
        let taken = |p: &ArtefactPlan| {
            let mut there = p.clone();
            if let Some(branch) = taken_under(&p.branches, of) {
                there.take(branch);
            }
            there
        };
        patterns.iter().map(taken).collect()
    };
    let there: Vec<(&BranchOf, Vec<ArtefactPlan>)> = values.into_iter().map(|of| (of, under(of))).collect();
    for a in targets {
        // What the repository's file states of a target it says itself.
        if make.stated.contains(&a.target) {
            continue;
        }
        if a.own_rule.is_none() && !a.missing_rule {
            let by_a_pattern = made_by_a_pattern(make, &a.target);
            let mut wrong = by_a_pattern != made_as_stated(patterns, a)?.is_some();
            for (_, patterns) in there.iter().filter(|(of, _)| taken_under(&a.branches, of).is_none()) {
                wrong |= by_a_pattern != made_as_stated(patterns, a)?.is_some();
            }
            a.by_pattern = (wrong && !a.steps.is_empty()).then_some(by_a_pattern);
        }
        for i in 0..a.branches.len() {
            let branch = a.branches[i].clone();
            let Some(by_a_pattern) = branch.by_pattern else { continue };
            let of_several = || under(&branch.of);
            let found = there.iter().find(|(of, _)| **of == branch.of).map(|(_, patterns)| patterns.clone());
            let patterns = &found.unwrap_or_else(of_several);
            let mut as_built = a.clone();
            as_built.take(branch);
            let said = as_built.steps.is_empty() || as_built.own_rule.is_some();
            if said || by_a_pattern == made_as_stated(patterns, &as_built)?.is_some() {
                a.branches[i].by_pattern = None;
            }
        }
    }
    Ok(())
}

/// [`plan_rule`], by `by` — a rule and the stem it matches `target` with —
/// where it is given, and otherwise by the rule the configuration has for
/// `target`.
fn plan_rule_by(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    robot_prefix: &str,
    target: &str,
    _on_release_path: bool,
    by: Option<(&super::makefile::Rule, Option<Stem>)>,
) -> Option<ArtefactPlan> {
    let stated_once = target.contains(crate::plan::stems::MARK);
    if stated_once {
        make.stem_values.replace(crate::plan::stem_values::of_the_stem(target));
    }
    let (planned, met) = make.met_by(|| plan_rule_read(repo, make, robot_prefix, target, by));
    let mut planned = planned?;
    let mut why = met.unstated;
    why.extend(not_stated(repo, make, robot_prefix, &planned));
    // A recipe that stops the build is come to where the target is out of date, once
    // what it needs is made, and none of its lines runs.
    if let Some(message) = met.stops_with {
        planned.steps = vec![Step::Refused { message }];
        planned.gaps = Vec::new();
    }
    if stated_once && planned.stem_values.is_empty() {
        planned = crate::plan::stems::with_the_values_it_has(planned, make.stem_values.borrow().clone())
            .expect("a target the planner made reads back");
    }
    // An input of every run that has the run's value here too is that input.
    planned.own_variables.retain(|name, _| !MakeModel::is_run_input(name));
    if why.is_empty() {
        return Some(planned);
    }
    // A pattern target says itself, for every name of its shape, why it is none.
    if target.contains(crate::plan::stems::MARK) {
        make.uncarried.borrow_mut().extend(why);
        return Some(planned);
    }
    // Nothing is made on the way to a target that is refused, and it is refused
    // each time it is asked for, whatever file has its name.
    Some(ArtefactPlan {
        steps: vec![Step::Refused { message: format!("no plan can state how `{target}` is made: {}", why.join("; ")) }],
        always: true,
        ..crate::spec::ArtefactSpec::named(target).into_plan()
    })
}

/// Refuse the plan where a variable passes between two recipes
/// ([`MakeModel::handed_over`]) and one of them is of something the build makes with an
/// engine of its own: that recipe is not run as a target's is, so it leaves the
/// variable no value and is given none. `planned` are the targets that are.
fn refuse_what_an_engine_hands_over(make: &MakeModel, planned: &std::collections::HashSet<&str>) {
    for (name, passing) in &make.handed {
        let an_engines = |of: &std::collections::BTreeSet<String>| of.iter().find(|t| !planned.contains(t.as_str())).cloned();
        let reading = passing.to.iter().filter(|t| planned.contains(t.as_str()) || make.an_engines_recipe_reads(t, name));
        let (by, to) = (an_engines(&passing.by), an_engines(&reading.cloned().collect()));
        if by.is_none() && to.is_none() {
            continue;
        }
        let one = |engines: Option<String>, of: &std::collections::BTreeSet<String>| {
            crate::plan::stems::spelled(&engines.or(of.first().cloned()).unwrap_or_default())
        };
        make.refuse(format!(
            "the recipe of `{}` reads `$({name})`, which the recipe of `{}` assigns (`$(eval {name} …)`): what it holds \
             depends on whether that recipe has run before, and owlmake makes one of the two with an engine of its own",
            one(to, &passing.to),
            one(by, &passing.by)
        ));
    }
}

/// [`plan_rule_by`], as the rule is read: each variable a line gives the target as
/// that value, and which others are read kept ([`MakeModel::read_for`]).
///
/// A target that one run of a recipe makes with others (`a b &: c`) needs what each of them
/// does: its own first, and then that of the others, the last the rule lists first. It is
/// dated by all of that. What its recipe reads as `$^` is its own.
fn plan_rule_read(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    robot_prefix: &str,
    target: &str,
    by: Option<(&super::makefile::Rule, Option<Stem>)>,
) -> Option<ArtefactPlan> {
    use crate::plan::listing::same_prerequisite;
    let by_its_own_rule = by.is_none();
    let mut planned = plan_rule_alone(repo, make, robot_prefix, target, by.clone())?;
    state_one_file(repo, make, robot_prefix, by, &mut planned);
    if !by_its_own_rule || make.stated.contains(target) {
        return Some(planned);
    }
    for other in make.grouped_with(target).into_iter().rev().filter(|other| *other != target) {
        let Some((rule, stem)) = make.rule_for(other) else { continue };
        let dating = expanded_prereqs_opt(repo, rule, stem.as_ref(), other, false);
        for need in expanded_prereqs(repo, rule, stem.as_ref(), other) {
            let is_it = |name: &String| same_prerequisite(name, &need);
            let dates = dating.iter().any(is_it);
            match planned.needs.iter().any(is_it) {
                true if dates => planned.order_only.retain(|name| !is_it(name)),
                true => {}
                false => {
                    planned.order_only.extend((!dates).then(|| need.clone()));
                    planned.needs.push(need);
                }
            }
        }
    }
    Some(planned)
}

/// Have `planned`, a target as the rule `by` makes it, say how it is made in a run in which
/// names it needs are one file ([`one_file`]), where its recipe does anything else then.
///
/// The rule is read again for each way, as one that names the file once. What a plan cannot
/// state of one fails the target in a run of that way alone.
fn state_one_file(
    repo: &OdkRepo,
    make: &MakeModel,
    robot_prefix: &str,
    by: Option<(&super::makefile::Rule, Option<Stem>)>,
    planned: &mut ArtefactPlan,
) {
    if planned.steps.is_empty() || planned.rules().is_some() || !make.of_one_file.borrow().is_empty() {
        return;
    }
    let ways = one_file::ways(&planned.needs.iter().filter(|name| make.is_one_name(name)).cloned().collect::<Vec<_>>());
    if ways.is_empty() {
        return;
    }
    let steps = |a: &ArtefactPlan| {
        let mut steps = serde_json::json!(crate::spec::ArtefactSpec::from_plan(a).steps);
        crate::plan::listing::canonical(&mut steps);
        steps
    };
    // What a target says of its variables is asked before its steps are chosen, so what is said
    // of one way is said of them all.
    let is_said = |there: &ArtefactPlan| {
        let own = there.own_variables.iter().all(|(name, value)| planned.own_variables.get(name) == Some(value));
        let not_written_as = there.not_written_as.iter().all(|(name, ways)| planned.not_written_as.get(name) == Some(ways));
        let writes = |a: &ArtefactPlan| (a.side_effect_only, a.stdout_file.clone());
        own && not_written_as && writes(there) == writes(planned) && there.recipe_variables == planned.recipe_variables
    };
    let mut differs = false;
    let computed = make.stem_values.borrow().len();
    let ways: Vec<OneFile> = ways
        .into_iter()
        .map(|names| {
            let unstated = |why: String| {
                vec![Step::Refused {
                    message: format!(
                        "no plan can state how `{}` is made where {} are one file: {why}",
                        crate::plan::stems::spelled(&planned.target),
                        names.iter().flatten().map(|name| format!("`{}`", crate::plan::stems::spelled(name))).collect::<Vec<_>>().join(" and ")
                    ),
                }]
            };
            make.of_one_file.replace(names.clone());
            let (there, unstated_there) = make.leaving_no_trace(|| {
                let (refused, held) = (make.uncarried.borrow().clone(), make.held_to_their_defaults());
                let (there, met) = make.met_by(|| plan_rule_alone(repo, make, robot_prefix, &planned.target, by.clone()));
                let mut why = met.unstated;
                why.extend(met.stops_with);
                why.extend(make.uncarried.borrow().difference(&refused).cloned());
                let held = make.held_to_their_defaults().into_iter().filter(|name| !held.contains(name));
                why.extend(held.map(|name| format!("it depends on what `{name}` is")));
                (there, why)
            });
            make.of_one_file.take();
            let (input, steps_there) = match there {
                None => (None, unstated("it has no rule then".into())),
                Some(_) if !unstated_there.is_empty() => (None, unstated(unstated_there.join("; "))),
                Some(there) if !is_said(&there) => (None, unstated("its recipe does other than make it".into())),
                Some(there) => {
                    differs |= there.input != planned.input || steps(&there) != steps(planned);
                    (there.input.filter(|input| planned.input.as_ref() != Some(input)), there.steps)
                }
            };
            differs |= matches!(steps_there[..], [Step::Refused { .. }]);
            OneFile { names, input, steps: steps_there }
        })
        .collect();
    match differs {
        true => planned.if_one_file = ways,
        false => make.stem_values.borrow_mut().truncate(computed),
    }
}

/// [`plan_rule_read`], with what the rule itself gives the target.
fn plan_rule_alone(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    robot_prefix: &str,
    target: &str,
    by: Option<(&super::makefile::Rule, Option<Stem>)>,
) -> Option<ArtefactPlan> {
    // A target the repository records as resolved is taken as written: its steps
    // are already what a recipe would have been planned into. One that only
    // extends the standard target is planned from the standard rule, which its
    // prerequisites have joined.
    if let Some(own) = repo.own_targets().iter().find(|t| t.target == target && !t.extends) {
        return Some(own.clone().into_plan());
    }
    let (rule, stem) = match by {
        Some((rule, stem)) => (rule, stem),
        None => make.rule_for(target)?,
    };
    // A name of the shape of a pattern target the repository records is that
    // target made for the name's text.
    if let Some(stem) = stem.as_ref() {
        let joined = make.joined_rules(target).iter().find(|way| std::ptr::eq(&way.rule, rule));
        if let Some(own) = repo.own_pattern_target(joined.map_or(rule, |way| &make.pattern_rules[way.by])) {
            // One with no rule but under another value of a switch makes none.
            if own.missing_rule && stem.text != crate::plan::stems::MARK {
                return None;
            }
            let made = crate::plan::stems::made_for(&own.clone().into_plan(), stem).ok()?;
            return Some(match joined {
                Some(_) => made.joined_to(&own_rule_of(repo, make, target)),
                None => made,
            });
        }
    }
    // The recipe of a grouped rule is planned once, under the first target it makes, whose
    // steps the others name as theirs. Where it is another for each, each is planned with the
    // recipe as it is for that one.
    let together = if stem.is_none() { make.made_together(target) } else { Vec::new() };
    if let Some(lead) = make.made_by.get(target).filter(|_| stem.is_none() && together.is_empty()) {
        return Some(ArtefactPlan {
            target: target.to_string(),
            input: None,
            needs: expanded_prereqs(repo, rule, None, target),
            order_only: order_only_of(
                &expanded_prereqs(repo, rule, None, target),
                &expanded_prereqs_opt(repo, rule, None, target, false),
            ),
            steps: Vec::new(),
            gaps: Vec::new(),
            absent: Vec::new(),
            missing_rule: false,
            side_effect_only: false,
            stdout_file: None,
            made_by: Some(lead.clone()),
            own_rule: None,
            by_pattern: None,
            always: false,
            phony: false,
            terminal: false,
            not_for: Vec::new(),
            made_with: Vec::new(),
            only_for: None,
            own_variables: Default::default(),
            not_written_as: Default::default(),
            stem_values: Vec::new(),
            if_one_file: Vec::new(),
            recipe_variables: Default::default(),
            branches: Vec::new(),
            intermediate: false,
        });
    }
    if !rule.several.is_empty() && (!rule.recipe.is_empty() || make.a_pattern_gives_a_recipe(target)) {
        return plan_several(repo, make, robot_prefix, target, rule);
    }
    let _own = make.reading_for(target);
    // For a pattern rule, make substitutes the stem for `%` in the prerequisites
    // before they reach `$<`/`$^` — AND, under `.SECONDEXPANSION`, expands what
    // the stem substitution exposes. `expanded_prereqs` is the one place that
    // does both, and it is already what the plan's `needs` is built from; doing
    // the `%` replacement by hand here bound `$^` to a DIFFERENT, unexpanded
    // list. UBERON's `$(TMPDIR)/collected-%.owl` lists `$$(COLLECTED_$$*_SOURCES)`
    // and its recipe is `merge $(foreach src,$^,-i $(src))`, so the literal
    // `$(COLLECTED_$*_SOURCES)` was recorded as a merge INPUT and the build died
    // with "merge input `$(COLLECTED_$*_SOURCES)` does not exist" — while `needs`
    // beside it named all fifteen real files.
    //
    // The automatic variables read the NORMAL prerequisites only — an order-only
    // one is a build-order edge, not an input. uPheno's
    // `$(IMPORTSEED): $(PRESEED) $(TMPDIR)/all_pattern_terms.txt | $(TMPDIR)` runs
    // `cat $^ | sort | uniq > $@`, where the directory in `$^` makes it
    // `cat: tmp: Is a directory` and the import seed loses the pattern terms.
    // `needs` below takes the full set, order-only included, because the graph
    // wants those edges.
    //
    // A variable that passes between recipes is read as what the run has: what this one
    // gives and takes of them is known when its last line is read. What the target needs
    // is part of the plan, so one read there is held.
    let reading = make.read_a_recipe(target);
    let prereqs: Vec<String> = expanded_prereqs_opt(repo, rule, stem.as_ref(), target, false);
    let listed = listed_prereqs(repo, rule, stem.as_ref(), target);
    // The order-only half of the same expansion. It is recorded separately because
    // the two answer different questions: everything here is a dependency the
    // graph must satisfy, and none of it decides whether this target is stale.
    let order_only = order_only_of(&expanded_prereqs(repo, rule, stem.as_ref(), target), &prereqs);
    // A target that needs itself is made without: the dependency is dropped when the
    // rule is used, so none of its lines reads the name as something it is made
    // from. It stays among `needs`, where it says which names a pattern rule is for:
    // `%.y: a.y` makes `a.y` only where `a.y` is there or named.
    let prereq_input =
        prereqs.first().filter(|first| *first != target).and_then(|_| make.first_needed(&prereqs, target));
    let without_itself = |names: Vec<String>| -> Vec<String> { names.into_iter().filter(|n| n != target).collect() };
    let order_only = one_file::told_apart(&without_itself(order_only), &listed.once, &make.of_one_file.borrow());
    let mut autos = Autos::of_rule(target, &listed, &order_only, stem.as_ref().or(rule.stem.as_ref()));
    if let Some(first) = prereq_input.as_ref().filter(|first| crate::plan::stem_values::holds_value(first)) {
        autos.set("<", first);
    }
    // A recorded recipe says HOW to build this target; WHETHER to build it is the
    // executor's decision, taken from the run's modes. So a switch a conditional
    // tests is on here by construction: if the switch that gates this target were
    // off, owlmake would not be building it. One no conditional tests is a
    // variable of the recipe, which the step refers to and the run gives its
    // value: MONDO's recipes hold `[ {param:IMP} = true ]`.
    // What the recipe's FIRST invocation opens its pipeline with, which is what
    // the pipeline actually reads. A rule's first prerequisite is a dependency
    // edge; only a recipe that spells `$<` also makes it the input.
    //
    // uPheno's mappings component is `components/upheno-mappings.owl: $(SRC)
    // …sssom.owl` with a recipe of `merge -i …sssom.owl -i …sssom.owl`. Opening
    // from `$(SRC)` there merged the edit ontology's whole import closure —
    // including the component's own previous build — into its replacement: 57 MB
    // of mapping sets became 195 MB, and every artefact above it grew with them.
    //
    // The mirror rules are the other side of it: `mirror-<id>: | $(TMPDIR)` has
    // no normal prerequisite at all, and its recipe curls the ontology and then
    // names the download explicitly. With no input the executor would thread an
    // EMPTY model through `remove`, leaving every `tmp/mirror-*.owl` a stub.
    let mut recipe_input: Option<String> = None;
    let mut saw_robot_line = false;
    let mut steps = Vec::new();
    // Where the recipe redirects its console output, when the redirect is the
    // only thing that names the target.
    let mut stdout_file: Option<String> = None;
    // Each command line is its own invocation. The first opens the pipeline from
    // the rule's input; every later one opens a new pipeline over its own
    // `--input`, so a `merge` that leads such a line REPLACES the model rather
    // than adding to it.
    let mut command_lines = 0usize;
    // Whether something since the end of a line was last stated can fail.
    let mut can_fail = false;
    // The commands whose output the steps take, run before the first of them.
    let mut captures = super::makefile::Captures::default();
    // Whether any recipe line names the target: `$@` before expansion, or the
    // target itself as a whole token after it.
    let mut names_target = false;
    let as_lines = runs_as_lines(make, &rule.recipe, &autos, target, robot_prefix);
    let stops = make.recipe_shell().stops_at_a_failure();
    for line in &rule.recipe {
        // The line as its commands are read: each command it holds for the
        // build to run stands as one word, and is written into the steps as
        // what the plan says of it once the line is read.
        let (mut parked, read) = make.recipe_line(
            line,
            &autos,
            target,
            &|line| {
                let mut steps = steps_of_line(line, robot_prefix, as_lines, stops);
                open_the_first_listed(&mut steps, target);
                steps
            },
            &|line| is_robot_line(line, robot_prefix),
        );
        // A line that assigns a variable and does no more (`$(eval VAR := VALUE)`)
        // runs no command. The value is in the lines after it, so the recorded step
        // carries the real command line and execution needs no make — UBERON's
        // `$(SUBSETCMD)` targets set `TERM_ID` this way before each invocation.
        if parked.is_blank() {
            continue;
        }
        make.name_the_files_read(&mut parked, &read, &steps, false);
        let expanded = parked.line.clone();
        let shell_line = is_its_shells(&parked, &read, robot_prefix);
        if !names_target {
            // `$@` may reach the expanded text through a variable's value, so
            // the expanded line is checked for both spellings of the target. A
            // token ends at shell punctuation as well as at whitespace: UBERON's
            // `if [ … ]; then … -o $@; fi` leaves the target as `…owl;`.
            names_target = line.contains("$@")
                || expanded
                    .split(|c: char| {
                        c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '<' | '>' | '\'' | '"' | '`')
                    })
                    .any(|t| t == target || t == "$@");
        }
        // The pipeline opens with the first ROBOT invocation's own input. A line
        // that runs something else — `$(MAKE) …`, `sssom convert …` — threads no
        // model, so the scan continues past it; the first robot line that names
        // no input is where the rule's own `$<` comes in, and the scan stops
        // there rather than reaching a later line's `--input`.
        //
        // A command in an `if` opens its own input ([`robot::parse_command`]):
        // the first file such a command opens is the recipe's input, and is read
        // where the command stands.
        //
        // A command its shell runs opens what the shell makes of its words, so a
        // word the shell expands (a command substitution, a variable, a file name
        // pattern) is no file the plan can state.
        let owlmakes_own = read.iter().any(works_on_an_ontology);
        let in_an_if = robot::opens_with_an_if(&expanded);
        if !shell_line && !saw_robot_line {
            let first = read.iter().find(|s| works_on_an_ontology(s));
            if let Some(branch @ Step::Branch { .. }) = first {
                saw_robot_line = true;
                recipe_input = first_opened(branch).filter(|file| opens_as_the_input(file, target)).map(str::to_string);
            } else if in_an_if && first.is_some() {
                saw_robot_line = true;
            } else if is_robot_line(&expanded, robot_prefix) {
                saw_robot_line = true;
                recipe_input = first_robot_input(&expanded, robot_prefix)
                    .filter(|file| owlmakes_own || !crate::build::recipe::has_shell_expansion(file))
                    .map(|file| make.input_stated(&parked, first_prerequisite(&file, target)));
            }
        }
        if stdout_file.is_none() && !as_lines {
            stdout_file = robot::chain_stdout_file(&expanded, robot_prefix);
        }
        let mut line_steps = if shell_line { vec![super::makefile::whole_line(line, &expanded)] } else { read };
        // A later line that is ITSELF a robot invocation naming its OWN input opens
        // a new pipeline over that input: a separate process shares nothing with
        // the last but files. Recording the boundary only for a line that happens
        // to open with `merge --input` left every other opening op reading
        // whatever the previous line had in memory — a CONSTRUCT's whole source
        // ontology in place of the construct, or a query run against the wrong
        // file entirely.
        //
        // Both conditions are load-bearing, and each was learnt from a build that
        // came out wrong without it:
        //
        //  * a NON-robot line is a separate process too, but it neither takes nor
        //    leaves an in-memory ontology, so the model in hand must SURVIVE it.
        //    MONDO's `filtered.obo` is two `perl -ne …` filters and then a robot
        //    invocation; resetting at the perl lines discarded the model the rest
        //    of the recipe works on, growing four release artefacts by ~17 MB and
        //    failing two outright. A shell line that rewrites the target on disk is
        //    already handled downstream, by re-reading what it staged.
        //  * a robot line naming NO input of its own continues from what it was
        //    given, so it is not a boundary either. Every case that motivated this
        //    — uPheno's bridge, OBA's PATO construct, EFO's legal_diseases — names
        //    its input explicitly.
        //
        // A recipe whose commands run as the lines they are opens none, and neither
        // does a line its shell runs: the command it starts reads its input itself.
        // A robot invocation that follows another command of its line has its
        // boundary where it stands, after what that command wrote.
        //
        // A line that opens over a REMOTE ontology is a boundary on ANY line,
        // including the first: an IRI cannot become the rule's `$<`, which is
        // resolved to a path, so the boundary is how the plan names it. Only
        // the input the line opens WITH counts: `merge -I <b> -i a.owl` opens
        // over `a.owl`, and `<b>` is one more input merged into it.
        //
        // So is a first line that opens over the target itself (`robot annotate
        // -i $@ … -o $@`), which edits the file an earlier build or the
        // repository left there: a target is no input of its own rule, and the
        // boundary reads it as it stands when the line runs.
        if !shell_line
            && !as_lines
            && owlmakes_own
            && is_robot_line(&expanded, robot_prefix)
            && opens_its_input(&line_steps) != Some(true)
        {
            let opens_with = first_robot_iri_input(&expanded, robot_prefix).or_else(|| {
                first_robot_input(&expanded, robot_prefix)
                    .map(|file| first_prerequisite(&file, target))
                    .filter(|file| command_lines > 0 || file == target)
            });
            if let Some(input) = opens_with {
                first_command(&mut line_steps).insert(0, Step::Boundary { input: Some(input), catalog: None });
            }
        }
        // Each command the line holds for the build to run, and each parameter
        // it leaves to the run, is written as what the plan says of it — in the
        // input a boundary opens over as in the steps read from the line.
        line_steps = match make.carry(target, &line_steps, &parked, &mut captures) {
            Ok(steps) => steps,
            Err(e) => {
                make.uncarried.borrow_mut().insert(format!("{e:#}"));
                Vec::new()
            }
        };
        line_steps.iter_mut().for_each(robot::require_backtick_tools);
        // A `mint` line that states no range and no `--id-range-file` draws from the single
        // `*-idranges.owl` beside the edit file, and the plan states that
        // pattern: which file it names is read when the plan is resolved, from
        // the ontology directory whatever directory `om` is run from.
        for step in &mut line_steps {
            if let Step::Op(Op::Mint { minted_id_prefix: None, id_ranges, .. }) = step {
                if id_ranges.is_empty() {
                    id_ranges.push(crate::plan::Each::of(ID_RANGES, &[]).stand_in(make.next_reading()));
                }
            }
        }
        // An `if` decided as its line was read leaves the commands of its body as
        // the recipe's own, and the first of them opens the recipe's input.
        if in_an_if && steps.is_empty() {
            if let Some(Step::Boundary { input: Some(file), catalog: None }) = line_steps.first() {
                if opens_as_the_input(file, target) {
                    recipe_input = Some(file.clone());
                    line_steps.remove(0);
                }
            }
        }
        if !line_steps.is_empty() {
            command_lines += 1;
        }
        if can_fail && !line_steps.is_empty() {
            steps.push(Step::NextLine);
            can_fail = false;
        }
        can_fail |= !line_steps.iter().all(crate::plan::lines::cannot_fail);
        steps.extend(line_steps);
    }
    if make.has_named_its_files() {
        match make.with_plain_names(&steps) {
            Ok(plain) => steps = plain,
            Err(e) => make.refuse(format!("{e:#}")),
        }
    }
    let (named, process) = (names_read_in_the_shell(&steps), steps.iter().any(has_an_environment));
    let environment = make.environment_recipes_assign(target, named, process, &autos, &mut captures);
    let of_the_recipe = reading.done(&autos, &mut captures);
    let recipe_variables = of_the_recipe.variables;
    let mut input = recipe_input.or(prereq_input);
    // A recipe whose ontology input is the target itself writes that file in an
    // earlier step of the same recipe — `git show master:… > $@` ahead of
    // `merge -i $@ reason -o $@.owl`. The rule PRODUCES its input, so recording it
    // as one asks execution to build the target in order to build the target.
    if input.as_deref() == Some(target) {
        input = None;
    }
    if !input.as_deref().is_some_and(|i| crate::io::Format::from_path(Path::new(i)).is_ok()) {
        drop_opening_on_nothing(&mut steps);
    }
    let is_target = is_target_of(repo, target);
    // Whether the closing write stands for one the recipe states. The steps left do not
    // say.
    let dropped = drop_target_write(&mut steps, &is_target);
    let folded = fold_output_bookkeeping(&mut steps, target, &is_target);
    let closes = dropped || folded || crate::plan::made::states_its_closing_write(&steps, &is_target);
    resolve_build_config_branches(&mut steps, repo);
    crate::plan::lines::tidy(&mut steps);
    if !steps.is_empty() {
        let mut exported = make.own_exports(target, &autos);
        exported.extend(environment);
        if !exported.is_empty() {
            steps.insert(0, Step::Export { exported });
        }
    }
    captures.commands.iter().for_each(|capture| make.note_an_opened_build_file(&capture.command));
    if !(steps.is_empty() && recipe_variables.gives.is_empty()) && !captures.commands.is_empty() {
        steps.insert(0, Step::Capture { commands: captures.commands });
    }
    // Step-level gaps only. Term-file gaps need the full set of planned targets,
    // which does not exist yet, so they are added once at the end of `build` —
    // by `crate::plan::gaps::absent_term_files`, the same function the loader calls,
    // so a plan cannot report different gaps depending on how it was obtained.
    let gaps: Vec<String> = steps.iter().flat_map(|s| s.gaps()).collect();
    // Only a recipe that THREADS A MODEL can be side-effect only in the sense
    // the executor asks about: whether the ontology the steps have in hand may be
    // written at the target path, at their end or for a step that works on the
    // file. It may where the closing write stands for one of the recipe. A rule of
    // shell commands alone owns its own outputs however it names them (a script may
    // write the target under a name the recipe never spells), and a grouping rule with
    // no recipe has no sides at all. A sub-make that names the target makes it.
    let threads_a_model = steps.iter().any(|s| match s {
        Step::OwlmakeCli { name, .. } if name == "make" => !names_target,
        s => works_on_an_ontology(s),
    });
    let side_effect_only =
        !closes && threads_a_model && crate::plan::made::may_be_written(&steps, &is_target);
    Some(ArtefactPlan {
        target: target.to_string(),
        input,
        needs: expanded_prereqs(repo, rule, stem.as_ref(), target),
        order_only,
        steps,
        gaps,
        absent: Vec::new(),
        missing_rule: false,
        side_effect_only,
        stdout_file,
        made_by: None,
        own_rule: None,
        by_pattern: None,
        // Filled in once every target is known, by `attach_branches`.
        branches: Vec::new(),
        intermediate: is_intermediate(make, target, stem.is_some()),
        always: rule.runs_always(),
        phony: make.is_phony_by_a_switch(target, Some(rule)),
        // Said of the pattern target, and of no name made from it.
        terminal: rule.double_colon && target.contains(crate::plan::stems::MARK),
        not_for: match target == crate::plan::stems::MARK && !rule.double_colon {
            true => make.names_of_a_kind(rule).iter().map(|kind| crate::plan::percent_replaced(kind, crate::plan::stems::STEM)).collect(),
            false => Vec::new(),
        },
        made_with: if together.is_empty() { made_with(rule, target) } else { together },
        only_for: None,
        own_variables: of_the_recipe.its_own.into_iter().chain(make.own_variables_read()).collect(),
        not_written_as: of_the_recipe.not_written_as,
        recipe_variables,
        stem_values: Vec::new(),
        if_one_file: Vec::new(),
    })
}

/// The other pattern targets of `rule`, whose recipe makes them with `target`
/// ([`ArtefactPlan::made_with`]).
fn made_with(rule: &super::makefile::Rule, target: &str) -> Vec<String> {
    use crate::plan::{is_pattern, percent_replaced, stems::MARK};
    if !target.contains(MARK) {
        return Vec::new();
    }
    let patterns = rule.targets.iter().filter(|t| is_pattern(t)).map(|t| percent_replaced(t, MARK));
    patterns.filter(|other| other != target).collect()
}

/// [`plan_rule_read`] for a target that `rule` holds several double-colon rules of:
/// each planned as the target's one rule would be, under a step that says what it needs
/// ([`Step::Rule`]).
fn plan_several(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    robot_prefix: &str,
    target: &str,
    rule: &super::makefile::Rule,
) -> Option<ArtefactPlan> {
    use crate::plan::{listing::same_prerequisite, RecipeVariables};
    // A variable one of the recipes assigns is the next one's to read. Rules that need
    // nothing are all run each time, and are one recipe. Of others each gives what it assigns
    // to those after it where it is run.
    if may_pass_variables(make, rule) && !make.is_run_rule_by_rule(target) {
        let one = super::makefile::Rule { several: Vec::new(), ..rule.clone() };
        return plan_rule_read(repo, make, robot_prefix, target, Some((&one, None)));
    }
    let mut whole: Option<ArtefactPlan> = None;
    for one in &rule.several {
        let mut planned = plan_rule_read(repo, make, robot_prefix, target, Some((one, None)))?;
        planned.by_pattern = (one.recipe.is_empty() && make.a_pattern_gives_a_recipe(target)).then_some(true);
        whole.get_or_insert_with(|| planned.with_no_rules()).and_by(planned);
    }
    whole
}

/// Whether a recipe of the several rules `rule` holds may assign a variable that the
/// one after it reads.
fn may_pass_variables(make: &MakeModel, rule: &super::makefile::Rule) -> bool {
    rule.recipe.iter().any(|line| make.holds_an_eval(line))
}

/// Why no plan can state how `planned`, made by a rule of `make`, is made: what
/// the lines that give it variables of its own do besides, and several rules that
/// are each run for reasons of their own. Empty where one can.
fn not_stated(repo: &OdkRepo, make: &MakeModel, robot_prefix: &str, planned: &ArtefactPlan) -> Vec<String> {
    let target = planned.target.as_str();
    let shown = crate::plan::stems::spelled(target);
    let mut why = Vec::new();
    why.extend(a_recipe_of_its_own(repo, make, robot_prefix, planned));
    let exported = planned.steps.iter().filter_map(|step| match step {
        Step::Export { exported } => Some(exported),
        _ => None,
    });
    let exported: std::collections::BTreeMap<_, _> = exported.flatten().collect();
    for (name, _) in exported.iter().filter(|(_, value)| crate::plan::listing::holds_stand_in(value.value())) {
        why.push(format!(
            "its recipe has `{name}` in its environment (`export`) with a value made of the names of the files a \
             pattern names"
        ));
    }
    let own = make.own_variables(target);
    let read = |name: &String| planned.own_variables.contains_key(name);
    for (name, variable) in &own {
        let line = format!("the line `{shown}: … {name} = …`");
        if variable.how.yields && !variable.yields_alone() && (read(name) || exported.contains_key(name)) {
            why.push(format!("{line} gives it a value only where the run has none (`?=`), its environment included"));
        }
        if MakeModel::is_run_input(name) && read(name) && make.gives_another_value(target, name) {
            why.push(format!("{line} gives it a value of its own for an input of every run"));
        }
    }
    why.extend(given_to_what_it_needs(repo, make, robot_prefix, target, &planned.needs, &own).refuses);
    why
}

/// Why a rule of `planned` that a pattern rule gives a recipe ([`Step::Rule`]) has another
/// than the plan states for every name of the pattern, if one does. The recipe may name all
/// the rule needs, or read a variable that a line gives the target.
fn a_recipe_of_its_own(repo: &OdkRepo, make: &MakeModel, robot_prefix: &str, planned: &ArtefactPlan) -> Option<String> {
    let target = planned.target.as_str();
    let rule = make.rules.get(target).filter(|rule| !rule.several.is_empty())?;
    let shown = crate::plan::stems::spelled(target);
    let several = format!("`{shown}` has {} double-colon rules, one of them with no recipe", rule.several.len());
    let by_patterns = planned.rules()?.into_iter().zip(&rule.several).filter(|(one, _)| one.by_pattern == Some(true));
    for (one, rule) in by_patterns {
        let own = crate::plan::OwnRule { needs: one.needs, order_only: one.order_only };
        for (pattern, stem) in make.pattern_rules_for(target).into_iter().filter(|(by, _)| !by.recipe.is_empty()) {
            let by = |rule| plan_rule_read(repo, make, robot_prefix, target, Some((rule, Some(stem.clone()))));
            let (alone, joined) = (by(pattern)?, by(&pattern.with_own(rule))?);
            let pattern = pattern.targets.join(" ");
            if !patterns::made_alike(&joined, &alone.joined_to(&own)) {
                return Some(format!(
                    "{several}, and the recipe the pattern rule for `{pattern}` gives it names all that rule needs"
                ));
            }
            if let Some(name) = make.own_variables(target).keys().next() {
                return Some(format!(
                    "{several}, which the pattern rule for `{pattern}` gives one, and the line `{shown}: … {name} = …` \
                     gives the target a variable of its own"
                ));
            }
        }
    }
    None
}

/// Refuse the plan where a line gives `target`, which owlmake makes with an
/// engine of its own and so by no recipe, a variable that its recipe or that of
/// something it needs reads: the engine would make it as if the line were not
/// there.
fn refuse_what_a_line_gives(repo: &OdkRepo, make: &MakeModel, robot_prefix: &str, target: &str) {
    let own = make.own_variables(target);
    if !own.keys().any(|name| make.gives_another_value(target, name)) {
        return;
    }
    let refused_before = make.uncarried.borrow().clone();
    let unknown_before = make.unknown_functions.borrow().clone();
    let needs = plan_rule_read(repo, make, robot_prefix, target, None).map(|planned| planned.needs).unwrap_or_default();
    let read = make.read_of_its_own();
    let handed_on = given_to_what_it_needs(repo, make, robot_prefix, target, &needs, &own).refuses;
    *make.uncarried.borrow_mut() = refused_before;
    *make.unknown_functions.borrow_mut() = unknown_before;
    if let Some(why) = handed_on {
        make.refuse(format!("no plan can state how `{target}` is made: {why}"));
    }
    for name in read.iter().filter(|name| make.gives_another_value(target, name)) {
        make.refuse(format!(
            "`{target}` is made by owlmake's own engine, which does not read the line `{target}: … {name} = …` that \
             gives its recipe `{name}`: state how it is made under `targets` or `imports` of owlmake.yaml"
        ));
    }
}

/// The variables a command line of `steps` has its shell read: `$NAME` or `${NAME}`.
fn names_read_in_the_shell(steps: &[Step]) -> std::collections::BTreeSet<String> {
    let named = |text: &str| -> Vec<String> {
        text.split('$')
            .skip(1)
            .map(|after| after.strip_prefix("{!").or(after.strip_prefix('{')).unwrap_or(after))
            .map(|after| after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>())
            .filter(|name| crate::plan::is_shell_name(name))
            .collect()
    };
    crate::spec::step_texts(steps).iter().flat_map(|(_, _, text)| named(text)).collect()
}

/// Whether `step` may start a process, which reads what it likes of its environment, or
/// a download, which goes through the proxy that names. An ontology command, `jq` and
/// `sssom` do neither.
fn has_an_environment(step: &Step) -> bool {
    match step {
        Step::Shell { .. } | Step::OwlmakeCli { .. } | Step::File(_) | Step::OrElse { .. } | Step::Branch { .. } => true,
        Step::MayFail(steps) => steps.iter().any(has_an_environment),
        _ => false,
    }
}

/// Whether a command line of `steps` has its shell read the variable `name`:
/// `$NAME` or `${NAME}`.
fn reads_in_its_environment(steps: &[Step], name: &str) -> bool {
    names_read_in_the_shell(steps).contains(name)
}

/// The first program `steps` start that is not owlmake's own, or the make they do.
fn starts_a_program(steps: &[Step]) -> Option<String> {
    steps.iter().find_map(|step| match step {
        Step::Shell { requires, .. } => requires.first().cloned(),
        Step::OwlmakeCli { name, .. } => (name == "make").then(|| name.clone()),
        Step::MayFail(steps) => starts_a_program(steps),
        Step::OrElse { steps, requires, .. } => starts_a_program(steps).or_else(|| requires.first().cloned()),
        Step::Branch { then_steps, else_steps, .. } => starts_a_program(then_steps).or_else(|| starts_a_program(else_steps)),
        _ => None,
    })
}

/// One of the pattern rules that may make a name: the name, and the rule's place among
/// [`MakeModel::pattern_rules`](super::makefile::MakeModel).
type Way = (String, usize);

/// What the variables a target is given come to in what it needs
/// ([`given_to_what_it_needs`]).
#[derive(Default)]
struct HandedOn {
    /// Why no plan can state the target.
    refuses: Option<String>,
    /// The pattern rules by which something it needs is made in a way that no plan can
    /// state, each one that comes after another for that name, and why.
    later: Vec<(Way, String)>,
}

/// What the variables `own` that `target` is given do to what it `needs`: make
/// gives each target those of the one it is made for, so the recipe of something
/// `target` needs that reads one is another recipe when `target` is what asks for
/// it. A plan states a target once, whatever it is made for.
///
/// Where several pattern rules may make what it needs, which of them does is for the files
/// there are to say. The plan states the name by the first, and one after it is what cannot
/// be stated where that one's recipe reads the variable, or a recipe only it comes to.
///
/// A recipe reads one in its text or, where the build exports it, in its
/// environment, which a program it starts may do without a word of it in the text.
fn given_to_what_it_needs(
    repo: &OdkRepo,
    make: &MakeModel,
    robot_prefix: &str,
    target: &str,
    needs: &[String],
    own: &std::collections::BTreeMap<String, super::makefile::OwnVariable>,
) -> HandedOn {
    let handed: Vec<String> = own
        .iter()
        .filter(|(name, variable)| !variable.how.private && make.gives_another_value(target, name))
        .map(|(name, _)| name.clone())
        .collect();
    let in_an_environment = |name: &String| make.exports(name) || own.get(name).is_some_and(|own| own.is_in_its_environment());
    let shown = crate::plan::stems::spelled;
    let gives = |name: &str, need: &str, reads: &str| {
        format!(
            "the line `{}: … {name} = …` gives `{name}` to all it needs as well, and the recipe of `{}` {reads}: a plan \
             states a target once, whatever it is made for (`private` gives it to `{}` alone)",
            shown(target),
            shown(need),
            shown(target),
        )
    };
    let mut out = HandedOn::default();
    // Each with what it is handed, the rule after a first that it is come to by, and the
    // pattern rules on the way to it since the last name the configuration spells out.
    type Come = (String, Vec<String>, Option<Way>, Vec<usize>);
    let mut met: std::collections::HashSet<Come> = Default::default();
    let mut queue: Vec<Come> = needs.iter().map(|need| (need.clone(), handed.clone(), None, Vec::new())).collect();
    while let Some(come) = queue.pop() {
        let (need, handed, through, using) = &come;
        if handed.is_empty() || need == target || met.contains(&come) {
            continue;
        }
        // One with a value of its own hands that on.
        let its_own = make.own_variables(need);
        let on: Vec<String> = handed.iter().filter(|name| !its_own.contains_key(*name)).cloned().collect();
        let in_use: Vec<&super::makefile::Rule> = using.iter().map(|nth| &make.pattern_rules[*nth]).collect();
        let nth = |by: &super::makefile::Rule| make.pattern_rules.iter().position(|rule| std::ptr::eq(rule, by));
        // Each rule that may make it, with its place among the pattern rules where it is one,
        // and whether another comes before it.
        type By<'a> = (&'a super::makefile::Rule, Option<Stem>, Option<usize>, bool);
        let mut ways: Vec<By> = Vec::new();
        for (at, (by, rule, stem)) in make.made_by_patterns_beneath(need, &in_use).into_iter().enumerate() {
            ways.push((rule, Some(stem), nth(by), at > 0));
        }
        if ways.is_empty() {
            let own = make.rule_for(need).filter(|(_, stem)| stem.is_none());
            ways.extend(own.map(|(rule, stem)| (rule, stem, None, false)));
        }
        let one_way = ways.len() == 1;
        for (rule, stem, nth, after_another) in ways {
            let through = through.clone().or_else(|| nth.filter(|_| after_another).map(|nth| (need.clone(), nth)));
            let using: Vec<usize> = nth.map_or(Vec::new(), |nth| using.iter().copied().chain([nth]).collect());
            queue.extend(expanded_prereqs(repo, rule, stem.as_ref(), need).into_iter().map(|of_it| {
                let using = if make.is_named(&of_it) { Vec::new() } else { using.clone() };
                (of_it, on.clone(), through.clone(), using)
            }));
            let by = || Some((rule, stem.clone()));
            let read = match make.read_for(need).filter(|_| one_way) {
                Some(read) => read,
                None => {
                    let _ = plan_rule_read(repo, make, robot_prefix, need, by());
                    make.read_for(need).unwrap_or_default()
                }
            };
            let mut why = handed.iter().find(|name| read.contains(*name)).map(|name| gives(name, need, "reads it"));
            let in_its_environment = |name: &String| make.reads_from_an_environment(name) || in_an_environment(name);
            if why.is_none() && handed.iter().any(in_its_environment) {
                let steps = plan_rule_read(repo, make, robot_prefix, need, by()).map(|planned| planned.steps);
                let steps = steps.unwrap_or_default();
                let read = handed.iter().find(|name| reads_in_its_environment(&steps, name));
                why = read.map(|name| gives(name, need, "reads it from its environment"));
                let exported = handed.iter().find(|name| in_an_environment(name));
                if let (None, Some(name), Some(program)) = (&why, exported, starts_a_program(&steps)) {
                    let reads = format!("starts `{program}`, which may read it from its environment (`export`)");
                    why = Some(gives(name, need, &reads));
                }
            }
            match (why, through) {
                (None, _) => {}
                (Some(why), Some(way)) => out.later.push((way, why)),
                (Some(why), None) => {
                    out.refuses = Some(why);
                    return out;
                }
            }
        }
        met.insert(come);
    }
    out
}

/// The pattern rules by which no plan can state how something is made that one of `names`
/// needs, with why: a line gives the name a variable, by each of the rules that may make it.
fn ways_given_a_variable(
    repo: &OdkRepo,
    make: &MakeModel,
    robot_prefix: &str,
    names: &[String],
) -> std::collections::BTreeMap<Way, String> {
    let mut out = std::collections::BTreeMap::new();
    for name in names {
        let own = make.own_variables(name);
        if own.values().all(|variable| variable.how.private) {
            continue;
        }
        let by_patterns = make.made_by_patterns(name).into_iter().map(|(_, rule, stem)| Some((rule, Some(stem))));
        let ways: Vec<_> = by_patterns.collect();
        for by in if ways.is_empty() { vec![None] } else { ways } {
            let Some(planned) = plan_rule_read(repo, make, robot_prefix, name, by) else { continue };
            let handed_on = given_to_what_it_needs(repo, make, robot_prefix, name, &planned.needs, &own);
            handed_on.later.into_iter().for_each(|(way, why)| drop(out.entry(way).or_insert(why)));
        }
    }
    out
}

/// What a bare `owlmake` (and a bare `owlmake make`) builds.
///
/// The default goal is the first target of the first explicit rule; its MEANING is
/// that rule's prerequisites. EFO's is
/// `all: all_imports all_gwas all_components release qc` — a release AND its QC —
/// so a bare build that stopped at the release artefacts would silently skip the
/// checks, under a workflow still called `ontology_qc`.
///
/// Resolved here, at plan time, because after the Makefile is deleted nothing
/// else knows what `all` meant. Members are pruned to the ones a default build
/// should actually run on its own:
///
///   * what an artefact needs is dropped where the goal names it after the release,
///     which has made it by then, and so are the ODK aggregate names. `all_imports`
///     stays there too where it groups a module no artefact needs: EFO's fourteen, of
///     which the release needs one. Each is brought up to date, or stands where nothing
///     makes its mirror, before what comes after it in the goal reads it;
///   * a member that has a rule but no entry in the plan stands in the list as well: the run
///     finds what makes it, or fails for want of it.
///
/// A member no rule makes is a source file: nothing builds it, and the build
/// fails without it. A goal with a recipe is a target of its own, which asks for
/// what it reads when it runs. A goal without one runs nothing, so the file
/// stands in the list where the goal names it, and the run asks for it there.
/// Whether it exists is not a question for the plan.
///
/// The release artefacts and what they need are built by the release pipeline
/// only where the goal is the release: it names it (`release`, `all`,
/// `all_assets`), or its prerequisites reach every release artefact, directly or
/// through grouping targets (`all: test all_artefacts`). A goal that reaches
/// part of the release — a first rule that makes one artefact, or `all: <id>.owl`
/// beside other products — is built as that part and no more.
///
/// A goal that reaches a recipe which gives a variable to those run after it
/// ([`crate::plan::RecipeVariables`]) is itself what a bare build makes.
///
/// Falls back to the release artefacts when the repo declares no goal, or a goal
/// with no recipe that names nothing the plan runs on its own, and to that goal
/// where there are none. There are none at all where the configuration leaves the
/// goal no one target (`.DEFAULT_GOAL :=` below every rule).
fn default_targets(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    artefacts: &[ArtefactPlan],
    prerequisites: &[ArtefactPlan],
    files: &std::collections::HashSet<String>,
) -> Vec<String> {
    use std::collections::HashSet;

    let release: Vec<String> = artefacts.iter().map(|a| a.target.clone()).collect();
    let Some(mut goal) = make.default_goal() else { return release };
    if goal.is_empty() {
        return Vec::new();
    }
    // Follow a pure ALIAS to the goal that actually lists the work: ODK's
    // `all: all_odk`, whose own prerequisites are the ordered phases
    // (`odkversion config_check test custom_reports all_assets`). Stopping at
    // `all` would hide that ordering and emit the artefacts first. A goal that
    // needs anything besides, order-only prerequisites among them, or that a
    // pattern rule makes, is no alias.
    for _ in 0..8 {
        let Some(rule) = make.rules.get(&goal).filter(|r| r.recipe.is_empty() && r.order_only.is_empty()) else { break };
        let [next] = &rule.prereqs[..] else { break };
        if !make.rules.contains_key(next) || !make.joined_rules(&goal).is_empty() {
            break;
        }
        goal = next.clone();
    }
    // A goal the configuration names and has no rule of its own for: a file a pattern
    // rule makes, a source file, or a name nothing makes, which the run says.
    let Some(rule) = make.rules.get(&goal) else { return vec![goal] };
    // One that owlmake makes by an engine of its own, a mirror, which is no target of the plan,
    // or a module cut from one, has what it needs made for it, in the order its rule names it.
    let is_stated = artefacts.iter().chain(prerequisites).any(|a| a.target == goal);
    let products = repo.yaml.import_group.iter().flat_map(|group| &group.products);
    let mut modules = products.map(|p| (&p.id, format!("imports/{}_import.owl", p.id))).filter(|(_, module)| *module == goal);
    let is_a_module = modules.any(|(id, module)| cut_from_its_mirror(repo, id, &module));
    if (!is_stated || is_a_module) && !make.is_left_out(&goal) {
        return vec![goal];
    }

    // Targets the release build already covers, so a default build must not run
    // them a second time (or, worse, run them FIRST and rebuild the world).
    let mut covered: HashSet<&str> = HashSet::new();
    for a in crate::plan::release_path(artefacts, prerequisites) {
        covered.insert(a.target.as_str());
        for n in &a.needs {
            covered.insert(n.as_str());
        }
    }
    const AGGREGATES: &[&str] = &[
        "refresh_imports",
        "no_mirror_refresh_imports",
        "refresh_imports_excluding_large",
        "patterns",
        "dosdp",
        "prepare_release",
        "prepare_release_fast",
        "all_assets",
    ];

    let nameable: HashSet<&str> = artefacts
        .iter()
        .chain(prerequisites.iter())
        .filter(|a| !a.missing_rule)
        .map(|a| a.target.as_str())
        .collect();

    // `expanded_prereqs` — NOT `make.expand` — because prerequisites are already
    // expanded at parse time and this is the spelling every other target string
    // in the plan uses (`ArtefactPlan::needs`). A one-token difference would drop
    // members silently.
    let members = expanded_prereqs(repo, rule, None, &goal);
    let planned = |t: &str| artefacts.iter().chain(prerequisites.iter()).find(|a| a.target == t && !a.missing_rule);
    let needs_of = |t: &str| -> Vec<String> {
        match planned(t) {
            Some(a) => a.needs.clone(),
            // A name a pattern rule fits and the plan has no target for. A rule for any
            // name at all would give one more for each it is asked of.
            None if files.contains(t) || make.fits_by_its_last_part(t) || make.fits_as_any_name(t) => Vec::new(),
            None => make
                .rule_for(t)
                .map(|(r, stem)| expanded_prereqs(repo, r, stem.as_ref(), t))
                .unwrap_or_default(),
        }
    };
    // What a recipe takes from the ones before it depends on the order they run in: a
    // goal that reaches one that gives is made as it stands, each target where the goal
    // reaches it.
    if crate::plan::reaches(std::slice::from_ref(&goal), &needs_of, &|t| make.gives_a_variable(t)) {
        return vec![goal];
    }
    // One of them may be on the way to others, and is then made once the others are.
    let waits = |t: &String| !make.phony.contains(t) && (is_secondary(make, t) || is_named_by(make, ".INTERMEDIATE", t));
    if release.is_empty() && members.iter().any(waits) {
        return vec![goal];
    }
    // The release in the order a build of the goal comes to it.
    let release = crate::plan::artefacts_as_reached(artefacts, &members, &needs_of);
    // Whether the goal is the release. Only then does the release pipeline run,
    // so only then are the targets it covers left to it.
    let reaches_release = {
        // The other targets of a rule that its recipe names: the recipe that
        // makes one of them writes those as well.
        let made_with = |t: &str| -> Vec<String> {
            let Some(r) = make.rules.get(t) else { return Vec::new() };
            let autos = Autos::of_a_recipe();
            let named: HashSet<String> = r
                .recipe
                .iter()
                .flat_map(|l| make.line_words(l, &autos, t).split_whitespace().map(str::to_string).collect::<Vec<_>>())
                .collect();
            r.targets.iter().filter(|o| o.as_str() != t && named.contains(o.as_str())).cloned().collect()
        };
        let mut reached: HashSet<String> = HashSet::from([goal.clone()]);
        let mut queue: Vec<String> = members.clone();
        while let Some(t) = queue.pop() {
            if reached.insert(t.clone()) {
                queue.extend(needs_of(&t));
                queue.extend(made_with(&t));
            }
        }
        artefacts.iter().filter(|a| !a.missing_rule).all(|a| reached.contains(&a.target))
    };
    let spells_release =
        members.iter().any(|m| matches!(m.replace('-', "_").as_str(), "all_assets" | "release" | "all"));
    let names_release = reaches_release || spells_release;
    // Where the release stands in a goal that is the release and spells none of
    // its names: at the first member that is an artefact, or that groups one with
    // others (a target with no steps of its own). `all: qc all_things` checks
    // first and then makes the release. Where every member that needs an artefact
    // has steps of its own, at the first of those.
    let stands_at = (names_release && !spells_release).then(|| {
        let released = |t: &str| artefacts.iter().any(|a| a.target == t);
        let reaches = |member: &str, through: &dyn Fn(&str) -> bool| -> bool {
            let mut seen: HashSet<String> = HashSet::new();
            let mut todo = vec![member.to_string()];
            while let Some(t) = todo.pop() {
                if released(&t) {
                    return true;
                }
                if through(&t) && seen.insert(t.clone()) {
                    todo.extend(needs_of(&t));
                }
            }
            false
        };
        let groups = |t: &str| planned(t).is_some_and(|a| !a.has_a_recipe());
        members
            .iter()
            .position(|m| reaches(m, &groups))
            .or_else(|| members.iter().position(|m| reaches(m, &|_| true)))
            .unwrap_or(0)
    });

    // A goal that names nothing, and has no recipe, is one with nothing to do.
    if members.is_empty() && planned(&goal).is_some_and(|a| !a.has_a_recipe()) {
        return vec![goal];
    }

    // A goal with a recipe is run itself, after the work it names.
    let goal_runs = artefacts
        .iter()
        .chain(prerequisites.iter())
        .any(|p| p.target == goal && p.has_a_recipe());

    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut pushed_release = false;
    for (at, m) in members.into_iter().enumerate() {
        if stands_at == Some(at) {
            pushed_release = true;
            out.extend(release.iter().filter(|r| seen.insert(r.to_string())).cloned());
        }
        let norm = m.replace('-', "_");
        // `all_assets` IS the release set, so expand it IN PLACE rather than
        // dropping it. A goal's prerequisites run left to right —
        // `odkversion config_check test custom_reports all_assets` — so `test`
        // precedes the artefacts, and HPO depends on that: its `test` includes
        // `test_obo`, whose recipe redirects into `hp.obo` as a SIDE EFFECT
        // (`… > hp.obo`). Building the artefacts first would let the release rule
        // write `hp.obo` and `test_obo` overwrite it; in the declared order
        // `all_assets` finds `hp.obo` already newer than its prerequisite.
        if norm == "all_assets" {
            if !pushed_release {
                pushed_release = true;
                for r in &release {
                    if seen.insert(r.clone()) {
                        out.push(r.clone());
                    }
                }
            }
            // `all_assets` is `$(ASSETS) check_rdfxml_assets` — the release set
            // AND the checks over it. Expanding it to the artefacts alone leaves
            // the checks named nowhere, and a bare build then stops at the
            // artefacts with its QC silently skipped. Carry the members the
            // release set does not already cover.
            if let Some(r) = make.rules.get(&m) {
                for extra in expanded_prereqs(repo, r, None, &m) {
                    if covered.contains(extra.as_str()) || !nameable.contains(extra.as_str()) {
                        continue;
                    }
                    if seen.insert(extra.clone()) {
                        out.push(extra);
                    }
                }
            }
            continue;
        }
        if AGGREGATES.contains(&norm.as_str()) {
            continue;
        }
        // What the release makes on its way is made where the goal names it, ahead of the
        // release: it fails there, and nothing after it is made.
        let left_to_the_release = names_release && pushed_release;
        if norm == "all_imports" && left_to_the_release && needs_of(&m).iter().all(|n| covered.contains(n.as_str())) {
            continue;
        }
        // The release member expands to the artefact set, once, in place.
        if norm == "release" || norm == "all" {
            if !pushed_release {
                pushed_release = true;
                for r in &release {
                    if seen.insert(r.clone()) {
                        out.push(r.clone());
                    }
                }
            }
            // …and the member's OWN recipe still has to run, after them. EFO's
            // `release: … ; cp $^ $(RELEASEDIR)` publishes the four artefacts to
            // the repository root, which is where the released files actually
            // live — expanding the target to its prerequisites and stopping there
            // would build all four and ship none of them.
            if prerequisites.iter().any(|p| p.target == m && p.has_a_recipe())
                && seen.insert(m.clone())
            {
                out.push(m);
            }
            continue;
        }
        if left_to_the_release && covered.contains(m.as_str()) {
            continue;
        }
        if !nameable.contains(m.as_str()) {
            // The goal's own run asks for what it needs, a phony name with no
            // rule stands for no file, and a target the configuration keeps for
            // managing itself is none of the build's.
            if goal_runs || make.phony.contains(&m) || make.is_left_out(&m) {
                continue;
            }
            // A source file, which the run asks for in its turn.
            if make.rule_for(&m).is_none() {
                if seen.insert(m.clone()) {
                    out.push(m);
                }
                continue;
            }
            if covered.contains(m.as_str()) {
                continue;
            }
            // One with a rule that the plan states otherwise than as a target of this name, or
            // has no use for as it is written: a run finds what makes it, or fails for want of
            // it.
        }
        if seen.insert(m.clone()) {
            out.push(m);
        }
    }
    // The GOAL'S OWN recipe runs last, after the work it names. The alias
    // walk above stops at the first rule that has a recipe, so on a Makefile whose
    // `all: release` has a single prerequisite it lands ON `release` — the members
    // are then the four artefacts and `release`'s own `cp $^ $(RELEASEDIR)` is
    // named nowhere. Such a build would produce every artefact and publish none of
    // them. (EFO's `all` lists five prerequisites and carries no recipe, so it does
    // not reach this; a stock `all: release` does.)
    if out.is_empty() && !goal_runs {
        // A goal of names there is nothing to be done for is asked for itself.
        let names_nothing_to_do = release.is_empty() && nameable.contains(goal.as_str());
        return if names_nothing_to_do { vec![goal] } else { release };
    }
    if goal_runs && !out.contains(&goal) {
        out.push(goal);
    }
    out
}

/// The edit ontology of a configuration that names none (`SRC`): the file its
/// `targets` are made from, and none of them makes, whose name says it is one —
/// `<id>-edit.obo` before `.owl` before `.ofn`. What no target is made from no
/// rule reads, whatever files the repository holds.
fn edit_file_in_use<'a>(targets: impl Iterator<Item = &'a ArtefactPlan> + Clone) -> Option<String> {
    let rank = |name: &str| ["-edit.obo", "-edit.owl", "-edit.ofn"].iter().position(|end| name.ends_with(end));
    targets
        .clone()
        .flat_map(|a| a.input.iter().chain(&a.needs))
        .filter(|need| !need.contains('/') && !targets.clone().any(|a| a.target == **need))
        .filter_map(|need| Some((rank(need)?, need)))
        .min()
        .map(|(_, need)| need.clone())
}

/// The components the configuration declares, as paths relative to the ontology
/// directory. It names a component by its bare file name (`subclasses.owl`), and
/// the file lives in `components/`, which is where the rule that makes it puts
/// it, whether or not it is there yet.
fn declared_components(repo: &OdkRepo) -> Vec<String> {
    let products = repo.yaml.components.iter().flat_map(|c| &c.products);
    products.map(|p| format!("components/{}", p.filename)).collect()
}

/// The releases this repo's outputs follow, as the repo itself declares them: the ODK's,
/// and the ontology command's.
///
/// The second decides artefact BYTES in more than one place, and 1.9.9 is the boundary in
/// each: at or above it, OBO Graphs JSON carries per-element nested axiom-annotation `meta`,
/// and `query --update` keeps the document's prefixes (an `xmlns:` line per unused prefix in
/// every artefact downstream of one). Whether a release is stated at all decides how named
/// individuals are written. A repo's committed releases carry the shape of the generation it
/// pins, so the question is asked once here and every behaviour reads the answer off the plan.
///
/// A repo answers it in one of three ways.
///
/// One whose Makefile the ODK generated takes both from the image. Usually the Makefile says
/// which, in `ODK_VERSION_MAKEFILE` or in its heading; MONDO's does not, and instead names `odkfull:v1.6` in
/// `src/ontology/run.sh` and as the `container:` of all thirteen of its workflows. That is
/// the same statement, made somewhere else, and `odk_image_version` reads it.
///
/// One with a hand-written Makefile may install a release of its own, and says so in
/// `.github/workflows/`. EFO installs v1.9.7 there, the generation its
/// `ROBOT = ../../bin/robot` launcher points at, so `efo.json` carries no nested `meta`.
///
/// Or its recipes run plain `robot` and nothing installs one, as in the ChEBI and PRO slims.
/// Then it is the one of the image the repo is built in, and the image is what the repo names.
///
/// A repo that says none of these has neither, and its outputs follow owlmake's own
/// conventions. So has one that launches a program of its own (`java -jar ../robot.jar`) and
/// does not say which release it is: an image named beside it does not provide that program.
///
/// The build of another directory, which a recipe starts, runs where the repository's own
/// does and follows what that one does ([`OdkRepo::releases_of_its_repository`]).
fn declared_releases(repo: &OdkRepo, make: &super::makefile::MakeModel) -> (Option<Version>, Option<Version>) {
    use super::workflows::{ci_robot_version, odk_image_version, odk_robot_version};
    if let Some(releases) = repo.releases_of_its_repository() {
        return releases;
    }
    let var = |name: &str| make.expand(&format!("$({name})")).trim().to_string();
    // Whether it has the variable is all that is asked: what a repository adds to it may be
    // for a command to say when the recipe runs.
    if make.default_of_assigned("ANNOTATE_ONTOLOGY_VERSION").trim().is_empty() {
        if let Some(installed) = ci_robot_version(super::checkout_root(&repo.root)) {
            return (None, Some(installed));
        }
        if !matches!(var("ROBOT").split_whitespace().next(), None | Some("robot")) {
            return (None, None);
        }
    }
    let declared = var("ODK_VERSION_MAKEFILE");
    let parts: Vec<u32> = declared.trim_start_matches('v').split('.').filter_map(|p| p.parse().ok()).collect();
    let odk = match parts.as_slice() {
        [maj, min, patch, ..] => Some((*maj, *min, *patch)),
        [maj, min] => Some((*maj, *min, 0)),
        _ => super::generated_by(&repo.dir).or_else(|| odk_image_version(super::checkout_root(&repo.root), &repo.dir)),
    };
    (odk, odk.map(odk_robot_version))
}

/// Whether the repo's `$(ROBOT)` launcher carries one of the given global flags.
fn robot_global_flag(make: &super::makefile::MakeModel, names: &[&str]) -> bool {
    let launcher = make.expand("$(ROBOT)");
    launcher.split_whitespace().any(|t| names.contains(&t))
}

/// The rebuild switches this repo exposes, and the plan targets each covers.
///
/// The configuration gates whole rule sets on `IMP`, `MIR` and `PAT`. Ingest reads
/// it under the value it gives each itself (see `MakeModel::WORKFLOW_FLAGS`), so the
/// plan is a pure function of the repo, and records here what each switch covers —
/// because after the Makefile is deleted nothing else knows that `IMP` existed, let
/// alone which targets it gated.
///
/// A group with no targets is not recorded: a switch that gates nothing is inert
/// plan content.
fn refresh_groups(
    make: &super::makefile::MakeModel,
    imports: &[ImportPlan],
    merged_import: Option<&str>,
    artefacts: &[ArtefactPlan],
    prerequisites: &[ArtefactPlan],
    guarded_there: &[(String, String)],
) -> Vec<crate::plan::RefreshGroup> {
    use crate::plan::{Freshness, RefreshGroup};
    let mirrordir = mirror_dir(make);

    // The mirror of every import the build makes one for, at the path it is made
    // at. A custom mirror is made by replaying the repo's own recipe rather than
    // by a single GET, and `MIR` gates it exactly as it gates a URL one — so it
    // belongs in the list that enumerates what the switch reaches. ECTO's
    // `mirror/foodon.owl` is the case: eighteen imports, one of them custom, and
    // `--rebuild mirrors` covers all eighteen. A mirror nothing in the build makes
    // is a file, and no switch reaches it: of EFO's fourteen, the group holds the
    // one its Makefile has a rule for.
    let mut mirrors: Vec<String> = imports
        .iter()
        .filter(|i| !i.has_no_mirror_rule())
        .map(|i| format!("{mirrordir}/{}.owl", i.id))
        .collect();
    // A rule's own guard decides its group. The merged mirror is the case in
    // point: its recipe is `if [ $(IMP) = true ] && [ $(MERGE_MIRRORS) = true ]`,
    // so under `MIR=false IMP=true` it still rebuilds — from the pinned mirrors —
    // and pinning it under MIR would refuse a build the reference performs.
    // Grouped under MIR only when the rule actually tests MIR (in an `ifeq`
    // frame or in the recipe itself); otherwise the imports sweep below picks it
    // up as a target built from the mirrors.
    let tests = |switch: &str, name: &str| -> Option<bool> {
        if guarded_there.iter().any(|(flag, target)| flag == switch && target == name) {
            return Some(true);
        }
        make.rule_for(name).map(|(r, _)| {
            r.guards.iter().any(|g| g == switch)
                || r.recipe.iter().any(|l| l.contains(&format!("$({switch})")))
        })
    };
    let tests_mir = |name: &str| tests("MIR", name);
    let merged_mirror = format!("{mirrordir}/merged.owl");
    if tests_mir(&merged_mirror) == Some(true) {
        mirrors.push(merged_mirror);
    }

    // A repo may define mirrors of its OWN, outside the ODK import machinery.
    // UBERON has 19 (`mirror-ma`, `mirror-fbbt`, …) feeding its composite
    // pipeline, and guards each in the RECIPE — `if [ $(MIR) = true ] && [ $(IMP)
    // = true ]; then curl …` — not with an `ifeq`. Ingest binds the workflow flags
    // to `true`, so that guard cannot survive into the plan as a condition; the
    // refresh group is what has to carry it.
    //
    // Without them `MIR=false` re-fetched every one and then rebuilt the committed
    // `imports/local-*.owl` they feed, and `tmp/collected-metazoan.owl` came out
    // with 79,070 of its 141,502 classes — FBbt 963 against 293,992.
    for a in prerequisites {
        let t = &a.target;
        let is_mirror = t.starts_with("mirror-")
            || Path::new(t).parent().is_some_and(|p| p == Path::new(&mirrordir));
        // A mirror-path target whose rule exists but never tests MIR is not of
        // this group, wherever it lives — its own guard says when it rebuilds. A
        // target with no rule at all stays: there is nothing to rebuild it with,
        // and the pin states that.
        // A `mirror-<id>` another rule needs states itself what the switch makes of
        // it, as any target does.
        let states_it = is_a_target_of_its_own(make, t);
        if is_mirror && !states_it && tests_mir(t) != Some(false) && !mirrors.contains(t) {
            mirrors.push(t.clone());
        }
    }

    // …and rules gated by an `ifeq` on MIR itself, whatever their path. UBERON's
    // mapping-set mirrors (`../mappings/fbbt.sssom.tsv`, `biomappings` and its
    // `tmp/` fetch) live inside `ifeq ($(strip $(MIR)),true)`: under `MIR=false`
    // GNU make has no rule for them and the committed files stand. Ingest binds
    // `MIR=true`, so the guard survives only as `Rule::workflow_guards`, and the
    // group carries it from there. Without this, `MIR=false` re-fetched the
    // 22 MB biomappings set live and rebuilt a release artefact the reference
    // left untouched — content that drifts with every fetch.
    for a in artefacts.iter().chain(prerequisites) {
        let mir_guarded = make.rule_for(&a.target).is_some_and(|(r, _)| r.guards.iter().any(|g| g == "MIR"));
        if mir_guarded && make.cond_vars.contains_key("MIR") && !mirrors.contains(&a.target) {
            mirrors.push(a.target.clone());
        }
    }

    // Under base merging the per-product modules are never written — ODK's
    // `IMPORT_ROOTS` is `merged_import` alone — so listing them here would make
    // `--rebuild imports` name 18 files the build does not produce.
    let mut import_targets: Vec<String> = match merged_import {
        Some(_) => Vec::new(),
        None => imports.iter().map(|i| i.output.clone()).filter(|o| !o.is_empty()).collect(),
    };
    if let Some(m) = merged_import {
        import_targets.push(m.to_string());
    }

    // A file that a rule of its own makes FROM a mirror is no product of the switch:
    // `IMP=false` takes away the rules a conditional of the switch holds, and
    // [`join_switch_groups`] adds those. OBA's `tmp/mirror-all.owl: mirror/merged.owl …`
    // is made under `IMP=false MIR=false` as well, from the mirrors that are there.
    //
    // Nor is a module one where the configuration reads `IMP` and the module's rule stands
    // whatever it is: neither an `ifeq` around the rule nor a test in its recipe asks. The
    // mirrors whose recipes test `IMP` beside `MIR` are the switch's too, those of a run
    // that gives `MIR` its other value among them. `--rebuild imports` and `--keep imports`
    // reach every module all the same.
    if make.reads_variable("IMP") {
        import_targets.retain(|target| tests("IMP", target) != Some(false));
        let asks = |i: &&ImportPlan| i.mirror_tests_imports || i.mirror_branches.iter().any(|b| b.mirror_tests_imports);
        import_targets.extend(imports.iter().filter(asks).map(|i| format!("{mirrordir}/{}.owl", i.id)));
    }

    // Whether an ORDINARY build re-fetches the mirrors — a different question
    // from whether owlmake CAN, which is what membership above answers.
    //
    // It does where a mirror's rule runs on every build that reaches it: the
    // mirror is itself a name and no file (`mirror-ma`), or is made from one —
    // the standard `$(MIRRORDIR)/%.owl: mirror-%`, whose `mirror-<id>` downloads.
    // The release depends on it, so `make all` re-fetches and `Rebuild` is what
    // the build does.
    //
    // A mirror whose rule is made from FILES is an ordinary file target, fetched
    // when it is absent or older than one of them — EFO's
    // `mirror/mondo.owl: mondo_mirror_version.txt`, the one MONDO release its
    // import is cut from. A build that finds it in place does not fetch it again,
    // so the default is `Keep`; the files a rule is made from are recorded with
    // the mirror (`ImportPlan::mirror_inputs`), and a mirror kept by default is
    // still made again when one of them is newer than it.
    //
    // Recording the wrong one silently changes what a release CONTAINS, because
    // the mirrors are its upstream input: under `Rebuild` a module is cut from
    // whatever upstream has published that morning, where the build its rules
    // describe uses the mirror on disk.
    //
    // A name is no file when the configuration declares it phony, or when it is
    // a bare word with a rule of its own (`mirror-ro`, a `FORCE`).
    let names_no_file = |name: &str| {
        let n = Path::new(name);
        make.phony.contains(name)
            || (n.parent().is_none_or(|p| p.as_os_str().is_empty())
                && n.extension().is_none()
                && make.rule_for(name).is_some())
    };
    // A `mirror-<id>` that is a target of its own is no mirror: the mirror made from
    // what it leaves is, and says so by what its rule needs.
    let build_fetches_mirrors = mirrors.iter().filter(|m| !is_a_target_of_its_own(make, m)).any(|m| {
        let Some((rule, stem)) = make.rule_for(m) else { return false };
        names_no_file(m)
            || rule.prereqs.iter().any(|p| match &stem {
                Some(s) => names_no_file(s.names(p, "%").trim()),
                None => names_no_file(p.trim()),
            })
    });
    // Nor does one whose recipes test a switch the configuration leaves off
    // (`MIR = false`): they run, and fetch nothing until a run turns it on.
    let engine_switches = make.engine_switches();
    let left_off = |flag: &str| engine_switches.get(flag).is_some_and(|value| !make.turned_on(flag, value));
    let mirrors_default = if build_fetches_mirrors && !left_off("MIR") && !left_off("IMP") {
        Freshness::Rebuild
    } else {
        Freshness::Keep
    };

    // The import modules are extracted FROM the mirrors, so an ordinary build
    // rebuilds them exactly when it re-fetches those: ECTO's Makefile defaults
    // `MIR = true` and `IMP = true`, so `make all` downloads the mirrors and the
    // merged module — older than what it is extracted from — is rebuilt against
    // them. EFO downloads one mirror, and that only when its pin moves, so its
    // modules are made again when they are older than what they are made from.
    //
    // Recording `keep` unconditionally made a bare build re-fetch every mirror
    // and then publish a release from the committed import anyway: fresh inputs
    // on disk, none of them in the artefacts.
    let imports_default = if build_fetches_mirrors && !import_targets.is_empty() && !left_off("IMP") {
        Freshness::Rebuild
    } else {
        Freshness::Keep
    };

    // The variable that switches a group, where the configuration tests it: in a
    // conditional, or in the recipe of what owlmake makes with an engine of its own.
    // EFO's names neither `IMP` nor `MIR`, so its modules and its mirror are made as
    // any file is whatever a run gives the two; `--rebuild imports` still names the
    // modules.
    let switched_by = |flag: &str| {
        let tested = make.switch_vars.contains(flag) || engine_switches.contains_key(flag);
        if tested { flag.to_string() } else { String::new() }
    };
    let mut groups: Vec<RefreshGroup> = [
        ("mirrors", "MIR", mirrors, mirrors_default),
        ("imports", "IMP", import_targets, imports_default),
    ]
    .into_iter()
    .filter(|(_, _, t, _)| !t.is_empty())
    .map(|(name, flag, targets, default)| RefreshGroup {
        name: name.to_string(),
        flag: switched_by(flag),
        targets,
        default,
    })
    .collect();
    join_switch_groups(make, artefacts, prerequisites, guarded_there, &mut groups);
    // What an import is made by may stand under a switch of its own inside those of the
    // imports, as one marked `is_large` has it under `IMP_LARGE`: the target that fetches
    // its mirror (`mirror-chebi`), or the rule of the mirror itself and that of the module.
    // While the switch is off the file there is stands.
    for import in imports {
        let mirror = [format!("mirror-{}", import.id), format!("{mirrordir}/{}.owl", import.id)];
        let mirror = mirror.into_iter().filter(|_| !import.has_no_mirror_rule());
        for name in mirror.chain([import.output.clone()]) {
            let Some((rule, _)) = make.rule_for(&name) else { continue };
            // A variable that a run gives any value is told apart by its cases, and has no group.
            for flag in rule.guards.iter().filter(|s| !IMPORT_SWITCHES.contains(&s.as_str()) && make.switch_vars.contains(*s)) {
                match groups.iter_mut().find(|g| g.flag == *flag) {
                    Some(group) if group.targets.contains(&name) => {}
                    Some(group) => group.targets.push(name.clone()),
                    None => groups.push(RefreshGroup {
                        name: crate::plan::switch_group_name(flag),
                        targets: vec![name.clone()],
                        default: if make.has_on(flag) { Freshness::Rebuild } else { Freshness::Keep },
                        flag: flag.clone(),
                    }),
                }
            }
        }
    }
    // The pattern engine's own switch, where the recipes of the pattern
    // products test it and no conditional does: it covers what the engine makes.
    if let (Some(value), Some(dir)) = (engine_switches.get("PAT"), pattern_pipeline_dir(make)) {
        if !groups.iter().any(|g| g.flag == "PAT") {
            groups.push(RefreshGroup {
                name: crate::plan::switch_group_name("PAT"),
                flag: "PAT".to_string(),
                targets: vec![format!("{dir}/definitions.owl")],
                default: if make.turned_on("PAT", value) { Freshness::Rebuild } else { Freshness::Keep },
            });
        }
    }
    groups
}

/// Record, for every target that is built differently under the other value of
/// a switch, how that value builds it.
///
/// A conditional is resolved once, so the plan holds the rules of the branch
/// taken. That is only half the configuration, and the missing half is not
/// always "nothing": UBERON's bridges section closes with
///
/// ```text
/// else # BRI=false
/// $(TMPDIR)/bridges:
///     touch $@
/// endif
/// ```
///
/// so under `BRI=false` the stamp is CREATED, not merely left alone. Pinning it
/// is right for the four targets whose rules simply cease to exist and wrong for
/// this one, and which of the two applies is a fact about each target rather than
/// about the switch. So it is recorded per target: a `branches` entry where the
/// other branch defines a recipe, and nothing where it defines no rule — the
/// refresh group already says the file stands.
///
/// A rule outside the conditional can change with the switch too: its recipe
/// or its prerequisites may name a variable that only the conditional defines.
/// `pattern_clean` removes `$(PATTERN_CLEAN_FILES)`, which lists the pattern
/// modules only while `PAT` is on, so under `PAT=false` it removes
/// `all_pattern_terms.txt` alone. And a line inside the conditional may give a
/// rule outside it a prerequisite (`test: pattern_schema_checks`), which it has
/// under that value alone. So a target is read under the other value when the
/// switch guards its rule, when its rule names a variable the switch changes
/// ([`changed_variables`]), and when the configuration gives it another rule
/// there; no other rule can come out differently.
///
/// A target with no rule on the other side is its refresh group's to keep, as a
/// file that stands — unless it is declared phony there. A phony name with no
/// rule is made by doing nothing, and that is its branch. A group keeps its
/// targets while the switch is off, so where it is turning the switch ON that
/// takes the rule away, the branch says that there is none.
///
/// The targets only the other side has a rule for are [`targets_only_there`]'s.
///
/// The other branch is read by resolving the SAME configuration again with the
/// switch bound to its other value, so the two models differ by that binding and
/// by nothing else. A target built the same way under both values has no branch
/// (a rule that sits inside the conditional with nothing that varies), so none
/// is recorded.
///
/// Returns each such resolution with the switch and the value it was read
/// under, for what else of the plan depends on the switch ([`switch_goals`]).
fn attach_branches(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    robot_prefix: &str,
    artefacts: &mut [ArtefactPlan],
    prerequisites: &mut [ArtefactPlan],
) -> Vec<OtherHalf> {
    // Each switch a conditional tests is read under its other value: one that
    // guards no rule may still give a variable another value there, or a rule
    // another prerequisite.
    let mut read = Vec::new();
    for flag in &make.switch_vars {
        let other = make.other_value(flag);
        let on = make.turned_on(flag, &other);
        let values: SwitchValues = [(flag.clone(), other)].into();
        let Some(alt_repo) = repo.half_of_a_run(&values) else { continue };
        let mut half = OtherHalf::of(make, values, alt_repo);
        // Where turning a switch on gives rules no plan can state, the plan does
        // not describe that value, and a run that gives it is refused.
        if on && !half.described {
            read.push(half);
            continue;
        }
        half.read_patterns(robot_prefix);
        let alt = &half.repo.make;
        let mut guarded: Vec<String> = Vec::new();
        let mut gone: std::collections::HashSet<String> = Default::default();
        let mut alike: Vec<String> = Vec::new();
        for a in artefacts.iter_mut().chain(prerequisites.iter_mut()) {
            let Some((rule, _)) = make.rule_for(&a.target) else { continue };
            let stands_under = |rule: &super::makefile::Rule| rule.guards.iter().any(|g| half.values.contains_key(g));
            let there = match half.makes(make, robot_prefix, a) {
                There::AsHere => {
                    // What a plan file says a target stands under (`when`) is where it exists.
                    let of_a_file = half.repo.spec.is_some();
                    // A phony name with no rule there has as much done for it as here.
                    let is_made_there = alt.rule_for(&a.target).is_some() || alt.phony.contains(&a.target);
                    if !of_a_file && stands_under(rule) && is_made_there {
                        alike.push(a.target.clone());
                    }
                    continue;
                }
                There::Made(there) => there,
                There::NoRule if on => with_no_rule(&a.target),
                // No rule on the other side: the target is not built under that
                // value, which is what the switch's refresh group says of it. One the
                // switch takes the rule of by what a variable is there, and not by
                // standing around the rule, is of the group too.
                There::NoRule => {
                    if !stands_under(rule) {
                        guarded.push(a.target.clone());
                    }
                    gone.insert(a.target.clone());
                    continue;
                }
            };
            a.branches.push(half.branch_of(&half.beside_its_own_rule(half.as_stated(there, robot_prefix))));
            let given_another = make.own_variables(&a.target) != alt.own_variables(&a.target);
            let stands_there = given_another || alt.rule_for(&a.target).is_some_and(|(rule, _)| stands_under(rule));
            if !stands_under(rule) && stands_there {
                guarded.push(a.target.clone());
            }
        }
        (half.guarded, half.gone, half.alike) = (guarded, gone, alike);
        read.push(half);
    }
    read
}

/// Complete the plan for the runs that change more than one switch, given each of
/// them alone (`halves`, as [`attach_branches`] read them).
///
/// A run is built by the branch that names the most of its switches
/// ([`crate::plan::chosen_by_switches`]). That is what the configuration says
/// wherever no two of them have a part in one target. Where they do — `$(A) $(B)`,
/// each given its value by a switch of its own, or a conditional inside another —
/// the target is stated under both values as well. So the configuration is resolved
/// again under each two of the switches, each target is held against what the plan
/// says of it there, and one that is made otherwise carries that as a branch.
///
/// Three switches or more are read together where each has a part with another of
/// them in some target, and where the others together are what comes to a conditional
/// on the last: one inside both of theirs. Two switches have a part together where a
/// conditional on the one stands inside the other's too, though the two make every target
/// as fewer do: what the one changes there may show only under a third.
///
/// A switch may have another value under the other half of another one, where the
/// configuration makes the first of the second (`PAT = $(IMP)`) or assigns it inside a
/// conditional on that. The half says how such a run is built, and a run may still give
/// the first the value the plan is written under, so the configuration is read under
/// the two of those as well.
///
/// Returns each of these resolutions, those that say something else of nothing but which
/// files a build keeps ([`transient_cases`]), and the targets the plan has no rule for but
/// under several values together.
#[allow(clippy::too_many_arguments)]
fn attach_joint_branches(
    repo: &OdkRepo,
    make: &MakeModel,
    robot_prefix: &str,
    halves: &[OtherHalf],
    goal: &Goal,
    artefacts: &mut [ArtefactPlan],
    prerequisites: &mut Vec<ArtefactPlan>,
    pattern_targets: &mut Vec<Patterned>,
    imports: &[ImportPlan],
    merged_import: Option<&str>,
) -> (Vec<OtherHalf>, Vec<OtherHalf>, Vec<OnlyThere>) {
    // A switch the plan does not describe the other value of is none a run gives.
    let halves: Vec<&OtherHalf> = halves.iter().filter(|half| half.described || !half.turns_one_on()).collect();
    let (mut joint, mut of_files, mut only_there): (Vec<OtherHalf>, Vec<OtherHalf>, Vec<OnlyThere>) = Default::default();
    // The switches with another value under another one, each held to the value the
    // plan is written under, and the pairs of the two.
    let changed_by = |half: &OtherHalf, flag: &String| {
        // One no conditional tests there is what the configuration makes it, or nothing,
        // which is no other value to a half that never reads it: a conditional on the one
        // switch may hold all there is of the other.
        let there = &half.repo.make;
        let value = there.cond_vars.get(flag).cloned().or_else(|| match there.vars.contains_key(flag) {
            true => Some(there.default_of_assigned(flag)),
            false => there.reads_unassigned(flag).then(String::new),
        });
        !half.values.contains_key(flag) && value.is_some_and(|value| make.turned_on(flag, &value) != make.has_on(flag))
    };
    let held: Vec<OtherHalf> = make
        .switch_vars
        .iter()
        .filter(|flag| halves.iter().any(|half| changed_by(half, flag)))
        .filter_map(|flag| {
            let values: SwitchValues = [(flag.clone(), make.cond_vars.get(flag)?.clone())].into();
            Some(OtherHalf::of(make, values.clone(), repo.half_of_a_run(&values)?))
        })
        .collect();
    let first_held = halves.len();
    let halves: Vec<&OtherHalf> = halves.into_iter().chain(&held).collect();
    let undone = |a: usize, b: usize| b >= first_held && halves[b].values.keys().all(|flag| changed_by(halves[a], flag));
    // The pairs of switches that have a part in one target.
    let mut meet: std::collections::BTreeSet<(usize, usize)> = Default::default();
    // Reading the configuration under two values is most of the work, and most
    // pairs have nothing to do with each other.
    let mirrors: Vec<String> = imports.iter().map(|i| format!("{}/{}.owl", mirror_dir(make), i.id)).collect();
    let named = artefacts.iter().chain(prerequisites.iter()).map(|a| a.target.as_str());
    let named: Vec<&str> = named.chain(mirrors.iter().map(String::as_str)).collect();
    let reach = Reach::of_each(make, &halves, &named);
    let another_goal: Vec<bool> =
        halves.iter().map(|half| goal.under(half, &[], goal.targets, artefacts, prerequisites).is_some()).collect();
    let runs_another: Vec<bool> = halves.iter().map(|half| lines_alone::differ(make, &half.repo.make)).collect();
    let comes_to = |a: usize, b: usize| comes_to_test(&halves[a].repo.make, halves[b], &make.comes_to_test);
    let one_inside_the_other = |a: usize, b: usize| b < first_held && (comes_to(a, b) || comes_to(b, a));
    let mut sets: Vec<Vec<usize>> = (0..halves.len())
        .flat_map(|a| (a + 1..halves.len()).map(move |b| (a, b)))
        .filter(|(a, b)| match *b >= first_held {
            true => *a < first_held && undone(*a, *b),
            false => {
                (another_goal[*a] && another_goal[*b])
                    || (runs_another[*a] && runs_another[*b])
                    || reach[*a].may_meet(&reach[*b]) || one_inside_the_other(*a, *b)
            }
        })
        .map(|(a, b)| vec![a, b])
        .collect();
    meet.extend(sets.iter().map(|pair| (pair[0], pair[1])).filter(|(a, b)| one_inside_the_other(*a, *b)));
    // The variables a conditional tests in the readings under fewer values.
    let mut tested: std::collections::BTreeSet<String> = make.comes_to_test.clone();
    halves.iter().for_each(|half| tested.extend(half.repo.make.comes_to_test.iter().cloned()));
    while !sets.is_empty() {
        let mut larger: std::collections::BTreeSet<Vec<usize>> = Default::default();
        let mut tested_together: std::collections::BTreeSet<String> = Default::default();
        for set in &sets {
            let of: Vec<&OtherHalf> = set.iter().map(|at| halves[*at]).collect();
            let values: SwitchValues = of.iter().flat_map(|half| half.values.clone()).collect();
            let Some(there) = repo.half_of_a_run(&values) else { continue };
            let mut half = OtherHalf::of(make, values, there);
            // Each switch a conditional comes to be on under these values together, and each
            // that has a part in the commands a build runs as it starts, where these have.
            let of_the_start = |more: usize| set.iter().chain([&more]).all(|at| *at < first_held && runs_another[*at]);
            for more in (0..halves.len()).filter(|more| !set.contains(more)) {
                if comes_to_test(&half.repo.make, halves[more], &tested) || of_the_start(more) {
                    let mut set = set.clone();
                    set.push(more);
                    set.sort_unstable();
                    larger.insert(set);
                }
            }
            tested_together.extend(half.repo.make.comes_to_test.iter().cloned());
            // What reading them together asks for that no plan states, and reading
            // each of them alone did not.
            let asked: Vec<String> = half
                .repo
                .make
                .uncarried_reads()
                .into_iter()
                .filter(|what| !of.iter().any(|one| one.repo.make.uncarried.borrow().contains(what)))
                .filter(|what| !make.uncarried.borrow().contains(what))
                .collect();
            half.described = asked.is_empty() || !half.turns_one_on();
            if !half.described {
                make.refuse(format!("under `{}`, {}", half.shown(), asked.join("; ")));
                continue;
            }
            let alone = set.iter().map(|at| (halves[*at], &reach[*at])).collect();
            let meeting = Meeting::of(make, alone, &half);
            // One held to the value the plan is written under is not what another makes it.
            let held = set.iter().any(|b| set.iter().any(|a| undone(*a, *b)));
            let goals_meet = held || set.iter().all(|at| another_goal[*at]);
            // One of them says whether a variable is exported, and another its value.
            let exports_meet =
                set.iter().any(|a| set.iter().any(|b| !reach[*a].exports.is_disjoint(&reach[*b].changes) && a != b));
            let named: Vec<String> = artefacts.iter().chain(prerequisites.iter()).map(|a| a.target.clone()).collect();
            // Nor is what a build runs as it starts what one of them alone says.
            let runs_meet = of.iter().copied().chain([&half]).any(|one| lines_alone::differ(make, &one.repo.make));
            // What makes a mirror is stated by its import ([`attach_mirror_branches`]).
            let files_there = said_of_files(&half.repo.make);
            let says_of_files = of.iter().map(|one| &one.repo.make).chain([make]).any(|one| said_of_files(one) != files_there);
            let of_imports = says_of_files || mirrors.iter().any(|mirror| meeting.in_target(make, mirror));
            if !goals_meet && !exports_meet && !runs_meet && !meeting.anywhere(make, &named) {
                drop(meeting);
                of_files.extend(of_imports.then_some(half));
                continue;
            }
            let patterns_meet = held
                || meeting.in_a_pattern_rule(make)
                || named.iter().any(|name| patterns::is_given_its_own(&half.repo.make, name));
            if patterns_meet {
                half.read_patterns(robot_prefix);
            }
            // Whether a switch keeps the file of `a` there is, no rule under its
            // value making it, and the plan says nothing else of a run of this half.
            let kept = |a: &ArtefactPlan| {
                let stated = crate::plan::stated_under(&a.branches, &|flag| half.has_on(flag));
                let says = |one: &OtherHalf| one.values.keys().any(|flag| stated.contains(flag.as_str()));
                of.iter().any(|one| one.gone.contains(&a.target) && !says(one))
            };
            // The branch `a` needs where a run of this half makes it as `there`
            // says and the plan does not.
            let missing = |a: &ArtefactPlan, there: Option<ArtefactPlan>| -> Option<crate::plan::Branch> {
                let says = half.as_the_plan_says(a);
                let refuses = |a: &ArtefactPlan| matches!(a.steps.as_slice(), [Step::Refused { .. }]);
                let agrees = match &there {
                    Some(there) => {
                        // Of a pattern target the run says what it is to others.
                        let of_many = a.target.contains(crate::plan::stems::MARK);
                        let as_it_says = built_alike(there, &says) && (of_many || there.intermediate == says.intermediate);
                        !kept(a) && !says.missing_rule && (as_it_says || (refuses(there) && refuses(&says)))
                    }
                    None => kept(a) || says.missing_rule,
                };
                (!agrees).then(|| match there {
                    Some(there) => {
                        let stated = half.as_stated(there, robot_prefix);
                        half.branch_of(&half.beside_its_own_rule(stated))
                    }
                    None => half.branch_of(&with_no_rule(&a.target)),
                })
            };
            let mut found = false;
            for a in artefacts.iter_mut().chain(prerequisites.iter_mut()) {
                if states(repo, &a.target) || !(held || meeting.in_target(make, &a.target)) {
                    continue;
                }
                let there = match half.makes(make, robot_prefix, a) {
                    There::AsHere => (!a.missing_rule).then(|| a.clone()),
                    There::NoRule => None,
                    There::Made(there) => Some(there),
                };
                if let Some(branch) = missing(a, there) {
                    a.branches.push(branch);
                    found = true;
                }
            }
            // And what this half alone has a rule for.
            let known = |target: &String| of.iter().any(|one| one.repo.make.rules.contains_key(target));
            if half.repo.make.rules.keys().any(|target| !make.rules.contains_key(target) && !known(target)) {
                let there = targets_only_there(
                    repo,
                    make,
                    robot_prefix,
                    &half,
                    artefacts,
                    prerequisites,
                    imports,
                    merged_import,
                );
                found |= !there.is_empty();
                add_only_there(&there, prerequisites);
                only_there.extend(there);
            }
            // The pattern targets, each against the one this half has in its place.
            if patterns_meet {
                let there = patterns::attach(repo, make, robot_prefix, &half, &of, &named, pattern_targets);
                found |= there.found;
                only_there.extend(there.only_there);
            }
            if let ([a, b], true) = (set.as_slice(), found) {
                meet.insert((*a, *b));
            }
            // One in which every target, the goal and every variable is as the cases of
            // fewer switches say has nothing to be stated.
            let states_more = found || goals_meet || exports_meet || runs_meet || !meeting.variables.is_empty();
            let states_more = states_more || half.repo.make.default_goal() != make.default_goal();
            drop(meeting);
            match states_more {
                true => joint.push(half),
                false => of_files.extend(of_imports.then_some(half)),
            }
        }
        // Each set with one more switch that meets one of it.
        for set in &sets {
            for more in (0..halves.len()).filter(|more| !set.contains(more)) {
                let meets = |at: &usize| meet.contains(&((*at).min(more), (*at).max(more)));
                let joined = set.windows(2).all(|two| meet.contains(&(two[0], two[1]))) || set.len() > 2;
                if joined && set.iter().any(meets) {
                    let mut set = set.clone();
                    set.push(more);
                    set.sort_unstable();
                    larger.insert(set);
                }
            }
        }
        tested.extend(tested_together);
        sets = larger.into_iter().collect();
    }
    (joint, of_files, only_there)
}

/// Whether a conditional the reading `there` of the configuration comes to tests a switch
/// of `half`, and none of the readings that come to test `before` does.
fn comes_to_test(there: &MakeModel, half: &OtherHalf, before: &std::collections::BTreeSet<String>) -> bool {
    half.values.keys().any(|flag| there.comes_to_test.contains(flag) && !before.contains(flag))
}

/// How far one switch reaches: what of the configuration is another thing under its
/// other value, and what that may be made of. Two switches that reach nothing in
/// common come out together as each does alone.
struct Reach {
    /// The variables it changes, itself among them ([`changed_variables`]).
    changes: std::collections::HashSet<String>,
    /// The variables that stand in what it decides: inside the conditionals that
    /// test one it changes, in either half, and in the values it gives one.
    reads: std::collections::HashSet<String>,
    /// The variables it exports, or does not.
    exports: std::collections::HashSet<String>,
    /// The targets it has a part in: it gives one another rule, or stands around
    /// one or changes a variable one names, in any reading of the rules.
    targets: std::collections::HashSet<String>,
    /// The patterns of the pattern rules it has such a part in.
    patterns: std::collections::BTreeSet<String>,
    /// The names of the build that are of the shape of one of those.
    fitting: std::collections::HashSet<String>,
    /// Another set of targets has a rule of its own.
    ruled: bool,
    /// Another target is the default goal.
    goal: bool,
}

impl Reach {
    /// The reach of the switch of each of `halves`, the readings of `make` under the
    /// other value of one switch, among the targets `named` that the plan has and
    /// the ones a rule of any reading is for.
    fn of_each(make: &MakeModel, halves: &[&OtherHalf], named: &[&str]) -> Vec<Reach> {
        use super::makefile::{read_in, Rule};
        let readings: Vec<&MakeModel> = std::iter::once(make).chain(halves.iter().map(|half| &half.repo.make)).collect();
        let targets: std::collections::BTreeSet<&String> = readings.iter().copied().flat_map(|r| r.rules.keys().chain(&r.phony)).collect();
        // Every rule a reading has for each target, the one of `make` first. What the
        // lines for a special target name, they name one by one, each its own.
        let special = |target: &&String| {
            [".PHONY", ".PRECIOUS", ".INTERMEDIATE", ".SECONDARY", super::makefile::KEPT, super::makefile::NOT_KEPT].contains(&target.as_str())
        };
        let rules: Vec<(&String, Vec<Option<&Rule>>)> = targets
            .into_iter()
            .filter(|target| !special(target))
            .map(|target| (target, readings.iter().map(|r| r.rule_for(target).map(|(rule, _)| rule)).collect()))
            .collect();
        let pattern_rules: Vec<&Rule> = readings.iter().flat_map(|reading| &reading.pattern_rules).collect();
        let of = |(at, half): (usize, &&OtherHalf)| -> Reach {
            let there = &half.repo.make;
            let changes = half.changed.clone();
            let inside = readings.iter().flat_map(|r| &r.inside_conditionals).filter(|(tested, _)| changes.contains(*tested));
            let mut reads: std::collections::HashSet<String> = inside.flat_map(|(_, names)| names.iter().cloned()).collect();
            for name in &changes {
                for var in [make.vars.get(name), there.vars.get(name)].into_iter().flatten() {
                    reads.extend(read_in(&var.value));
                }
            }
            let has_a_part = |rule: &Rule| {
                rule.guards.iter().any(|flag| half.values.contains_key(flag)) || names_one_of(rule, &changes)
            };
            let reached = |(target, of_each): &&(&String, Vec<Option<&Rule>>)| {
                of_each[0] != of_each[at + 1]
                    || of_each.iter().flatten().any(|rule| has_a_part(rule))
                    || make.phony.contains(*target) != there.phony.contains(*target)
                    || readings.iter().any(|r| r.phony_under(target).iter().any(|flag| half.values.contains_key(flag)))
            };
            // The names of the rules it has a part in that another took the place of.
            let replaced = readings.iter().flat_map(|reading| &reading.replaced).filter(|rule| has_a_part(rule));
            let replaced: Vec<&String> = replaced.flat_map(|rule| &rule.targets).collect();
            let of_both = |a: &MakeModel, b: &MakeModel| -> Vec<Rule> {
                a.pattern_rules.iter().filter(|rule| b.pattern_rules.contains(rule)).cloned().collect()
            };
            let another_order = of_both(make, there) != of_both(there, make);
            let changed = |rule: &&&Rule| {
                another_order
                    || has_a_part(rule)
                    || make.pattern_rules.contains(**rule) != there.pattern_rules.contains(**rule)
            };
            let is_a_pattern = |name: &&&String| crate::plan::is_pattern(name);
            let patterns = pattern_rules.iter().filter(changed).flat_map(|rule| &rule.targets);
            let patterns: std::collections::BTreeSet<String> =
                patterns.chain(replaced.iter().filter(is_a_pattern).copied()).cloned().collect();
            let given = readings.iter().flat_map(|reading| reading.given_variables()).map(String::as_str);
            let names: std::collections::BTreeSet<&str> =
                rules.iter().map(|(target, _)| target.as_str()).chain(named.iter().copied()).chain(given).collect();
            let given_another = names.iter().filter(|name| {
                half.gives_another_of_its_own(make, name) || is_secondary(make, name) != is_secondary(there, name)
            });
            let fitting = names.iter().filter(|name| patterns.iter().any(|pattern| is_of_the_shape(pattern, name)));
            let exported = |reading: &MakeModel| -> std::collections::HashSet<String> {
                reading.exported_names().into_iter().map(str::to_string).collect()
            };
            Reach {
                exports: exported(make).symmetric_difference(&exported(there)).cloned().collect(),
                targets: rules
                    .iter()
                    .filter(reached)
                    .map(|(target, _)| *target)
                    .chain(replaced.iter().filter(|name| !is_a_pattern(name)).copied())
                    .cloned()
                    .chain(given_another.map(|name| name.to_string()))
                    .collect(),
                fitting: fitting.map(|name| name.to_string()).collect(),
                patterns,
                ruled: make.rules.len() != there.rules.len() || !make.rules.keys().all(|t| there.rules.contains_key(t)),
                goal: make.default_goal() != there.default_goal(),
                changes,
                reads,
            }
        };
        halves.iter().enumerate().map(of).collect()
    }

    /// Whether anything of the configuration may be another thing under the values
    /// of this switch and of `other` together than under each alone.
    fn may_meet(&self, other: &Reach) -> bool {
        let one_way = |a: &Reach, b: &Reach| {
            super::makefile::may_be_among(&a.reads, &b.changes)
                || !a.exports.is_disjoint(&b.changes)
                || !a.fitting.is_disjoint(&b.targets)
                || (a.goal && (b.goal || b.ruled))
        };
        !self.changes.is_disjoint(&other.changes)
            || !self.targets.is_disjoint(&other.targets)
            || self.meets_in_a_pattern(other)
            || one_way(self, other)
            || one_way(other, self)
    }

    /// Whether this switch and `other` have a part in one pattern rule, or in the two
    /// that a name of the build is of the shape of. What makes any other name is told
    /// when it is asked for, among the pattern targets as each of them is then.
    fn meets_in_a_pattern(&self, other: &Reach) -> bool {
        !self.patterns.is_disjoint(&other.patterns) || !self.fitting.is_disjoint(&other.fitting)
    }

    /// Whether it has a part in how `target` is made, by a rule of its own or a pattern's.
    fn has_a_part_in(&self, target: &str) -> bool {
        self.targets.contains(target)
            || self.fitting.contains(target)
            || self.patterns.iter().any(|pattern| is_of_the_shape(pattern, target))
    }
}

/// Where several switches have a part in one thing of the configuration: what is
/// not there under all of their other values as it is under each of them alone.
struct Meeting<'a> {
    /// Each of the switches alone, with how far it reaches.
    alone: Vec<(&'a OtherHalf, &'a Reach)>,
    together: &'a MakeModel,
    /// The variables that more than one of the switches changes, or that are not
    /// what the one that changes them makes them.
    variables: std::collections::HashSet<String>,
}

impl<'a> Meeting<'a> {
    fn of(make: &MakeModel, alone: Vec<(&'a OtherHalf, &'a Reach)>, together: &'a OtherHalf) -> Meeting<'a> {
        let values = &together.values;
        let together = &together.repo.make;
        let mut variables: std::collections::HashSet<String> = Default::default();
        for name in alone.iter().flat_map(|(_, reach)| &reach.changes) {
            if alone.iter().filter(|(_, reach)| reach.changes.contains(name)).count() > 1 {
                variables.insert(name.clone());
            }
        }
        // The release version and the day, which every reading holds as references to the
        // run's.
        let (here, there) = (make.inputs(), together.inputs());
        let alone_give: Vec<_> = alone.iter().map(|(half, _)| half.repo.make.inputs()).collect();
        for (name, given) in there.iter().filter(|(name, _)| !values.contains_key(*name)) {
            let changed = alone_give.iter().map(|inputs| &inputs[name]).find(|input| **input != here[name]);
            if given != changed.unwrap_or(&here[name]) {
                variables.insert(name.clone());
            }
        }
        let theirs = alone.iter().flat_map(|(half, _)| half.repo.make.vars.keys());
        let names = make.vars.keys().chain(together.vars.keys()).chain(theirs);
        for name in names.filter(|name| !values.contains_key(*name)) {
            let here = make.vars.get(name);
            let there = alone.iter().map(|(half, _)| half.repo.make.vars.get(name)).find(|there| *there != here);
            if together.vars.get(name) != there.unwrap_or(here) {
                variables.insert(name.clone());
            }
        }
        Meeting { alone, together, variables }
    }

    /// Whether they meet anywhere, `named` being the targets the plan states.
    fn anywhere(&self, make: &MakeModel, named: &[String]) -> bool {
        let goal = |make: &MakeModel| make.default_goal();
        let goals = self.alone.iter().filter(|(_, reach)| reach.goal).count();
        let models = || std::iter::once(make).chain(self.alone.iter().map(|(half, _)| &half.repo.make)).chain([self.together]);
        let targets: std::collections::BTreeSet<&String> =
            models().flat_map(|make| make.rules.keys()).chain(named).collect();
        !self.variables.is_empty()
            || goals > 1
            || (goals == 0 && goal(self.together) != goal(make))
            || self.in_a_pattern_rule(make)
            || targets.into_iter().any(|target| self.in_target(make, target))
    }

    /// Whether they meet in how `target` is made, or in whether it is a file on the way
    /// to others ([`is_intermediate`]).
    fn in_target(&self, make: &MakeModel, target: &str) -> bool {
        fn rule<'m>(make: &'m MakeModel, target: &str) -> Option<&'m super::makefile::Rule> {
            make.rule_for(target).map(|(rule, _)| rule)
        }
        if self.alone.iter().filter(|(_, reach)| reach.has_a_part_in(target)).count() > 1 {
            return true;
        }
        if made_by_a_pattern(make, target) {
            let named = make.mentioned_explicitly(target);
            let mut alone = self.alone.iter().map(|(half, _)| half.repo.make.mentioned_explicitly(target));
            let there = if alone.any(|there| there != named) { !named } else { named };
            if self.together.mentioned_explicitly(target) != there {
                return true;
            }
        }
        let here = rule(make, target);
        let there = self.alone.iter().map(|(half, _)| rule(&half.repo.make, target)).find(|there| *there != here);
        rule(self.together, target) != there.unwrap_or(here) || here.is_some_and(|rule| self.names_one_they_meet_in(rule))
    }

    /// Whether they meet in a pattern rule, or in which of them there are.
    fn in_a_pattern_rule(&self, make: &MakeModel) -> bool {
        let mut pairs = (0..self.alone.len()).flat_map(|a| (a + 1..self.alone.len()).map(move |b| (a, b)));
        let changed = |half: &&OtherHalf| half.repo.make.pattern_rules != make.pattern_rules;
        let mut alone = self.alone.iter().map(|(half, _)| *half).filter(changed);
        // What the one of them that changes the pattern rules makes of them, if only one does.
        let as_alone = alone.next().map_or(&make.pattern_rules, |half| &half.repo.make.pattern_rules);
        pairs.any(|(a, b)| self.alone[a].1.meets_in_a_pattern(self.alone[b].1))
            || alone.next().is_some()
            || self.together.pattern_rules != *as_alone
            || self.together.pattern_rules.iter().chain(&make.pattern_rules).any(|rule| self.names_one_they_meet_in(rule))
    }

    fn names_one_they_meet_in(&self, rule: &super::makefile::Rule) -> bool {
        !self.variables.is_empty() && names_one_of(rule, &self.variables)
    }
}

/// Whether a rule for `pattern` is for `name`, or may be for one of the names it stands
/// for: each opens and closes as the text around the stand-in does.
fn is_of_the_shape(pattern: &str, name: &str) -> bool {
    use crate::plan::{listing, stems::Stem};
    if !listing::holds_stand_in(name) {
        return Stem::of(pattern, "%", name).is_some();
    }
    let Some((opens, closes)) = pattern.split_once('%') else { return pattern == name };
    let (head, tail) = listing::literal_ends(name);
    // A pattern with no folder is for a name in any, by its last part.
    let head = if pattern.contains('/') { head } else { head.rsplit('/').next().unwrap_or(head) };
    (head.starts_with(opens) || opens.starts_with(head)) && (tail.ends_with(closes) || closes.ends_with(tail))
}

/// Whether `rule` names one of `variables` in what it needs or in its recipe, or one
/// whose name is computed and may be one of them.
fn names_one_of(rule: &super::makefile::Rule, variables: &std::collections::HashSet<String>) -> bool {
    let mut texts = rule.prereqs.iter().chain(&rule.order_only).chain(&rule.recipe);
    texts.any(|text| super::makefile::may_refer_to(text, variables))
}

/// Add each target of `only_there` to `prerequisites`: the branch that makes it to
/// the target the plan has, or the target.
fn add_only_there(only_there: &[OnlyThere], prerequisites: &mut Vec<ArtefactPlan>) {
    for there in only_there {
        match prerequisites.iter_mut().find(|a| a.target == there.target.target) {
            Some(a) => a.branches.extend(there.target.branches.iter().cloned()),
            None => prerequisites.push(there.target.clone()),
        }
    }
}

/// Values of switches, by the name of each.
type SwitchValues = std::collections::BTreeMap<String, String>;

/// The configuration as [`attach_branches`] read it under the value of a switch
/// that the plan is not written under, or [`attach_joint_branches`] under such
/// values of several.
struct OtherHalf {
    values: SwitchValues,
    /// The switches the plan is written with on.
    written: std::collections::HashSet<String>,
    repo: OdkRepo,
    /// Its pattern targets, in the order it defines them, where they are asked for
    /// ([`OtherHalf::patterns`]).
    patterns: std::cell::OnceCell<Vec<Patterned>>,
    /// The targets whose rule stands under the switch in this half and under
    /// nothing, or another switch, in the one the plan is written in.
    guarded: Vec<String>,
    /// The targets no rule of this half makes, though the plan has a rule for each
    /// as it is written: their refresh group keeps them.
    gone: std::collections::HashSet<String>,
    /// The targets whose rule stands under the switch, and makes them here as it does in
    /// the half the plan is written in.
    alike: Vec<String>,
    /// Reading this half asked for nothing that no plan can state and reading the
    /// other did not ([`MakeModel::uncarried_reads`]): a target's name or a
    /// prerequisite only a command knows, say.
    described: bool,
    /// The commands a build of this half runs once, when it starts, by the name
    /// each output has, where the plan runs none of that name or another one: the
    /// plan's are run by every build, whatever its switches.
    captures: Vec<(String, String)>,
    /// What a bare build of this half makes, once asked for ([`Goal::under`]).
    goal: std::cell::OnceCell<Vec<String>>,
    /// Which files it leaves behind, once asked for ([`OtherHalf::leaves`]).
    left_behind: std::cell::OnceCell<LeftBehind>,
    /// What its lines say of names more and less than those of the plan ([`OtherHalf::says_more`]).
    more: std::cell::OnceCell<Statements>,
    /// The variables that are another thing here than in the half the plan is written
    /// in ([`changed_variables`]).
    changed: std::collections::HashSet<String>,
}

/// How an [`OtherHalf`] makes a target the plan has.
enum There {
    /// As the plan makes it as it is written.
    AsHere,
    /// By no rule.
    NoRule,
    Made(ArtefactPlan),
}

/// A target only the other half of a switch's conditionals has a rule for, as
/// the plan states it.
struct OnlyThere {
    /// The target, with how that half makes it as the branch of the switch.
    target: ArtefactPlan,
    /// The switches its rule stands under there.
    guards: Vec<String>,
    /// The build keeps the file there ([`LeftBehind`]).
    kept: bool,
    /// It is phony there.
    phony: bool,
}

/// The target `target` where no rule makes it.
fn with_no_rule(target: &str) -> ArtefactPlan {
    ArtefactPlan { missing_rule: true, ..crate::spec::ArtefactSpec::named(target).into_plan() }
}

/// The target `target` where `make` has no rule for it: one that is phony there has nothing to
/// be done for it, and of any other nothing makes it.
fn without_a_rule(make: &super::makefile::MakeModel, target: &str) -> ArtefactPlan {
    match make.phony.contains(target) {
        true => ArtefactPlan { phony: make.is_phony_by_a_switch(target, None), ..crate::spec::ArtefactSpec::named(target).into_plan() },
        false => with_no_rule(target),
    }
}

/// The targets a run has under `half`, the other value of a switch, that the
/// plan does not name as it is written: those only that half of a conditional has
/// a rule for, and what they are made from. The pattern targets are
/// [`patterns::attach`]'s.
///
/// With `X = false`, `ifeq ($(X),true)` holds the only rule of `extra.txt`. A run
/// given `X=true` makes it, so the plan names it as a target with no rule and,
/// under `X=true`, the rule there is. A target the plan's own rules make by a
/// pattern, and that half by a rule of its own, is stated as each makes it.
#[allow(clippy::too_many_arguments)]
fn targets_only_there(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    robot_prefix: &str,
    half: &OtherHalf,
    artefacts: &[ArtefactPlan],
    prerequisites: &[ArtefactPlan],
    imports: &[ImportPlan],
    merged_import: Option<&str>,
) -> Vec<OnlyThere> {
    use crate::plan::listing::of_any_reading;
    let alt = &half.repo.make;
    let mut out = Vec::new();
    if !half.described {
        return out;
    }
    let named = |target: &String| make.rules.contains_key(target) || super::makefile::declares_about_targets(target);
    // A file it says there that the build keeps, or that is on the way to others, is told from
    // the rest by its name.
    let said_here = make.names_said_of();
    let says_of_another = || alt.names_said_of().iter().any(|name| !said_here.contains(name) && !make.rules.contains_key(name));
    if !alt.rules.keys().all(|target| named(target) || alt.is_left_out(target)) || says_of_another() {
        let mut planned: std::collections::HashSet<String> =
            artefacts.iter().chain(prerequisites).map(|a| of_any_reading(&a.target)).collect();
        // What owlmake makes by its own engines has no target under either value.
        planned.extend(native_mirror_targets(make, imports));
        planned.extend(native_patterns(repo, make));
        planned.extend(native_import_targets(make, imports, merged_import));
        let patterned = half.patterns();
        let (there, _) = plan_prerequisites(&half.repo, alt, robot_prefix, artefacts, imports, merged_import, patterned);
        for target in there.into_iter().filter(|t| !planned.contains(&of_any_reading(&t.target))) {
            let target = half.as_stated(target, robot_prefix);
            let mut stated = plan_rule(repo, make, robot_prefix, &target.target, false)
                .unwrap_or_else(|| without_a_rule(make, &target.target));
            let same_kind = made_by_a_pattern(make, &target.target) == made_by_a_pattern(alt, &target.target);
            let alike = built_alike(&stated, &target) && stated.intermediate == target.intermediate && same_kind;
            let mut guards = alt.rule_for(&target.target).map(|(rule, _)| rule.guards.clone()).unwrap_or_default();
            match stated.missing_rule || !alike {
                true => stated.branches.push(half.branch_of(&half.beside_its_own_rule(target))),
                // The switch has no part in one that is made alike in both.
                false => guards.clear(),
            }
            out.push(half.only_there(stated, guards));
        }
    }
    // A name that no rule makes is the switch's to say something of where a line has it phony
    // under one of the values: there it is made by doing nothing, and here it is a file.
    let is_a_part = |name: &str| name.starts_with("mirror-") && ![make, alt].iter().any(|m| is_a_target_of_its_own(m, name));
    let has_no_rule = |name: &&String| {
        !is_a_part(name) && !crate::plan::is_pattern(name) && [make, alt].iter().all(|m| m.rule_for(name).is_none())
    };
    let mut names: Vec<&String> = make.phony.symmetric_difference(&alt.phony).filter(has_no_rule).collect();
    let stated = |name: &String| artefacts.iter().chain(prerequisites).chain(out.iter().map(|t| &t.target)).any(|a| a.target == *name);
    names.retain(|name| !stated(name));
    names.sort();
    for name in names {
        let mut stated = without_a_rule(make, name);
        stated.branches.push(half.branch_of(&without_a_rule(alt, name)));
        out.push(half.only_there(stated, Vec::new()));
    }
    out
}

impl OtherHalf {
    /// `repo`, the repository resolved under the `values` of switches, where the
    /// plan is written from `make`.
    fn of(make: &MakeModel, values: SwitchValues, mut repo: OdkRepo) -> OtherHalf {
        let named = make.rules.keys().chain(&make.phony).filter(|name| is_a_target_of_its_own(make, name));
        repo.make.mirrors_made_of.extend(named.cloned());
        let fetches_one = |name: &&String| name.starts_with("mirror-") && !is_a_target_of_its_own(make, name);
        repo.make.parts_of_mirrors = make.rules.keys().chain(&make.phony).filter(fetches_one).cloned().collect();
        let there = &repo.make;
        let described = there.uncarried.borrow().is_subset(&make.uncarried.borrow())
            && there.unknown_functions.borrow().is_subset(&make.unknown_functions.borrow());
        let runs = make.plan_captures();
        // One that runs the same text prints something else where it is given what
        // another prints that is not the same.
        let mut names: std::collections::HashSet<String> = Default::default();
        let mut captures = Vec::new();
        for (name, capture) in there.plan_captures() {
            let of_another = |text: &String| crate::plan::step::capture_refs(text).iter().any(|name| names.contains(*name));
            if !runs.contains(&(name.clone(), capture.clone())) || capture.texts().any(of_another) {
                captures.push((name.clone(), capture.shown()));
                names.insert(name);
            }
        }
        OtherHalf {
            changed: changed_variables(make, there, &values, &names),
            values,
            written: make.cond_vars.keys().filter(|flag| make.has_on(flag)).cloned().collect(),
            repo,
            patterns: Default::default(),
            guarded: Vec::new(),
            gone: Default::default(),
            alike: Vec::new(),
            described,
            captures,
            goal: Default::default(),
            left_behind: Default::default(),
            more: Default::default(),
        }
    }

    /// Read the pattern targets of this half.
    fn read_patterns(&self, robot_prefix: &str) {
        self.patterns.get_or_init(|| pattern_targets_of(&self.repo, &self.repo.make, robot_prefix));
    }

    /// The pattern targets of this half, where they were read.
    fn patterns(&self) -> &[Patterned] {
        self.patterns.get().map_or(&[], Vec::as_slice)
    }

    /// The values this half is under, as a command line gives them.
    fn shown(&self) -> String {
        self.values.iter().map(|(flag, value)| format!("{flag}={value}")).collect::<Vec<_>>().join(" ")
    }

    /// Whether this half turns a switch on that the plan is written with off.
    fn turns_one_on(&self) -> bool {
        self.values.iter().any(|(flag, value)| self.repo.make.turned_on(flag, value))
    }

    /// Whether a switch is on in this half: as it gives it, and any other as the
    /// plan is written, which is what a branch of that switch is not under.
    fn has_on(&self, flag: &str) -> bool {
        self.values.get(flag).map_or_else(|| self.written.contains(flag), |value| self.repo.make.turned_on(flag, value))
    }

    /// The branch of `a` that the plan has a run of this half take.
    fn chosen<'a>(&self, a: &'a ArtefactPlan) -> Option<&'a crate::plan::Branch> {
        crate::plan::chosen_by_switches(&a.branches, |branch| &branch.of, &|flag| self.has_on(flag))
    }

    /// `a` as the plan has a run of this half make it.
    fn as_the_plan_says(&self, a: &ArtefactPlan) -> ArtefactPlan {
        let mut taken = a.clone();
        if let Some(branch) = self.chosen(a).cloned() {
            taken.take(branch);
        }
        taken
    }

    /// Whether the rules that make the mirror of `id` are here those `make` has, and name
    /// nothing that is another here.
    fn makes_the_mirror_alike(&self, make: &MakeModel, id: &str) -> bool {
        let alt = &self.repo.make;
        let is_alike = |name: &String| match (make.rule_for(name), alt.rule_for(name)) {
            (None, None) => true,
            (Some((rule, stem)), Some((there, stem_there))) => {
                stem.is_some() == stem_there.is_some()
                    && (&rule.prereqs, &rule.order_only, &rule.recipe) == (&there.prereqs, &there.order_only, &there.recipe)
                    && !names_one_of(rule, &self.changed)
                    && !self.gives_another_of_its_own(make, name)
            }
            _ => false,
        };
        // A name that no more and no fewer lines give here is needed by the rules that need it
        // as the plan is written, and so is a target of its own or a part of the mirror as there.
        let name = (SaidOf::Named, format!("mirror-{id}"));
        !self.says_more(make).0.contains_key(&name) && [name.1, format!("{}/{id}.owl", mirror_dir(make))].iter().all(is_alike)
    }

    /// Whether the variables this half gives `target` of its own are others than those
    /// `make` gives it, or have another value here.
    fn gives_another_of_its_own(&self, make: &MakeModel, target: &str) -> bool {
        let own = self.repo.make.own_variables(target);
        let commands = self.captures.iter().map(|(name, _)| name.clone()).collect();
        make.own_variables(target) != own || own.values().any(|variable| variable.reads_one_of(&self.changed, &commands))
    }

    /// How this half makes `a`, a target the plan is written with from `make`. One it
    /// builds as the plan does and has on the way to others where the plan does not, or
    /// the other way round, is another target here: under `MIR=false` ODK's
    /// `tmp/stamp-component-x.owl` is a name pattern rules alone give, and no reason to
    /// make `components/x.owl` while it is missing.
    fn makes(&self, make: &MakeModel, robot_prefix: &str, a: &ArtefactPlan) -> There {
        let alt = &self.repo.make;
        let there = self.builds(make, robot_prefix, a);
        // Of a pattern target it is the run's to say, as the run may ask for the name, and
        // a target the repository's file states says itself what it is under each value.
        let said = a.missing_rule || a.target.contains(crate::plan::stems::MARK) || states(&self.repo, &a.target);
        let on_the_way = |target: &str| made_by_a_pattern(alt, target) && !alt.phony.contains(target) && !self.names(target);
        let intermediate = || is_secondary(alt, &a.target) || on_the_way(&a.target);
        match there {
            There::AsHere if !said && intermediate() != a.intermediate => {
                There::Made(ArtefactPlan { intermediate: !a.intermediate, branches: Vec::new(), ..a.clone() })
            }
            there => there,
        }
    }

    /// Whether a rule of this half that is no pattern rule names `target`, as what it makes
    /// or as what it needs. A target the repository's file states has a rule in every half,
    /// and that rule names nothing in one where a pattern target makes the target.
    fn names(&self, target: &str) -> bool {
        use crate::plan::stems::{made_as_stated, spelled_target};
        let by_a_pattern = |ruled: &String| {
            let stated = self.repo.own_targets().iter().find(|t| t.target == *ruled && !t.extends);
            stated.is_some_and(|stated| {
                let here = self.as_the_plan_says(&stated.clone().into_plan());
                let told_by_its_steps = || {
                    let patterns: Vec<ArtefactPlan> =
                        self.patterns().iter().filter_map(|p| spelled_target(&p.target).ok()).collect();
                    made_as_stated(&patterns, &here).is_ok_and(|by| by.is_some())
                };
                here.by_pattern.unwrap_or_else(told_by_its_steps)
            })
        };
        let rules = &self.repo.make.rules;
        let needs = |rule: &super::makefile::Rule| rule.prereqs.iter().chain(&rule.order_only).any(|need| need == target);
        rules.contains_key(target) || rules.iter().any(|(ruled, rule)| needs(rule) && !by_a_pattern(ruled))
    }

    /// How this half builds `a`, whatever it is to the targets made from it.
    fn builds(&self, make: &MakeModel, robot_prefix: &str, a: &ArtefactPlan) -> There {
        let alt = &self.repo.make;
        // `plan_rule` is the same seam ingest used for the branch that was
        // taken, so a branch's steps are built exactly as the recorded ones
        // were and cannot drift from them.
        let planned = || match plan_rule(&self.repo, alt, robot_prefix, &a.target, false) {
            Some(there) => There::Made(self.refused(there, &[])),
            None => match without_a_rule(alt, &a.target) {
                there if there.missing_rule => There::NoRule,
                there => There::Made(there),
            },
        };
        let Some((rule, stem)) = make.rule_for(&a.target) else { return planned() };
        let names_changed = names_one_of(rule, &self.changed);
        let redefined = alt.rule_for(&a.target).is_none_or(|(other, _)| {
            (&other.prereqs, &other.order_only, &other.recipe) != (&rule.prereqs, &rule.order_only, &rule.recipe)
        });
        let given_another = self.gives_another_of_its_own(make, &a.target)
            || alt.phony.contains(&a.target) != make.phony.contains(&a.target);
        if !rule.guards.iter().any(|g| self.values.contains_key(g)) && !names_changed && !redefined && !given_another {
            return There::AsHere;
        }
        // A rule of the target's own and a pattern rule with the same recipe build it
        // alike, and are not the same where what it needs is not there.
        let same_kind = stem.is_some() == made_by_a_pattern(alt, &a.target);
        let alike = |there: &ArtefactPlan| built_alike(there, a) && there.missing_rule == a.missing_rule && same_kind;
        let there = match planned() {
            // The same text for both may stand for what another command prints.
            There::Made(there) if !alike(&there) => there,
            There::NoRule if !a.missing_rule => return There::NoRule,
            _ => return There::AsHere,
        };
        // Nor is it another of a name that a pattern rule both values have
        // makes: which of a value's pattern rules makes a name is told, for
        // the files there are, when it is made.
        let same = |there: &ArtefactPlan| built_alike(there, a) && self.commands_of_its_own(there).is_empty();
        let by_a_pattern = stem.is_some() && !alt.rules.contains_key(&a.target);
        let by = |(rule, stem)| plan_rule_by(&self.repo, alt, robot_prefix, &a.target, false, Some((rule, Some(stem))));
        if by_a_pattern && alt.pattern_rules_that_may_make(&a.target).into_iter().filter_map(by).any(|t| same(&t)) {
            return There::AsHere;
        }
        There::Made(there)
    }

    /// `planned`, how this half makes a target, or the target refused where the
    /// plan cannot say how: for what planning it asks for that no plan states, and
    /// for what [`OtherHalf::refused`] finds.
    fn as_stated(&self, planned: ArtefactPlan, robot_prefix: &str) -> ArtefactPlan {
        let make = &self.repo.make;
        let before = (make.uncarried.take(), make.unknown_functions.take());
        let _ = plan_rule(&self.repo, make, robot_prefix, &planned.target, false);
        let asked = (make.uncarried.take(), make.unknown_functions.take());
        let mut why: Vec<String> = asked.0.iter().cloned().collect();
        why.extend(asked.1.iter().map(|f| format!("it calls `{f}`, a function owlmake does not implement")));
        make.uncarried.borrow_mut().extend(before.0.into_iter().chain(asked.0));
        make.unknown_functions.borrow_mut().extend(before.1.into_iter().chain(asked.1));
        self.refused(planned, &why)
    }

    /// The commands `planned` uses the output of that a build runs once, as it starts, in
    /// this half alone.
    fn commands_of_its_own(&self, planned: &ArtefactPlan) -> Vec<&str> {
        let mut taken: Vec<String> = Vec::new();
        let _ = crate::spec::rewrite_step_strings(&planned.steps, &mut |_, _, text| {
            taken.extend(crate::plan::step::capture_refs(text).into_iter().map(str::to_string));
            Ok(None)
        });
        self.captures.iter().filter(|(name, _)| taken.contains(name)).map(|(_, command)| command.as_str()).collect()
    }

    /// `planned`, refused for each reason of `why` and for each command it uses
    /// the output of that a build runs once, as it starts, in this half alone. It
    /// needs what it does, which says whether it has to be made at all.
    fn refused(&self, planned: ArtefactPlan, why: &[String]) -> ArtefactPlan {
        let mut why = why.to_vec();
        why.extend(self.commands_of_its_own(&planned).into_iter().map(|command| {
            format!("it uses what `{command}` prints, a command run once, as a build starts, under that value alone")
        }));
        if why.is_empty() {
            return planned;
        }
        let message = format!(
            "how `{}` makes `{}` cannot be stated in the plan: {}",
            self.shown(),
            crate::plan::stems::spelled(&planned.target),
            why.join("; "),
        );
        ArtefactPlan {
            steps: vec![Step::Refused { message }],
            needs: planned.needs,
            order_only: planned.order_only,
            intermediate: planned.intermediate,
            ..crate::spec::ArtefactSpec::named(&planned.target).into_plan()
        }
    }

    /// `target`, planned from this half, with the rule of its own it has here beside the
    /// pattern target that makes it ([`ArtefactPlan::own_rule`]).
    fn beside_its_own_rule(&self, target: ArtefactPlan) -> ArtefactPlan {
        let own_rule = own_rule_beside(&self.repo, &self.repo.make, &target);
        ArtefactPlan { own_rule, ..target }
    }

    /// The run this half is what a build is under.
    fn this_value(&self) -> crate::plan::BranchOf {
        crate::plan::BranchOf::Switches(self.values.clone())
    }

    /// The branch that makes a target as this half does, which `target` says. It
    /// says whether a pattern rule makes it here, until it is known whether its
    /// steps say so themselves ([`say_what_steps_do_not`]).
    fn branch_of(&self, target: &ArtefactPlan) -> crate::plan::Branch {
        let make = &self.repo.make;
        let of_one_name = !target.target.contains(crate::plan::stems::MARK);
        let told = of_one_name && !target.missing_rule && !make.stated.contains(&target.target);
        let by_pattern = told.then(|| made_by_a_pattern(make, &target.target));
        crate::plan::Branch { by_pattern, ..crate::plan::Branch::of(self.this_value(), target) }
    }

    /// What this half exports to the commands of its steps, and the shell its command
    /// lines run in. The plan is refused
    /// for a value no plan states, and for one made of what a command prints that
    /// a build of this half alone runs once, as it starts.
    fn exported(
        &self,
    ) -> Result<(std::collections::BTreeMap<String, crate::plan::Exported>, crate::plan::RecipeShell)> {
        let make = &self.repo.make;
        let asked = make.uncarried.take();
        let (exported, shell) = (make.exported(), make.recipe_shell());
        let texts = |e: &crate::plan::Exported| {
            let commands = e.commands().iter().flat_map(|c| c.texts().cloned());
            commands.chain([e.value().to_string()]).collect::<Vec<_>>()
        };
        for text in exported.values().flat_map(texts) {
            let taken = crate::plan::step::capture_refs(&text);
            for (_, command) in self.captures.iter().filter(|(name, _)| taken.contains(&name.as_str())) {
                make.refuse(format!(
                    "what `{command}` prints in a variable that `{}` exports, a command run once, as a build \
                     starts, under that value alone",
                    self.shown()
                ));
            }
        }
        let refused = refuse_uncarried(make);
        make.uncarried.borrow_mut().extend(asked);
        refused.map(|()| (exported, shell))
    }

    /// The target the plan states as `target`, whose rule in this half stands
    /// under `guards`.
    fn only_there(&self, target: ArtefactPlan, mut guards: Vec<String>) -> OnlyThere {
        let make = &self.repo.make;
        // Where the plan has a rule for it as it is written, no other switch takes
        // that one away.
        guards.retain(|flag| target.missing_rule || self.values.contains_key(flag));
        let phony = make.phony.contains(&target.target);
        OnlyThere { kept: self.leaves(&target.target), phony, guards, target }
    }

    /// Whether this half leaves the file `path` behind ([`LeftBehind`]).
    fn leaves(&self, path: &str) -> bool {
        self.left().keeps(&self.repo.make, path)
    }

    /// How many lines more, or fewer, say each thing of a name here than in `make`, the plan's.
    fn says_more(&self, make: &MakeModel) -> &Statements {
        self.more.get_or_init(|| Statements::between(make, &self.repo.make))
    }

    fn left(&self) -> &LeftBehind {
        self.left_behind.get_or_init(|| LeftBehind::of(&self.repo.make))
    }
}

/// Whether two resolutions of the configuration build a target from the same
/// prerequisites by the same steps over the same input, as a plan writes both. A folder
/// each lists is one listing, whatever number each gave its reading of it.
fn built_alike(a: &ArtefactPlan, b: &ArtefactPlan) -> bool {
    as_written(a) == as_written(b)
}

/// What a target is made from and by which steps, as a plan writes it, for
/// [`built_alike`].
fn as_written(a: &ArtefactPlan) -> serde_json::Value {
    let spec = crate::spec::ArtefactSpec::from_plan(a);
    let from = [&a.needs, &a.order_only];
    let writes = (a.side_effect_only, &a.stdout_file);
    let variables = (&a.own_variables, &a.not_written_as, &a.recipe_variables, &a.stem_values, &spec.if_one_file);
    let mut said = serde_json::json!([from, a.input, spec.steps, a.always, a.phony, writes, variables]);
    crate::plan::listing::canonical(&mut said);
    said
}

/// The variables other `values` of switches change: those `make` and `alt` (the
/// configuration resolved again under them) define differently or only one of
/// them defines, those that hold what one of `commands` prints, which is another
/// command under them, the switches themselves, and every variable whose definition
/// names one of these.
fn changed_variables(
    make: &super::makefile::MakeModel,
    alt: &super::makefile::MakeModel,
    values: &SwitchValues,
    commands: &std::collections::HashSet<String>,
) -> std::collections::HashSet<String> {
    let differs = |name: &&String| {
        let held = || alt.vars.get(*name).is_some_and(|var| super::makefile::holds_one_of(&var.value, commands));
        make.vars.get(*name) != alt.vars.get(*name) || held()
    };
    let mut changed: std::collections::HashSet<String> =
        make.vars.keys().chain(alt.vars.keys()).filter(differs).cloned().collect();
    changed.extend(values.keys().cloned());
    changed.extend(make.reads_other_files(alt).then(|| super::makefile::build_files::NAMED_BY.to_string()));
    // One only the lines read in the one is read by the recipes too in the other.
    changed.extend(make.private.symmetric_difference(&alt.private).cloned());
    // The release version and the day are references to the run's in each, whatever value
    // each gives them.
    let there = alt.inputs();
    changed.extend(make.inputs().into_iter().filter(|(name, input)| there.get(name) != Some(input)).map(|(name, _)| name));
    loop {
        let before = changed.len();
        for (name, var) in make.vars.iter().chain(alt.vars.iter()) {
            if changed.contains(name) {
                continue;
            }
            if super::makefile::may_refer_to(&var.value, &changed) {
                changed.insert(name.clone());
            }
        }
        if changed.len() == before {
            return changed;
        }
    }
}

/// What a bare build makes, as the plan is written: the default goal is the first
/// rule the configuration defines, and what it makes is a list of targets.
struct Goal<'a> {
    targets: &'a [String],
    /// The files of the repository the default goal names.
    files: &'a std::collections::HashSet<String>,
    /// The ontology's id, which names the products of a standard release.
    id: &'a str,
}

impl Goal<'_> {
    /// What a bare build makes under the values of `half`, where that is not `said`,
    /// what the plan says of such a run: `None` where it is. A target of `said` that
    /// a switch keeps the file of, no rule under its value making it, is one the run
    /// leaves out by itself; `fewer` are the readings under some of the values.
    fn under(
        &self,
        half: &OtherHalf,
        fewer: &[&OtherHalf],
        said: &[String],
        artefacts: &[ArtefactPlan],
        prerequisites: &[ArtefactPlan],
    ) -> Option<Vec<String>> {
        let targets = half.goal.get_or_init(|| {
            // The targets as those values have them, with what they release.
            let released = release_candidates(&half.repo, &half.repo.make, self.id);
            let there = artefacts.iter().map(|a| half.as_the_plan_says(a));
            let (artefacts, beside): (Vec<_>, Vec<_>) = there.partition(|a| released.contains(&a.target));
            let prerequisites: Vec<_> =
                prerequisites.iter().map(|a| half.as_the_plan_says(a)).chain(beside).collect();
            default_targets(&half.repo, &half.repo.make, &artefacts, &prerequisites, self.files)
        });
        let kept = |target: &String| fewer.iter().copied().chain([half]).any(|half| half.gone.contains(target));
        let made = said.iter().filter(|target| targets.contains(target) || !kept(target));
        (!made.eq(targets.iter())).then(|| targets.clone())
    }
}

/// What a bare build makes under the other values of the switches, where that
/// differs: `goal` is what it makes under those the plan is written under.
///
/// A rule that sits in a conditional on a switch is not defined under the switch's
/// other value, so the goal there is the rule after it, or the same target by
/// another recipe, with other prerequisites. A goal of one name under both may need
/// one more target there, or one fewer.
fn switch_goals(
    under_other_values: &[OtherHalf],
    goal: &Goal,
    artefacts: &[ArtefactPlan],
    prerequisites: &[ArtefactPlan],
) -> Vec<crate::plan::GoalCase> {
    let mut goals: Vec<crate::plan::GoalCase> = Vec::new();
    for half in under_other_values {
        // What the plan says of such a run already: for several switches, what it
        // says of one of them.
        let said = crate::plan::chosen_by_switches(&goals, |goal| &goal.of, &|flag| half.has_on(flag));
        let said = said.map_or(goal.targets, |goal| goal.targets.as_slice());
        let fewer: Vec<&OtherHalf> = under_other_values
            .iter()
            .filter(|other| other.values.iter().all(|value| half.values.iter().any(|mine| mine == value)))
            .collect();
        if let Some(targets) = goal.under(half, &fewer, said, artefacts, prerequisites) {
            goals.push(crate::plan::GoalCase { of: half.this_value(), targets });
        }
    }
    goals
}

/// What the build exports under other values of the switches than those the plan
/// is written under, which `exported` is what it exports under.
fn switch_exports(
    under_other_values: &[OtherHalf],
    here: crate::plan::Surroundings,
) -> Result<Vec<crate::plan::ExportCase>> {
    use crate::plan::ExportCase;
    let mut cases: Vec<ExportCase> = Vec::new();
    for half in under_other_values.iter().filter(|half| half.described) {
        let (there, its_shell) = half.exported()?;
        // What the cases of fewer switches come to.
        let (mut said, mut said_shell) = (here.0.clone(), here.1);
        for case in crate::plan::answering(&cases, |case| &case.of, &|flag| half.has_on(flag)) {
            for (name, value) in &case.exported {
                match value {
                    Some(value) => said.insert(name.clone(), value.clone()),
                    None => said.remove(name),
                };
            }
            said_shell = case.shell.as_ref().unwrap_or(said_shell);
        }
        if said != there || *said_shell != its_shell {
            let of = half.this_value();
            let differs = ExportCase::between(of.clone(), here, (&there, &its_shell));
            // Nothing differs from the plan as it is written, though it does from
            // what one of the switches alone changes.
            cases.push(differs.unwrap_or(ExportCase { of, exported: Default::default(), shell: None }));
        }
    }
    Ok(cases)
}

/// The variables the conditionals of the configuration test, each with the value a plan
/// states for it ([`MakeModel::tested_value`]).
fn tested_values(make: &MakeModel) -> impl Iterator<Item = (String, String)> + '_ {
    make.cond_vars.keys().filter_map(|name| Some((name.clone(), make.tested_value(name)?)))
}

/// What the variables of the configuration are under other values of the switches
/// than those the plan is written under, from `make`
/// ([`crate::plan::Plan::switch_variables`]).
fn switch_variables(make: &MakeModel, under_other_values: &[OtherHalf]) -> Vec<crate::plan::SwitchVariables> {
    use crate::plan::SwitchVariables;
    // A variable a conditional tests is stated with the value it has there.
    let mut here = make.assigned();
    here.extend(tested_values(make).map(|(name, value)| (name, Some(value))));
    let parameters = make.parameters();
    let inputs_here = make.inputs();
    let mut cases: Vec<SwitchVariables> = Vec::new();
    for half in under_other_values.iter().filter(|half| half.described) {
        let there = &half.repo.make;
        let differs = |name: &String, value: &Option<String>| {
            !half.values.contains_key(name) && here.get(name) != Some(value)
        };
        let decides = |name: &String| {
            !half.values.contains_key(name) && !parameters.get(name).is_some_and(|parameter| parameter.fixed)
        };
        // Of several switches together only what they meet in is planned again, so
        // what the steps under one of them hold is held here too.
        let of_fewer = under_other_values.iter().filter(|other| other.values.iter().all(|v| half.values.iter().any(|w| v == w)));
        let by_steps = of_fewer.flat_map(|other| other.repo.make.held_by_its_steps()).filter(|(name, _)| !there.assigns(name));
        let read_under = there.read_under().iter().map(|(name, value)| (name.clone(), value.clone()));
        let fixed: std::collections::BTreeMap<String, String> =
            by_steps.chain(read_under).filter(|(name, _)| decides(name)).collect();
        // One that is read before it is assigned there has both, and is stated as both.
        let stated = |(name, value): &(String, Option<String>)| differs(name, value) || fixed.contains_key(name);
        // One that is the same variable in both is what the plan states already.
        let another = |name: &str| half.changed.contains(name) || fixed.contains_key(name) || !there.declares_as(make, name);
        let mut assigned: std::collections::BTreeMap<String, Option<String>> =
            there.assigned_among(&another).into_iter().filter(stated).collect();
        // What a conditional of this half tests has another value there where the
        // configuration makes it of the switches of this half (`PAT = $(IMP)`), or
        // assigns it under one of them: another switch, or a variable whose value
        // this half is written under.
        let tested = tested_values(there).map(|(name, value)| (name, Some(value))).filter(|(name, value)| differs(name, value));
        assigned.extend(tested);
        // What the cases of fewer switches come to, of the variables that are no
        // switch of this half.
        let said = crate::plan::answering(&cases, |case| &case.of, &|flag| half.has_on(flag));
        let no_switch = |name: &String| !half.values.contains_key(name);
        let said_assigned: std::collections::BTreeMap<_, _> =
            said.iter().flat_map(|c| c.assigned.clone()).filter(|(name, _)| no_switch(name)).collect();
        let said_fixed: std::collections::BTreeMap<_, _> =
            said.iter().flat_map(|c| c.fixed.clone()).filter(|(name, _)| no_switch(name)).collect();
        let mut inputs = there.inputs();
        inputs.retain(|name, input| inputs_here.get(name) != Some(input));
        let said_inputs: std::collections::BTreeMap<_, _> = said.iter().flat_map(|c| c.inputs.clone()).collect();
        // A switch of this half that the case of another of them gives another value
        // (`PAT = $(IMP)`, in a run that gives `PAT` the value the plan is written under).
        let given_here = |name: &String, value: &str| {
            half.values.get(name).is_some_and(|given| make.turned_on(name, given) != make.turned_on(name, value))
        };
        let undone = said.iter().any(|case| {
            let assigned = case.assigned.iter().filter_map(|(name, value)| Some((name, value.as_ref()?)));
            case.fixed.iter().chain(assigned).any(|(name, value)| given_here(name, value))
        });
        if assigned != said_assigned || fixed != said_fixed || inputs != said_inputs || undone {
            cases.push(SwitchVariables { of: half.this_value(), assigned, fixed, inputs });
        }
    }
    cases
}

/// `mirrors` and `imports`, above, cover what is made from an import's mirror as
/// well as what their switch guards. Every other switch — `PAT`, and each one a
/// repository invents — covers exactly the targets it guards.
///
/// A switch is a variable a conditional tests against a boolean word
/// (`MakeModel::switch_vars`), and its group is the targets whose RECIPE exists
/// only inside that conditional. UBERON's `BRI` is the case: it guards the rules
/// that regenerate the bridges — `tmp/bridges.rules`, `tmp/bridges` and the two
/// externally-curated `bridge/uberon-bridge-to-*.owl` — and under `BRI=false`
/// none of them exists and the committed `bridge/*.owl` are used as they stand.
/// That is "refresh this group or keep it", the same question the mirrors and the
/// imports answer, so it is recorded as the same kind of answer.
///
/// What a target is called decides nothing. A README under `src/patterns/` whose
/// rule stands outside `ifeq ($(PAT),true)` is made under `PAT=false`, and a file
/// of any name whose rule stands inside it is not. Nor is a target covered for
/// being made from one that is: its own rule exists under either value, and
/// makes it again when the kept file is newer than it.
///
/// The default is what the configuration's own value says: UBERON sets
/// `BRI = true`, so an ordinary build regenerates and only a run that says
/// `BRI=false` keeps.
///
/// A switch that guards no target is not recorded — `GH_ACTION` selects between
/// two values of a variable, so there is nothing for a run to pin, and a group
/// with no targets is plan content that does nothing.
///
/// A target whose rule stands under a switch in the other half of its
/// conditionals alone (`guarded_there`, each switch with the target) is of the
/// switch's group, as any other is. All of them join the group the switch has
/// already, where it has one: `ifeq ($(IMP),true)` around a table made from no
/// mirror takes the table's rule away under `IMP=false`, as it does a module's.
fn join_switch_groups(
    make: &super::makefile::MakeModel,
    artefacts: &[ArtefactPlan],
    prerequisites: &[ArtefactPlan],
    guarded_there: &[(String, String)],
    groups: &mut Vec<crate::plan::RefreshGroup>,
) {
    use crate::plan::{Freshness, RefreshGroup};
    for flag in &make.switch_vars {
        let guarded = |a: &ArtefactPlan| {
            make.rule_for(&a.target).is_some_and(|(r, _)| r.guards.iter().any(|g| g == flag))
        };
        let there: Vec<&String> =
            guarded_there.iter().filter(|(by, _)| by == flag).map(|(_, target)| target).collect();
        let planned = artefacts.iter().chain(prerequisites).filter(|a| guarded(a) || there.contains(&&a.target));
        let mut targets: Vec<String> = Vec::new();
        for target in planned.map(|a| &a.target).chain(there.iter().copied()) {
            if !targets.contains(target) {
                targets.push(target.clone());
            }
        }
        if targets.is_empty() {
            continue;
        }
        if let Some(group) = groups.iter_mut().find(|g| &g.flag == flag) {
            targets.retain(|target| !group.targets.contains(target));
            group.targets.extend(targets);
            continue;
        }
        let default = if make.has_on(flag) { Freshness::Rebuild } else { Freshness::Keep };
        groups.push(RefreshGroup { name: crate::plan::switch_group_name(flag), flag: flag.clone(), targets, default });
    }
}

/// The mirrors that no rule makes under `half`, the other value of a switch that is none of the
/// imports', each with the switch. Pattern rules alone make such a mirror, from the name that
/// fetches it (`mirror/%.owl: mirror-%`), and that half says nothing of the name: neither the
/// rule for it nor the line that makes it phony. Where one of the two stands outside the switch
/// the mirror's rule is used, and finds nothing to put in place.
fn mirrors_without_a_name(make: &MakeModel, half: &OtherHalf, imports: &[ImportPlan]) -> Vec<(String, String)> {
    let Some(flag) = half.values.keys().next().filter(|flag| half.values.len() == 1 && !IMPORT_SWITCHES.contains(&flag.as_str())) else {
        return Vec::new();
    };
    let there = &half.repo.make;
    let mirrordir = mirror_dir(make);
    let unnamed = imports.iter().filter(|import| {
        let name = format!("mirror-{}", import.id);
        make.rules.contains_key(&name) && !there.phony.contains(&name) && !there.mentioned_explicitly(&name)
    });
    let mirrors = unnamed.map(|import| format!("{mirrordir}/{}.owl", import.id));
    let by_pattern = mirrors.filter(|mirror| !there.rules.contains_key(mirror) && there.rule_for(mirror).is_some());
    by_pattern.map(|mirror| (flag.clone(), mirror)).collect()
}

/// The switches that say whether owlmake's import engine runs: for the modules,
/// and for the mirrors they are cut from.
pub(super) const IMPORT_SWITCHES: [&str; 2] = ["IMP", "MIR"];

/// The switch that says whether owlmake's pattern engine runs.
const PATTERN_SWITCHES: [&str; 1] = ["PAT"];

/// The repo's `owl:imports` catalog for a configuration that does not name one:
/// `catalog-v001.xml` in the ontology directory, the catalog an ontology
/// command reads beside the document it is given when it is told of none.
/// Named whether or not the tree holds it, so a catalog added after the plan
/// was written is read by the next build; a build that finds none there
/// resolves imports as it does with no catalog.
pub(super) use crate::plan::CONVENTIONAL_CATALOG;

/// The query the ODK runs over the COMMITTED `definitions.owl` to seed the
/// import when patterns are not regenerated (`PAT=false`).
///
/// Read from the rule that branch defines for `$(TMPDIR)/all_pattern_terms.txt`
/// — the else half of `ifeq ($(PAT),true)`, which ingest's own parse (every flag
/// TRUE) never sees. `alt` is the configuration as it stands with pattern generation
/// switched off.
fn cached_pattern_seed_query(alt: &MakeModel) -> Option<String> {
    let tmpdir = {
        let d = alt.expand("$(TMPDIR)").trim().to_string();
        if d.is_empty() { "tmp".to_string() } else { d }
    };
    let seed_terms = format!("{tmpdir}/all_pattern_terms.txt");
    let rule = alt.rules.get(&seed_terms)?;
    // `$(ROBOT) query --use-graphs true -f csv -i $< --query $(SPARQLDIR)/terms.sparql $@`
    let autos = Autos::of_a_recipe();
    for line in &rule.recipe {
        let expanded = alt.line_words(line, &autos, &seed_terms);
        let toks: Vec<&str> = expanded.split_whitespace().collect();
        if let Some(i) = toks.iter().position(|t| *t == "--query" || *t == "-q") {
            if let Some(q) = toks.get(i + 1) {
                return Some(q.to_string());
            }
        }
    }
    None
}

/// The pattern directory of a build that runs the DOSDP pipeline, which is a
/// build with a rule for `<pattern directory>/definitions.owl`. A build without
/// one generates no pattern products, whatever the repository holds on disk.
fn pattern_pipeline_dir(make: &super::makefile::MakeModel) -> Option<String> {
    let dir = make.expand("$(PATTERNDIR)");
    let dir = match dir.trim() {
        "" => "../patterns",
        d => d,
    };
    make.rules.contains_key(&format!("{dir}/definitions.owl")).then(|| dir.to_string())
}

/// The DOSDP pattern set, each template and each table stated as the pattern
/// that names it: which files there are, and whether there are any, is read
/// when the plan is resolved.
///
/// `patterns` is what gets BUILT — a template paired with a data table, which is
/// ODK's `DOSDP_PATTERN_NAMES_DEFAULT = $(patsubst %.tsv,%,$(notdir $(wildcard
/// $(PATTERNDIR)/data/default/*.tsv)))`. `templates` is every YAML in the pattern
/// directory, which is a SUPERSET: `dosdp validate` covers templates that have no
/// data yet, and recording only the paired set would let validation check a
/// subset while reporting success.
fn plan_dosdp(
    dir: &std::path::Path,
    pattern_dir: &str,
    make: Option<&super::makefile::MakeModel>,
    edit_file: Option<&str>,
    cached_seed_query: Option<String>,
    ontbase: &str,
    version: &str,
) -> crate::spec::DosdpSpec {
    use crate::spec::{DosdpPattern, DosdpSpec};
    let root = dir.join(pattern_dir);
    let tpl_dir = root.join("dosdp-patterns");
    let data_dir = root.join("data").join("default");
    let rel = |p: &std::path::Path| -> String {
        p.strip_prefix(dir).unwrap_or(p).to_string_lossy().replace('\\', "/")
    };
    // Which files there are is read when the plan is resolved: one stand-in
    // name takes the place of the names each pattern will give.
    let mut readings = 0usize;
    let mut stand_in = |pattern: &str| {
        readings += 1;
        let reading = make.map_or(readings, |m| m.next_reading());
        crate::plan::Each::of(pattern, &[]).stand_in(reading)
    };
    // Every pattern file `prototype` reads from the directory.
    let templates: Vec<String> =
        ["yaml", "yml"].iter().map(|ext| stand_in(&format!("{}/*.{ext}", rel(&tpl_dir)))).collect();

    // The data directories the generator is run over, in the order
    // `definitions.owl` merges them, each with the options of ITS invocation. A
    // repo with no `definitions.owl` rule to read has the stock single pipeline
    // over `data/default`.
    let pipelines = make
        .map(|m| dosdp_pipelines(m, dir, pattern_dir, edit_file))
        .filter(|p: &Vec<(std::path::PathBuf, DosdpGenerateOptions)>| !p.is_empty())
        .unwrap_or_else(|| vec![(data_dir.clone(), DosdpGenerateOptions::standard(edit_file))]);

    // One module for each table of a data directory, under the table's name,
    // from the template of that name.
    let mut patterns: Vec<DosdpPattern> = Vec::new();
    for (data_dir, opts) in &pipelines {
        let data = stand_in(&format!("{}/*.tsv", rel(data_dir)));
        let Some(name) = data.rsplit('/').next().and_then(|file| file.strip_suffix(".tsv")) else { continue };
        patterns.push(DosdpPattern {
            name: name.to_string(),
            template: format!("{}/{name}.yaml", rel(&tpl_dir)),
            data: data.clone(),
            restrict_axioms: opts.restrict_axioms.clone(),
            restrict_axioms_column: opts.restrict_axioms_column.clone(),
            add_axiom_source_annotation: opts.add_axiom_source_annotation,
            axiom_source_annotation_property: opts.axiom_source_annotation_property.clone(),
            generate_defined_class: opts.generate_defined_class,
            obo_prefixes: opts.obo_prefixes,
            prefixes: opts.prefixes.clone(),
            ontology: opts.ontology.clone(),
            needs: opts.needs.clone(),
        });
    }

    let output = rel(&root.join("definitions.owl"));
    let (merged_with, steps) = dosdp_merge_steps(make, pattern_dir, ontbase, version);

    DosdpSpec {
        output,
        cached_seed_query,
        patterns,
        merged_with,
        steps,
        templates,
    }
}

/// The data directories `definitions.owl` is merged from, each paired with the
/// options of the `generate` invocation that fills it.
///
/// Read off the `definitions.owl` rule's own prerequisites — `$(DOSDP_OWL_FILES_*)`,
/// already expanded — rather than off every rule that mentions the generator: a
/// repository may run it for something else entirely (HPO's
/// `tmp/norm_patterns.ofn` is a curation pipeline over `tmp/norm_patterns`), and
/// those products are not part of the release.
fn dosdp_pipelines(
    make: &super::makefile::MakeModel,
    dir: &Path,
    pattern_dir: &str,
    edit_file: Option<&str>,
) -> Vec<(std::path::PathBuf, DosdpGenerateOptions)> {
    let mut out: Vec<(std::path::PathBuf, DosdpGenerateOptions)> = Vec::new();
    let Some(rule) = make.rules.get(&format!("{pattern_dir}/definitions.owl")) else {
        return out;
    };
    for pre in &rule.prereqs {
        for tok in make.expand(pre).split_whitespace() {
            if !tok.ends_with(".ofn") {
                continue;
            }
            let Some(parent) = Path::new(tok).parent() else { continue };
            let data_dir = dir.join(parent);
            if out.iter().any(|(d, _)| d == &data_dir) {
                continue;
            }
            // The options are the ones the rule that WRITES this module passes,
            // and what the module needs is what that rule lists besides the
            // tables of its directory and the templates.
            let opts = make
                .rule_for(tok)
                .map(|(r, _)| DosdpGenerateOptions {
                    needs: module_needs(make, r, &format!("{}/", parent.display()), pattern_dir),
                    ..dosdp_generate_options(make, &[r])
                })
                .unwrap_or_else(|| DosdpGenerateOptions::standard(edit_file));
            out.push((data_dir, opts));
        }
    }
    out
}

/// What the rule that writes a pattern module lists besides the tables of its
/// data directory and their templates: the plan names those already, a table and
/// a template to each module. What is left is what else a module is made from —
/// in the standard build, the preprocessed edit file, and in that of ODK 1.7 every
/// template there is, whether or not a table fills it in.
fn module_needs(
    make: &super::makefile::MakeModel,
    rule: &super::makefile::Rule,
    data_dir: &str,
    pattern_dir: &str,
) -> Vec<String> {
    let templates = format!("{pattern_dir}/dosdp-patterns/");
    let mut needs: Vec<String> = Vec::new();
    for pre in &rule.prereqs {
        for tok in make.expand(pre).split_whitespace() {
            let table = tok.starts_with(data_dir) && tok.ends_with(".tsv");
            let every_template = || {
                crate::plan::listing::marks(tok).iter().any(|mark| mark.each.pattern.starts_with(&templates))
            };
            let template = tok.starts_with(&templates) && !every_template();
            if table || template || needs.iter().any(|n| crate::plan::listing::same_prerequisite(n, tok)) {
                continue;
            }
            needs.push(tok.to_string());
        }
    }
    needs
}

/// What the repo does to the merged per-pattern products, recorded from its
/// `definitions.owl` rule.
///
/// The generator writes one `.ofn` per pattern and the rule merges them; every
/// step AFTER that merge is the repo's own, and the plan has to carry it. OBA's
/// rule inserts `query --update ../sparql/postprocess-definitions.ru` between the
/// merge and the `annotate`s, and the update rewrites ~1,900 definitions.
///
/// The leading `merge` is not recorded: its inputs are `$^`, the products this
/// very step generates, so execution merges what it just built rather than a
/// frozen file list. What else it merges, which the rule lists beside them, is given with
/// the steps, ahead of them ([`crate::spec::DosdpSpec::merged_with`]). The closing `-o definitions.ofn && mv definitions.ofn $@` is
/// not recorded either — writing the output is what the caller does with the
/// model it gets back.
///
/// With no Makefile to read (an edit-only repo), the two IRI stamps are all there
/// is, and they are written into the plan HERE so that execution has one path,
/// not a recorded one and a derived one.
fn dosdp_merge_steps(
    make: Option<&super::makefile::MakeModel>,
    pattern_dir: &str,
    ontbase: &str,
    version: &str,
) -> (Vec<String>, Vec<crate::spec::StepSpec>) {
    use crate::plan::step::{AnnotateSpec, Op, Step};
    let mut merged_with: Vec<String> = Vec::new();
    let recorded = make.and_then(|m| {
        let definitions = format!("{pattern_dir}/definitions.owl");
        let rule = m.rules.get(&definitions)?;
        let robot_prefix = {
            let p = m.expand("$(ROBOT)");
            if p.trim().is_empty() { "robot".to_string() } else { p.trim().to_string() }
        };
        // The opening merge reads `$^`, the products this step generates: one
        // name stands for them in it, and goes with it.
        let mut autos = Autos::of_a_recipe();
        m.with_switches_on(&PATTERN_SWITCHES, &mut autos);
        const PRODUCTS: &str = "products.ofn";
        let is_a_product = |file: &str| file.ends_with(".ofn") && file.starts_with(&format!("{pattern_dir}/data/"));
        let needs: Vec<String> = rule.prereqs.iter().flat_map(|need| m.names_in(need)).collect();
        let others = needs.iter().map(String::as_str).filter(|need| !is_a_product(need));
        autos.set("^", &std::iter::once(PRODUCTS).chain(others).collect::<Vec<_>>().join(" "));
        autos.set("@", &definitions);
        let mut steps: Vec<Step> = Vec::new();
        for line in &rule.recipe {
            let line_steps = m.engine_steps(line, &autos, "the pattern products", &steps, &|line| {
                on_the_engines_ontology(where_tables_are_listed(as_an_engine_takes_them(recorded_steps(line, &robot_prefix))))
            });
            steps.extend(line_steps);
        }
        // The merge the recipe opens with, and the output bookkeeping it closes
        // with, are the caller's business.
        let opening = steps.iter().position(|s| !matches!(s, Step::Op(Op::Prefixes { .. })));
        if let Some(k) = opening.filter(|&k| matches!(steps[k], Step::Op(Op::Merge { .. }))) {
            if let Step::Op(Op::Merge { inputs, .. }) = steps.remove(k) {
                merged_with = inputs.into_iter().filter(|file| file != PRODUCTS && !is_a_product(file)).collect();
            }
        }
        while matches!(steps.last(), Some(Step::File(_)) | Some(Step::Op(Op::Write { .. }))) {
            steps.pop();
        }
        (!steps.is_empty()).then_some(steps)
    });
    let steps = recorded.unwrap_or_else(|| {
        vec![
            Step::Op(Op::Annotate(AnnotateSpec {
                ontology_iri: Some(format!("{ontbase}/patterns/definitions.owl")),
                ..Default::default()
            })),
            Step::Op(Op::Annotate(AnnotateSpec {
                version_iri: Some(format!(
                    "{ontbase}/releases/{}/patterns/definitions.owl",
                    crate::plan::VERSION_TODAY
                )),
                annotations: vec![(
                    "http://www.w3.org/2002/07/owl#versionInfo".to_string(),
                    version.to_string(),
                )],
                ..Default::default()
            })),
        ]
    });
    (merged_with, steps.iter().map(crate::spec::StepSpec::from_step).collect())
}

/// The pattern-generator options a repo's own `generate` rule passes, read off
/// that recipe. ODK spells them in `dosdp_tools_options` and bakes them into the
/// `$(DOSDP_OWL_FILES_DEFAULT)` recipe, which is where they are unambiguous —
/// already expanded, and attached to the invocation that actually runs.
#[derive(Default)]
struct DosdpGenerateOptions {
    restrict_axioms: Option<String>,
    restrict_axioms_column: Option<String>,
    add_axiom_source_annotation: bool,
    axiom_source_annotation_property: Option<String>,
    generate_defined_class: bool,
    obo_prefixes: bool,
    prefixes: Option<String>,
    ontology: Option<String>,
    /// What the rule lists besides its tables and the templates ([`module_needs`]).
    needs: Vec<String>,
}

impl DosdpGenerateOptions {
    /// The options of the standard pipeline where no rule states them: OBO prefixes,
    /// and the labels of the edit file.
    fn standard(edit_file: Option<&str>) -> DosdpGenerateOptions {
        DosdpGenerateOptions { obo_prefixes: true, ontology: edit_file.map(str::to_string), ..Default::default() }
    }
}

fn dosdp_generate_options(
    make: &super::makefile::MakeModel,
    rules: &[&super::makefile::Rule],
) -> DosdpGenerateOptions {
    let mut out = DosdpGenerateOptions::default();
    let mut rules: Vec<&super::makefile::Rule> = rules.to_vec();
    // Deterministic: `rules` may come from a HashMap, and two rules could both
    // invoke the generator.
    rules.sort_by(|a, b| a.targets.cmp(&b.targets));
    for rule in rules {
        let mut autos = Autos::of_a_recipe();
        make.with_switches_on(&PATTERN_SWITCHES, &mut autos);
        // The standard recipe names the ontology as the first of what its rule lists.
        let listed: Vec<String> = rule.prereqs.iter().map(|p| make.expand(p)).collect();
        autos.set("<", listed.iter().flat_map(|names| names.split_whitespace()).next().unwrap_or(""));
        for line in &rule.recipe {
            let expanded = make.engine_words(line, &autos, "the pattern products");
            if !expanded.contains(" generate") || !expanded.contains("dosdp") {
                continue;
            }
            let toks: Vec<String> = super::robot::tokenize(&expanded);
            let mut it = toks.iter().peekable();
            while let Some(t) = it.next() {
                let (name, inline): (&str, Option<String>) = match t.split_once('=') {
                    Some((n, v)) => (n, Some(v.to_string())),
                    None => (t.as_str(), None),
                };
                let mut value = || {
                    inline.clone().or_else(|| it.next().cloned())
                };
                let truthy = |v: Option<String>| {
                    v.as_deref().map(|s| !matches!(s.to_lowercase().as_str(), "false" | "0")).unwrap_or(true)
                };
                match name {
                    "--restrict-axioms-to" => out.restrict_axioms = value(),
                    "--restrict-axioms-column" => out.restrict_axioms_column = value(),
                    "--add-axiom-source-annotation" => {
                        out.add_axiom_source_annotation = truthy(value())
                    }
                    "--axiom-source-annotation-property" => {
                        out.axiom_source_annotation_property = value()
                    }
                    "--generate-defined-class" => out.generate_defined_class = truthy(value()),
                    "--obo-prefixes" => out.obo_prefixes = truthy(value()),
                    "--prefixes" => out.prefixes = value(),
                    "--ontology" => out.ontology = value(),
                    _ => {}
                }
            }
        }
    }
    out
}

/// The import modules owlmake builds NATIVELY: each `ImportPlan`'s own product,
/// and the merged import. `build_imports_fresh` extracts the ⊥-module over
/// `import_seed` (the committed `*_terms.txt` plus the edit signature plus the
/// DOSDP pattern terms) and applies the recorded `exclude_iri_patterns` — so
/// replaying the `merged_import.owl` recipe as well is a second implementation of
/// the same product, and the one that wins is whichever runs last. Two
/// implementations racing over one artefact is not a build anyone can reason
/// about, so only one of them is kept.
pub(crate) fn native_import_targets(
    make: &super::makefile::MakeModel,
    imports: &[ImportPlan],
    merged_import: Option<&str>,
) -> std::collections::HashSet<String> {
    let mut out: std::collections::HashSet<String> = Default::default();
    let mut add = |t: String| {
        out.insert(t);
    };
    // The per-import `<id>_import.owl` rules stay: they carry the
    // `<id>_terms*.txt` prerequisites into the plan, and dropping the modules
    // orphans those rules, leaving the native build without its term files.
    //
    // The MERGED import does NOT. Its rule is a second implementation of what
    // `build_imports_fresh` already does, and the two do not agree — replaying
    // ECTO's recipe writes a visibly larger module than the seed-driven native
    // build. Excluding it leaves the plan naming a merged import with no target
    // that produces it, and that gap is closed by NAME: `cmd::make::classify` maps
    // the merged import's own path to `all_imports`, so `om make
    // imports/merged_import.owl` runs the native builder and `om make all_imports
    // IMP=true` builds the one product ODK's `$(IMPORT_ROOTS)` names.
    //
    // …EXCEPT where the recipe is not a second implementation but the ONLY one.
    // MONDO extracts its merged import from `mirror/merged.owl` — every mirror
    // merged, then `remove --axioms equivalent --preserve-structure false` — over
    // `merged_terms_combined.txt`. The native builder does neither: it seeds from
    // the committed `*_terms.txt` plus the edit signature, a far wider term set,
    // and never drops the equivalences, so it would write a module several times
    // the size of the one MONDO releases. Only the repo's own recipe expresses
    // that module, so the test is what the rule READS: a merged mirror means the
    // repo builds its module from the whole merged upstream.
    //
    // Determinism caveat: replaying that recipe is byte-stable for a GIVEN set of
    // mirrors, not across refreshes of them. Re-fetch the mirrors and the module
    // comes back with the same content but with its handful of ontology-level
    // `Annotation(dc:source …)` lines in a different order, so a release diff over
    // a mirror refresh shows those lines moving.
    let _ = imports;
    if let Some(m) = merged_import {
        if !reads_merged_mirror(make, m) {
            add(m.to_string());
        }
    }
    out
}

/// Does `target`'s rule read `$(MIRRORDIR)/merged.owl`? — see
/// `native_import_targets`.
fn reads_merged_mirror(make: &super::makefile::MakeModel, target: &str) -> bool {
    let mirrordir = mirror_dir(make);
    let merged = format!("{mirrordir}/merged.owl");
    for name in [target.to_string(), format!("imports/{}", Path::new(target).file_name().and_then(|s| s.to_str()).unwrap_or(target))] {
        if let Some((rule, _)) = make.rule_for(&name) {
            if rule.prereqs.iter().any(|p| p.trim() == merged) {
                return true;
            }
        }
    }
    false
}

/// The repo's mirror directory, spelled ONE way.
///
/// `./mirror` and `mirror` name the same directory, and the plan has to settle on
/// one: a target has a single name, whichever way the build configuration spells its
/// folder.
fn mirror_dir(make: &super::makefile::MakeModel) -> String {
    let d = make.expand("$(MIRRORDIR)");
    let d = d.trim();
    let d = d.strip_prefix("./").unwrap_or(d).trim_end_matches('/');
    if d.is_empty() { "mirror".to_string() } else { d.to_string() }
}

/// The mirror targets the executor serves natively, in the plan's own spelling.
///
/// A mirror is `ImportPlan::source` plus `ImportPlan::mirror_steps`, so the
/// `mirror-<id>` phony and the `$(MIRRORDIR)/%.owl` copy rule are not recorded as
/// rules of their own — recording them too would be a second implementation of
/// the same thing, and would let a `MIR=false` build re-download every mirror and
/// overwrite the pinned copies.
///
/// They are still PRODUCED, so a rule that names one as a prerequisite is not a
/// gap: `imports/<id>_import.owl: mirror/<id>.owl` is every ODK import rule, and
/// treating that prerequisite as unbuildable would make the whole import chain
/// unrunnable from the plan.
///
/// Only what the build has a way to make is here. A mirror nothing makes is a
/// file ([`ImportPlan::has_no_mirror_rule`]). And `mirror-<id>` names the phony
/// that fetches a mirror, where there is one: a mirror whose own rule writes
/// `mirror/<id>.owl`, from files (EFO's `mirror/mondo.owl:
/// mondo_mirror_version.txt`) or from what a phony of another name downloaded
/// (ECTO's `mirror/go.owl: download-mirror-go`), is asked for by its path alone.
/// The plan tells the two apart by what the steps write, since the steps of a
/// `mirror-<id>` leave a staged copy of that name for the build to install; a name
/// they do not tell of is one the file states (`native_targets`). A `mirror-<id>` that
/// another rule needs is a target of the plan like any other
/// ([`MakeModel::mirrors_others_need`]).
pub(crate) fn native_mirror_targets(
    make: &super::makefile::MakeModel,
    imports: &[ImportPlan],
) -> std::collections::HashSet<String> {
    let mirrordir = mirror_dir(make);
    let mut out = std::collections::HashSet::new();
    for i in imports.iter().filter(|i| !i.has_no_mirror_rule()) {
        let (file, name) = (format!("{mirrordir}/{}.owl", i.id), format!("mirror-{}", i.id));
        let copy = format!("{name}.owl");
        let is_copy = |path: &str| Path::new(path).file_name().is_some_and(|f| f == copy.as_str());
        if is_a_target_of_its_own(make, &name) {
            out.insert(file);
            continue;
        }
        let staged = i.mirror_steps.iter().any(|s| puts_file(s, &is_copy) || writes_file(s, &is_copy));
        // A rule that has no recipe, and does not need the name, has no part of it.
        let has_no_recipe = make.rule_for(&file).is_some_and(|(rule, _)| rule.recipe.is_empty());
        let is_apart = has_no_recipe && !fetches_by_its_name(make, &file, &name);
        if !is_apart && (staged || make.phony.contains(&name) || make.rule_for(&name).is_some()) {
            out.insert(name);
        }
        out.insert(file);
    }
    out
}

/// Whether the rule of the mirror `file` needs `name`, the one that fetches it.
fn fetches_by_its_name(make: &super::makefile::MakeModel, file: &str, name: &str) -> bool {
    make.rule_for(file).is_some_and(|(rule, stem)| {
        let named = |need: &String| stem.as_ref().map_or_else(|| need.clone(), |stem| stem.names(need, "%")) == name;
        rule.prereqs.iter().chain(&rule.order_only).any(named)
    })
}

/// The pattern products owlmake builds NATIVELY, so they are not plan content.
///
/// owlmake has its own DOSDP engine (`crate::dosdp`) and `PatternsMode` — ODK
/// `PAT` — is the switch that drives it. Ingesting the ODK's rules for these would
/// make the build depend on which side of `ifeq ($(PAT),true)` was parsed rather
/// than on the native option, which is the mirror plumbing's failure mode too.
///
/// Each is named as every path of a plan is: from the ontology directory
/// (`../patterns/definitions.owl`).
pub(crate) fn native_pattern_targets(
    make: &super::makefile::MakeModel,
) -> std::collections::HashSet<String> {
    // A build with no pattern pipeline claims none of its targets. Whether the
    // repository holds a pattern yet decides nothing here: the first one it
    // gains is in the next build.
    let Some(patterndir) = pattern_pipeline_dir(make) else {
        return Default::default();
    };
    let tmpdir = {
        let d = make.expand("$(TMPDIR)");
        let d = d.trim();
        if d.is_empty() { "tmp".to_string() } else { d.to_string() }
    };
    let mut out: std::collections::HashSet<String> = Default::default();
    let mut add = |t: String| {
        out.insert(t);
    };
    add(format!("{patterndir}/definitions.owl"));
    // `pattern.owl` is owlmake's to write natively only while the repo still
    // builds it with the stock rule, a `prototype` expansion over the pattern
    // directory. uPheno OVERRIDES that rule — `merge … remove … reason … reduce
    // … annotate` over a DIFFERENT template directory (`patterns/dosdp-dev`),
    // and outside the `PAT` conditional, so it runs whether or not patterns are
    // regenerated. Claiming it left the plan with no rule for it, and the
    // COMMITTED file shipped as the release artefact: 76 lines out, still
    // carrying the previous release's version IRI.
    let pattern_owl = format!("{patterndir}/pattern.owl");
    let built_by_dosdp = match make.rules.get(&pattern_owl) {
        None => true,
        Some(r) => {
            let autos = Autos::of_a_recipe();
            r.recipe.iter().any(|l| make.line_words(l, &autos, &pattern_owl).contains("dosdp-tools"))
        }
    };
    if built_by_dosdp {
        add(pattern_owl);
    }
    // The pattern half of the import seed, where the build has a rule for it.
    for name in ["pattern_owl_seed.txt", "all_pattern_terms.txt"] {
        let path = format!("{tmpdir}/{name}");
        if make.rules.contains_key(&path) {
            add(path);
        }
    }
    // Any data directory the engine runs the generator over, not a fixed pair
    // of names: `definitions.owl` merges one batch per directory. What another one holds
    // is made by the rules there are for it.
    let folders: Vec<std::path::PathBuf> =
        dosdp_pipelines(make, Path::new(""), &patterndir, None).into_iter().map(|(folder, _)| folder).collect();
    let is_a_batchs = |t: &str| match folders.is_empty() {
        true => t.starts_with(&format!("{patterndir}/data/")),
        false => Path::new(t).parent().is_some_and(|folder| folders.iter().any(|f| f == folder)),
    };
    let data: Vec<String> = make
        .rules
        .keys()
        .filter(|t| is_a_batchs(t) && (t.ends_with(".ofn") || t.ends_with(".txt")))
        .cloned()
        .collect();
    for t in data {
        add(t);
    }
    out
}

/// Walk the prerequisite graph of every artefact and import, and plan each
/// generated file that has a rule of its own — the ODK's `all_robot_plugins`,
/// `tmp/simple_seed.txt`, `subsets/<x>-tags.ofn`, generated SSSOM components, and
/// so on. Discovering and replaying these from the Makefile *during* execution
/// would mean `owlmake.json` did not describe the build it claims to, and would
/// leave a prerequisite that fails to build as a warning the run carries on past
/// — which is how CL comes to ship `cl-simple.owl`/`cl-basic.owl` built without
/// their filter seed.
///
/// Returned in dependency order — deepest first — so executing the list front to
/// back satisfies every dependency before it is needed. Targets that are already
/// artefacts are skipped (they are built by the artefact loop), as are phony
/// targets with no recipe.
fn plan_prerequisites(
    repo: &OdkRepo,
    make: &super::makefile::MakeModel,
    robot_prefix: &str,
    artefacts: &[ArtefactPlan],
    imports: &[ImportPlan],
    merged_import: Option<&str>,
    patterned: &[Patterned],
) -> (Vec<ArtefactPlan>, std::collections::HashSet<String>) {
    use std::collections::HashSet;

    // A target made from each name of a pattern is one target, however many
    // places read the pattern to name it, so what is planned is held by names
    // that say nothing of the reading.
    let is_artefact: HashSet<String> =
        artefacts.iter().map(|a| crate::plan::listing::of_any_reading(&a.target)).collect();
    let mut planned: HashSet<String> = HashSet::new();
    let mut out: Vec<ArtefactPlan> = Vec::new();
    // The names a pattern rule fits and none makes: files, for all the plan says.
    let mut files: HashSet<String> = HashSet::new();
    // A pathological or cyclic graph must not spin: bound total work, and bound
    // recursion depth.
    let mut budget = 4000usize;

    // The ODK's mirror PLUMBING is not plan content. A mirror is `source` plus
    // `mirror_steps`, both recorded on the ImportPlan, and the executor fetches
    // and processes it natively — so the `mirror-<id>` phony, its
    // `$(TMPDIR)/<id>-download.owl`, and the `$(MIRRORDIR)/%.owl` copy rule would
    // be a SECOND implementation of the same thing. Keeping both would let a
    // `MIR=false` build re-download every mirror and overwrite the pinned copies:
    // the native path pins them, replayed rules do not.
    let mut native: HashSet<String> = native_mirror_targets(make, imports);

    native.extend(native_patterns(repo, make));
    native.extend(native_import_targets(make, imports, merged_import));
    let made_here = native.iter().chain(imports.iter().map(|i| &i.output));
    made_here.for_each(|target| refuse_what_a_line_gives(repo, make, robot_prefix, target));

    // Post-order DFS: a target is pushed only after everything it needs.
    fn visit(
        repo: &OdkRepo,
        make: &super::makefile::MakeModel,
        robot_prefix: &str,
        target: &str,
        depth: usize,
        is_artefact: &HashSet<String>,
        native: &HashSet<String>,
        planned: &mut HashSet<String>,
        out: &mut Vec<ArtefactPlan>,
        budget: &mut usize,
        files: &mut HashSet<String>,
        using: &[&super::makefile::Rule],
        patterned: &[Patterned],
    ) {
        // Served natively from the ImportPlan — see the note where `native` is built.
        if native.contains(target) {
            return;
        }
        let one = crate::plan::listing::of_any_reading(target);
        if depth == 0 || *budget == 0 || planned.contains(&one) || is_artefact.contains(&one) {
            if std::env::var("OM_PLAN_DEBUG").is_ok() {
                eprintln!(
                    "plan-skip:  {target}  depth0={} budget0={} already={} artefact={}",
                    depth == 0,
                    *budget == 0,
                    planned.contains(&one),
                    is_artefact.contains(&one)
                );
            }
            return;
        }
        // The rule that plans the target, and the pattern rule in use where one is.
        let (rule, stem, pattern) = match make.rule_for(target) {
            Some((rule, None)) => (rule, None, None),
            // A pattern rule is not used again to make what it needs, so a file a
            // rule reads from another folder (`x-%: cache/x-%`) is no target of
            // the same rule, and one for any name makes nothing a pattern rule needs.
            Some(_) => match make.made_by_patterns_beneath(target, using).into_iter().next() {
                Some((pattern, rule, stem)) => (rule, Some(stem), Some(pattern)),
                None => {
                    files.insert(target.to_string());
                    return;
                }
            },
            None => return,
        };
        *budget -= 1;
        planned.insert(one);
        let prereqs = expanded_prereqs(repo, rule, stem.as_ref(), target);
        // The file of a repository states every target of its own, those pattern
        // rules make among them.
        let stated = stem.is_none() && states(repo, target);
        // The pattern rules in use while what `target` needs is planned: those on
        // the way to it, or the ones that may have made it what its file states. The
        // file states each target that a rule for any name makes.
        let in_use: Vec<&super::makefile::Rule> = match pattern {
            Some(pattern) => using.iter().copied().chain([pattern]).collect(),
            None if stated => {
                let its_own = make.pattern_rules_for(target).into_iter().map(|(rule, _)| rule);
                its_own.chain(make.rules_for_any_name()).collect()
            }
            None => Vec::new(),
        };
        for pre in &prereqs {
            // A name it needs that fits a pattern by its last part and is not
            // stated is a file, as far as its file says.
            if stated && !make.rules.contains_key(pre) && make.fits_by_its_last_part(pre) {
                files.insert(pre.clone());
                continue;
            }
            // A name the configuration spells out is looked for afresh.
            let using = if !stated && make.is_named(pre) { &[][..] } else { &in_use[..] };
            visit(repo, make, robot_prefix, pre, depth - 1, is_artefact, native, planned, out, budget, files, using, patterned);
        }
        // A rule with no recipe still gets an entry. It contributes nothing to
        // RUN — `qc: sparql_test all_reports …` is pure grouping, and its
        // prerequisites have already been visited above — but the plan is the
        // only way to NAME a target now, and one that is not written down cannot
        // be asked for: without the entry `om qc` fails with "no rule to make
        // target" while the four targets it groups are all present.
        let by = stem.is_some().then(|| (rule, stem.clone()));
        let planned_ok = plan_rule_by(repo, make, robot_prefix, target, false, by);
        if std::env::var("OM_PLAN_DEBUG").is_ok() {
            eprintln!(
                "plan-visit: {target}  prereqs={prereqs:?}  plan_rule={}",
                if planned_ok.is_some() { "Some" } else { "None" }
            );
        }
        if let Some(p) = planned_ok {
            // The first of the files one recipe makes, which each of the others needs and
            // no rule lists.
            // A target made from each name of a pattern is named as its own
            // rule names it, however this one's needs read the pattern.
            let ruled = |n: &String| make.ruled_name(n).unwrap_or_else(|| n.clone());
            let mut named: Vec<String> = p.needs.iter().map(ruled).filter(|n| !prereqs.contains(n)).collect();
            // And each goal of the makes its recipe starts that no pattern target makes:
            // the configuration spells the name out, so it is planned under that name.
            let mut makes = Vec::new();
            makes_of(&p.steps, &repo.as_named(), None, &mut makes);
            let refused = |goal: &String| refused_by_a_pattern(repo, make, patterned, goal, &[], &mut HashSet::new());
            named.extend(makes.iter().flat_map(|args| make_goals(args)).filter(|goal| written_out(goal) && refused(goal)));
            // And each other file its recipe makes, where the pattern target of that file
            // refuses to run: a run that needs one has this target to make it.
            if let (Some(pattern), Some(stem)) = (pattern, &stem) {
                let refuses = |of: &&String| {
                    let of = crate::plan::percent_replaced(of, crate::plan::stems::MARK);
                    patterned.iter().any(|p| p.refused && p.target.target == of)
                };
                let beside = pattern.targets.iter().filter(refuses).map(|of| stem.names(of, "%"));
                named.extend(beside.filter(|name| name != target));
            }
            for name in named {
                visit(repo, make, robot_prefix, &name, depth - 1, is_artefact, native, planned, out, budget, files, &[], patterned);
            }
            out.push(p);
        }
    }

    // A mirror rule's own prerequisites are planned too. `mirror-<id>` itself is
    // native plumbing (the import carries it as `mirror_steps`), so the DFS never
    // descends through it — and MONDO's `mirror-ncbigene` needs
    // `../sparql/construct/construct-ncbigene.sparql`, a GENERATED file whose rule
    // (`awk` the ncbigene terms out of `merged_terms_combined.txt` into a query
    // template) is reachable from nowhere else. Without this the plan would record
    // that the mirror reads the file but not how to make it, and the refresh would
    // die on `No such file or directory`. A prerequisite made by a pattern rule is
    // reached no other way at all: OBA's SwissLipids mirror merges five
    // `tmp/sl_%.ttl`, each made by one rule from its own query.
    let mirror_prerequisites: Vec<String> = imports
        .iter()
        .flat_map(|i| [format!("mirror-{}", i.id), format!("mirror/{}.owl", i.id)])
        .filter_map(|t| make.rule_for(&t).map(|(r, s)| (t, r, s)))
        .flat_map(|(t, rule, stem)| expanded_prereqs(repo, rule, stem.as_ref(), &t))
        .collect();

    // An artefact and an import module are built by their own pipelines, so of
    // each only what it needs is planned here.
    let roots = artefacts
        .iter()
        .map(|a| a.target.clone())
        .chain(imports.iter().map(|i| i.output.clone()))
        .collect::<Vec<_>>();
    let needed = roots.iter().flat_map(|root| match make.rule_for(root) {
        Some((rule, stem)) => expanded_prereqs(repo, rule, stem.as_ref(), root),
        None => Vec::new(),
    });
    for pre in needed.collect::<Vec<_>>().into_iter().chain(mirror_prerequisites) {
        visit(
            repo,
            make,
            robot_prefix,
            &pre,
            64,
            &is_artefact,
            &native,
            &mut planned,
            &mut out,
            &mut budget,
            &mut files,
            &[],
            patterned,
        );
    }

    // Then every other explicit rule the repo defines, so that running one
    // (`om test`, `om sparql_test`, a project's own `greet`) needs only the plan.
    // Without this the plan would describe just the release path, and every other
    // target would become unrunnable the moment the Makefile is deleted — the
    // executor has no second source to fall back on, by design.
    // `.PHONY`, `.PRECIOUS`, `.SECONDARY`, … declare things ABOUT targets; they
    // are not targets themselves, and recording one would produce a plan entry
    // whose "prerequisites" were the phony list. A path that begins with a dot
    // is a target: a rule for `../sparql/terms.sparql` is planned as any other.
    let said_of = make.names_said_of();
    let mut others: Vec<&String> = make
        .rules
        .keys()
        // And each a pattern rule makes that a line gives a variable by name.
        .chain(make.given_variables().filter(|t| !make.rules.contains_key(*t)))
        // Or that `.IGNORE` names.
        .chain(make.ignored_names().filter(|t| !make.rules.contains_key(*t)))
        // Or that a line says is kept or on the way to others.
        .chain(&said_of)
        .filter(|t| !super::makefile::declares_about_targets(t))
        .collect();
    others.sort();
    others.dedup();
    for target in others {
        visit(
            repo,
            make,
            robot_prefix,
            target,
            64,
            &is_artefact,
            &native,
            &mut planned,
            &mut out,
            &mut budget,
            &mut files,
            &[],
            patterned,
        );
    }
    (out, files)
}

/// Build the conventional release plan for a repo that ships only an edit
/// ontology (no Makefile/config): the primary `<id>.owl` is `merge → reason →
/// relax → reduce → annotate`, and `<id>-base.owl` is `merge → reason →
/// remove-external → annotate`, plus the configured exports. An import the edit
/// file declares is read where the catalog says it is, and one that is found
/// nowhere fails the build, so a release is never made without it.
fn build_edit_only(repo: &OdkRepo, only: &[String]) -> Plan {
    use super::robot::{AnnotateSpec, Op, SelectionSpec};

    let id = repo.yaml.id.clone();
    let edit = repo.edit_file.clone().unwrap_or_default();
    // A reference to the plan's `version` field, not a date: see `build`.
    let version = crate::plan::VERSION_REF;
    let ontbase = format!("http://purl.obolibrary.org/obo/{id}");
    let reasoner = repo.yaml.reasoner.clone().unwrap_or_else(|| "ELK".into());

    // Components. The ODK yaml DECLARES them, so that list comes first; the
    // other ontology files of `components/` supplement it, for a repo that
    // ships component files without listing them. The plan states the patterns
    // that name those, less the declared ones, so a component file that is
    // added is in the next build.
    let mut components: Vec<String> = declared_components(repo);
    for (n, ext) in ["obo", "ofn", "owl"].iter().enumerate() {
        let mut each = crate::plan::Each::of(&format!("components/*.{ext}"), &[]);
        each.except = components.iter().filter(|c| each.would_name(c)).cloned().collect();
        components.push(each.stand_in(n + 1));
    }

    // A configuration that uses DOSDP patterns builds `definitions.owl` and
    // merges it into the release, as one of its sources; one that does not
    // generates nothing from a pattern directory it happens to hold.
    let dosdp = repo
        .yaml
        .use_dosdps
        .then(|| {
            let edit = repo.edit_file.as_deref().map(str::trim).filter(|file| !file.is_empty());
            plan_dosdp(&repo.dir, "../patterns", None, edit, None, &ontbase, version)
        });
    if let Some(d) = &dosdp {
        if !d.patterns.is_empty() && !components.contains(&d.output) {
            components.push(d.output.clone());
        }
    }

    let reason = || Op::Reason {
        reasoner: Some(reasoner.clone()),
        equivalent_classes_allowed: Some("asserted-only".into()),
        exclude_tautologies: Some("structural".into()),
        annotate_inferred_axioms: None,
        allow_incoherent: None,
        exclude_external_entities: None,
        exclude_owl_thing: None,
        include_indirect: None,
        dump_unsatisfiable: None,
        remove_redundant_subclass_axioms: None,
        create_new_ontology: None,
        create_new_ontology_with_annotations: None,
        exclude_duplicate_axioms: None,
        axiom_generators: Vec::new(),
        properties: Vec::new(),
    };
    let merge = || Op::plain_merge(components.clone());
    let ann = |art: &str| {
        Op::Annotate(AnnotateSpec {
            ontology_iri: Some(format!("{ontbase}/{art}")),
            version_iri: Some(format!("{ontbase}/releases/{version}/{art}")),
            ..Default::default()
        })
    };
    // The primary `<id>.owl` keeps the bare ontology IRI `obo/<id>.owl`.
    let ann_primary = || {
        Op::Annotate(AnnotateSpec {
            ontology_iri: Some(format!("{ontbase}.owl")),
            version_iri: Some(format!("{ontbase}/releases/{version}/{id}.owl")),
            ..Default::default()
        })
    };

    let full_target = format!("{id}.owl");
    let base_target = format!("{id}-base.owl");

    let matches = |target: &str| -> bool {
        only.is_empty()
            || only.iter().any(|o| {
                target == o || *target == format!("{id}-{o}.owl") || *target == format!("{id}.{o}")
            })
    };

    let mut artefacts: Vec<ArtefactPlan> = Vec::new();

    // Primary / full release.
    artefacts.push(ArtefactPlan {
        target: full_target.clone(),
        input: Some(edit.clone()),
        needs: vec![edit.clone()],
        order_only: vec![],
        steps: vec![
            Step::Op(merge()),
            Step::Op(reason()),
            Step::Op(Op::Relax { include_subclass_of: false }),
            Step::Op(Op::Reduce {
                reasoner: Some(reasoner.clone()),
                include_subproperties: None,
                preserve_annotated_axioms: false,
                named_classes_only: false,
            }),
            Step::Op(ann_primary()),
        ],
        gaps: vec![],
        absent: Vec::new(),
        missing_rule: false,
        side_effect_only: false,
        stdout_file: None,
        made_by: None,
        own_rule: None,
        by_pattern: None,
        always: false,
        phony: false,
        terminal: false,
        not_for: Vec::new(),
        made_with: Vec::new(),
        only_for: None,
        own_variables: Default::default(),
        not_written_as: Default::default(),
        stem_values: Vec::new(),
        if_one_file: Vec::new(),
        recipe_variables: Default::default(),
        intermediate: false,
        // A repo with no build configuration has no conditionals to branch on.
        branches: Vec::new(),
    });

    // Base release: independent of imports' axioms (external axioms removed).
    let base_prefix = format!("http://purl.obolibrary.org/obo/{}_", id.to_uppercase());
    artefacts.push(ArtefactPlan {
        target: base_target.clone(),
        input: Some(edit.clone()),
        needs: vec![edit.clone()],
        order_only: vec![],
        steps: vec![
            Step::Op(merge()),
            Step::Op(reason()),
            Step::Op(Op::Remove(SelectionSpec {
                axioms: vec!["external".into()],
                base_iri: vec![base_prefix],
                trim: Some(false.into()),
                ..Default::default()
            })),
            Step::Op(ann(&base_target)),
        ],
        gaps: vec![],
        absent: Vec::new(),
        missing_rule: false,
        side_effect_only: false,
        stdout_file: None,
        made_by: None,
        own_rule: None,
        by_pattern: None,
        always: false,
        phony: false,
        terminal: false,
        not_for: Vec::new(),
        made_with: Vec::new(),
        only_for: None,
        own_variables: Default::default(),
        not_written_as: Default::default(),
        stem_values: Vec::new(),
        if_one_file: Vec::new(),
        recipe_variables: Default::default(),
        intermediate: false,
        // A repo with no build configuration has no conditionals to branch on.
        branches: Vec::new(),
    });

    // Exports of the primary.
    for fmt in &repo.yaml.export_formats {
        if fmt == "owl" {
            continue;
        }
        let target = format!("{id}.{fmt}");
        artefacts.push(ArtefactPlan {
            target: target.clone(),
            input: Some(full_target.clone()),
        needs: vec![full_target.clone()],
        order_only: vec![],
        steps: vec![Step::Op(Op::Convert { format: Some(fmt.clone()), clean_obo: None, output: None, check: None })],
            gaps: vec![],
            absent: Vec::new(),
            missing_rule: false,
        side_effect_only: false,
            stdout_file: None,
            made_by: None,
            own_rule: None,
            by_pattern: None,
            always: false,
            phony: false,
            terminal: false,
            not_for: Vec::new(),
            made_with: Vec::new(),
            only_for: None,
            own_variables: Default::default(),
            not_written_as: Default::default(),
            stem_values: Vec::new(),
            if_one_file: Vec::new(),
            recipe_variables: Default::default(),
            intermediate: false,
            branches: Vec::new(),
        });
    }

    // `only` restriction: membership of `plan.artefacts` is itself the statement
    // that an artefact is on the release path, so the filter is applied directly
    // rather than recorded per artefact and applied later.
    artefacts.retain(|a| matches(&a.target));

    Plan {
        // No Makefile was read, so no backtick named a version file: an ODK yaml
        // states its version directly, and `version` below is that literal.
        version_file: None,
        // No Makefile was read, so the repo stated no ODK release here, and no
        // tool version either.
        emulate_odk_version: None,
        // A repo with no Makefile has no conditional rule sets, so it exposes no
        // rebuild switches: an empty list is the honest statement, and
        // `--rebuild <anything>` on it is a hard error rather than a silent no-op.
        refresh_groups: Vec::new(),
        // …and no conditionals either, so no switch can be assigned at all.
        gating_flags: std::collections::BTreeMap::new(),
        switch_words: Default::default(),
        assigned: Default::default(),
        exported: Default::default(),
        exported_cases: Vec::new(),
        run_options: Vec::new(),
        shell: Default::default(),
        switch_variables: Vec::new(),
        assigned_cases: Vec::new(),
        recipe_assignments: Vec::new(),
        default_targets: artefacts.iter().map(|a| a.target.clone()).collect(),
        default_target_cases: Vec::new(),
        stops: Vec::new(),
        phony: Vec::new(),
        // A spec repo states its targets outright; none is reached only through a
        // pattern, so none is a stage file the build throws away.
        transient_targets: Vec::new(),
        listed_on_the_way: Vec::new(),
        transient_target_cases: Vec::new(),
        delete_on_error: false,
        precious: Vec::new(),
        // …and no rule for a name of a shape.
        pattern_targets: Vec::new(),
        captures: Vec::new(),
        parameters: Default::default(),
        // No Makefile means no DOSDP or mirror rules to have been superseded, so
        // nothing here is built by an engine rather than by a recorded rule.
        native_targets: Vec::new(),
        // Never `Some("")`: an empty relative path joins to the ontology
        // DIRECTORY, which exists, so `is_file()` guards downstream would still
        // have been handed a directory to parse.
        edit_file: repo
            .edit_file
            .clone()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        catalog_file: Some(CONVENTIONAL_CATALOG.to_string()),
        emulate_robot_version: None,
        strict: false,
        xml_entities: false,
        dosdp,
        id,
        // A repo that ships only an edit ontology names no version, so it
        // releases under the date of the build unless the run says otherwise.
        version: crate::plan::VERSION_TODAY.to_string(),
        ontology_iri: String::new(),
        use_base_merging: false,
        exclude_iri_patterns: vec![],
        slme_individuals: None,
        // The edit file declares what it imports, and the catalog the plan names
        // says where each is: both are the curator's to edit, and the build
        // reads them when it opens the edit file.
        imports: Vec::new(),
        merged_import: None,
        merged_import_iri: None,
        merged_import_shards: None,
            merged_import_shard_bytes: None,
        variables: std::collections::BTreeMap::new(),
        component_gaps: Vec::new(),
        prerequisites: Vec::new(),
        artefacts,
    }
}

/// Put a plan's targets in the order every plan lists them in: by name.
///
/// Where a target stands decides nothing a build does. A build runs the goals
/// in the order given, each after what it needs, and looks every target up by
/// its name. So the order is one that follows from the targets alone, and two
/// resolutions of one build — from its configuration, from its file — list
/// them alike.
pub(super) fn by_name(targets: &mut [ArtefactPlan]) {
    targets.sort_by(|a, b| a.target.cmp(&b.target));
}

/// Makefile variables whose values are consumed at *execution* time and so must
/// travel with the plan. Empty values are not recorded (they carry no more
/// information than their absence).
pub(crate) const EXEC_VARS: [&str; 5] = [
    // `SRC` is recorded for recipes that still expand `$(SRC)`; the edit file the
    // BUILD reads is `Plan::edit_file`, resolved at ingest.
    "SRC",
    "OTHER_SRC",
    "ROBOT",
    "OBOBASE",
    // Where mirrors live. A hard-coded `mirror/` in the executor would write the
    // downloads of a repo that sets `$(MIRRORDIR)` somewhere its recipes do not
    // look — build configuration decided by a string constant instead of the plan.
    "MIRRORDIR",
];

/// What a recipe line of `rule`, the rule for `target`, reads its prerequisites and
/// its name as.
fn bound_for(repo: &OdkRepo, rule: &super::makefile::Rule, stem: Option<&Stem>, target: &str) -> Autos {
    let listed = listed_prereqs(repo, rule, stem, target);
    Autos::of_rule(target, &listed, &expanded_prereqs(repo, rule, stem, target), stem.or(rule.stem.as_ref()))
}

/// The targets whose recipes make the mirror of the import `id`, in the order they
/// run: `mirror-<id>` and the mirror's own. A `mirror-<id>` that is a target of the
/// plan ([`is_a_target_of_its_own`]) is what the mirror is made from, so its recipe is
/// none of the mirror's.
fn mirror_rules(repo: &OdkRepo, id: &str) -> Vec<String> {
    let (name, file) = (format!("mirror-{id}"), format!("{}/{id}.owl", mirror_dir(&repo.make)));
    // A name that the rule of the mirror does not need fetches nothing for it.
    let is_apart = || repo.make.rule_for(&file).is_some() && !fetched_by_name(repo, id);
    match is_a_target_of_its_own(&repo.make, &name) || is_apart() {
        true => vec![file],
        false => vec![name, file],
    }
}

/// Whether `name`, a `mirror-<id>`, is a target of the plan and no part of the
/// mirror's own steps: where another rule needs it too
/// ([`MakeModel::mirrors_others_need`]), where the mirror's own rule has steps to make
/// it from what the name leaves, or none at all, where the recipe of the name writes the mirror
/// and leaves nothing to put in place, and where the repository's file states it, or a
/// mirror made from it. One that is a target as the plan is written is one under every
/// value of the switches ([`OtherHalf::of`]), whether or not it has a rule there, and one
/// that is a part of the mirror's steps is so under each where the mirror's rule alone
/// needs it.
fn is_a_target_of_its_own(make: &MakeModel, name: &str) -> bool {
    if make.mirrors_made_of.contains(name) {
        return true;
    }
    let Some(id) = name.strip_prefix("mirror-") else { return false };
    let its_mirror = make.rule_for(&format!("{}/{id}.owl", mirror_dir(make)));
    // One with no recipe takes the mirror as the recipe of the name leaves it.
    let puts_nothing_in_place = its_mirror.as_ref().is_some_and(|(rule, _)| !installs_staged_mirror(rule));
    let its_mirror_needs_it = || fetches_by_its_name(make, &format!("{}/{id}.owl", mirror_dir(make)), name);
    let is_a_part = || make.parts_of_mirrors.contains(name) && its_mirror_needs_it();
    // One with no rule fetches nothing. The mirror is made by its own rule where the name is
    // phony, and is not made otherwise. A plan file says of the import which it is.
    if make.rule_for(name).is_none() {
        let is_of_a_file = its_mirror.as_ref().is_some_and(|(rule, _)| rule.stated.is_some());
        return !is_of_a_file && its_mirror_needs_it() && !is_a_part();
    }
    make.mirrors_others_need().contains(name)
        || make.stated.contains(name)
        || writes_its_mirror(make, name)
        || (puts_nothing_in_place && !is_a_part())
}

/// Whether the recipe of `name`, a `mirror-<id>`, writes that mirror itself, and not a copy
/// that the mirror's rule puts in place (`tmp/mirror-<id>.owl`).
fn writes_its_mirror(make: &MakeModel, name: &str) -> bool {
    let names = make.names_that_write_mirrors.get_or_init(|| {
        let robot_prefix = make.expand("$(ROBOT)").trim().to_string();
        let staged_in = make.expand("$(TMPDIR)").trim().trim_end_matches('/').to_string();
        let staged_in = if staged_in.is_empty() { "tmp".to_string() } else { staged_in };
        let writes = |(name, rule): (&String, &super::makefile::Rule)| -> Option<String> {
            let id = name.strip_prefix("mirror-").filter(|id| !id.is_empty())?;
            let mut autos = Autos::of_a_recipe();
            autos.set("@", name);
            make.with_switches_on(&IMPORT_SWITCHES, &mut autos);
            let steps = rule.recipe.iter().flat_map(|line| recorded_steps(&make.line_words(line, &autos, name), &robot_prefix));
            let written = crate::build::mirror_writes(&steps.collect::<Vec<Step>>());
            let writes = |file: String| written.iter().any(|path| crate::build::same_path(path, &file));
            let itself = writes(format!("{}/{id}.owl", mirror_dir(make))) && !writes(format!("{staged_in}/{name}.owl"));
            itself.then(|| name.clone())
        };
        make.rules.iter().filter_map(writes).collect()
    });
    names.contains(name)
}

/// The IRI a mirror recipe reads DIRECTLY, if it reads one.
///
/// Most ODK mirror rules download to a file first (`curl … -o mirror/<id>.owl`),
/// and that fetch is recorded as a step. Some read the network straight into a
/// `robot` command instead — MONDO's is `robot convert -I
/// http://purl.obolibrary.org/obo/ncbitaxon/subsets/taxslim.owl` — and there the
/// input is a bare `-I` on a step whose recorded form carries only its output.
/// Recording it as the import's `source` is what `run_mirror_pipeline` already
/// expects ("where there is none, the recipe read the IRI directly … which the
/// plan records as the import's `source`"); leaving it out leaves the executor
/// with a pipeline and nothing to feed it.
fn mirror_input_iri(repo: &OdkRepo, id: &str) -> Option<String> {
    for target in mirror_rules(repo, id) {
        let Some((rule, stem)) = repo.make.rule_for(&target) else { continue };
        let mut autos = bound_for(repo, rule, stem.as_ref(), &target);
        repo.make.with_switches_on(&IMPORT_SWITCHES, &mut autos);
        let what = format!("the mirror of `{id}`");
        let read = |line: &String| repo.make.fixed_address_after(&["-I", "--input-iri"], line, &autos, &target, &what);
        if let Some(iri) = rule.recipe.iter().find_map(read) {
            return Some(iri);
        }
    }
    None
}

/// The files a mirror's rule is made from — see `ImportPlan::mirror_inputs`:
/// those some OTHER rule makes, and those the repository holds.
///
/// The phony `mirror-<id>` prerequisite of `mirror/<id>.owl` is the recipe
/// itself, not an input, but where the name is a target of its own
/// ([`mirror_rules`]). A phony one is among the others, which may write what the mirror is
/// made from (`mirror/envo.owl: download-mirror-envo`), and so is one that leaves no file and
/// has the mirror made in every run (`FORCE:`).
/// A prerequisite no rule makes is a file of the repository whether or not it
/// is there when the plan is written: the build reads it, and whether it is
/// there is a question for the build.
fn mirror_inputs(repo: &OdkRepo, id: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for target in mirror_rules(repo, id) {
        let Some((rule, stem)) = repo.make.rule_for(&target) else { continue };
        // Order-only prerequisites (`| $(TMPDIR)`) are [`mirror_order_only`]'s.
        for p in expanded_prereqs_opt(repo, rule, stem.as_ref(), &target, false) {
            if p.starts_with("mirror-") && !is_a_target_of_its_own(&repo.make, &p) {
                continue;
            }
            if !repo.make.is_left_out(&p) && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// What a mirror's rule needs to be there and is not made from — see
/// `ImportPlan::mirror_order_only`: the order-only prerequisites of `mirror-<id>` and
/// of `mirror/<id>.owl`, whether or not a rule makes them.
fn mirror_order_only(repo: &OdkRepo, id: &str) -> Vec<String> {
    use crate::build::recipe::FileOp;
    let robot_prefix = repo.make.expand("$(ROBOT)").trim().to_string();
    let mirrors = mirror_dir(&repo.make);
    let only_made = |dir: &str| {
        let planned = plan_rule(repo, &repo.make, &robot_prefix, dir, false);
        planned.is_some_and(|a| !a.steps.is_empty() && a.steps.iter().all(|s| matches!(s, Step::File(FileOp::Mkdir { .. }))))
    };
    let mut out: Vec<String> = Vec::new();
    for target in mirror_rules(repo, id) {
        let Some((rule, stem)) = repo.make.rule_for(&target) else { continue };
        let normal = expanded_prereqs_opt(repo, rule, stem.as_ref(), &target, false);
        for p in order_only_of(&expanded_prereqs(repo, rule, stem.as_ref(), &target), &normal) {
            let is_its_name = p == format!("mirror-{id}") && !is_a_target_of_its_own(&repo.make, &p);
            let made_here = is_its_name || (p.trim_end_matches('/') == mirrors && only_made(&p));
            if !made_here && !repo.make.is_left_out(&p) && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Whether the mirror of `id` is an intermediate — see `ImportPlan::mirror_intermediate`.
fn mirror_intermediate(repo: &OdkRepo, id: &str) -> bool {
    let mirror = format!("{}/{id}.owl", mirror_dir(&repo.make));
    let by_pattern = repo.make.rule_for(&mirror).map(|(_, stem)| stem.is_some());
    by_pattern.is_some_and(|by_pattern| is_intermediate(&repo.make, &mirror, by_pattern))
}

/// Whether a run that turns `MIR` off has the rule for the mirror of `id` that `repo` has —
/// see `ImportPlan::mirror_outside_its_switch`. Neither a conditional around its rules nor a
/// recipe that makes it asks for the switch. Where `repo` has the switch off, the rule there
/// is stands for that, and the steps are those its recipe has then.
fn stands_without_mir(repo: &OdkRepo, id: &str) -> bool {
    let make = &repo.make;
    let on = make.has_on("MIR");
    let tests = |name: &str| {
        let (rule, _) = make.rule_for(name)?;
        let in_its_recipe = || rule.recipe.iter().any(|line| line.contains("$(MIR)"));
        Some((on && rule.guards.iter().any(|g| g == "MIR")) || ((on || make.read_as_on("MIR")) && in_its_recipe()))
    };
    tests(&format!("{}/{id}.owl", mirror_dir(make))) == Some(false) && tests(&format!("mirror-{id}")) != Some(true)
}

/// Whether a rule of its own makes the mirror of `id`, by steps that do not name it — see
/// `ImportPlan::mirror_by_its_age`.
fn mirror_by_its_age(repo: &OdkRepo, id: &str) -> bool {
    let mirror = format!("{}/{id}.owl", mirror_dir(&repo.make));
    repo.make.rule_for(&mirror).is_some_and(|(rule, _)| !rule.recipe.is_empty())
        && !fetched_by_a_part_of_it(repo, id)
        && !names_the_mirror(repo, id, &mirror_steps(repo, id))
}

/// Whether the rule for the mirror of `id` makes it from what `mirror-<id>` leaves.
fn fetched_by_name(repo: &OdkRepo, id: &str) -> bool {
    let mirror = format!("{}/{id}.owl", mirror_dir(&repo.make));
    let rule = repo.make.rule_for(&mirror);
    rule.is_some_and(|(rule, stem)| expanded_prereqs(repo, rule, stem.as_ref(), &mirror).contains(&format!("mirror-{id}")))
}

/// Whether `mirror-<id>` fetches the mirror of `id` as a part of its steps, and not as a
/// target of its own that the mirror's rule needs ([`is_a_target_of_its_own`]).
fn fetched_by_a_part_of_it(repo: &OdkRepo, id: &str) -> bool {
    fetched_by_name(repo, id) && !is_a_target_of_its_own(&repo.make, &format!("mirror-{id}"))
}

/// Whether `steps` say that they write the mirror of `id`.
fn names_the_mirror(repo: &OdkRepo, id: &str, steps: &[Step]) -> bool {
    let mirror = format!("{}/{id}.owl", mirror_dir(&repo.make));
    crate::build::mirror_writes(steps).iter().any(|path| crate::build::same_path(path, &mirror))
}

/// Whether pattern rules alone make the mirror of `id`, from files they name — see
/// `ImportPlan::mirror_by_pattern`.
fn mirror_by_pattern(repo: &OdkRepo, id: &str) -> bool {
    let names_a_file = !(mirror_inputs(repo, id).is_empty() && mirror_order_only(repo, id).is_empty());
    let mut rules = mirror_rules(repo, id).into_iter().filter_map(|name| repo.make.rule_for(&name)).peekable();
    names_a_file && rules.peek().is_some() && rules.all(|(_, stem)| stem.is_some())
}

/// Whether making `name` does anything: its rule has a recipe, or the
/// repository's file states steps for it.
fn has_a_recipe(repo: &OdkRepo, name: &str) -> bool {
    repo.make.rule_for(name).is_some_and(|(rule, _)| !rule.recipe.is_empty())
        || repo.own_targets().iter().any(|t| t.target == name && !t.steps.is_empty())
}

/// The rules whose recipes make the mirror of `id`: the mirror's own, and that of the name
/// which fetches it where the mirror's rule needs that and the name is no target of its own
/// ([`is_a_target_of_its_own`]). The recipe of one that is says for itself what it does.
fn rules_of_the_mirror<'a>(repo: &'a OdkRepo, id: &str) -> [Option<&'a super::makefile::Rule>; 2] {
    let mirror = repo.make.rule_for(&format!("{}/{id}.owl", mirror_dir(&repo.make))).map(|(rule, _)| rule);
    let needs_its_name = mirror.is_none() || fetched_by_name(repo, id);
    let name = format!("mirror-{id}");
    let is_a_part = needs_its_name && !is_a_target_of_its_own(&repo.make, &name);
    let name = is_a_part.then(|| repo.make.rule_for(&name)).flatten();
    [mirror, name.map(|(rule, _)| rule)]
}

/// Whether a recipe of the mirror of `id` reads any of `switches`.
fn recipe_asks_for(repo: &OdkRepo, id: &str, switches: &[&str]) -> bool {
    let reads = |line: &String| switches.iter().any(|switch| line.contains(&format!("$({switch})")));
    rules_of_the_mirror(repo, id).into_iter().flatten().any(|rule| rule.recipe.iter().any(reads))
}

/// Whether the recipe of the mirror of `id` reads any of `switches`, or that of the name that
/// fetches it, which may be a target of its own.
fn one_asks_for(repo: &OdkRepo, id: &str, switches: &[&str]) -> bool {
    let reads = |line: &String| switches.iter().any(|switch| line.contains(&format!("$({switch})")));
    let names = [format!("{}/{id}.owl", mirror_dir(&repo.make)), format!("mirror-{id}")];
    names.iter().filter_map(|name| repo.make.rule_for(name)).any(|(rule, _)| rule.recipe.iter().any(reads))
}

/// Whether a recipe of the mirror of `id` tests the switch of the imports — see
/// `ImportPlan::mirror_tests_imports`.
fn mirror_tests_imports(repo: &OdkRepo, id: &str) -> bool {
    recipe_asks_for(repo, id, &["IMP"])
}

/// Whether a recipe of the mirror of `id` tests the switch of the mirrors, and the mirror has
/// its rule whatever that is — see `ImportPlan::mirror_tests_its_switch`.
fn mirror_tests_its_switch(repo: &OdkRepo, id: &str) -> bool {
    let rules = rules_of_the_mirror(repo, id);
    let goes = |rule: &super::makefile::Rule| repo.make.has_on("MIR") && rule.guards.iter().any(|guard| guard == "MIR");
    let stands = rules[0].is_some() && !rules.into_iter().flatten().any(goes);
    stands && rules.into_iter().flatten().any(|rule| rule.recipe.iter().any(|line| line.contains("$(MIR)")))
}

/// Whether `name` is a phony target with a recipe: one that writes a file, if
/// it writes any, under another name.
fn makes_no_file(repo: &OdkRepo, name: &str) -> bool {
    repo.make.phony.contains(name) && has_a_recipe(repo, name)
}

/// Whether a mirror's download is the recipe of a target other than the
/// mirror's own `mirror-<id>`: the mirror is then made from what that target
/// writes, and its own rule fetches nothing.
fn downloaded_by_another_target(repo: &OdkRepo, id: &str) -> bool {
    use crate::build::recipe::FileOp;
    mirror_inputs(repo, id).iter().any(|input| makes_no_file(repo, input))
        && !Step::flattened(&mirror_steps(repo, id)).any(|s| matches!(s, Step::File(FileOp::Fetch { .. })))
}

/// The steps of a custom mirror rule (`mirror-<id>` or `mirror/<id>.owl`), so a
/// plan-only build can still run the project's own mirror script. Empty when the
/// repo has no such rule.
///
/// A mirror rule threads no model between its commands — each names its own
/// `-i`/`-o`, and its downloads write files — so every expanded line is parsed on
/// its own terms and the recorded steps carry the paths the recipe named, rather
/// than being chained into one pipeline that would drop them.
fn mirror_steps(repo: &OdkRepo, id: &str) -> Vec<Step> {
    mirror_steps_without(repo, id, &[])
}

/// [`mirror_steps`], as a run that turns the switches `off` has the recipes, of those that
/// a recipe alone tests.
fn mirror_steps_without(repo: &OdkRepo, id: &str, off: &[&str]) -> Vec<Step> {
    let robot_prefix = repo.make.expand("$(ROBOT)").trim().to_string();
    let mut steps = Vec::new();
    // Whether something of the line before can fail, so that where it ends is stated.
    let mut can_fail = false;
    // `mirror/<id>.owl: mirror-<id>`, so the PREREQUISITE's recipe (the fetch and
    // its post-processing) runs before the target's (compare-and-copy). Both are
    // collected: returning on the first match would record only the copy and drop
    // the fetch entirely.
    for target in mirror_rules(repo, id) {
        let Some((rule, stem)) = repo.make.rule_for(&target) else { continue };
        // Installing the staged mirror — comparing `tmp/mirror-<id>.owl` with
        // `mirror/<id>.owl` and copying it over when they differ — is what
        // owlmake does with every mirror once its steps have run, so a rule that
        // does only that is not a step of the mirror.
        if installs_staged_mirror(rule) && !is_a_target_of_its_own(&repo.make, &format!("mirror-{id}")) {
            continue;
        }
        // With the pattern stem, or MONDO's copy guard
        // `[ -f $(TMPDIR)/mirror-$*.owl ]` would expand to `tmp/mirror-.owl`, a
        // file that never exists — so the test would silently fail and the mirror
        // would never be updated.
        let mut autos = bound_for(repo, rule, stem.as_ref(), &target);
        // Inside a mirror recipe the import switches are on. These steps are
        // recorded as `imports[].mirror_steps`, and the executor reaches them only
        // where the mirrors are fetched again. Their position in the plan already
        // says "this is what refreshing a mirror does", so the recipe's own
        // `if [ $(MIR) = true ] && [ $(IMP) = true ]` guard is asking a question
        // the plan has answered.
        repo.make.with_switches_on(&IMPORT_SWITCHES, &mut autos);
        off.iter().for_each(|switch| autos.set(switch, "false"));
        let as_lines = runs_as_lines(&repo.make, &rule.recipe, &autos, &target, &robot_prefix);
        let stops = repo.make.recipe_shell().stops_at_a_failure();
        for line in &rule.recipe {
            // Parse into OPS, like every other recipe: MONDO's mirror rules are a
            // `curl`, a `robot convert`, a `robot remove --axioms external` and an
            // `mv`, inside an `if [ $(MIR) = true ]` guard — all of which owlmake
            // runs natively. Recording them as opaque shell would make a mirror
            // "custom" in practice as well as in name.
            let line_steps = repo.make.engine_steps(line, &autos, &format!("the mirror of `{id}`"), &steps, &|line| {
                opening_its_own_files(as_an_engine_takes_them(steps_of_line(line, &robot_prefix, as_lines, stops)), line, &robot_prefix)
            });
            if can_fail && !line_steps.is_empty() {
                steps.push(Step::NextLine);
                can_fail = false;
            }
            can_fail |= !line_steps.iter().all(crate::plan::lines::cannot_fail);
            steps.extend(line_steps);
        }
    }
    crate::plan::lines::tidy(&mut steps);
    // A mirror's pipeline opens the file its fetch wrote, so a boundary that
    // opens that same file first is not a step of it.
    let files = steps.iter().take_while(|s| matches!(s, Step::File(_) | Step::NextLine)).count();
    let fetched = steps[..files].iter().rev().find_map(|s| match s {
        Step::File(crate::build::recipe::FileOp::Fetch { dst, .. }) => Some(dst.clone()),
        _ => None,
    });
    if fetched.is_some() && matches!(steps.get(files), Some(Step::Boundary { input, catalog: None }) if *input == fetched) {
        steps.remove(files);
    }
    if fetched.is_none() {
        drop_opening_on_nothing(&mut steps);
    }
    steps
}

/// Whether a rule does nothing but install the staged mirror: compare
/// `$(TMPDIR)/mirror-$*.owl` with its target and copy it over when the two
/// differ. The standard build's `$(MIRRORDIR)/%.owl` rule is exactly that, and so
/// is a repository's own spelling of it with a switch test in front.
fn installs_staged_mirror(rule: &super::makefile::Rule) -> bool {
    let text: String = rule.recipe.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    let staged = "$(TMPDIR)/mirror-$*.owl";
    text.contains(&format!("cmp -s {staged} $@"))
        && text.contains(&format!("cp {staged} $@"))
        && !text.contains("curl ")
        && !text.contains("$(ROBOT)")
}

/// Where the mirror of the import product `p` is fetched from (`ImportPlan::source`).
fn mirror_source(repo: &OdkRepo, p: &super::ImportProduct, obobase: &str) -> String {
    // The standard build has no rule for the mirror of a `no_mirror` product
    // that says nothing of where to fetch it from.
    let no_mirror = p.mirror_type.as_deref() == Some("no_mirror") && p.mirror_from.is_none() && !p.use_base;
    if no_mirror || p.mirror_type.as_deref() == Some("custom") {
        // A custom mirror usually has no single URL, but where its recipe
        // reads one directly the plan must name it — see
        // `mirror_input_iri`.
        mirror_input_iri(repo, &p.id).unwrap_or_else(|| "<custom mirror script>".to_string())
    } else if downloaded_by_another_target(repo, &p.id) {
        // The rule of that target says what is downloaded, and the
        // address the configuration gives is not read for it.
        "<custom mirror script>".to_string()
    } else if let Some(m) = &p.mirror_from {
        m.clone()
    } else if p.use_base {
        // `use_base` mirrors the upstream `-base` product directly (no local
        // base-reduction step needed).
        format!("{obobase}/{0}/{0}-base.owl", p.id)
    } else {
        format!("{obobase}/{}.owl", p.id)
    }
}

/// Where a mirror of the repository's own is fetched from, by what its `steps` download.
fn fetched_source(repo: &OdkRepo, id: &str, steps: &[Step]) -> String {
    use crate::build::recipe::FileOp;
    Step::flattened(steps)
        .find_map(|s| match s {
            Step::File(FileOp::Fetch { url, .. }) => Some(url.clone()),
            _ => None,
        })
        .or_else(|| mirror_input_iri(repo, id))
        .unwrap_or_else(|| "<custom mirror script>".to_string())
}

/// Have `make` hold each switch that the recipe of a mirror tests in one of `halves` alone for
/// one of the engine that makes the mirrors ([`MakeModel::engine_switches`]): a run says
/// whether it is on, though nothing reads it as the plan is written.
///
/// [`MakeModel::engine_switches`]: super::makefile::MakeModel::engine_switches
fn note_the_switches_of_mirrors(make: &super::makefile::MakeModel, halves: &[&OtherHalf], imports: &[ImportPlan]) {
    let tests = |half: &OtherHalf, flag: &str| {
        imports.iter().any(|import| recipe_asks_for(&half.repo, &import.id, &[flag]))
    };
    // Whether a run gives it a value is told where something reads it.
    let is_the_runs = |half: &OtherHalf, flag: &str| {
        half.repo.make.left_to_the_run(flag) && (make.left_to_the_run(flag) || !make.reads_variable(flag))
    };
    for flag in IMPORT_SWITCHES {
        if halves.iter().any(|half| is_the_runs(half, flag) && tests(half, flag)) {
            make.switch_of_the_engines(flag);
        }
    }
}

/// State of each of `imports` whether its mirror has its rule in a run that turns `MIR` off
/// ([`ImportPlan::mirror_outside_its_switch`]), and how a run under other values of the
/// switches makes it, where that is another way than the import says for such a run
/// ([`ImportPlan::mirror_branches`]). `halves` are the configuration read under those
/// values, one of fewer switches before one of more. A mirror whose rule goes with a switch is of that switch's group, which keeps the
/// file, and is stated no case. One the plan has no rule for as it is written is a target
/// like any other where there is one. An import the repository's file states whole says
/// itself what each value makes of it.
fn attach_mirror_branches(
    repo: &OdkRepo,
    halves: &[&OtherHalf],
    obobase: &str,
    imports: &mut [ImportPlan],
) {
    use crate::plan::{chosen_by_switches, MirrorBranch};
    let stated = |i: &ImportPlan| repo.own_imports().iter().any(|own| own.id == i.id && !own.extends);
    let written = |b: &MirrorBranch| {
        let steps: Vec<_> = b.mirror_steps.iter().map(crate::spec::StepSpec::from_step).collect();
        let from = (&b.source, &b.mirror_inputs, &b.mirror_order_only);
        let how = (b.mirror_intermediate, b.mirror_by_its_age, b.mirror_by_pattern, b.mirror_tests_imports, b.mirror_tests_its_switch);
        let mut said = serde_json::json!([from, steps, how]);
        crate::plan::listing::canonical(&mut said);
        said
    };
    // The recipe of any mirror may be the one that reads the switch.
    let reads_mir = repo.make.reads_variable("MIR");
    for import in imports.iter_mut().filter(|i| !stated(i)) {
        import.mirror_outside_its_switch = reads_mir && stands_without_mir(repo, &import.id);
    }
    // Each reading: the values it is of, whether it has a switch on, whether it turns one on
    // that the plan is written with off, and the mirror there, where what the plan says so far
    // may not be it: what it says is a case or the import's own, and in play or not.
    type Reading<'t> = &'t dyn Fn(&ImportPlan, (bool, bool)) -> Option<ImportPlan>;
    let mut state = |values: &SwitchValues, on: &dyn Fn(&str) -> bool, turns_one_on: bool, there: Reading| {
        let of = || crate::plan::BranchOf::Switches(values.clone());
        // Whether such a run makes a mirror by the rule that `b` is of.
        let in_play = |b: &MirrorBranch| {
            !b.has_no_rule()
                && (on("MIR") || !reads_mir || b.mirror_outside_its_switch)
                && (on("IMP") || !b.mirror_tests_imports)
        };
        for import in imports.iter_mut().filter(|i| !stated(i) && !i.has_no_mirror_rule()) {
            let chosen = chosen_by_switches(&import.mirror_branches, |b| &b.of, on).cloned();
            let by_a_case = chosen.is_some();
            let says = chosen.unwrap_or_else(|| import.mirror_as(of()));
            let Some(there) = there(import, (by_a_case, in_play(&says))) else { continue };
            let there = there.mirror_as(of());
            let agrees = match (in_play(&says), in_play(&there)) {
                (true, true) => written(&says) == written(&there),
                (false, false) => true,
                // The group of a switch turned off keeps the mirror whose rule goes with it, but
                // the imports' does not.
                (true, false) => !by_a_case && !turns_one_on && !values.contains_key("IMP"),
                (false, true) => false,
            };
            if !agrees {
                import.mirror_branches.push(there);
            }
        }
    };
    // Whether a run has a switch on that names no value of it, and one that has `half`.
    let by_recipes = repo.make.engine_switches();
    let given = |flag: &str| by_recipes.get(flag).map_or_else(|| repo.make.has_on(flag), |value| repo.make.turned_on(flag, value));
    let on_in = |half: &OtherHalf, flag: &str| match half.values.contains_key(flag) || !by_recipes.contains_key(flag) {
        true => half.has_on(flag),
        false => given(flag),
    };
    let tested: Vec<&str> = IMPORT_SWITCHES.into_iter().filter(|flag| by_recipes.contains_key(*flag)).collect();
    let off_here = IMPORT_SWITCHES.into_iter().filter(|flag| repo.make.reads_variable(flag) && !given(flag));
    let off_here: Vec<&str> = off_here.collect();
    let in_half = |half: &OtherHalf, import: &ImportPlan, (by_a_case, in_play): (bool, bool)| {
        let stands = reads_mir && stands_without_mir(&half.repo, &import.id);
        let is_out = reads_mir && !half.has_on("MIR") && !stands;
        let is_the_same = || {
            !by_a_case
                && stands == import.mirror_outside_its_switch
                && half.makes_the_mirror_alike(&repo.make, &import.id)
                && mirror_intermediate(&half.repo, &import.id) == import.mirror_intermediate
        };
        if (is_out && !in_play) || is_the_same() {
            return None;
        }
        let mut there = mirror_there(half, import, obobase);
        there.mirror_outside_its_switch = stands;
        // The name is a target of the plan or a part of the mirror, and not each under
        // another value.
        let name = format!("mirror-{}", import.id);
        let is_a_part = || native_mirror_targets(&repo.make, std::slice::from_ref(import)).contains(&name);
        let needs_what_has_no_rule = half.repo.make.rule_for(&name).is_none() && fetched_by_name(&half.repo, &import.id);
        if needs_what_has_no_rule && is_a_part() {
            // Nothing makes the name there, so nothing makes the mirror, unless the name is
            // phony: the rule of the mirror is all there is then.
            let file = format!("{}/{}.owl", mirror_dir(&half.repo.make), import.id);
            let by_a_pattern = half.repo.make.rule_for(&file).is_some_and(|(_, stem)| stem.is_some());
            // Where that rule puts in place what the name downloads, the group of the switch says
            // that nothing fetches the mirror.
            let is_fetched = there.mirror_steps.is_empty() && there.source != "<custom mirror script>";
            match half.repo.make.phony.contains(&name) {
                true if is_fetched => {}
                true => there.mirror_inputs.push(name.clone()),
                false if by_a_pattern => return Some(made_by_nothing(&half.repo, &import.id)),
                false => {
                    let message = format!("no rule to make target `{name}`, needed by `{file}`, under `{}`", half.shown());
                    let refused = Step::Refused { message };
                    let has_no_recipe = half.repo.make.rule_for(&file).is_some_and(|(rule, _)| rule.recipe.is_empty());
                    // The name may be that of a file, and a rule without a recipe then leaves the
                    // mirror as it stands.
                    (there.mirror_steps, there.mirror_inputs) = match has_no_recipe {
                        true => {
                            there.source = "<custom mirror script>".to_string();
                            let condition = crate::plan::step::Condition::FileExists(name.clone());
                            (vec![Step::Branch { condition, then_steps: Vec::new(), else_steps: vec![refused] }], vec![name.clone()])
                        }
                        false => (vec![refused], Vec::new()),
                    };
                    return Some(there);
                }
            }
        }
        if there.mirror_inputs.contains(&name) && !there.mirror_steps.is_empty() && is_a_part() {
            there.mirror_steps = vec![Step::Refused {
                message: format!(
                    "under `{}` the mirror of `{}` is made from what `{name}` leaves by a recipe of its own, and \
                     otherwise `{name}` is what fetches it: a plan states the name as one of the two",
                    half.shown(),
                    import.id
                ),
            }];
        }
        Some(there)
    };
    for half in halves {
        state(&half.values, &|flag| on_in(half, flag), half.turns_one_on(), &|import, said| in_half(half, import, said));
        // And for a run that turns on the others that the plan is written with off, where they
        // are read together for nothing else: a recipe that asks for one makes the mirror then.
        let turned_on: Vec<&str> = off_here.iter().copied().filter(|flag| !half.values.contains_key(*flag)).collect();
        let mut values = half.values.clone();
        values.extend(turned_on.iter().map(|flag| (flag.to_string(), "true".to_string())));
        if turned_on.is_empty() || halves.iter().any(|half| half.values == values) {
            continue;
        }
        // One that a conditional tests is read with it on.
        let by_recipes_alone = turned_on.iter().all(|flag| by_recipes.contains_key(*flag));
        let read = (!by_recipes_alone).then(|| Some(OtherHalf::of(&repo.make, values.clone(), repo.half_of_a_run(&values)?)));
        let half = match &read {
            None => *half,
            Some(Some(read)) if read.described => read,
            Some(_) => continue,
        };
        state(&values, &|flag| turned_on.contains(&flag) || on_in(half, flag), true, &|import, said| in_half(half, import, said));
    }
    // A switch that recipes alone test is read as on wherever an engine makes something by
    // one ([`MakeModel::with_switches_on`]), so what a recipe does with it off is read apart.
    let mut without: Vec<Vec<&str>> = tested.iter().map(|flag| vec![*flag]).collect();
    without.extend((tested.len() > 1).then(|| tested.clone()));
    for off in &without {
        let values = |half: Option<&OtherHalf>| -> SwitchValues {
            let of_the_half = half.into_iter().flat_map(|half| half.values.clone());
            off.iter().map(|flag| (flag.to_string(), "false".to_string())).chain(of_the_half).collect()
        };
        let there = |import: &ImportPlan, _: (bool, bool)| {
            if !one_asks_for(repo, &import.id, off) {
                return None;
            }
            let steps = mirror_steps_without(repo, &import.id, off);
            if steps.is_empty() || (Step::say_alone(&steps) && !Step::say_alone(&import.mirror_steps)) {
                return Some(made_by_nothing(repo, &import.id));
            }
            let source = fetched_source(repo, &import.id, &steps);
            Some(ImportPlan {
                mirror_by_its_age: !names_the_mirror(repo, &import.id, &steps) && !fetched_by_a_part_of_it(repo, &import.id),
                mirror_outside_its_switch: import.mirror_outside_its_switch || off.contains(&"MIR"),
                mirror_tests_imports: import.mirror_tests_imports && !off.contains(&"IMP"),
                ..mirror_only(repo, &import.id, source, steps.clone())
            })
        };
        state(&values(None), &|flag| !off.contains(&flag) && given(flag), false, &there);
        // And in a half that the conditionals of another switch select.
        for half in halves.iter().filter(|half| !off.iter().any(|flag| half.values.contains_key(*flag))) {
            let there = |import: &ImportPlan, (_, in_play): (bool, bool)| {
                let stands = reads_mir && stands_without_mir(&half.repo, &import.id);
                if (reads_mir && !half.has_on("MIR") && !stands && !in_play) || !one_asks_for(&half.repo, &import.id, off) {
                    return None;
                }
                let whole = mirror_there(half, import, obobase);
                let steps = mirror_steps_without(&half.repo, &import.id, off);
                let does_nothing = steps.is_empty() || (Step::say_alone(&steps) && !Step::say_alone(&whole.mirror_steps));
                if whole.mirror_steps.is_empty() || does_nothing {
                    return Some(made_by_nothing(&half.repo, &import.id));
                }
                Some(ImportPlan {
                    mirror_by_its_age: !names_the_mirror(&half.repo, &import.id, &steps) && !fetched_by_a_part_of_it(&half.repo, &import.id),
                    mirror_steps: steps,
                    mirror_outside_its_switch: stands || off.contains(&"MIR"),
                    mirror_tests_imports: whole.mirror_tests_imports && !off.contains(&"IMP"),
                    ..whole
                })
            };
            state(&values(Some(*half)), &|flag| !off.contains(&flag) && on_in(half, flag), half.turns_one_on(), &there);
        }
    }
}

/// The mirror of `import` as the configuration `there`, read under other values of the
/// switches, makes it. One it has no rule for is made by no steps and fetched from nowhere, and
/// so is one whose rule gives no recipe and does not name what `mirror-<id>` leaves. One that
/// a rule for any mirror only says something of is made by what the plan says of that rule
/// ([`crate::spec::bind_switches`]).
fn mirror_there(half: &OtherHalf, import: &ImportPlan, obobase: &str) -> ImportPlan {
    let there = &half.repo;
    let id = &import.id;
    let file = format!("{}/{id}.owl", mirror_dir(&there.make));
    let names_it_alone = import.is_mirror_only() && import.mirror_inputs.is_empty();
    let has_a_rule = match there.make.rule_for(&file) {
        Some((rule, _)) => !rule.recipe.is_empty() || made_from_its_name(there, id) || there.make.stated.contains(&file),
        None => names_it_alone && there.make.rule_for(&format!("mirror-{id}")).is_some(),
    };
    // A rule may say what the mirror needs and have no recipe. A name that writes the mirror is
    // among what it needs, and one with no rule makes nothing for it.
    let has_no_recipe = there.make.rule_for(&file).is_some_and(|(rule, _)| rule.recipe.is_empty());
    let has_a_name = there.make.rule_for(&format!("mirror-{id}")).is_some();
    let needs_alone = has_no_recipe && !fetched_by_a_part_of_it(there, id) && (has_a_name || !fetched_by_name(there, id));
    if needs_alone && !has_a_rule {
        let mut mirror = mirror_only(there, id, "<custom mirror script>".to_string(), Vec::new());
        // One that waits for the plugins of the standard build alone is a rule all the same, and
        // says so by the name that installs them.
        if let Some((rule, stem)) = there.make.rule_for(&file).filter(|_| !mirror.mirror_has_no_recipe()) {
            let needs = expanded_prereqs(there, rule, stem.as_ref(), &file).into_iter();
            mirror.mirror_order_only = needs.filter(|p| there.make.phony.contains(p) && there.make.rule_for(p).is_some()).collect();
        }
        return mirror;
    }
    let steps = mirror_steps(there, id);
    let by_a_pattern = there.make.rule_for(&file).is_some_and(|(_, stem)| stem.is_some());
    let is_told_by_the_pattern = Step::say_alone(&steps)
        && !Step::say_alone(&import.mirror_steps)
        && by_a_pattern
        && mirror_intermediate(there, id) == (import.mirror_intermediate || !half.left().keeps(&there.make, &file));
    if !has_a_rule || is_told_by_the_pattern {
        return made_by_nothing(there, id);
    }
    let products = there.yaml.import_group.iter().flat_map(|group| &group.products);
    let made_of_its_name = mirror_inputs(there, id).contains(&format!("mirror-{id}"));
    let source = match products.into_iter().find(|p| p.id == *id) {
        Some(_) if made_of_its_name => "<custom mirror script>".to_string(),
        Some(product) => mirror_source(there, product, obobase),
        None => fetched_source(there, id, &steps),
    };
    mirror_only(there, id, source, steps)
}

/// The mirror of `id` where nothing makes it: no rule, or one that does nothing.
fn made_by_nothing(repo: &OdkRepo, id: &str) -> ImportPlan {
    let nothing = mirror_only(repo, id, "<custom mirror script>".to_string(), Vec::new());
    ImportPlan { mirror_inputs: Vec::new(), mirror_order_only: Vec::new(), ..nothing }
}

/// The mirrors a repository keeps for its own targets, beyond the import
/// products: each is a phony `mirror-<id>` of its own, read from `mirror/<id>.owl`
/// by its rules and made into no module. UBERON has nineteen, feeding its
/// composite pipeline. Each is recorded as an import with `mirror_steps` alone, so
/// the executor fetches, processes and installs it as it does every mirror, and
/// its switch group pins it as it pins theirs. A mirror whose rule is not made from
/// that name is none of them ([`made_from_its_name`]).
fn own_mirrors(repo: &OdkRepo, imports: &[ImportPlan], merged_cached: bool) -> Vec<ImportPlan> {
    let mirrordir = mirror_dir(&repo.make);
    let known = |id: &str| imports.iter().any(|i| i.id == id);
    let mut out: Vec<ImportPlan> = Vec::new();
    // Stated by the repository's file.
    for own in repo.own_imports() {
        if own.output.is_empty() && own.steps.is_empty() && !known(&own.id) {
            out.push(own.clone().into_plan(&repo.dir, &mirrordir, merged_cached));
        }
    }
    // Found in its rules.
    let mut ids: Vec<&str> = repo
        .make
        .phony
        .iter()
        .filter_map(|p| p.strip_prefix("mirror-"))
        .filter(|id| !id.is_empty() && *id != "merged" && !known(id))
        .filter(|id| !out.iter().any(|i| i.id == *id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    for id in ids {
        let steps = mirror_steps(repo, id);
        if steps.is_empty() || !made_from_its_name(repo, id) {
            continue;
        }
        out.push(mirror_only(repo, id, fetched_source(repo, id, &steps), steps));
    }
    out
}

/// Whether the mirror `mirror/<id>.owl` is made from what `mirror-<id>` leaves, or has no
/// rule of its own. One whose rule names no such prerequisite, or needs it made before
/// the mirror and no more (`mirror/%.owl: %.src | mirror-%`), is a file target like any
/// other, and so is the name.
fn made_from_its_name(repo: &OdkRepo, id: &str) -> bool {
    let mirror = format!("{}/{id}.owl", mirror_dir(&repo.make));
    repo.make.rule_for(&mirror).is_none_or(|(rule, stem)| {
        expanded_prereqs_opt(repo, rule, stem.as_ref(), &mirror, false).contains(&format!("mirror-{id}"))
    })
}

/// Whether the module `module` of the import `id` is made from its mirror: the
/// rule for it names the mirror, or a file whose rule does (EFO's
/// `imports/hp_import.owl`, by way of `imports/hp_bot.owl`).
fn cut_from_its_mirror(repo: &OdkRepo, id: &str, module: &str) -> bool {
    let mirror = format!("{}/{id}.owl", mirror_dir(&repo.make));
    let phony = format!("mirror-{id}");
    let mut seen = std::collections::HashSet::new();
    // Each name it is made from, with the pattern rules on the way to it.
    let mut next: Vec<(String, Vec<&super::makefile::Rule>)> = vec![(module.to_string(), Vec::new())];
    while let Some((target, using)) = next.pop() {
        if crate::build::same_path(&target, &mirror) || target == phony {
            return true;
        }
        let by_a_pattern = repo.make.made_by_patterns_beneath(&target, &using).into_iter().next();
        let (rule, stem, using) = match by_a_pattern {
            Some((pattern, rule, stem)) => (rule, Some(stem), using.into_iter().chain([pattern]).collect()),
            None => match repo.make.rule_for(&target) {
                Some((rule, None)) => (rule, None, Vec::new()),
                _ => continue,
            },
        };
        for need in expanded_prereqs(repo, rule, stem.as_ref(), &target) {
            if seen.insert(need.clone()) {
                let using = if repo.make.is_named(&need) { Vec::new() } else { using.clone() };
                next.push((need, using));
            }
        }
    }
    false
}

/// A mirror the build makes by `steps` and makes into no module
/// ([`ImportPlan::is_mirror_only`]).
fn mirror_only(repo: &OdkRepo, id: &str, source: String, steps: Vec<Step>) -> ImportPlan {
    ImportPlan {
        id: id.to_string(),
        source,
        output: String::new(),
        steps: Vec::new(),
        cached: repo.dir.join(format!("{}/{id}.owl", mirror_dir(&repo.make))).exists(),
        absent: None,
        product: None,
        mirror_steps: steps,
        mirror_inputs: mirror_inputs(repo, id),
        mirror_order_only: mirror_order_only(repo, id),
        mirror_intermediate: mirror_intermediate(repo, id),
        mirror_outside_its_switch: false,
        mirror_by_its_age: mirror_by_its_age(repo, id),
        mirror_by_pattern: mirror_by_pattern(repo, id),
        mirror_tests_imports: mirror_tests_imports(repo, id),
        mirror_tests_its_switch: mirror_tests_its_switch(repo, id),
        mirror_branches: Vec::new(),
        by_its_rule: false,
    }
}

/// Whether a recipe line invokes robot at all — as against running a script, a
/// sub-make, or one of the other tools a recipe reaches for.
fn is_robot_line(cmd: &str, robot_prefix: &str) -> bool {
    robot::recipe_prefix(cmd).0.split(['|', ';', '&']).any(|seg| {
        let toks = robot::tokenize(seg);
        !toks.is_empty() && robot::is_robot(&toks, robot_prefix)
    })
}

/// The REMOTE ontology a robot line opens over (`--input-iri` / `-I`), where
/// what it opens over is one ([`opening_robot_input`]).
///
/// Kept apart from [`first_robot_input`] because the two answers are used
/// differently: a file input becomes the rule's `$<` and is resolved to a path,
/// an IRI cannot be and instead opens the line's pipeline as a boundary.
///
/// Recording it is what puts the fetch in the plan: a rule with no prerequisites
/// has no other input, so the line's own IRI is the only thing that says what the
/// pipeline opens over.
pub(super) fn first_robot_iri_input(cmd: &str, robot_prefix: &str) -> Option<String> {
    opening_robot_input(cmd, robot_prefix).filter(|v| v.starts_with("http://") || v.starts_with("https://"))
}

/// The input, a file or an IRI, the first `robot` invocation on this recipe
/// line opens its chain over: that of the chain's first command to name one. A
/// command reads every `--input` before any `--input-iri`, whichever it is
/// given first, so it opens over its first `--input`, or over its first
/// `--input-iri` where it is given no `--input`.
pub(crate) fn opening_robot_input(cmd: &str, robot_prefix: &str) -> Option<String> {
    for seg in robot::recipe_prefix(cmd).0.split(['|', ';', '&']) {
        let toks = robot::tokenize(seg);
        if toks.is_empty() || !robot::is_robot(&toks, robot_prefix) {
            continue;
        }
        // The first `--input-iri` of the command being read.
        let mut iri: Option<String> = None;
        let mut it = toks.iter();
        while let Some(t) = it.next() {
            let (option, value) = match t.split_once('=') {
                Some((option @ ("--input" | "--input-iri"), value)) => (option, Some(value.to_string())),
                _ => (t.as_str(), None),
            };
            match option {
                "-i" | "--input" => {
                    if let Some(file) = value.or_else(|| it.next().cloned()).filter(|v| !v.starts_with('-')) {
                        return Some(file);
                    }
                }
                "-I" | "--input-iri" => {
                    let named = value.or_else(|| it.next().cloned()).filter(|v| !v.starts_with('-'));
                    iri = iri.or(named);
                }
                // The next command: the one before it opens the chain if it
                // names an input.
                _ if iri.is_some() && robot::is_subcommand_token(t) => return iri,
                _ => {}
            }
        }
        return iri;
    }
    None
}

/// The file the first `robot` invocation on this recipe line reads (`-i`/`--input`),
/// which is what opens the pipeline for the rule it belongs to.
///
/// Only a robot command counts — `sed -i` is an in-place edit, not an input — and
/// only a path: a `--input` naming an http(s) IRI loads over the network, and is
/// not a file the executor can thread a model from. That case is
/// [`first_robot_iri_input`].
pub(super) fn first_robot_input(cmd: &str, robot_prefix: &str) -> Option<String> {
    for seg in robot::recipe_prefix(cmd).0.split(['|', ';', '&']) {
        let toks = robot::tokenize(seg);
        // `is_robot` indexes `toks[0]`, and splitting on `&` yields empty segments
        // for the `&&` in `curl … && robot remove …`.
        if toks.is_empty() || !robot::is_robot(&toks, robot_prefix) {
            continue;
        }
        let mut it = toks.iter();
        while let Some(t) = it.next() {
            let v = match t.as_str() {
                "-i" | "--input" => it.next(),
                _ => t.strip_prefix("--input=").map(|_| t),
            };
            let Some(v) = v else { continue };
            let v = v.strip_prefix("--input=").unwrap_or(v);
            if v.starts_with("http://") || v.starts_with("https://") || v.starts_with('-') {
                continue;
            }
            return Some(v.to_string());
        }
    }
    None
}

/// The steps a recipe line contributes to the plan: each command it holds, one that
/// changes no file among them. `cat $<` and `cd $(DIR)` leave nothing behind, and the
/// recipe stops at them where what they name is not there; `true` and `pwd` run, and a dry
/// run prints them.
///
/// A plan describes what a build DOES, so a command that never runs has no business
/// being in one: the half of an `if` that is decided as the plan is written, and what
/// answers for a list with nothing in it to fail.
fn recorded_steps(cmd: &str, robot_prefix: &str) -> Vec<Step> {
    let mut steps = fold_static_branches(robot::parse_recipe_line(cmd, robot_prefix));
    drop_steps(&mut steps, &|_| false);
    steps
}

/// `steps`, of a line of something owlmake builds with an engine of its own, without the
/// commands that only print ([`robot::prints_alone`]): the engine says what it does itself.
fn as_an_engine_takes_them(mut steps: Vec<Step>) -> Vec<Step> {
    drop_steps(&mut steps, &robot::prints_alone);
    steps
}

/// The steps one line of a recipe contributes to the plan, as owlmake's own
/// steps or, where the recipe runs `as_lines` ([`runs_as_lines`]) and the line
/// works on an ontology, as the line it is. So is a line that goes on past a command
/// that fails, where the shell of the recipes `stops` at one: which commands of it
/// that shell comes to is the shell's to say.
fn steps_of_line(line: &str, robot_prefix: &str, as_lines: bool, stops: bool) -> Vec<Step> {
    if stops && robot::goes_on_past_a_failure(line) {
        return vec![robot::whole_line(line)];
    }
    let steps = recorded_steps(line, robot_prefix);
    if as_lines && steps.iter().any(works_on_an_ontology) && steps.iter().all(|s| s.gaps().is_empty()) {
        return vec![robot::whole_line(line)];
    }
    steps
}

/// Whether a step is an ontology command's, on its own or in a command the
/// recipe lets fail or a branch.
fn works_on_an_ontology(step: &Step) -> bool {
    match step {
        Step::Op(_) | Step::Partial { .. } | Step::Boundary { .. } => true,
        Step::OwlmakeCli { name, .. } => crate::build::takes_an_ontology(name),
        Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => steps.iter().any(works_on_an_ontology),
        Step::Branch { then_steps, else_steps, .. } => then_steps.iter().chain(else_steps).any(works_on_an_ontology),
        _ => false,
    }
}

/// Where a command of `target`'s recipe opens over the names of a listing
/// (`robot merge $(patsubst %,-i %,$^)`), have it open over the first of them:
/// it reads the others as its inputs.
fn open_the_first_listed(steps: &mut [Step], target: &str) {
    for step in steps {
        match step {
            Step::Boundary { input: Some(file), .. } => *file = first_prerequisite(file, target),
            Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => open_the_first_listed(steps, target),
            Step::Branch { then_steps, else_steps, .. } => {
                open_the_first_listed(then_steps, target);
                open_the_first_listed(else_steps, target);
            }
            _ => {}
        }
    }
}

/// The first file an ontology command of `step` opens as a step of its own says
/// ([`Step::Boundary`]).
fn first_opened(step: &Step) -> Option<&str> {
    match step {
        Step::Boundary { input, .. } => input.as_deref(),
        Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => steps.iter().find_map(first_opened),
        Step::Branch { then_steps, else_steps, .. } => then_steps.iter().chain(else_steps).find_map(first_opened),
        _ => None,
    }
}

/// The steps of a line of something owlmake builds with an engine of its own —
/// a mirror read from an address, an import module, the pattern products — which
/// gives the line's first command the ontology it works on. An `if` decided as
/// the line was read, or a command that answers for the line's, leaves that
/// command saying which file it opens, and the engine has it open.
fn on_the_engines_ontology(mut steps: Vec<Step>) -> Vec<Step> {
    match steps.first_mut() {
        Some(Step::Boundary { input: Some(_), catalog: None }) => {
            steps.remove(0);
        }
        Some(Step::MayFail(crate::plan::step::Tolerated { steps: list, .. }) | Step::OrElse { steps: list, .. }) => {
            *list = on_the_engines_ontology(std::mem::take(list));
        }
        _ => {}
    }
    steps
}

/// Whether the ontology `steps` have in hand at their end is the one `file` holds: what a
/// command wrote there, wherever it was moved or copied since, with no command after it.
fn holds_the_ontology_in_hand(steps: &[Step], file: &str) -> bool {
    use crate::build::recipe::FileOp;
    use crate::plan::plain_name;
    fn follow(steps: &[Step], held: &mut std::collections::BTreeSet<String>) {
        for step in Step::flattened(steps) {
            match step {
                Step::Op(Op::Write { path }) => {
                    held.insert(plain_name(path).to_string());
                }
                Step::Op(Op::Convert { output, .. }) => {
                    *held = output.iter().map(|path| plain_name(path).to_string()).collect();
                }
                Step::File(op @ (FileOp::Move { src, dst } | FileOp::Copy { src, dst, .. })) => {
                    let is_held = src.iter().any(|file| held.contains(plain_name(file)));
                    if matches!(op, FileOp::Move { .. }) {
                        src.iter().for_each(|file| {
                            held.remove(plain_name(file));
                        });
                    }
                    match is_held {
                        true => held.insert(plain_name(dst).to_string()),
                        false => held.remove(plain_name(dst)),
                    };
                }
                Step::Branch { then_steps, else_steps, .. } => {
                    follow(then_steps, held);
                    follow(else_steps, held);
                }
                step if works_on_an_ontology(step) => held.clear(),
                step => crate::plan::gaps::recipe_outputs(std::slice::from_ref(step)).iter().for_each(|file| {
                    held.remove(plain_name(file));
                }),
            }
        }
    }
    let mut held = Default::default();
    follow(steps, &mut held);
    held.contains(plain_name(file))
}

/// Drop the step that says the template a recipe opens with opens nothing, where
/// the recipe is handed no ontology: there is none for it to start without.
fn drop_opening_on_nothing(steps: &mut Vec<Step>) {
    let Some(at) = steps.iter().position(works_on_an_ontology) else { return };
    let opened = steps[at + 1..].iter().find(|s| !matches!(s, Step::Op(Op::Prefixes { .. })));
    if matches!(steps[at], Step::Boundary { input: None, .. }) && matches!(opened, Some(Step::Op(Op::Template { .. }))) {
        steps.remove(at);
    }
}

/// The steps of the line `line` of a mirror's recipe. A mirror has no input to
/// stand for the file a command reads, so the line's first command says which
/// it opens, as those after it do: a file the repository holds, or one of the
/// files the mirror's rule is made from. An address is stated as the import's
/// source, which the engine has open.
fn opening_its_own_files(steps: Vec<Step>, line: &str, robot_prefix: &str) -> Vec<Step> {
    /// Have the first command of `steps` that works on an ontology open `input`.
    fn open(steps: &mut Vec<Step>, input: String) {
        let Some(at) = steps.iter().position(works_on_an_ontology) else { return };
        match &mut steps[at] {
            Step::MayFail(crate::plan::step::Tolerated { steps: list, .. }) | Step::OrElse { steps: list, .. } => open(list, input),
            _ => steps.insert(at, Step::Boundary { input: Some(input), catalog: None }),
        }
    }
    let is_address = |input: &str| input.starts_with("http://") || input.starts_with("https://");
    if steps.first().and_then(first_opened).is_some_and(is_address) {
        return on_the_engines_ontology(steps);
    }
    let mut steps = steps;
    if opens_its_input(&steps) == Some(false) {
        if let Some(file) = opening_robot_input(line, robot_prefix).filter(|input| !is_address(input)) {
            open(&mut steps, file);
        }
    }
    steps
}

/// Whether the file a recipe's first command opens is stated as the target's
/// input: a file that is there before the recipe runs. An address, the target
/// itself and a name the run computes are opened by the step that names them.
fn opens_as_the_input(file: &str, target: &str) -> bool {
    !file.starts_with("http://")
        && !file.starts_with("https://")
        && file != target
        && crate::plan::step::capture_refs(file).is_empty()
        && crate::plan::param_refs(file).is_empty()
}

/// Whether a recipe's ontology commands run as the lines they are, each in a
/// process of its own that reads its input and writes its output itself. They
/// do when one of them keeps what it says in a file (`robot … 2> err.log`,
/// `robot … > $@ || true`), which takes a process: a command that ran in
/// owlmake's own beside it would hold an ontology in memory that the other
/// neither reads nor writes.
///
/// One that is a whole line and the only one of its recipe takes none: the plan
/// says where the recipe's console output goes ([`robot::chain_stdout_file`]).
/// With a second ontology command, that would be where both print.
fn runs_as_lines(
    make: &MakeModel,
    recipe: &[String],
    autos: &Autos,
    target: &str,
    robot_prefix: &str,
) -> bool {
    let autos = autos.apart();
    let stops = make.recipe_shell().stops_at_a_failure();
    let (mut ontology_lines, mut printed_lines) = (0, 0);
    for line in recipe {
        let line = make.line_words(line, &autos, target);
        if !is_robot_line(&line, robot_prefix) {
            continue;
        }
        ontology_lines += 1;
        // A line its shell runs whole ([`steps_of_line`]) works in a process too.
        if stops && robot::goes_on_past_a_failure(&line) {
            return true;
        }
        if line.contains('>') {
            if robot::keep_what_they_say(&recorded_steps(&line, robot_prefix), robot_prefix) {
                return true;
            }
            printed_lines += usize::from(robot::chain_stdout_file(&line, robot_prefix).is_some_and(|f| f != "/dev/null"));
        }
    }
    printed_lines > 0 && ontology_lines > 1
}

/// Remove the steps `is_left_out` names, inside conditional branches too, and what answers
/// for a list with nothing in it to fail, which never runs.
fn drop_steps(steps: &mut Vec<Step>, is_left_out: &dyn Fn(&Step) -> bool) {
    steps.retain(|s| !is_left_out(s));
    for s in steps.iter_mut() {
        match s {
            Step::Branch { then_steps, else_steps, .. } => {
                drop_steps(then_steps, is_left_out);
                drop_steps(else_steps, is_left_out);
            }
            Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => drop_steps(steps, is_left_out),
            _ => {}
        }
    }
    steps.retain(|s| !matches!(s, Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } if steps.is_empty()));
}

/// Replace every branch whose condition is already decided by the body that will
/// run, recursively. What is left is what the step actually does.
///
/// The ODK build-mode switches are the conditions this must NOT decide: they are
/// not properties of the ontology but of the run. owlmake spells them
/// `--imports cached|fresh` and `--patterns regenerate|cached` and resolves them
/// when it executes, so ingest expands their guards as taken rather than freezing
/// one run's answer into the plan.
fn fold_static_branches(steps: Vec<Step>) -> Vec<Step> {
    let mut out = Vec::with_capacity(steps.len());
    for step in steps {
        match step {
            Step::Branch { condition, then_steps, else_steps } => match decided(&condition) {
                Some(true) => out.extend(fold_static_branches(then_steps)),
                Some(false) => out.extend(fold_static_branches(else_steps)),
                None => out.push(Step::Branch {
                    condition,
                    then_steps: fold_static_branches(then_steps),
                    else_steps: fold_static_branches(else_steps),
                }),
            },
            Step::OrElse { steps, command, requires } => {
                out.push(Step::OrElse { steps: fold_static_branches(steps), command, requires });
            }
            Step::MayFail(steps) => out.push(Step::MayFail(steps.with(fold_static_branches(steps.to_vec())))),
            s => out.push(s),
        }
    }
    out
}

/// What a condition is decided as before its recipe runs: nothing where it
/// tests what a command prints, which is read when the recipe runs.
fn decided(condition: &crate::plan::step::Condition) -> Option<bool> {
    match condition {
        crate::plan::step::Condition::Shell(raw) if super::makefile::holds_command(raw) => None,
        condition => condition.static_value(),
    }
}

/// The steps of a `definitions.owl` recipe as the pattern engine takes them.
/// The engine merges the modules there are and none where no table is there,
/// so what the recipe does only where a listing names a file is what the
/// engine is given to do.
fn where_tables_are_listed(steps: Vec<Step>) -> Vec<Step> {
    use crate::plan::listing;
    use crate::plan::step::Condition;
    let mut out = Vec::with_capacity(steps.len());
    for step in steps {
        match step {
            Step::Branch { condition: Condition::Shell(raw), then_steps, else_steps } if listing::holds_stand_in(&raw) => {
                match Condition::Shell(listing::where_named(&raw)).static_value() {
                    Some(true) => out.extend(where_tables_are_listed(then_steps)),
                    Some(false) => out.extend(where_tables_are_listed(else_steps)),
                    None => out.push(Step::Branch { condition: Condition::Shell(raw), then_steps, else_steps }),
                }
            }
            Step::MayFail(steps) => out.push(Step::MayFail(steps.with(where_tables_are_listed(steps.to_vec())))),
            step => out.push(step),
        }
    }
    out
}

/// Decide, here, every branch whose condition reads the repository's BUILD
/// CONFIGURATION, and keep only the body that runs.
///
/// `config_check` hashes the repo's ODK config and compares the digest with the
/// one the build was generated from. That file is precisely what the plan
/// replaces, so a plan-only repo can never answer the test: left as a branch it
/// takes the else arm and announces a configuration drift that has not happened.
/// Ingest has the file in front of it, so the answer is a build-configuration
/// read like any other — resolved now, recorded as its consequence.
///
/// Only a condition naming that file is decided. A condition about anything else
/// — a build output, a run input — is left standing, because those are answered
/// when the build runs and not before.
fn resolve_build_config_branches(steps: &mut Vec<Step>, repo: &OdkRepo) {
    // Most recipes ask nothing, and which file it is has to be looked for.
    if !steps.iter().any(|step| matches!(step, Step::Branch { .. } | Step::OrElse { .. } | Step::MayFail(_))) {
        return;
    }
    let Some(config) = repo.config_file_name() else { return };
    let mut out: Vec<Step> = Vec::with_capacity(steps.len());
    for step in steps.drain(..) {
        match step {
            Step::Branch { condition, mut then_steps, mut else_steps } => {
                resolve_build_config_branches(&mut then_steps, repo);
                resolve_build_config_branches(&mut else_steps, repo);
                let Condition::Shell(raw) = &condition else {
                    out.push(Step::Branch { condition, then_steps, else_steps });
                    continue;
                };
                if !raw.contains(&config) {
                    out.push(Step::Branch { condition, then_steps, else_steps });
                    continue;
                }
                let why = super::gate::Structural::configuration_check();
                // The check is answered under the values the configuration
                // assigns: a parameter it reads is held to its default.
                let read: Vec<String> = crate::plan::param_refs(raw).into_iter().map(str::to_string).collect();
                let valued = crate::plan::bind_params(raw, &|name| Ok(repo.make.default_of(name)))
                    .unwrap_or_else(|_| raw.clone());
                let answer = super::gate::configuration_matches(valued.as_str(), &repo.dir, &why);
                if answer.is_some() {
                    read.iter().for_each(|name| repo.make.fix_parameter(name));
                }
                match answer {
                    Some(true) => out.extend(then_steps),
                    Some(false) => out.extend(else_steps),
                    // A test of the configuration file that is no comparison
                    // of its digest has no answer owlmake reads off the file,
                    // and the file will not be there for a build to ask.
                    None => {
                        repo.make.uncarried.borrow_mut().insert(format!(
                            "the test `{raw}` of the build configuration, which is not the comparison of \
                             its SHA-256 with a recorded one"
                        ));
                        out.push(Step::Branch { condition, then_steps, else_steps });
                    }
                }
            }
            Step::OrElse { steps: mut list, command, requires } => {
                resolve_build_config_branches(&mut list, repo);
                if !list.is_empty() {
                    out.push(Step::OrElse { steps: list, command, requires });
                }
            }
            Step::MayFail(mut list) => {
                resolve_build_config_branches(&mut list, repo);
                if !list.is_empty() {
                    out.push(Step::MayFail(list));
                }
            }
            s => out.push(s),
        }
    }
    *steps = out;
}

pub(crate) fn exec_variables(repo: &OdkRepo) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for name in EXEC_VARS {
        let v = repo.make.expand(&format!("$({name})"));
        let v = v.trim();
        // Each is one value: a variable that lists the files of a pattern is none of them.
        if !v.is_empty() && !crate::plan::listing::holds_stand_in(v) {
            out.insert(name.to_string(), v.to_string());
        }
    }
    out
}

/// Build the mirror→module pipeline for one import product.
///
/// Walks the Makefile rule chain `imports/<id>_import.owl ← … ← mirror/<id>.owl`,
/// parsing each recipe into native steps so per-import excludes / renames / extra
/// seed terms are captured faithfully. A `--term-file` is recorded as the recipe
/// names it. EFO's `imports/<id>_terms.txt` is a `cat | sort | uniq` of
/// `iri_dependencies/<id>_terms.txt` and `iri_dependencies/efo-relations.txt`, and
/// the extraction reads the file that rule makes, which the build makes first:
/// `cat` joins bytes, so whether a line of one list runs into the first line of
/// the next is a question of what the lists hold, which the build reads and the
/// plan never does. Under a merged import a product may have no recipe of its
/// own, and the canonical BOT/make-base pipeline is synthesized from its flags.
fn import_pipeline(repo: &OdkRepo, p: &super::ImportProduct, obobase: &str) -> Vec<Step> {
    let make = &repo.make;
    let robot_prefix = {
        let p = make.expand("$(ROBOT)");
        if p.trim().is_empty() { "robot".to_string() } else { p.trim().to_string() }
    };

    // Collect the rule chain from the module target back toward the mirror,
    // following the first prerequisite (`$<`) while it is itself an `imports/…`
    // intermediate with its own rule (e.g. `imports/<id>_bot.owl`).
    let target = format!("imports/{}_import.owl", p.id);
    let mut visited = std::collections::HashSet::new();
    let mut cur = target.clone();
    // Each recipe, with what its lines read.
    let mut chain: Vec<(Vec<String>, Autos)> = Vec::new();
    while visited.insert(cur.clone()) && chain.len() < 16 {
        let Some((rule, stem)) = make.rule_for(&cur) else { break };
        let named = |list: &[String]| -> Vec<String> {
            match &stem {
                Some(s) => list.iter().map(|q| s.names(q, "%")).collect(),
                None => list.to_vec(),
            }
        };
        let prereqs = named(&rule.prereqs);
        let mut autos = Autos::of_rule(&cur, &Needed::of(&prereqs, &cur), &named(&rule.order_only), stem.as_ref().or(rule.stem.as_ref()));
        // This chain builds an import module, so the switches that gate importing
        // are settled before it is reached.
        make.with_switches_on(&IMPORT_SWITCHES, &mut autos);
        chain.push((rule.recipe.clone(), autos));
        match prereqs.first() {
            Some(inp)
                if inp.starts_with("imports/")
                    && inp.ends_with(".owl")
                    && make.rule_for(inp).is_some() =>
            {
                cur = inp.clone();
            }
            _ => break,
        }
    }

    // No recipe at all → synthesize the canonical pipeline from product flags.
    if chain.is_empty() {
        return synth_import_pipeline(p, obobase);
    }

    // Parse recipes mirror-side first (the chain was collected target-first).
    chain.reverse();
    let mut steps = Vec::new();
    let mut captures = super::makefile::Captures::default();
    // What a command of the pipeline opens is the ontology in hand, but for the first
    // one where it opens a file that is neither the mirror nor what a recipe of the
    // chain makes: MONDO's module is cut from `mirror/merged.owl`, and says so.
    let mirror = format!("{}/{}.owl", mirror_dir(make), p.id);
    let in_hand = |file: &str| {
        std::iter::once(&mirror).chain(&visited).any(|f| crate::plan::plain_name(f) == crate::plan::plain_name(file))
    };
    // One of a later line opens the file it names, but for the one the ontology in hand was
    // last written to.
    let opening = |line: &str, line_steps: Vec<Step>, before: &[Step]| {
        let is_later = before.iter().any(works_on_an_ontology);
        let works = line_steps.iter().any(works_on_an_ontology);
        let stated = line_steps.iter().find_map(first_opened).map(str::to_string);
        match stated.or_else(|| opening_robot_input(line, &robot_prefix)) {
            Some(file) if works && is_later && !holds_the_ontology_in_hand(before, &file) => {
                opening_its_own_files(line_steps, line, &robot_prefix)
            }
            Some(file) if works && !is_later && !in_hand(&file) => opening_its_own_files(line_steps, line, &robot_prefix),
            _ => on_the_engines_ontology(line_steps),
        }
    };
    // The recipes of the chain are one pipeline, so they run one way.
    let as_lines = chain.iter().any(|link| runs_as_lines(make, &link.0, &link.1, &target, &robot_prefix));
    let stops = make.recipe_shell().stops_at_a_failure();
    // Whether something of the line before can fail, so that where it ends is stated.
    let mut can_fail = false;
    for (recipe, mut autos) in chain {
        for line in &recipe {
            let (mut parked, mut line_steps) = make.recipe_line(
                line,
                &autos,
                &target,
                &|line| opening(line, as_an_engine_takes_them(steps_of_line(line, &robot_prefix, as_lines, stops)), &steps),
                &|_| true,
            );
            if parked.is_blank() {
                continue;
            }
            make.name_the_files_read(&mut parked, &line_steps, &steps, false);
            if parked.runs_backticks() && parked.backticks_only_read() {
                line_steps = vec![super::makefile::whole_line(line, &parked.line)];
            } else if parked.runs_backticks() {
                make.uncarried.borrow_mut().insert(format!(
                    "the backticks in the recipe of the import module `{}`, whose steps owlmake runs \
                     without a shell",
                    autos_target(&autos)
                ));
                continue;
            }
            match make.carry(&target, &line_steps, &parked, &mut captures) {
                Ok(line_steps) => {
                    if can_fail && !line_steps.is_empty() {
                        steps.push(Step::NextLine);
                        can_fail = false;
                    }
                    can_fail |= !line_steps.iter().all(crate::plan::lines::cannot_fail);
                    steps.extend(line_steps);
                }
                Err(e) => {
                    make.uncarried.borrow_mut().insert(format!("{e:#}"));
                }
            }
        }
    }
    let is_target = is_target_of(repo, &target);
    drop_target_write(&mut steps, &is_target);
    fold_output_bookkeeping(&mut steps, &target, &is_target);
    crate::plan::lines::tidy(&mut steps);
    if !steps.is_empty() && !captures.commands.is_empty() {
        steps.insert(0, Step::Capture { commands: captures.commands });
    }
    steps
}

/// Whether the prerequisites of `special`, a name that says something of targets,
/// name `path`. A `%` among them stands for nothing: it is part of the name of one file.
fn is_named_by(make: &MakeModel, special: &str, path: &str) -> bool {
    use crate::plan::listing::of_any_reading;
    make.rules.get(special).is_some_and(|r| {
        let path = of_any_reading(path);
        r.prereqs.iter().any(|p| make.names_in(p).iter().any(|name| crate::build::same_path(&of_any_reading(name), &path)))
    })
}

/// Whether `target` is a file on the way to others that the build keeps
/// (`.SECONDARY: mid.txt`): one that is no reason to make them again while it is
/// missing. A `.SECONDARY` that names nothing says it of every file.
fn is_secondary(make: &MakeModel, target: &str) -> bool {
    let special = ".SECONDARY";
    let of_every_file = make.rules.get(special).is_some_and(|r| r.prereqs.is_empty());
    (of_every_file || is_named_by(make, special, target)) && !make.phony.contains(target)
}

/// Whether `target` is an intermediate of the chain that uses it: a file a pattern rule
/// makes (`by_pattern`) and whose own name the configuration never spells, or one it
/// says is on the way to others ([`is_secondary`]). A phony name is a recipe and no
/// file, and takes no part in this.
fn is_intermediate(make: &MakeModel, target: &str, by_pattern: bool) -> bool {
    is_secondary(make, target) || by_pattern && !make.phony.contains(target) && !make.mentioned_explicitly(target)
}

/// Which of the files the build writes on the way to something else are left behind.
///
/// A path the build configuration reaches only through a pattern exists to carry
/// one step's output to the next, and goes once the chain that needed it is done.
/// Naming it outright keeps it: another rule reads it, or it is declared precious.
/// EFO's `imports/uberon_bot.owl` is read by a QC target and `imports/oba_bot.owl`
/// by the OBA module's own rule, so those two survive a release while the other
/// nine ⊥-modules do not.
///
/// A path may be named from the repository root or from the build's own directory, so
/// paths are compared on whole trailing components. A path made from the names of a
/// pattern is the same whichever reading of the pattern it is of.
#[derive(Default, Clone)]
struct LeftBehind {
    /// The names the special targets keep, and the patterns.
    precious: std::collections::HashSet<String>,
    patterns: Vec<String>,
    /// The names of `.SECONDARY`, which keeps the files it names. One that names nothing
    /// says it of every file.
    secondary: Option<Vec<String>>,
    /// The names of `.INTERMEDIATE`.
    intermediate: Vec<String>,
    named: Named,
}

/// Each name of a rule, as a target or as what it needs. A reading under other values of the
/// switches has most of those of the plan, and says which it has besides and which it has not.
#[derive(Default, Clone)]
struct Named {
    names: std::rc::Rc<std::collections::HashSet<String>>,
    /// What follows a `/` in one of those.
    ends: std::rc::Rc<std::collections::HashSet<String>>,
    more: std::collections::HashSet<String>,
    less: std::collections::HashSet<String>,
}

impl Named {
    fn of(names: impl Iterator<Item = String>) -> Named {
        let names: std::collections::HashSet<String> = names.collect();
        let ends = names.iter().flat_map(|name| after_each_slash(name)).map(str::to_string).collect();
        Named { names: names.into(), ends: std::rc::Rc::new(ends), ..Default::default() }
    }

    fn contains(&self, path: &str) -> bool {
        self.more.contains(path) || (self.names.contains(path) && !self.less.contains(path))
    }

    /// Whether `path` is what follows a `/` in one of them.
    fn ends_one(&self, path: &str) -> bool {
        let is_its_end = |name: &&String| name.strip_suffix(path).is_some_and(|folder| folder.ends_with('/'));
        let another = || self.names.iter().filter(|name| !self.less.contains(*name)).find(is_its_end).is_some();
        self.more.iter().any(|name| is_its_end(&name))
            || (self.ends.contains(path) && (!self.less.iter().any(|name| is_its_end(&name)) || another()))
    }
}

/// What a line of the configuration says of a name that bears on whether a build leaves the
/// file behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum SaidOf {
    /// It is kept (`.PRECIOUS`), a pattern as its rule writes it.
    Precious,
    /// It is kept by what a plan file says of it.
    Kept,
    /// It is a file on the way that is kept (`.SECONDARY`).
    Secondary,
    /// A `.SECONDARY` that names nothing, which says it of every file.
    AllSecondary,
    Intermediate,
    /// A rule names it, as a target or as what it needs.
    Named,
}

/// How many times the configuration says each thing of each name: a line inside a
/// conditional takes away one, and the name another line gives as well stays.
#[derive(Clone, Default)]
struct Statements(std::collections::HashMap<(SaidOf, String), i64>);

/// The lines that say something of the names they give, and what.
const SAYING: [(&str, SaidOf); 5] = [
    (".PRECIOUS", SaidOf::Precious),
    (super::makefile::KEPT, SaidOf::Kept),
    (".SECONDARY", SaidOf::Secondary),
    (".INTERMEDIATE", SaidOf::Intermediate),
    (super::makefile::NOT_KEPT, SaidOf::Intermediate),
];

impl Statements {
    fn of(make: &MakeModel) -> Statements {
        let mut out = Statements::default();
        for (special, said) in SAYING {
            make.rules.get(special).into_iter().for_each(|rule| out.say_of_each(make, said, &rule.prereqs, 1));
        }
        out.say(SaidOf::AllSecondary, String::new(), make.keeps_every_file);
        make.rules.iter().for_each(|(target, rule)| out.say_of_a_rule(make, target, rule, 1));
        out
    }

    /// What `there` says more than `here`, and less where a number is below nothing. A rule
    /// both have as it is, and that refers to nothing, says the same in each.
    fn between(here: &MakeModel, there: &MakeModel) -> Statements {
        let mut out = Statements::default();
        for (special, said) in SAYING {
            for (make, times) in [(there, 1), (here, -1)] {
                make.rules.get(special).into_iter().for_each(|rule| out.say_of_each(make, said, &rule.prereqs, times));
            }
        }
        out.say(SaidOf::AllSecondary, String::new(), there.keeps_every_file - here.keeps_every_file);
        let is_alike = |rule: &super::makefile::Rule, other: &super::makefile::Rule| {
            (&rule.prereqs, &rule.order_only) == (&other.prereqs, &other.order_only)
                && !rule.prereqs.iter().chain(&rule.order_only).any(|need| need.contains('$'))
        };
        for (make, other, times) in [(there, here, 1), (here, there, -1)] {
            for (target, rule) in &make.rules {
                if !other.rules.get(target).is_some_and(|other| is_alike(rule, other)) {
                    out.say_of_a_rule(make, target, rule, times);
                }
            }
        }
        out.0.retain(|_, times| *times != 0);
        out
    }

    /// Say so `times` of each name that `texts` give.
    fn say_of_each(&mut self, make: &MakeModel, said: SaidOf, texts: &[String], times: i64) {
        for name in texts.iter().flat_map(|text| make.names_in(text)) {
            self.say(said, of_one_reading(name), times);
        }
    }

    /// Say `times` that `rule`, the one of `target`, names what it does.
    fn say_of_a_rule(&mut self, make: &MakeModel, target: &str, rule: &super::makefile::Rule, times: i64) {
        self.say(SaidOf::Named, of_one_reading(target.to_string()), times);
        self.say_of_each(make, SaidOf::Named, &rule.prereqs, times);
        self.say_of_each(make, SaidOf::Named, &rule.order_only, times);
    }

    fn say(&mut self, said: SaidOf, name: String, times: i64) {
        if times != 0 {
            *self.0.entry((said, name)).or_default() += times;
        }
    }
}

/// What the lines of a reading say: what those of the plan do, but for the number of times the
/// reading says each of `there`.
struct Lines<'s> {
    here: &'s Statements,
    there: std::collections::HashMap<&'s (SaidOf, String), i64>,
}

impl<'s> Lines<'s> {
    fn of(here: &'s Statements) -> Lines<'s> {
        Lines { here, there: Default::default() }
    }

    /// The names of which `said` is said.
    fn names(&self, said: SaidOf) -> impl Iterator<Item = &String> {
        let is_said = move |((of, _), times): &(&(SaidOf, String), &i64)| *of == said && **times > 0;
        let here = self.here.0.iter().filter(is_said).filter(|(what, _)| !self.there.contains_key(what));
        let there = self.there.iter().map(|(what, times)| (*what, times)).filter(is_said);
        here.chain(there).map(|((_, name), _)| name)
    }
}

impl LeftBehind {
    fn of(make: &MakeModel) -> LeftBehind {
        LeftBehind::said(&Lines::of(&Statements::of(make)), make, None)
    }

    /// What `said` comes to, with the pattern rules of `make`, where `here` is what the lines of
    /// the plan alone name.
    fn said(said: &Lines, make: &MakeModel, here: Option<&Named>) -> LeftBehind {
        let names = |of: SaidOf| said.names(of).cloned();
        let kept = names(SaidOf::Precious).chain(names(SaidOf::Kept));
        let (patterns, precious): (Vec<String>, Vec<String>) = kept.partition(|name| crate::plan::is_pattern(name));
        // A pattern is kept for being the target of a pattern rule, as it is written there.
        let of_a_rule = |pattern: &String| make.pattern_rules.iter().any(|rule| rule.targets.contains(pattern));
        let secondary: Vec<String> = names(SaidOf::Secondary).collect();
        let all = names(SaidOf::AllSecondary).next().is_some() && secondary.is_empty();
        let named = here.map_or_else(
            || Named::of(names(SaidOf::Named)),
            |here| {
                let of_rules = said.there.iter().filter(|((of, _), _)| *of == SaidOf::Named);
                let (more, less): (Vec<_>, Vec<_>) = of_rules.partition(|(_, times)| **times > 0);
                let names = |of: Vec<(&&(SaidOf, String), &i64)>| of.into_iter().map(|((_, name), _)| name.clone()).collect();
                Named { more: names(more), less: names(less), ..here.clone() }
            },
        );
        LeftBehind {
            precious: precious.into_iter().collect(),
            patterns: patterns.into_iter().filter(of_a_rule).collect(),
            secondary: (all || !secondary.is_empty()).then_some(secondary),
            intermediate: names(SaidOf::Intermediate).collect(),
            named,
        }
    }

    /// What of the names of `.INTERMEDIATE` the plan has to say apart from the files a build does
    /// not keep ([`crate::plan::Plan::listed_on_the_way`]).
    ///
    /// Those are the ones made from the names of a pattern
    /// (`$(patsubst %.x,%.y,$(wildcard *.x))`) that may be the name of one of the paths
    /// `made`, or that a pattern rule makes for whatever a run asks for. Which it is of, a build
    /// finds out. One that may be of a path that `.SECONDARY` names is none of these: that path
    /// stays. And those are the names of paths that are precious as well, which stay and are on
    /// the way to others all the same.
    ///
    /// So is each of the names where a `.SECONDARY` that names nothing has every file stay, and
    /// a pattern rule makes the path: nothing else tells it from one that patterns alone name.
    /// And so is one that no rule makes, of `.SECONDARY` too, where something needs it: what
    /// needs it is up to date without it.
    fn listed_on_the_way<'n>(&self, make: &MakeModel, made: impl Iterator<Item = &'n String> + Clone) -> Vec<String> {
        use crate::plan::listing::{could_name_one, holds_stand_in, of_any_reading};
        // One that a target is stated for by the same pattern goes by the name of that.
        let is_a_target = |name: &String| made.clone().any(|path| of_any_reading(path) == of_any_reading(name));
        // One that is precious stays though a line names it so ([`Plan::precious`]).
        let by_itself = LeftBehind { secondary: self.secondary.clone(), ..Default::default() };
        let all_stay = self.secondary.as_ref().is_some_and(Vec::is_empty);
        let by_a_pattern = |name: &str| make.rule_for(name).is_some_and(|(_, stem)| stem.is_some());
        let is_one = |name: &&String| {
            if !holds_stand_in(name) {
                let stays_with_all = all_stay && by_a_pattern(name);
                return is_a_target(name) && (stays_with_all || (self.is_precious(name) && !by_itself.keeps(make, name)));
            }
            let mut may_be = made.clone().filter(|path| !path.contains(crate::plan::stems::STEM) && could_name_one(name, path)).peekable();
            // A run may ask for something made from one, which no rule names.
            !is_a_target(name)
                && (may_be.peek().is_some() || by_a_pattern(name))
                && (all_stay || !may_be.any(|path| by_itself.keeps(make, path)))
        };
        let has_no_rule = |name: &&String| {
            !holds_stand_in(name)
                && make.rule_for(name).is_none()
                && !make.phony.contains(*name)
                && (self.named.contains(name) || a_pattern_rule_needs(make, name))
        };
        // A `.SECONDARY` that names nothing says it of every name of a rule.
        let of_rules = self.named.names.iter().chain(&self.named.more).filter(|name| all_stay && self.named.contains(name));
        let said = self.intermediate.iter().chain(self.secondary.iter().flatten()).chain(of_rules);
        let mut listed: Vec<String> = self.intermediate.iter().filter(is_one).chain(said.filter(has_no_rule)).cloned().collect();
        listed.sort();
        listed.dedup();
        listed
    }

    /// Whether a line calls `path` precious, by its name or by the pattern of its rule.
    fn is_precious(&self, path: &str) -> bool {
        let fits = |path: &str| self.patterns.iter().any(|kept| super::makefile::match_pattern(kept, path).is_some());
        let base = path.rsplit_once('/').map(|(_, base)| base);
        [Some(path), base].into_iter().flatten().any(|path| self.precious.contains(path) || fits(path))
    }

    /// Whether `path` is left behind by a build that `make` states.
    fn keeps(&self, make: &MakeModel, path: &str) -> bool {
        let path = &of_one_reading(path.to_string());
        let names_it = |names: &Vec<String>| names.iter().any(|name| crate::build::same_path(name, path));
        let is_secondary =
            || self.secondary.as_ref().is_some_and(|names| names.is_empty() || names_it(names)) && !make.phony.contains(path);
        if self.is_precious(path) || is_secondary() {
            return true;
        }
        // `.INTERMEDIATE` makes a file an intermediate however it is named: a
        // standard file records its repository's intermediates this way, since
        // every target it records is a rule of its own.
        if names_it(&self.intermediate) {
            return false;
        }
        self.named.contains(path) || self.named.ends_one(path) || after_each_slash(path).any(|end| self.named.contains(end))
    }
}

/// `name`, with nothing in it to say which reading of a pattern it is of.
fn of_one_reading(name: String) -> String {
    match crate::plan::listing::holds_stand_in(&name) {
        true => crate::plan::listing::of_any_reading(&name),
        false => name,
    }
}

/// What follows each `/` of `path`.
fn after_each_slash(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(at, _)| &path[at + 1..])
}

/// What of the names a configuration calls precious the plan has a target for
/// ([`crate::plan::Plan::precious`]): each name of one the build makes, and each pattern that
/// is the target of a pattern rule, under either value of a switch.
struct Precious {
    targets: std::collections::HashSet<String>,
    patterns: std::collections::HashSet<String>,
    /// The files on the way that a line keeps by name (`.SECONDARY: mid.txt`) and a pattern
    /// rule makes, each with the targets of that rule.
    secondary: std::collections::HashMap<String, Vec<String>>,
}

impl Precious {
    fn among<'a>(
        make: &MakeModel,
        halves: &[&OtherHalf],
        planned: impl Iterator<Item = &'a ArtefactPlan>,
        imports: &[ImportPlan],
    ) -> Precious {
        use crate::plan::{listing::of_any_reading, plain_name};
        let readings = std::iter::once(make).chain(halves.iter().map(|half| &half.repo.make));
        let rules = readings.clone().flat_map(|reading| &reading.pattern_rules);
        let secondary = readings.filter_map(|reading| reading.rules.get(".SECONDARY")).flat_map(|rule| &rule.prereqs);
        let made_by_a_pattern = |name: &String| {
            let (rule, _) = make.rule_for(name).filter(|(_, stem)| stem.is_some())?;
            Some((of_any_reading(plain_name(name)), rule.targets.iter().map(|target| plain_name(target).to_string()).collect()))
        };
        let of_imports = imports.iter().flat_map(|imp| [imp.output.clone(), format!("{}/{}.owl", mirror_dir(make), imp.id)]);
        Precious {
            targets: planned.map(|a| of_any_reading(&a.target)).chain(of_imports).collect(),
            patterns: rules.flat_map(|rule| &rule.targets).map(|target| plain_name(target).to_string()).collect(),
            secondary: secondary.filter_map(made_by_a_pattern).collect(),
        }
    }

    /// Those that `said` calls precious, a pattern with the mark where its `%` stands. A file
    /// that `said` keeps by name and by such a pattern is among them by its name as well,
    /// which says that a line names it.
    fn names(&self, said: &Lines) -> Vec<String> {
        let name = |name: &String| crate::plan::listing::of_any_reading(crate::plan::plain_name(name));
        let mut named: std::collections::BTreeSet<String> = said.names(SaidOf::Precious).map(name).collect();
        let is_of_one = |file: &String| self.secondary.get(file).is_some_and(|patterns| patterns.iter().any(|p| named.contains(p)));
        let by_both: Vec<String> = said.names(SaidOf::Secondary).map(name).filter(is_of_one).collect();
        named.extend(by_both);
        let is_one = |name: &String| match crate::plan::is_pattern(name) {
            true => self.patterns.contains(name),
            false => self.targets.contains(name),
        };
        let mut out: Vec<String> = named.into_iter().filter(is_one).map(|p| p.replacen('%', crate::plan::stems::STEM, 1)).collect();
        out.sort();
        out
    }
}

/// Every path the build writes on its way to something else and does not keep: the targets
/// the build configuration reaches only through a pattern, those that an import pipeline has
/// the steps of among them, and the mirrors whose rule it reaches so.
///
/// `cases` are what [`transient_cases`] says of the runs under other values of the
/// switches: one that some of those have the build keep, and others not, is on the way in
/// every other run. One that no rule makes but in runs that keep it is on the way in none, and
/// no case is left that says so.
fn transient_targets(
    make: &MakeModel,
    left: &LeftBehind,
    made: &std::collections::BTreeSet<String>,
    only_there: &[OnlyThere],
    cases: &mut Vec<crate::plan::TransientCase>,
) -> Vec<String> {
    let there = |name: &String| only_there.iter().filter(|there| there.target.target == *name).map(|there| there.kept).collect::<Vec<bool>>();
    let made_there_alone = |name: &&String| {
        let there = there(name);
        let is_removed_there = there.contains(&false) || cases.iter().any(|case| case.targets.contains(name));
        !there.is_empty() && !is_removed_there && make.rule_for(name).is_none()
    };
    let made_there_alone: std::collections::BTreeSet<String> = made.iter().filter(made_there_alone).cloned().collect();
    cases.iter_mut().for_each(|case| case.kept.retain(|name| !made_there_alone.contains(name)));
    cases.retain(crate::plan::TransientCase::says_something);
    let kept_there = |name: &String| there(name).contains(&true) && !cases.iter().any(|case| case.kept.contains(name));
    made.iter().filter(|name| !left.keeps(make, name) && !kept_there(name)).cloned().collect()
}

/// Every path the build writes that may be on the way to something else: what it makes of
/// the targets `named`, those an import pipeline has the steps of, and the mirrors a rule makes.
fn paths_made<'a>(
    make: &MakeModel,
    imports: &[ImportPlan],
    named: impl Iterator<Item = &'a ArtefactPlan>,
) -> std::collections::BTreeSet<String> {
    let mut out: std::collections::BTreeSet<String> = named.map(|a| a.target.clone()).collect();
    for imp in imports {
        let mirror = format!("{}/{}.owl", mirror_dir(make), imp.id);
        // A pattern target of a plan file may have a rule in some runs only.
        let is_made = |rule: &super::makefile::Rule| rule.stated.as_ref().is_none_or(|stated| stated.has_a_rule);
        out.extend(make.rule_for(&mirror).filter(|(rule, _)| is_made(rule)).map(|_| mirror));
        // A file the pipeline of the module is threaded through is on the way where a rule makes
        // it, one the pipeline has the steps of. Any other is written by the module's recipe
        // beside the module, and stays as whatever a recipe writes does.
        out.extend(imp.steps.iter().filter_map(|step| match step {
            Step::Op(Op::Write { path }) if !crate::build::same_path(path, &imp.output) && make.rule_for(path).is_some() => {
                Some(path.clone())
            }
            _ => None,
        }));
    }
    out
}

/// What the configuration says of its targets by the lines that say whether a file made on
/// the way to another stays.
fn said_of_files(make: &MakeModel) -> Vec<Option<&Vec<String>>> {
    let said = [".PRECIOUS", ".SECONDARY", ".INTERMEDIATE", super::makefile::KEPT, super::makefile::NOT_KEPT];
    said.iter().map(|special| make.rules.get(*special).map(|rule| &rule.prereqs)).collect()
}

/// What a run under other values of the switches does otherwise with the files it makes:
/// which of the paths `made` it keeps and which it does not, and which targets are precious
/// to it, where a line that says so, or one that names the path, stands inside a conditional
/// on a switch. `here` is what the lines of the plan say and what that comes to, and
/// `precious` what the lines of a reading call so ([`Precious::among`]).
///
/// Two switches that each take away one of the two lines that keep a file have it go
/// together, and neither says so alone. The lines there are without what either takes away
/// say so. Where two of the switches have a part in one thing, a conditional inside another
/// say, which is where `halves` has the configuration as it reads under both
/// ([`attach_joint_branches`]), each may take away the same line: what the lines come to then
/// is read under all of the values.
fn transient_cases(
    repo: &OdkRepo,
    (statements, left): (&Statements, &LeftBehind),
    halves: &[&OtherHalf],
    made: &std::collections::BTreeSet<String>,
    precious: &Precious,
    imports: &[ImportPlan],
) -> Vec<crate::plan::TransientCase> {
    use crate::plan::TransientCase;
    let make = &repo.make;
    // Each reading, with what its lines say more and less than those of the plan, where it
    // bears on a file that is made there: a rule names many that are not.
    let of_the_files = Mentioned::of(made.iter());
    let more = |half: &OtherHalf| {
        let bears_on_one = |(said, name): &(SaidOf, String)| {
            *said != SaidOf::Named
                || crate::plan::listing::holds_stand_in(name)
                || (of_the_files.names.contains(name) && half.repo.make.rule_for(name).is_some())
                || of_the_files.names_by_another_folder(name)
        };
        let more = half.says_more(make).0.iter().filter(|(what, _)| bears_on_one(what));
        Statements(more.map(|(what, times)| (what.clone(), *times)).collect())
    };
    let read: Vec<(&OtherHalf, Statements)> = halves.iter().map(|half| (*half, more(half))).collect();
    let mut together = together_for_the_files(&read, made.iter().chain(&precious.names(&Lines::of(statements))));
    let is_read = |set: &Vec<usize>| {
        let values = values_of(set.iter().map(|at| read[*at].0));
        read.iter().any(|(half, _)| half.values == values)
    };
    together.retain(|set| set.len() == 1 || !(repo.one_half || is_read(set)));
    // What a run under more values does is said over what one under fewer of them does.
    together.sort_by_key(|set| values_of(set.iter().map(|at| read[*at].0)).len());
    let mut cases: Vec<TransientCase> = Vec::new();
    let here: Vec<String> = made.iter().filter(|name| !left.keeps(make, name)).cloned().collect();
    let listed_here = left.listed_on_the_way(make, made.iter());
    let precious_here = precious.names(&Lines::of(statements));
    for set in together {
        let of: Vec<&OtherHalf> = set.iter().map(|at| read[*at].0).collect();
        let on = |flag: &str| of.iter().find(|half| half.values.contains_key(flag)).unwrap_or(&of[0]).has_on(flag);
        let values = values_of(of.iter().copied());
        let mut said = here.clone();
        crate::plan::take_transient_cases(&mut said, &cases, &on);
        let mut said_precious = precious_here.clone();
        crate::plan::take_precious_cases(&mut said_precious, &cases, &on);
        let mut said_listed = listed_here.clone();
        crate::plan::take_listed_cases(&mut said_listed, &cases, &on);
        let said = said.into_iter().collect();
        let run = OfTheFiles { said, said_listed, said_precious, made, mentioned: &of_the_files, imports, on: &on };
        let makes: Vec<&MakeModel> = of.iter().map(|half| &half.repo.make).collect();
        // How often each thing is said there of each name of which it is said more or less.
        let mut there: std::collections::HashMap<&(SaidOf, String), i64> = Default::default();
        for (what, times) in set.iter().flat_map(|at| &read[*at].1 .0) {
            *there.entry(what).or_insert_with(|| statements.0.get(what).copied().unwrap_or(0)) += times;
        }
        let lines = Lines { here: statements, there };
        let left_there = LeftBehind::said(&lines, makes[0], Some(&left.named));
        let asked = run.told_otherwise(&lines, (left, &left_there), cases.iter().filter(|case| case.of.answers(&on)));
        let mut case = run.case(&values, (&left_there, precious.names(&lines)), &makes, &asked);
        let is_of_these = |half: &OtherHalf| half.values.iter().all(|(flag, value)| values.get(flag) == Some(value));
        if set.len() > 1 && case.is_some() && read.iter().any(|(half, _)| half.values.len() > 1 && is_of_these(half)) {
            case = repo.half(&values).and_then(|all| {
                let lines = Statements::of(&all.make);
                let lines = Lines::of(&lines);
                let left_there = LeftBehind::said(&lines, &all.make, None);
                let asked: Vec<&String> = made.iter().collect();
                run.case(&values, (&left_there, precious.names(&lines)), &[&all.make], &asked)
            });
        }
        cases.extend(case);
    }
    cases
}

/// What the plan says so far of the files of one run under other values of the switches,
/// for [`transient_cases`] to compare with what the lines there are for it say.
struct OfTheFiles<'a> {
    /// Those it does not keep.
    said: std::collections::HashSet<String>,
    /// The listings that say which others it does not keep.
    said_listed: Vec<String>,
    said_precious: Vec<String>,
    made: &'a std::collections::BTreeSet<String>,
    /// Those of `made`, to ask after a name.
    mentioned: &'a Mentioned,
    imports: &'a [ImportPlan],
    /// Which switches the run has on.
    on: &'a dyn Fn(&str) -> bool,
}

impl<'a> OfTheFiles<'a> {
    /// The files that the lines `there` of the run may leave otherwise than those of the plan
    /// do, by what each comes to (`left`), or that one of `cases` says so of.
    fn told_otherwise<'c>(
        &self,
        there: &Lines,
        left: (&LeftBehind, &LeftBehind),
        cases: impl Iterator<Item = &'c crate::plan::TransientCase>,
    ) -> Vec<&'a String> {
        use crate::plan::listing::holds_stand_in;
        let is_said = |times: Option<&i64>| times.is_some_and(|times| *times > 0);
        let others = there.there.iter().filter(|(what, times)| is_said(Some(times)) != is_said(there.here.0.get(**what)));
        let others: Vec<(SaidOf, &String)> = others.map(|((said, name), _)| (*said, name)).collect();
        let of_every_file = |(said, name): &(SaidOf, &String)| {
            matches!(said, SaidOf::AllSecondary | SaidOf::Secondary | SaidOf::Intermediate) || holds_stand_in(name)
        };
        if others.iter().any(of_every_file) {
            return self.made.iter().collect();
        }
        let mut asked: std::collections::BTreeSet<&String> =
            cases.flat_map(|case| case.targets.iter().chain(&case.kept)).filter_map(|name| self.made.get(name)).collect();
        // A pattern is kept by the lines where a pattern rule has it as its target, too.
        let patterns = left.0.patterns.iter().filter(|name| !left.1.patterns.contains(name));
        let patterns = patterns.chain(left.1.patterns.iter().filter(|name| !left.0.patterns.contains(name)));
        let names = others.iter().map(|(_, name)| *name).filter(|name| !crate::plan::is_pattern(name));
        let (elsewhere, names): (Vec<&String>, Vec<&String>) = names.partition(|name| self.mentioned.names_by_another_folder(name));
        asked.extend(names.into_iter().filter_map(|name| self.made.get(name)));
        let wide = Mentioned::of(patterns.chain(elsewhere));
        if !(wide.names.is_empty() && wide.patterns.is_empty()) {
            asked.extend(self.made.iter().filter(|path| wide.names(path)));
        }
        // One made from the names of a pattern has the name of no line as it stands.
        if !(others.is_empty() && asked.is_empty()) {
            asked.extend(self.made.iter().filter(|path| holds_stand_in(path)));
        }
        asked.into_iter().collect()
    }

    /// The case the plan needs for the run, which is under `values`, where its lines come to
    /// `left` and call `precious_there` so, and its rules are those that each of `makes` has.
    /// It leaves the files that are not among `asked` as the plan says.
    fn case(
        &self,
        values: &SwitchValues,
        (left, precious_there): (&LeftBehind, Vec<String>),
        makes: &[&MakeModel],
        asked: &[&String],
    ) -> Option<crate::plan::TransientCase> {
        use crate::plan::listing::{could_name_one, holds_stand_in};
        let (made, said) = (self.made, &self.said);
        let leaves = |name: &String| left.keeps(makes[0], name);
        // No rule names a file that is to go, so a pattern rule has the build come to it.
        let comes_to = |name: &String| values.len() == 1 || makes.iter().all(|make| a_pattern_rule_needs(make, name));
        let differs = |name: &&String| {
            // Whether it is the plan's to go, and stays there.
            let is_kept = said.contains(*name);
            let is_other = leaves(name) == is_kept;
            is_other && makes.iter().all(|make| self.rule_of(name, make).is_some()) && (is_kept || comes_to(name))
        };
        let (mut targets, mut kept): (Vec<&String>, Vec<&String>) =
            asked.iter().copied().filter(differs).partition(|name| !said.contains(*name));
        // A file may be made by its own name and for being one a pattern names. One the run
        // keeps by either stays, so what may be another name of one it does not is said too.
        let may_be_one_of = |name: &&String| {
            let one_file = |target: &&String| {
                (holds_stand_in(target) || holds_stand_in(name)) && could_name_one(target, name)
            };
            !said.contains(*name) && !targets.contains(name) && targets.iter().any(one_file) && leaves(name)
        };
        if !targets.is_empty() {
            kept.extend(made.iter().filter(may_be_one_of));
        }
        let listed = left.listed_on_the_way(makes[0], made.iter());
        let mut not_precious = without(&self.said_precious, &precious_there);
        // One that a pattern alone names there is not among them by its own name, whichever
        // pattern that is.
        let is_named_by_patterns = |name: &str, make: &MakeModel| {
            !make.phony.contains(name) && !make.mentioned_explicitly(name) && make.rule_for(name).is_some_and(|(_, stem)| stem.is_some())
        };
        not_precious.retain(|name| {
            makes.iter().all(|make| self.makes_as_none_of(&precious_there, name, make) || is_named_by_patterns(name, make))
        });
        let owned = |names: Vec<&String>| names.into_iter().cloned().collect();
        let case = crate::plan::TransientCase {
            of: crate::plan::BranchOf::Switches(values.clone()),
            targets: owned(targets),
            kept: owned(kept),
            precious: without(&precious_there, &self.said_precious),
            not_precious,
            listed: without(&listed, &self.said_listed),
            not_listed: without(&self.said_listed, &listed),
        };
        case.says_something().then_some(case)
    }

    /// The rule the run has for `name`, a target or the pattern of some. One the plan's file
    /// states with the switches it is there under is not there with one of them off.
    fn rule_of<'m>(&self, name: &str, make: &'m MakeModel) -> Option<&'m super::makefile::Rule> {
        let pattern = name.replacen(crate::plan::stems::STEM, "%", 1);
        let its_switches_are_on = |rule: &super::makefile::Rule| rule.guards.iter().all(|flag| (self.on)(flag));
        let there = |rule: &&super::makefile::Rule| rule.stated.is_none() || its_switches_are_on(rule);
        if pattern != name {
            let is_it = |target: &String| crate::plan::plain_name(target) == pattern;
            return make.pattern_rules.iter().filter(|rule| rule.targets.iter().any(is_it)).find(there);
        }
        let its_own = make.rule_for(name).filter(|(rule, stem)| {
            stem.is_none() && (!make.stated.contains(name) || its_switches_are_on(rule))
        });
        its_own.map(|(rule, _)| rule).or_else(|| make.pattern_rules_for(name).into_iter().map(|(rule, _)| rule).find(there))
    }

    /// Whether the run makes `name`, a target or the pattern of some, which is none of those
    /// that are `precious` to it, and by no rule for a pattern that is one: for the mirror
    /// of an import, a rule makes it ([`ImportPlan::mirror_branches`]).
    fn makes_as_none_of(&self, precious: &[String], name: &str, make: &MakeModel) -> bool {
        let mirrors = mirror_dir(make);
        let is_made = |import: &ImportPlan| {
            (self.on)("MIR")
                || crate::plan::chosen_by_switches(&import.mirror_branches, |b| &b.of, self.on)
                    .map_or(import.mirror_outside_its_switch, |b| b.mirror_outside_its_switch && !b.mirror_steps.is_empty())
        };
        let is_precious = |target: &String| {
            let target = crate::plan::plain_name(target).replacen('%', crate::plan::stems::STEM, 1);
            precious.contains(&target)
        };
        self.rule_of(name, make).is_some_and(|rule| !rule.targets.iter().any(is_precious))
            && self.imports.iter().find(|import| name == format!("{mirrors}/{}.owl", import.id)).is_none_or(is_made)
    }
}

/// Those of `a` that are none of `b`.
fn without(a: &[String], b: &[String]) -> Vec<String> {
    a.iter().filter(|name| !b.contains(name)).cloned().collect()
}

/// Whether a pattern rule of `make` may need the file `name`.
fn a_pattern_rule_needs(make: &MakeModel, name: &str) -> bool {
    let is_it = |need: &String| need.contains('$') || super::makefile::match_pattern(need, name).is_some();
    make.pattern_rules.iter().any(|rule| rule.prereqs.iter().chain(&rule.order_only).any(is_it))
}

/// The values of all of `halves`.
fn values_of<'h>(halves: impl Iterator<Item = &'h OtherHalf>) -> SwitchValues {
    halves.flat_map(|half| half.values.clone()).collect()
}

/// The readings `read`, by their places, whose switches are to be held together for what a
/// build leaves behind: each alone, and those of one switch that say something each of one
/// of `names`, two of them or more.
fn together_for_the_files<'n>(
    read: &[(&OtherHalf, Statements)],
    names: impl Iterator<Item = &'n String>,
) -> Vec<Vec<usize>> {
    let of_one: Vec<(usize, Mentioned)> = read
        .iter()
        .enumerate()
        .filter(|(_, (half, _))| half.values.len() == 1)
        .map(|(at, (_, more))| (at, Mentioned::by(more)))
        .collect();
    let mut sets: std::collections::BTreeSet<Vec<usize>> = Default::default();
    for name in names {
        let said_of: Vec<usize> = of_one.iter().filter(|(_, said)| said.names(name)).map(|(at, _)| *at).collect();
        if said_of.len() < 2 || said_of.len() > MOST_SWITCHES_OF_ONE_FILE || sets.contains(&said_of) {
            continue;
        }
        for chosen in 1usize..1 << said_of.len() {
            let set: Vec<usize> = said_of.iter().enumerate().filter(|(n, _)| chosen & (1 << n) != 0).map(|(_, at)| *at).collect();
            if set.len() > 1 {
                sets.insert(set);
            }
        }
    }
    (0..read.len()).map(|at| vec![at]).chain(sets).collect()
}

/// The most switches that lines about one file may stand under for the plan to say what
/// becomes of it under all of them together.
const MOST_SWITCHES_OF_ONE_FILE: usize = 6;

/// The names some statements are about.
struct Mentioned {
    names: std::collections::HashSet<String>,
    /// What follows a `/` in one of those.
    ends: std::collections::HashSet<String>,
    /// Those made from the names of a listing.
    listed: Vec<String>,
    patterns: Vec<String>,
    /// They are of every file.
    all: bool,
}

impl Mentioned {
    fn by(said: &Statements) -> Mentioned {
        let all = said.0.keys().any(|(said, _)| *said == SaidOf::AllSecondary);
        Mentioned { all, ..Mentioned::of(said.0.keys().map(|(_, name)| name)) }
    }

    fn of<'n>(names: impl Iterator<Item = &'n String>) -> Mentioned {
        let (patterns, names): (Vec<&String>, Vec<&String>) = names.partition(|name| crate::plan::is_pattern(name));
        Mentioned {
            ends: names.iter().flat_map(|name| after_each_slash(name)).map(str::to_string).collect(),
            listed: names.iter().filter(|name| crate::plan::listing::holds_stand_in(name)).map(|name| name.to_string()).collect(),
            names: names.into_iter().cloned().collect(),
            patterns: patterns.into_iter().cloned().collect(),
            all: false,
        }
    }

    fn names(&self, path: &str) -> bool {
        let path = &of_one_reading(path.to_string());
        let base = path.rsplit_once('/').map_or(path.as_str(), |(_, base)| base);
        let pattern = path.replacen(crate::plan::stems::STEM, "%", 1);
        let fits = |kept: &String| {
            *kept == pattern || [path, base].into_iter().any(|path| super::makefile::match_pattern(kept, path).is_some())
        };
        let is_of = |listed: &String| crate::plan::listing::could_name_one(listed, path);
        self.all
            || self.names.contains(path)
            || self.names_by_another_folder(path)
            || self.patterns.iter().any(fits)
            || self.listed.iter().any(is_of)
    }

    /// Whether one of them is `path` as another folder has it.
    fn names_by_another_folder(&self, path: &str) -> bool {
        self.ends.contains(path) || after_each_slash(path).any(|end| self.names.contains(end))
    }
}

/// The canonical import pipeline when the repo ships no per-import recipe: an
/// optional base-reduction (`make-base` / `base-iris` keep only the source's own
/// axioms) followed by a ⊥-locality (BOT) module over the product's seed terms.
///
/// The seed is the product's term list, `imports/<id>_terms.txt`, named whether
/// or not the tree holds it: the build reads it when it runs, makes it first
/// where a target of the plan makes it, and stops, naming it, where it is not
/// there and nothing makes it.
fn synth_import_pipeline(p: &super::ImportProduct, obobase: &str) -> Vec<Step> {
    use super::robot::{Op, SelectionSpec};
    let mut steps = Vec::new();
    if p.make_base || !p.base_iris.is_empty() {
        let base_iri = if p.base_iris.is_empty() {
            vec![format!("{obobase}/{}_", p.id.to_uppercase())]
        } else {
            p.base_iris.clone()
        };
        steps.push(Step::Op(Op::Remove(SelectionSpec {
            axioms: vec!["external".into()],
            base_iri,
            ..Default::default()
        })));
    }
    let term_files = vec![format!("imports/{}_terms.txt", p.id)];
    steps.push(Step::Op(Op::Extract {
        method: "BOT".into(),
        terms: vec![],
        term_files,
        copy_ontology_annotations: false,
        individuals: None,
        branch_from_terms: vec![],
        branch_from_term_files: vec![],
        lower_terms: vec![],
        lower_term_files: vec![],
        upper_terms: vec![],
        upper_term_files: vec![],
        intermediates: None,
        force: true,
        exclude_imports: false,
        annotate_with_source: false,
        sources: None,
        output_iri: None,
    }));
    steps
}

// --- Human stage descriptions -------------------------------------------------

/// The steps of a line's first command, which its input opens: the command
/// the recipe lets fail where the line opens with one (`cmd || true`). Reading
/// the input is the first thing that command does, so a missing input is the
/// command's failure, which the recipe tolerates.
fn first_command(line_steps: &mut Vec<Step>) -> &mut Vec<Step> {
    if matches!(line_steps.first(), Some(Step::MayFail(_))) {
        let Some(Step::MayFail(cmd)) = line_steps.first_mut() else { unreachable!() };
        return cmd;
    }
    line_steps
}

/// Whether the first step of a line that works on an ontology opens the file it
/// reads (`true`) or goes on from the ontology in hand; `None` where none does.
/// Each command in a branch, or in a list another command answers for, opens
/// its own ([`robot::parse_command`]).
fn opens_its_input(line_steps: &[Step]) -> Option<bool> {
    line_steps.iter().find_map(|step| match step {
        Step::Boundary { .. } => Some(true),
        Step::Branch { .. } if works_on_an_ontology(step) => Some(true),
        Step::Op(_) | Step::Partial { .. } => Some(false),
        Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => opens_its_input(steps),
        _ => None,
    })
}

/// Whether a path a recipe of `target` spells is the target, from the ontology
/// directory or from the repository root.
fn is_target_of<'t>(repo: &OdkRepo, target: &'t str) -> impl Fn(&str) -> bool + 't {
    let dir = repo.dir.strip_prefix(&repo.root).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    move |path| crate::build::same_target(path, target, &dir)
}

/// Drop the write of the target that the pipeline's closing write performs.
///
/// The closing write writes the target from the model the steps end with. A
/// command's `-o $@` is that write when no later step goes on past it
/// ([`made::goes_on_past`]): the rule's final `-o $@`.
///
/// Any other is where the target is written, and is kept. A later step that works
/// on the file needs it on disk: an invocation over it (MONDO's
/// `subsets/mondo-rare.owl` is `extract … --output $@ && robot annotate --input
/// $@ …`), a `cp`/`mv` of it (`-o $@` and then `cp $@ tmp/side.owl`), or a
/// command line that edits it or asks after it (`sed -i … $@`, `test -s $@`),
/// tolerated or in a branch as much as on its own. So does one that may work on
/// it and does not say so, as a script or a pattern of file names may. It would
/// otherwise take whatever an earlier build left at the target, or find nothing
/// there. A chain that goes on past it with a command that changes the model leaves
/// the target as it stands at the `-o`, not as the chain ends: MONDO's `$(ONT).owl`
/// is `merge … annotate … -o $@ convert --add-prefixes config/prefixes.jsonld
/// -f ofn -o tmp/mondo.owl.ofn`, and only `tmp/mondo.owl.ofn` declares the
/// prefixes the `convert` adds. And where a later step fails, the target is there
/// as the `-o` left it, to see what failed: `merge … -o $@ verify --queries …`, or
/// `reason … -o $@ annotate … -o $@`.
///
/// The final `-o $@` is kept too where the steps before it left the target on
/// disk and its command opens another file: what a step has written or put there
/// is the target until a step says otherwise ([`made::closing_write_follows`]).
/// `cp x.owl $@ && robot annotate --input $@ … -o $@` writes the annotated
/// ontology over the copy, and `cp x.owl $@ && robot verify --input $@ …`
/// leaves the copy as it is.
///
/// A write in a branch, or of a command the recipe lets fail, is kept whatever
/// follows it: a run may not come to it, and then makes no such write.
///
/// Returns whether the closing write stands for one left out.
///
/// [`made::closing_write_follows`]: crate::plan::made::closing_write_follows
/// [`made::goes_on_past`]: crate::plan::made::goes_on_past
fn drop_target_write(steps: &mut Vec<Step>, is_target: &dyn Fn(&str) -> bool) -> bool {
    use crate::plan::made::{closing_write_follows, goes_on_past};
    let writes_target = |s: &Step| matches!(s, Step::Op(robot::Op::Write { path }) if is_target(path));
    let Some(at) = steps.iter().rposition(writes_target).filter(|at| !goes_on_past(&steps[at + 1..], is_target)) else {
        return false;
    };
    let write = steps.remove(at);
    let closes = closing_write_follows(steps, is_target);
    if !closes {
        steps.insert(at, write);
    }
    closes
}

/// Whether `step` writes a file `is_file` names: a command's `-o`, a `convert`'s
/// output, a move or copy onto it or a shell redirect into it, or a branch that
/// may do one of these.
fn writes_file(step: &Step, is_file: &dyn Fn(&str) -> bool) -> bool {
    match step {
        Step::Op(robot::Op::Write { path }) | Step::Partial { op: robot::Op::Write { path }, .. } => is_file(path),
        Step::Op(robot::Op::Convert { output: Some(o), .. })
        | Step::Partial { op: robot::Op::Convert { output: Some(o), .. }, .. } => is_file(o),
        Step::Branch { then_steps, else_steps, .. } => {
            then_steps.iter().chain(else_steps).any(|s| writes_file(s, is_file))
        }
        Step::MayFail(cmd) => cmd.iter().any(|s| writes_file(s, is_file)),
        Step::OrElse { steps, command, .. } => {
            steps.iter().any(|s| writes_file(s, is_file)) || writes_file(&robot::answering_step(command), is_file)
        }
        s => crate::plan::gaps::recipe_outputs(std::slice::from_ref(s)).iter().any(|o| is_file(o)),
    }
}

/// Whether `step` puts a file at the path `is_file` names that is not the model
/// the steps go on with: a copy or a move onto it, a fetch to it, a shell
/// redirect into it, the results of a query, the module of a reason's
/// unsatisfiable classes, or a branch or a command the recipe
/// lets fail that may do one of these.
fn puts_file(step: &Step, is_file: &dyn Fn(&str) -> bool) -> bool {
    use crate::build::recipe::FileOp;
    match step {
        Step::File(FileOp::Copy { dst, .. } | FileOp::Move { dst, .. } | FileOp::Fetch { dst, .. }) => is_file(dst),
        Step::Op(op) => op.side_outputs().iter().any(|out| is_file(out)),
        Step::Shell { .. } => writes_file(step, is_file),
        Step::OrElse { steps, command, .. } => {
            steps.iter().any(|s| puts_file(s, is_file)) || puts_file(&robot::answering_step(command), is_file)
        }
        Step::Branch { then_steps, else_steps, .. } => {
            then_steps.iter().chain(else_steps).any(|s| puts_file(s, is_file))
        }
        Step::MayFail(cmd) => cmd.iter().any(|s| puts_file(s, is_file)),
        _ => false,
    }
}

/// Whether the model the steps go on with after `step` differs from the one it
/// was handed: every command does that but a write, and a new invocation opens
/// a model of its own.
fn changes_model(step: &Step) -> bool {
    match step {
        Step::Op(op) | Step::Partial { op, .. } => {
            !matches!(op, robot::Op::Write { .. } | robot::Op::Convert { clean_obo: None, check: None, .. })
        }
        Step::Boundary { .. } => true,
        Step::Branch { then_steps, else_steps, .. } => then_steps.iter().chain(else_steps).any(changes_model),
        Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => steps.iter().any(changes_model),
        _ => false,
    }
}

/// Record what a pipeline's tail DOES rather than how the recipe staged it.
///
/// A recipe that ends `… --output $@.tmp.owl && mv $@.tmp.owl $@` writes the
/// target once; the staging file is how it avoids leaving a half-written target
/// behind, which the pipeline's closing write already guarantees. So a closing
/// write to a staging file followed by the move of that file onto the target is
/// recorded as the write alone: a `convert` keeps its format, which the staging file's
/// name gives where it states none and the target's name gives another, and loses its
/// `output`, and a `write` — a write with no format of its own — goes
/// entirely. Where the steps before them left the target on disk there is no
/// closing write to stand for them ([`drop_target_write`]), and they stay as they
/// are.
///
/// A target whose own name gives no format has only the staging file's name to
/// say what it is written in, so there both steps stand: MONDO's `NORM` is
/// `convert -i NORM.norm -o NORM.tmp.obo && mv NORM.tmp.obo NORM`.
///
/// Two `annotate`s side by side are one annotation of the ontology, and are
/// recorded as one, unless either clears the existing annotations or both set
/// the same IRI — there the order is the meaning.
///
/// Returns whether the closing write stands for one the steps no longer state.
fn fold_output_bookkeeping(steps: &mut Vec<Step>, target: &str, is_target: &dyn Fn(&str) -> bool) -> bool {
    use crate::build::recipe::FileOp;
    let mut closes = false;
    // Where a line ends says nothing of what its steps do, and neither does a command that
    // only prints. Each is taken out with the place of the step after it, and put back there
    // while there is one.
    let mut between: Vec<(usize, Step)> = Vec::new();
    let mut at = 0;
    steps.retain(|s| {
        let is_between = matches!(s, Step::NextLine) || robot::prints_alone(s);
        if is_between {
            between.push((at, s.clone()));
        } else {
            at += 1;
        }
        !is_between
    });
    let same_file = |a: &str, b: &str| {
        std::path::Path::new(a).file_name() == std::path::Path::new(b).file_name()
    };
    let put = |steps: &[Step]| steps.iter().any(|s| puts_file(s, &|p| same_file(p, target)));
    if let [before @ .., write, Step::File(FileOp::Move { src, dst })] = steps.as_slice() {
        let staging = &steps[..steps.len() - 1];
        let staged = match write {
            Step::Op(robot::Op::Convert { output: Some(o), .. }) => Some(o),
            Step::Op(robot::Op::Write { path }) => Some(path),
            _ => None,
        };
        let folds = !put(before)
            && crate::plan::made::closing_write_follows(staging, is_target)
            && is_target(dst)
            && crate::io::Format::from_path(std::path::Path::new(target)).is_ok()
            && matches!((staged, src.as_slice()), (Some(o), [only]) if o == only && !same_file(o, target));
        if folds {
            closes = true;
            steps.pop();
            // The staging file's extension chose the format the target is
            // written in: `-o $@.owl && mv $@.owl $@` writes RDF/XML to a
            // target whose own name says otherwise.
            let staged_ext = |p: &str| {
                std::path::Path::new(p).extension().and_then(|e| e.to_str()).map(str::to_lowercase)
            };
            let target_ext = staged_ext(target);
            match steps.last_mut() {
                Some(Step::Op(robot::Op::Convert { output, format, .. })) => {
                    let staged = output.take().and_then(|path| staged_ext(&path));
                    if format.is_none() && staged != target_ext {
                        *format = staged;
                    }
                }
                Some(Step::Op(robot::Op::Write { path })) if staged_ext(path) != target_ext => {
                    let format = staged_ext(path);
                    *steps.last_mut().unwrap() = Step::Op(robot::Op::Convert {
                        format,
                        clean_obo: None,
                        output: None,
                        check: None,
                    });
                }
                _ => {
                    steps.pop();
                }
            }
        }
    }

    // A closing `convert` that names the target outright is the same write.
    let stands = put(steps);
    if let Some(Step::Op(robot::Op::Convert { output, .. })) = steps.last_mut() {
        if !stands && output.as_deref().is_some_and(is_target) {
            closes = true;
            *output = None;
        }
    }

    let mut i = 0;
    while i + 1 < steps.len() {
        let (Step::Op(robot::Op::Annotate(a)), Step::Op(robot::Op::Annotate(b))) =
            (&steps[i], &steps[i + 1])
        else {
            i += 1;
            continue;
        };
        // Two steps are one when neither depends on what the other does first:
        // header annotations and IRIs set once. What reads the IRIs or the
        // axioms (interpolation, axiom annotations, merged files, derived-from,
        // defined-by) stays a step of its own.
        let alone = |s: &robot::AnnotateSpec| {
            s.remove_annotations
                || s.interpolate
                || !s.axiom_annotations.is_empty()
                || !s.annotation_files.is_empty()
                || s.annotate_derived_from
                || s.annotate_defined_by
        };
        let independent = !alone(a)
            && !alone(b)
            && !(a.ontology_iri.is_some() && b.ontology_iri.is_some())
            && !(a.version_iri.is_some() && b.version_iri.is_some());
        if !independent {
            i += 1;
            continue;
        }
        let Step::Op(robot::Op::Annotate(b)) = steps.remove(i + 1) else { unreachable!() };
        between.retain(|(at, step)| *at != i + 1 || !matches!(step, Step::NextLine));
        between.iter_mut().filter(|(at, _)| *at > i + 1).for_each(|(at, _)| *at -= 1);
        let Step::Op(robot::Op::Annotate(a)) = &mut steps[i] else { unreachable!() };
        a.ontology_iri = a.ontology_iri.take().or(b.ontology_iri);
        a.version_iri = a.version_iri.take().or(b.version_iri);
        a.annotations.extend(b.annotations);
        a.link_annotations.extend(b.link_annotations);
        a.language_annotations.extend(b.language_annotations);
        a.typed_annotations.extend(b.typed_annotations);
    }
    let held = steps.len();
    for (at, step) in between.into_iter().rev() {
        let at = at.min(held);
        let parts_two = || at > 0 && steps.get(at).is_some_and(|next| !matches!(next, Step::NextLine));
        if !matches!(step, Step::NextLine) || parts_two() {
            steps.insert(at, step);
        }
    }
    closes
}

/// Expand a rule's prerequisites for a concrete `target` (with optional pattern
/// `stem`). This applies the pattern stem (`%`) AND a *second expansion* pass
/// (`.SECONDEXPANSION`): a prerequisite such as UBERON's
/// `$$(COLLECTED_$$*_SOURCES)` survives the first ingest pass as the literal
/// `$(COLLECTED_$*_SOURCES)` and is only resolved here, with `$*`/`$@` bound, into
/// the concrete file list it names. A single prerequisite token may expand to
/// several whitespace-separated files (a computed variable holding a list), so the
/// result is flattened.
pub(super) fn expanded_prereqs(
    repo: &OdkRepo,
    rule: &super::makefile::Rule,
    stem: Option<&Stem>,
    target: &str,
) -> Vec<String> {
    expanded_prereqs_opt(repo, rule, stem, target, true)
}

/// [`expanded_prereqs`], optionally WITHOUT the order-only prerequisites, each
/// file once, however often the rule names it. `$^` and `$<` are of the normal
/// ones alone: OBA's
/// `$(IMPORTSEED): $(PRESEED) $(TMPDIR)/all_pattern_terms.txt | $(TMPDIR)` runs
/// `cat $^ | sort | uniq > $@`, and including `tmp` would make it `cat: tmp: Is a
/// directory`.
pub(super) fn expanded_prereqs_opt(
    repo: &OdkRepo,
    rule: &super::makefile::Rule,
    stem: Option<&Stem>,
    target: &str,
    order_only: bool,
) -> Vec<String> {
    let named = named_prereqs(repo, rule, stem, target, order_only);
    // Where a prerequisite stands for the names of a listing, each file is
    // named once, at the place that names it first, and the target never.
    match crate::plan::listing::prerequisites(&named, target) {
        Ok(named) => named,
        // A target no plan keeps has its prerequisites stated by none.
        Err(_) if repo.make.is_a_plugin(target) => named,
        Err(e) => {
            repo.make.refuse(e.to_string());
            named
        }
    }
}

/// Those of `needs`, all a target needs, that are none of `normal`, its
/// prerequisites that are not order-only. The files of a pattern a second expansion
/// names are read for each list anew.
fn order_only_of(needs: &[String], normal: &[String]) -> Vec<String> {
    use crate::plan::listing::same_prerequisite;
    needs.iter().filter(|need| !normal.iter().any(|name| same_prerequisite(name, need))).cloned().collect()
}

/// What the recipe of `rule`, the rule for `target`, reads as its prerequisites.
fn listed_prereqs(repo: &OdkRepo, rule: &super::makefile::Rule, stem: Option<&Stem>, target: &str) -> Needed {
    let [all, normal] = [true, false].map(|order_only| named_prereqs(repo, rule, stem, target, order_only));
    let needed = Needed::among(&all, &normal, target);
    Needed { once: one_file::told_apart(&needed.once, &[], &repo.make.of_one_file.borrow()), ..needed }
}

/// The prerequisites `rule` names for `target`, as often as it names each, in the order
/// they are made: with the order-only ones among them where `order_only` asks for those.
fn named_prereqs(
    repo: &OdkRepo,
    rule: &super::makefile::Rule,
    stem: Option<&Stem>,
    target: &str,
    order_only: bool,
) -> Vec<String> {
    let mut autos = Autos::default();
    autos.set("@", target);
    if let Some(s) = stem.or(rule.stem.as_ref()) {
        autos.set("*", &crate::plan::stem_values::given_by_the_stem(s, target));
    }
    // Order-only prerequisites are dependencies too — they just don't feed
    // `$^`/`$<`. Callers that build the graph need both; callers that expand the
    // automatic variables use `rule.prereqs` directly.
    let names: Vec<String> = rule
        .in_order()
        .into_iter()
        .filter(|(_, is_order_only)| order_only || !is_order_only)
        .flat_map(|(p, _)| {
            // A wildcard that a second expansion gives or the text of a pattern
            // rule's `%` completes is read here, any other with its rule.
            let of_a_pattern = stem.filter(|_| crate::plan::is_pattern(p));
            let completed = p.contains('$') || of_a_pattern.is_some();
            let is_a_name = repo.make.is_a_name_with_a_dollar(p);
            // The folder a pattern is matched without stands in front of each
            // name a prerequisite with a `%` gives, once it is expanded.
            let (p, folder) = match of_a_pattern.and_then(|s| Some((s, crate::plan::around_the_percent(p)?))) {
                Some((s, (opens, closes))) => {
                    // What the name holds of a `$` is no reference.
                    let text = if is_a_name { s.text.clone() } else { s.text.replace('$', "$$") };
                    (format!("{opens}{text}{closes}"), s.folder.as_str())
                }
                None => (p.clone(), ""),
            };
            // Re-expand: a no-op for ordinary prerequisites (already fully expanded
            // at ingest, no `$` left), and the deferred second expansion for
            // `.SECONDEXPANSION` ones.
            let names = match is_a_name {
                true => p,
                false => repo.make.expand_prerequisites(&p, &autos, target),
            };
            names
                .split_whitespace()
                .map(|word| format!("{folder}{}", crate::plan::plain_name(word)))
                .map(|word| if completed { repo.make.files_named(&word, target) } else { word })
                // A target made from each name of a pattern is named as its
                // own rule names it.
                .map(|word| repo.make.ruled_name(&word).unwrap_or(word))
                .collect::<Vec<_>>()
        })
        .collect();
    repo.make.note_files_needed(names.iter());
    names
}

/// The ID policy `mint` draws definitive IDs from where its command names none:
/// the one file of this name beside the edit file.
const ID_RANGES: &str = "*-idranges.owl";

#[cfg(test)]
mod recipe_only_tests {
    use super::*;

    /// A variable only recipes read is a parameter of the build where a
    /// recipe's `if` tests it, or where every reading of it can be handed a
    /// run's value: the test of an `if`, a command line a shell reads, a file
    /// a step removes or writes a message to, the one word of an option that says how
    /// an ontology command does its work. Any other reading in an ontology
    /// command, in a copy, as the program a step runs, or under a function
    /// leaves it a variable the plan is written under.
    #[test]
    fn a_variable_only_recipes_read_is_a_parameter_where_each_reading_can_be_handed_a_value() {
        let told = |text: &str| -> Option<Vec<String>> {
            let under = super::super::makefile::Under { recipe_only: Some(&[]), ..Default::default() };
            let mut make = MakeModel::with_flags(Path::new("."), &[], under);
            make.overlay_text(text).unwrap();
            recipe_only(&mut make).map(|names| names.into_iter().collect())
        };
        let named = |names: &[&str]| Some(names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        assert_eq!(told("QUICK = false\nout.txt:\n\tif [ $(QUICK) = false ]; then echo slow > $@; fi\n"), named(&["QUICK"]));
        assert_eq!(
            told("GITHUB_ACTION = false\nROBOT = robot\nout.owl: in.owl\n\tif [ $(GITHUB_ACTION) = false ]; then $(ROBOT) merge -i $< -o $@; fi\n"),
            named(&["GITHUB_ACTION"])
        );
        assert_eq!(told("CLEANFILES = a.tmp\nclean:\n\trm -f $(CLEANFILES)\n"), named(&["CLEANFILES"]));
        assert_eq!(told("WHO = alice\nout.txt:\n\techo \"who=$(WHO)\" > $@\n"), named(&["WHO"]));
        assert_eq!(told("DIR = tmp\nout.txt:\n\tif [ -f $(DIR)/in.txt ]; then cat $(DIR)/in.txt > $@; fi\n"), named(&["DIR"]));
        assert_eq!(
            told("SUM = abc\nout.txt:\n\tif [ \"$$(cat sum.txt)\" = \"$(SUM)\" ]; then touch $@; fi\n"),
            named(&["SUM"])
        );
        assert_eq!(
            told("QUICK = false\nUNLESS_QUICK = [ $(QUICK) = false ]\nout.txt:\n\tif $(UNLESS_QUICK); then touch $@; fi\n"),
            named(&["QUICK", "UNLESS_QUICK"])
        );
        // One made of others is a parameter, and so is each it is made of that no other
        // reading states.
        assert_eq!(told("A = a\nB = b\nX = $(A) $(B)\nout.txt: $(B)\n\techo $(X) > $@\n"), named(&["A", "X"]));
        assert_eq!(told("A = a\nX = $(A) x\nY = $(X) y\nout.txt:\n\techo $(Y) > $@\n"), named(&["A", "X", "Y"]));
        assert_eq!(told("A = a\nX = $(A) x\nout.txt:\n\techo $(words $(X)) > $@\n"), named(&[]));
        assert_eq!(told("A = a\nX = $(words $(A)) x\nout.txt:\n\techo $(X) > $@\n"), named(&["X"]));
        // Not one that is something else for each target or each run, or that a line calls.
        assert_eq!(told("A = a\nX = $@ $(A)\nout.txt:\n\techo $(X) > $@\n"), named(&["A"]));
        assert_eq!(told("A = a\nX = $(shell date) $(A)\nout.txt:\n\techo $(X) > $@\n"), named(&["A"]));
        assert_eq!(told("A = a\nX = $(1) $(A)\nout.txt:\n\techo $(call X,b) > $@\n"), named(&["A"]));
        assert_eq!(told("IMP = true\nA = a\nX = $(IMP) $(A)\nifeq ($(IMP),true)\nendif\nout.txt:\n\techo $(X) > $@\n"), named(&["A"]));
        // An option of an ontology command that says how it does its work takes one word.
        let report = |line: &str| told(&format!("ROBOT = robot\nON = none\nLABEL = -l true\nout.tsv: in.owl\n\t{line}\n"));
        assert_eq!(report("$(ROBOT) report -i $< $(LABEL) --fail-on $(ON) -o $@"), named(&["ON"]));
        assert_eq!(report("if [ -f $< ]; then robot report -i $< -F $(ON) -o $@; fi"), named(&["ON"]));
        assert_eq!(report("robot report -i $< --fail-on $(ON) -o $(ON)"), named(&[]));
        assert_eq!(report("robot report -i $(ON) -o $@"), named(&[]));
        assert_eq!(report("robot report -i $< --profile $(ON) -o $@"), named(&[]));
        assert_eq!(report("robot validate-profile -i $< --profile $(ON) -o $@"), named(&["ON"]));
        // So does one of a command that is a step of a chain.
        let step = |line: &str| told(&format!("ON = ofn\nout.owl: in.owl\n\trobot {line} -o $@\n"));
        assert_eq!(step("convert -i $< --format $(ON)"), named(&["ON"]));
        assert_eq!(step("reason -i $< -r $(ON) annotate --ontology-iri http://x.org/out.owl"), named(&["ON"]));
        assert_eq!(step("reason -i $< --axiom-generators $(ON)"), named(&[]));
        assert_eq!(step("extract -i $< --method $(ON) --term http://x.org/A"), named(&[]));
        assert_eq!(step("query -i $< --format $(ON) --query q.rq q.txt"), named(&["ON"]));
        assert_eq!(step("query -i $< --format $(ON) --queries q.rq"), named(&[]));
        assert_eq!(step("convert -i $<.$(ON) --format $(ON)"), named(&[]));
        assert_eq!(
            told("ROBOT = robot\nWHO = alice\nout.owl: in.owl\n\techo $(WHO) > who.txt && $(ROBOT) convert -i $< -o $@\n"),
            named(&[])
        );
        assert_eq!(told("HEAP = 20G\nout.owl: in.owl\n\tOWLTOOLS_MEMORY=$(HEAP) owltools $< -o $@\n"), named(&[]));
        assert_eq!(told("KIND = elk\noort: in.owl\n\tontology-release-runner --reasoner $(KIND) $< --outdir $@\n"), named(&[]));
        // Whatever names the program a line runs, the line runs it.
        assert_eq!(
            told("QELK = --silence-elk\nOWLTOOLS = owltools --use-catalog\nout.txt: in.owl\n\t$(OWLTOOLS) $< $(QELK) -u > $@\n"),
            named(&[])
        );
        // A value a command of owlmake's own could not take as a parameter
        // would leave the command to a shell, and to a program of the machine's.
        assert_eq!(
            told(
                "BABELON = babelon -q\nADAPTER = simpleobo:x.obo\nFIELDS = rdfs:label\n\
                 out.tsv: x.obo in.tsv\n\
                 \t$(BABELON) prepare-translation in.tsv \\\n\
                 \t\t--oak-adapter $(ADAPTER) \\\n\
                 \t\t--language-code jp \\\n\
                 \t\t$(foreach n,$(FIELDS), --field $(n)) \\\n\
                 \t\t-o $@\n"
            ),
            named(&[])
        );
        // owlmake copies a release it publishes under a second name itself.
        assert_eq!(told("RELEASEDIR = ../..\nrelease: x.owl\n\tcp $^ $(RELEASEDIR)\n"), named(&[]));
        // A test the value would decide is kept whatever else reads the variable.
        assert_eq!(
            told("SET = a\nout.txt:\n\tcp $(SET).txt $@\n\tif [ $(SET) = a ]; then echo first >> $@; fi\n"),
            named(&["SET"])
        );
        // The program a step runs is one the plan requires by its path.
        assert_eq!(told("SCRIPTS = ../scripts\nout.txt:\n\t$(SCRIPTS)/run.sh > $@\n"), named(&[]));
        // A function takes the value up while the line is read; one reading the plan states is enough.
        assert_eq!(told("N = a b\nout.txt:\n\techo $(words $(N)) > $@\n"), named(&[]));
        assert_eq!(told("N = a b\nout.txt:\n\techo $(N) > $@\n\techo $(words $(N)) >> $@\n"), named(&[]));
        // No recipe names one: the configuration is not read a second time.
        assert_eq!(told("QUICK = false\nout.txt:\n\ttouch $@\n"), None);
        assert_eq!(told("SET = a\nout.txt: $(SET).txt\n\tcp $(SET).txt $@\n"), None);
        assert_eq!(told("QUICK ?= false\nout.txt:\n\tif [ $(QUICK) = false ]; then touch $@; fi\n"), None);
    }
}

#[cfg(test)]
mod target_write_tests {
    use super::*;

    /// The writes of `target` the planner keeps among the steps of `line`.
    fn kept_writes(line: &str, target: &str) -> Vec<String> {
        let mut steps = recorded_steps(line, "robot");
        drop_target_write(&mut steps, &|p| p == target);
        steps
            .iter()
            .filter_map(|s| match s {
                Step::Op(Op::Write { path }) => Some(path.clone()),
                _ => None,
            })
            .collect()
    }

    /// A command's `-o $@` is the closing write when nothing after it works on an
    /// ontology or can fail. Where the chain goes on past it, it is kept: the target
    /// holds the document as it stood there, also when a later command fails.
    #[test]
    fn a_write_of_the_target_the_chain_goes_on_from_is_kept() {
        // MONDO's `$(ONT).owl`: the prefixes are added after the target is written.
        assert_eq!(
            kept_writes(
                "robot merge -i r.owl annotate -V http://x/v/x.owl -o x.owl \
                 convert --add-prefixes p.jsonld -f ofn -o tmp/x.owl.ofn",
                "x.owl"
            ),
            ["x.owl"],
            "the write of x.owl is dropped, so x.owl is written as the chain ends, with the prefixes added after it"
        );
        // The rule's final `-o $@`, and one that only words follow.
        for line in ["robot annotate -i r.owl -V http://x/v/x.owl -o x.owl", "robot merge -i r.owl -o x.owl && echo made"] {
            assert!(kept_writes(line, "x.owl").is_empty(), "{line}");
        }
        // A later command that fails leaves what this one wrote: one that writes other
        // files, one that writes none, one that writes the target again.
        for later in ["convert -f obo -o x.obo", "verify --queries q.rq", "&& test -f y.owl"] {
            let line = format!("robot merge -i r.owl -o x.owl {later}");
            assert_eq!(kept_writes(&line, "x.owl"), ["x.owl"], "{line}");
        }
        assert_eq!(kept_writes("robot merge -i r.owl -o x.owl reason -o x.owl", "x.owl"), ["x.owl", "x.owl"]);
    }

    /// Once a step puts a file at the target, the target is that file and no
    /// closing write goes over it, so a command's `-o $@` after it is kept.
    #[test]
    fn a_write_over_a_file_a_step_put_at_the_target_is_kept() {
        let after = |put: &str| {
            kept_writes(&format!("{put} && robot annotate -i tmp/x.owl -V http://x/v/x.owl -o tmp/x.owl"), "tmp/x.owl")
        };
        for put in [
            "cp y.owl tmp/x.owl",
            "mv y.owl tmp/x.owl",
            "wget http://example.org/y.owl -O tmp/x.owl",
            "sed s/a/b/ y.owl > tmp/x.owl",
            "robot query -i y.owl --query q.rq tmp/x.owl",
        ] {
            assert_eq!(after(put), ["tmp/x.owl"], "{put}");
        }
        // A copy of the target to somewhere else puts nothing there.
        assert!(after("cp y.owl tmp/y.owl").is_empty());
    }
}

#[cfg(test)]
mod pattern_target_tests {
    use super::*;

    /// A plan reads the configuration under each value of a switch, for each case of a
    /// parameter, and without the blank a value ends with, and for each two of these. A
    /// pattern target that every reading states alike is held to its rule in one of them.
    #[test]
    fn a_pattern_target_is_held_to_its_rule_once_however_often_the_configuration_is_read() {
        let root = crate::scratch::dir().join("held_once");
        let dir = root.join("src/ontology");
        std::fs::create_dir_all(&dir).unwrap();
        let text = "IMP = true\nMIR = true\nMODE ?= slow\nID_human = 9606\nID_mouse = 10090\n\
                    FIRST = one # said first\nSECOND = two # said second\n\
                    all: a.txt b.txt c.txt notes.txt human.id\n\
                    ifeq ($(IMP),true)\na.txt:\n\techo a > $@\nendif\n\
                    ifeq ($(MIR),true)\nb.txt:\n\techo b > $@\nendif\n\
                    ifeq ($(MODE),fast)\nc.txt:\n\techo fast > $@\nelse\nc.txt:\n\techo slow > $@\nendif\n\
                    notes.txt:\n\techo '$(FIRST)$(SECOND)' > $@\n\
                    %.id:\n\techo $(ID_$*) > $@\n";
        std::fs::write(dir.join("Makefile"), text).unwrap();
        let repo = OdkRepo::load(&root).unwrap();
        // What planning a repository finds is noted in the copy of it that is planned.
        let repo = repo.to_plan();
        let plan = super::build(&repo, &[]).unwrap();
        let stated: Vec<(&str, bool)> =
            plan.pattern_targets.iter().map(|a| (a.target.as_str(), a.stem_values.is_empty())).collect();
        assert_eq!(stated, [("{stem}.id", false)]);
        assert_eq!(repo.make.holdings.borrow().len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}
