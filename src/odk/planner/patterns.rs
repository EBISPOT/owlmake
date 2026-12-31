//! What the plan says of the pattern targets under the other values of the switches.
//!
//! A pattern rule stands for every name of its shape, and several may stand for one
//! name: the first that has what it needs makes it. So what a run builds depends on
//! which of the rules there are and on their order, and a switch may change both. The
//! plan states them as one list of entries, and each entry says, for the values of the
//! switches that make it another, how it is then: another rule, or none. A run reads the
//! list from the first entry to the last, passing over those with no rule in it, and
//! [`attach`] sees to it that what is left is what the configuration defines for the
//! values of that run, in its order.

use super::{as_written, built_alike, own_rule_of, plan_rule_by, plan_rule_read, ways_given_a_variable, with_no_rule, OnlyThere, OtherHalf, Patterned};
use crate::odk::makefile::MakeModel;
use crate::odk::OdkRepo;
use crate::plan::listing::in_any_list;
use crate::plan::stems::{made_for, spelled_target, Stem, MARK};
use crate::plan::step::Step;
use crate::plan::{ArtefactPlan, Branch};
use std::collections::BTreeSet;

/// Whether a line gives `name`, which several pattern rules may make, a variable of its own,
/// or a rule of its own that has no recipe gives it more to need.
pub(super) fn is_given_its_own(make: &MakeModel, name: &str) -> bool {
    let given = !make.joined_rules(name).is_empty() || !make.own_variables(name).is_empty();
    given && make.made_by_patterns(name).len() > 1
}

/// Have `patterned`, the pattern targets `make` has, say how each of them makes those of
/// `names` that it does not say it for among all the names of its shape: a line gives the
/// name a variable of its own, a rule of its own gives it more to need and the recipe names
/// all a target needs, or the pattern target cannot be stated once for every name
/// ([`Patterned::refused`]), or makes the name otherwise for a target that is given a
/// variable ([`ways_given_a_variable`]). Such a name gets an entry to itself
/// ([`ArtefactPlan::only_for`]), ahead of the entry for every name.
///
/// The first pattern rule that makes a name is the one the plan states the name itself by.
pub(super) fn state_single_names(
    repo: &OdkRepo,
    make: &MakeModel,
    robot_prefix: &str,
    names: &[String],
    patterned: &mut Vec<Patterned>,
) {
    let asked_before = (make.uncarried.borrow().clone(), make.unknown_functions.borrow().clone());
    let of_another = ways_given_a_variable(repo, make, robot_prefix, names);
    (*make.uncarried.borrow_mut(), *make.unknown_functions.borrow_mut()) = asked_before;
    for name in names.iter().filter(|name| !make.stated.contains(*name)) {
        let given = is_given_its_own(make, name);
        for (by, rule, stem) in make.made_by_patterns(name).into_iter().skip(1) {
            let nth = make.pattern_rules.iter().position(|r| std::ptr::eq(r, by));
            let is_it = |p: &Patterned| {
                p.nth == nth
                    && p.target.only_for.is_none()
                    && Stem::of(&p.target.target, MARK, name).as_ref() == Some(&stem)
            };
            // What the repository's file states of a pattern target it says of each name.
            let given_another = nth.and_then(|nth| of_another.get(&(name.clone(), nth)));
            let may_differ = |at: &usize| {
                patterned[*at].of_the_file.is_none() && (given || given_another.is_some() || patterned[*at].refused)
            };
            let Some(at) = patterned.iter().position(is_it).filter(may_differ) else { continue };
            let asked_before = (make.uncarried.borrow().clone(), make.unknown_functions.borrow().clone());
            let by = || Some((rule, Some(stem.clone())));
            let planned = plan_rule_by(repo, make, robot_prefix, name, false, by());
            // What it needs says whether it is the rule for the name, refused or not.
            let needing = planned.as_ref().filter(|a| given_another.is_some() || crate::plan::stems::is_refused(a));
            let needing = needing.and_then(|_| plan_rule_read(repo, make, robot_prefix, name, by()));
            let asked = (make.uncarried.replace(asked_before.0), make.unknown_functions.replace(asked_before.1));
            let mut why: Vec<String> = asked.0.difference(&make.uncarried.borrow()).cloned().collect();
            let unknown = make.unknown_functions.borrow();
            let calls = |f: &String| format!("it calls `{f}`, a function owlmake does not implement");
            why.extend(asked.1.difference(&unknown).map(calls));
            why.extend(given_another.cloned());
            drop(unknown);
            let Some(mut planned) = planned else { continue };
            if !why.is_empty() {
                let message = format!("no plan can state how `{name}` is made: {}", why.join("; "));
                (planned.steps, planned.gaps) = (vec![Step::Refused { message }], Vec::new());
            }
            let for_every_name = &patterned[at];
            let as_the_others = || -> anyhow::Result<bool> {
                let made = made_for(&spelled_target(&for_every_name.target)?, &stem)?;
                Ok(made_alike(&planned, &made.joined_to(&own_rule_of(repo, make, name))))
            };
            match as_the_others() {
                Ok(true) => continue,
                Ok(false) => {}
                Err(e) => {
                    make.refuse(format!("{e:#}"));
                    continue;
                }
            }
            if let Some(needing) = needing {
                (planned.needs, planned.order_only) = (needing.needs, needing.order_only);
            }
            let target = ArtefactPlan {
                target: for_every_name.target.target.clone(),
                only_for: Some(name.clone()),
                terminal: for_every_name.target.terminal,
                not_for: for_every_name.target.not_for.clone(),
                made_with: for_every_name.target.made_with.clone(),
                intermediate: false,
                own_rule: None,
                ..planned
            };
            let (refused, guards) = (crate::plan::stems::is_refused(&target), for_every_name.guards.clone());
            patterned.insert(at, Patterned { target, refused, guards, of_the_file: None, nth });
        }
    }
}

/// Whether a target planned by the rule for its name and one `made` by a pattern target
/// are the same, whichever list a name either needs is read in.
pub(super) fn made_alike(planned: &ArtefactPlan, made: &ArtefactPlan) -> bool {
    let each = |needs: &[String]| needs.iter().map(|need| in_any_list(need)).collect();
    let needing = |a: &ArtefactPlan| ArtefactPlan {
        input: a.input.as_deref().map(in_any_list),
        needs: each(&a.needs),
        order_only: each(&a.order_only),
        ..a.clone()
    };
    built_alike(&needing(planned), &needing(made))
}

/// What a pattern target is for: the names of a shape, or one of them.
type For = (String, Option<String>);

fn is_for(a: &ArtefactPlan) -> For {
    (a.target.clone(), a.only_for.clone())
}

/// Have `stated`, the pattern targets of the plan, say how a run of `half` has them.
/// `alone` are the switches of a half of several, each by itself, and nothing for a half
/// of one switch.
///
/// An entry stands for the rule it is of in each half, told by the steps, by what it
/// needs, or by its place among those for its name. A rule that stands in another order in
/// `half` than its entry does has an entry more, which has a rule there alone.
///
/// Where `half` has no rule for a name at all, the refresh group of its switch says so:
/// it keeps the files there are.
///
/// `named` are the targets the plan states ([`state_single_names`]).
pub(super) fn attach(
    repo: &OdkRepo,
    make: &MakeModel,
    robot_prefix: &str,
    half: &OtherHalf,
    alone: &[&OtherHalf],
    named: &[String],
    stated: &mut Vec<Patterned>,
) -> Attached {
    let mut there = half.patterns().to_vec();
    state_single_names(&half.repo, &half.repo.make, robot_prefix, named, &mut there);
    let there: Vec<Patterned> =
        there.into_iter().map(|p| Patterned { target: half.refused(p.target, &[]), ..p }).collect();
    let says: Vec<ArtefactPlan> = stated.iter().map(|a| half.as_the_plan_says(&a.target)).collect();
    let written_here: Vec<serde_json::Value> = says.iter().map(as_written).collect();
    let written_there: Vec<serde_json::Value> = there.iter().map(|p| as_written(&p.target)).collect();
    let alike = |i: usize, j: usize| {
        let (here, there) = (&says[i], &there[j].target);
        !here.missing_rule
            && written_here[i] == written_there[j]
            && (here.terminal, &here.made_with) == (there.terminal, &there.made_with)
    };
    let names: BTreeSet<For> = stated.iter().chain(&there).map(|a| is_for(&a.target)).collect();
    let patterns: BTreeSet<&String> = names.iter().map(|(pattern, _)| pattern).collect();
    let together = in_order_together(&patterns);
    let set_of = |a: &Patterned| together.iter().position(|names| names.contains(&a.target.target.as_str()));
    let sets_here: Vec<_> = stated.iter().map(set_of).collect();
    let sets_there: Vec<_> = there.iter().map(set_of).collect();

    // Where the entry of each rule of `half` stands.
    let mut places: Vec<Option<usize>> = vec![None; there.len()];
    {
        // How much says that the entry `i` and the rule `j` are one, or nothing where they
        // cannot be.
        let likeness = |i: usize, j: usize| -> usize {
            let (a, b) = (&stated[i].target, &there[j].target);
            let needs = |needs: &[String], order_only: &[String]| *needs == b.needs && *order_only == b.order_only;
            if is_for(a) != is_for(b) || stated[i].of_the_file != there[j].of_the_file {
                0
            } else if stated[i].of_the_file.is_some() || alike(i, j) {
                100
            } else if (!a.missing_rule && needs(&a.needs, &a.order_only))
                || a.branches.iter().any(|b| !b.missing_rule && needs(&b.needs, &b.order_only))
            {
                10
            } else {
                usize::from(!says[i].missing_rule)
            }
        };
        for set in (0..together.len()).map(Some) {
            let of_the_set = |sets: &[Option<usize>]| (0..sets.len()).filter(|at| sets[*at] == set).collect::<Vec<_>>();
            for (i, j) in one_with_another(&of_the_set(&sets_here), &of_the_set(&sets_there), &likeness) {
                places[j] = Some(i);
            }
        }
    }

    let mut branches: Vec<(usize, Branch)> = Vec::new();
    for (name, only_for) in &names {
        let is_it = |a: &ArtefactPlan| a.target == *name && a.only_for == *only_for;
        let here: Vec<usize> = (0..stated.len()).filter(|i| is_it(&stated[*i].target)).collect();
        let is_there = there.iter().any(|p| p.target.target == *name);
        // Whether a run of `half` keeps the files of the name, by a switch that leaves it no
        // rule for one and that no entry says anything of.
        let said = |i: &usize| crate::plan::stated_under(&stated[*i].target.branches, &|flag| half.has_on(flag));
        let said: BTreeSet<&str> = here.iter().flat_map(said).collect();
        let says_nothing_of = |one: &&&OtherHalf| !one.values.keys().any(|flag| said.contains(flag.as_str()));
        let kept = alone.iter().filter(says_nothing_of).any(|one| one.gone.contains(name));
        if !is_there && (kept || (alone.is_empty() && !half.turns_one_on())) {
            continue;
        }
        // What the repository's file states of a pattern target it says itself, for every value.
        for i in here.into_iter().filter(|i| stated[*i].of_the_file.is_none()) {
            let rule = places.iter().position(|at| *at == Some(i));
            let refused = |a: &ArtefactPlan| matches!(a.steps.as_slice(), [Step::Refused { .. }]);
            let agrees = match rule {
                Some(j) => !kept && (alike(i, j) || (refused(&says[i]) && refused(&there[j].target))),
                None => says[i].missing_rule,
            };
            if !agrees {
                let none = with_no_rule(name);
                branches.push((i, half.branch_of(rule.map_or(&none, |j| &there[j].target))));
            }
        }
    }
    let covered = match alone.is_empty() {
        true => covered(repo, make, half, stated, &there, &branches, &places),
        false => Covered::default(),
    };
    let mut found = !branches.is_empty();
    for (i, branch) in branches {
        stated[i].target.branches.push(branch);
    }

    // The rules `half` alone has, each after the ones it comes after there.
    let mut only_there = Vec::new();
    for j in 0..there.len() {
        if places[j].is_some() {
            continue;
        }
        let Patterned { target, guards, .. } = &there[j];
        let with_it = |k: &usize| sets_there[*k] == sets_there[j];
        let after = places[..j].iter().flatten().max().map_or(0, |at| at + 1);
        let least = (0..j).filter(with_it).filter_map(|k| places[k]).max().map_or(0, |at| at + 1);
        let most = (j + 1..there.len()).filter(with_it).filter_map(|k| places[k]).min().unwrap_or(stated.len());
        let at = after.clamp(least, most);
        let entry = ArtefactPlan {
            branches: vec![half.branch_of(target)],
            only_for: target.only_for.clone(),
            ..with_no_rule(&target.target)
        };
        // A group keeps its targets by name while its switch is off, and a rule
        // for this pattern that is there with the switch off is none of it.
        let another = stated.iter().any(|a| a.target.target == target.target && !a.target.missing_rule);
        let turned_on = |flag: &str| half.values.get(flag).is_some_and(|value| half.repo.make.turned_on(flag, value));
        let guards: Vec<String> = guards.iter().filter(|flag| !another || turned_on(flag)).cloned().collect();
        if entry.only_for.is_none() {
            only_there.push(half.only_there(entry.clone(), guards.clone()));
        }
        stated.insert(at, Patterned { target: entry, refused: false, guards, of_the_file: None, nth: None });
        places.iter_mut().flatten().filter(|place| **place >= at).for_each(|place| *place += 1);
        places[j] = Some(at);
        found = true;
    }
    Attached { found, only_there, covered }
}

/// What [`attach`] had the plan say.
pub(super) struct Attached {
    /// That it had the plan say anything.
    pub(super) found: bool,
    /// The entries it added, which have no rule as the plan is written.
    pub(super) only_there: Vec<OnlyThere>,
    pub(super) covered: Covered,
}

/// The patterns the refresh group of a switch covers, as [`OtherHalf`] has them.
#[derive(Default)]
pub(super) struct Covered {
    guarded: Vec<String>,
    gone: Vec<String>,
    alike: Vec<String>,
}

impl Covered {
    /// Add them to the targets that `half`, the other value of the switch, has.
    pub(super) fn by(self, half: &mut OtherHalf) {
        half.guarded.extend(self.guarded);
        half.gone.extend(self.gone);
        half.alike.extend(self.alike);
    }
}

/// The patterns the refresh group of the one switch of `half` covers: those it takes
/// every rule of away, which it keeps the files of, and those it gives a rule. One that is
/// made by the same rules under either value is none of it.
fn covered(
    repo: &OdkRepo,
    make: &MakeModel,
    half: &OtherHalf,
    stated: &[Patterned],
    there: &[Patterned],
    branches: &[(usize, Branch)],
    places: &[Option<usize>],
) -> Covered {
    let of_every_name = |a: &Patterned| a.target.only_for.is_none();
    let here = stated.iter().filter(|a| !a.target.missing_rule && of_every_name(a));
    let names: BTreeSet<&String> = here.map(|a| &a.target.target).collect();
    let under = |guards: &[String]| guards.iter().any(|flag| half.values.contains_key(flag));
    let mut covered = Covered::default();
    for name in names {
        let stands_under = make.rule_for(name).is_some_and(|(rule, _)| under(&rule.guards));
        let is_one = |j: &usize| there[*j].target.target == *name && of_every_name(&there[*j]);
        let rules: Vec<usize> = (0..there.len()).filter(is_one).collect();
        if rules.is_empty() {
            // Where the switch is what turns them off. Turned on, it keeps nothing.
            if !half.turns_one_on() {
                covered.gone.push(name.clone());
                covered.guarded.extend((!stands_under).then(|| name.clone()));
            }
            continue;
        }
        let changed = |j: &&usize| branches.iter().any(|(i, _)| places[**j] == Some(*i));
        let given_another = make.own_variables(name) != half.repo.make.own_variables(name);
        if !stands_under && rules.iter().filter(changed).any(|j| given_another || under(&there[*j].guards)) {
            covered.guarded.push(name.clone());
        }
        // What a plan file says a target stands under (`when`) is where it exists.
        let is_it = |i: usize| stated[i].target.target == *name && of_every_name(&stated[i]);
        if stands_under && repo.spec.is_none() && !branches.iter().any(|(i, _)| is_it(*i)) {
            covered.alike.push(name.clone());
        }
    }
    covered
}

/// The names of pattern targets in the sets whose order counts: any two of a set may be
/// for one name, with stems of one length, or are joined by others that are.
fn in_order_together<'n>(names: &BTreeSet<&'n String>) -> Vec<BTreeSet<&'n str>> {
    let mut sets: Vec<BTreeSet<&str>> = Vec::new();
    for name in names {
        let (with, others): (Vec<_>, Vec<_>) =
            sets.into_iter().partition(|set: &BTreeSet<&str>| set.iter().any(|other| may_be_for_one_name(name, other)));
        sets = others;
        sets.push(with.into_iter().flatten().chain([name.as_str()]).collect());
    }
    sets
}

/// Whether a name may fit both `a` and `b`, the names of two pattern targets, with stems
/// of one length: then the first of the two in the plan makes it.
fn may_be_for_one_name(a: &str, b: &str) -> bool {
    let (Some((a_opens, a_closes)), Some((b_opens, b_closes))) = (a.split_once(MARK), b.split_once(MARK)) else {
        return a == b;
    };
    // One with no folder is for a name in any, by its last part.
    let opens_alike = a.contains('/') != b.contains('/') || a_opens.starts_with(b_opens) || b_opens.starts_with(a_opens);
    a_opens.len() + a_closes.len() == b_opens.len() + b_closes.len()
        && opens_alike
        && (a_closes.ends_with(b_closes) || b_closes.ends_with(a_closes))
}

/// The pairs, one of `here` with one of `there`, that are the most alike in all, both in
/// their order.
fn one_with_another(here: &[usize], there: &[usize], likeness: &dyn Fn(usize, usize) -> usize) -> Vec<(usize, usize)> {
    let alike: Vec<Vec<usize>> = here.iter().map(|i| there.iter().map(|j| likeness(*i, *j)).collect()).collect();
    // The most that the pairs from the `i`th and the `j`th on come to.
    let mut most = vec![vec![0; there.len() + 1]; here.len() + 1];
    for i in (0..here.len()).rev() {
        for j in (0..there.len()).rev() {
            let paired = if alike[i][j] > 0 { alike[i][j] + most[i + 1][j + 1] } else { 0 };
            most[i][j] = paired.max(most[i + 1][j]).max(most[i][j + 1]);
        }
    }
    let (mut pairs, mut i, mut j) = (Vec::new(), 0, 0);
    while i < here.len() && j < there.len() {
        if alike[i][j] > 0 && most[i][j] == alike[i][j] + most[i + 1][j + 1] {
            pairs.push((here[i], there[j]));
            (i, j) = (i + 1, j + 1);
        } else if most[i][j] == most[i + 1][j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}
