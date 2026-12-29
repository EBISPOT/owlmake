//! Targets that one run of a recipe makes together, each of which the recipe reads by name.
//!
//! `a.txt b.txt &: c.txt` makes both files with one run of its recipe, and `$@` is then the
//! one the run came to first. A recipe that reads no name of its target is stated once, for
//! the first of them ([`ArtefactPlan::made_by`]). One that does is stated for each, with
//! the others beside it ([`ArtefactPlan::made_with`]), and a run takes the steps of the one
//! it comes to first on its way from what it was asked for ([`settle`]).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::{stems, ArtefactPlan, Plan};

/// Have each target of `plan` that a recipe makes with others be made by the steps of the
/// one of them a run asked for `goals` comes to first, whose files are under `dir`.
pub fn settle(plan: &mut Plan, goals: &[String], dir: &Path) {
    let is_one = |a: &ArtefactPlan| !a.made_with.is_empty() && !stems::holds_stem(&a.target);
    let stated: Vec<&ArtefactPlan> = plan.artefacts.iter().chain(&plan.prerequisites).collect();
    if !stated.iter().any(|a| is_one(a)) {
        return;
    }
    let targets: HashMap<&str, &ArtefactPlan> = stated.iter().map(|a| (a.target.as_str(), *a)).collect();
    // The target each is made by, for the ones the run came to.
    let mut made_by: HashMap<String, String> = HashMap::new();
    let mut take = |a: &ArtefactPlan| {
        if is_one(a) && !made_by.contains_key(&a.target) {
            made_by.extend(a.made_with.iter().map(|other| (other.clone(), a.target.clone())));
            made_by.insert(a.target.clone(), a.target.clone());
        }
    };
    let mut come_to: HashSet<&str> = HashSet::new();
    let mut waiting: Vec<&str> = goals.iter().rev().map(String::as_str).collect();
    while let Some(name) = waiting.pop() {
        let Some(a) = targets.get(name).filter(|_| come_to.insert(name)) else { continue };
        take(a);
        // What a target needs is made in order, but that a file on the way to others that
        // is not there waits for the rest.
        let waits = |need: &&String| {
            let on_the_way = |a: &&ArtefactPlan| a.intermediate || plan.transient_targets.contains(&a.target);
            targets.get(need.as_str()).is_some_and(on_the_way) && !dir.join(need).exists()
        };
        let (later, first): (Vec<&String>, Vec<&String>) = a.needs.iter().partition(waits);
        waiting.extend(first.into_iter().chain(later).rev().map(String::as_str));
    }
    // One the run does not come to is made by the first of them there is.
    stated.iter().for_each(|a| take(a));
    for a in plan.artefacts.iter_mut().chain(&mut plan.prerequisites) {
        let Some(by) = made_by.get(&a.target) else { continue };
        a.made_with.clear();
        if *by != a.target {
            let named = crate::spec::ArtefactSpec::named(&a.target).into_plan();
            let (branches, needs, made_by) = (std::mem::take(&mut a.branches), vec![by.clone()], Some(by.clone()));
            *a = ArtefactPlan { needs, made_by, branches, missing_rule: false, ..named };
        }
    }
}
