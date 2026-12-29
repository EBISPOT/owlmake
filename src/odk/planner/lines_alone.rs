//! The commands a build runs once, as it starts, and the switches each runs under.
//!
//! A line of the configuration that is a command alone (`$(shell mkdir -p tmp)`), or that
//! prints what one says (`$(info $(shell date))`), runs where a run reads that line, so one
//! inside a conditional on a switch runs under one value of the switch. What an immediate
//! assignment has run is held to no switch: nothing but the steps that refer to it depends
//! on it.

use super::super::makefile::{MadeCapture, MakeModel, COMMAND_ALONE};
use super::OtherHalf;
use crate::plan::step::{bind_captures, capture_ref, capture_refs, Capture};
use std::collections::{BTreeMap, BTreeSet};

/// The configuration under other values of the switches than the plan is written under.
struct There<'a> {
    half: &'a OtherHalf,
    /// The switches that are on where the plan is written with them off, and the other way.
    differs: BTreeMap<String, bool>,
    made: Vec<MadeCapture>,
    /// What an immediate assignment has run there, and not where the plan is written.
    changed: BTreeSet<String>,
}

impl There<'_> {
    /// Whether the line that has `command` run has the same one run there, whatever the
    /// commands of a line alone are called.
    fn has(&self, command: &MadeCapture) -> bool {
        let unnamed = |capture: &Capture| {
            let own = |name: &str| name.split('.').next() == Some(COMMAND_ALONE);
            let text = |text: &str| Ok(bind_captures(text, &|name| own(name).then(String::new)));
            capture.rewritten(&text).map(|capture| Capture { word: false, under: BTreeMap::new(), ..capture }).ok()
        };
        let same = |there: &MadeCapture| there.at == command.at && unnamed(&there.capture) == unnamed(&command.capture);
        self.made.iter().any(same) && !self.refers_to_a_changed_one(&command.capture)
    }

    fn refers_to_a_changed_one(&self, capture: &Capture) -> bool {
        capture.texts().any(|text| capture_refs(text).into_iter().any(|name| self.changed.contains(name)))
    }

    /// Whether what is said of `capture` has it run there.
    fn is_said_of(&self, capture: &Capture, make: &MakeModel) -> bool {
        let on = |flag: &String| self.differs.get(flag).copied().unwrap_or_else(|| make.has_on(flag));
        capture.under.iter().all(|(flag, value)| on(flag) == crate::plan::is_on(value))
    }
}

/// Whether the commands that lines alone have a build of `there` run are others than those
/// they have one of `make` run.
pub(super) fn differ(make: &MakeModel, there: &MakeModel) -> bool {
    let alone = |make: &MakeModel| make.captures_made().into_iter().filter(|made| made.alone).collect::<Vec<_>>();
    alone(make) != alone(there)
}

/// The commands a build of `make` runs once, as it starts, in the order the lines of the
/// configuration have them run, those that only the resolutions `halves` have among them.
///
/// The plan is refused for one that runs under values of the switches it cannot say.
pub(super) fn run_as_a_build_starts(make: &MakeModel, halves: &[OtherHalf]) -> Vec<(String, Capture)> {
    let mut all = make.captures_made();
    let mut others: Vec<There> = halves.iter().filter(|half| half.described).map(|half| read_there(make, half, &all)).collect();
    if !all.iter().chain(others.iter().flat_map(|there| &there.made)).any(|made| made.alone || made.capture.prints_nothing) {
        return make.plan_captures();
    }
    others.sort_by_key(|there| there.differs.len());
    // One a switch takes away runs under the value the plan is written with.
    let hold = |all: &mut Vec<MadeCapture>| loop {
        let mut held = false;
        for there in &others {
            for made in all.iter_mut().filter(|made| made.alone) {
                if !there.is_said_of(&made.capture, make) || there.has(made) {
                    continue;
                }
                let mut left = there.differs.keys().filter(|flag| !made.capture.under.contains_key(*flag));
                if let (Some(flag), None) = (left.next(), left.next()) {
                    made.capture.under.insert(flag.clone(), make.has_on(flag).to_string());
                    held = true;
                }
            }
        }
        if !held {
            break;
        }
    };
    hold(&mut all);
    for there in &others {
        let lines: BTreeSet<&Vec<usize>> = there.made.iter().filter(|made| made.alone).map(|made| &made.at.0).collect();
        for line in lines {
            let own: Vec<&MadeCapture> = there.made.iter().filter(|made| made.alone && made.at.0 == *line).collect();
            let is_there = |made: &&MadeCapture| all.iter().any(|known| known.at == made.at && there.has(known));
            if own.iter().all(is_there) {
                continue;
            }
            // Its commands refer to one another, and are called as nothing else in the plan is.
            let mut names: BTreeMap<String, String> = BTreeMap::new();
            for made in own {
                let taken = |name: &String| all.iter().any(|there| there.name == *name);
                let numbered = (2..).map(|n| format!("{}.{n}", COMMAND_ALONE));
                let first = std::iter::once(COMMAND_ALONE.to_string());
                let Some(name) = first.chain(numbered).find(|name| !taken(name)) else { continue };
                names.insert(made.name.clone(), name.clone());
                let text = |text: &str| Ok(bind_captures(text, &|name| names.get(name).map(|name| capture_ref(name))));
                let Ok(mut capture) = made.capture.rewritten(&text) else { continue };
                capture.under = there.differs.iter().map(|(flag, on)| (flag.clone(), on.to_string())).collect();
                let at = all.iter().position(|known| known.at > made.at).unwrap_or(all.len());
                all.insert(at, MadeCapture { name, capture, ..made.clone() });
            }
        }
        hold(&mut all);
    }
    for there in &others {
        for made in &all {
            let runs = there.has(made);
            let stated = match made.alone {
                true => there.is_said_of(&made.capture, make) == runs && !(runs && there.refers_to_a_changed_one(&made.capture)),
                // A line that is a variable alone says what the command of its value prints.
                false => {
                    let prints_nothing = |at| there.made.iter().any(|made| made.at == at && made.capture.prints_nothing);
                    made.capture.prints_nothing == prints_nothing(made.at.clone())
                }
            };
            if !stated {
                make.refuse(format!(
                    "`{}`, which a line of the configuration is alone, under `{}`: whether a run reads the line, or \
                     what the command is there, is more than a plan states of it",
                    made.capture.shown(),
                    there.half.shown()
                ));
            }
        }
    }
    make.with_stated_captures(all)
}

/// What `half` has a build run as it starts, beside `all`, what the plan has run as it is
/// written from `make`.
fn read_there<'a>(make: &MakeModel, half: &'a OtherHalf, all: &[MadeCapture]) -> There<'a> {
    let there = &half.repo.make;
    let is_on = |flag: &String| match there.cond_vars.contains_key(flag) {
        true => there.has_on(flag),
        false => half.has_on(flag),
    };
    let differs = make.switch_vars.iter().map(|flag| (flag.clone(), is_on(flag))).filter(|(flag, on)| make.has_on(flag) != *on);
    let made = there.captures_made();
    let mut changed: BTreeSet<String> = BTreeSet::new();
    for one in made.iter().filter(|made| !made.alone) {
        let alike = |known: &MadeCapture| known.name == one.name && known.capture.shown() == one.capture.shown();
        let of_a_changed = one.capture.texts().any(|text| capture_refs(text).into_iter().any(|name| changed.contains(name)));
        if !all.iter().any(alike) || of_a_changed {
            changed.insert(one.name.clone());
        }
    }
    There { half, differs: differs.collect(), made, changed }
}
