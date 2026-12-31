//! Where the lines of a recipe part ([`Step::NextLine`]), and what a run given `-i`
//! makes of them.
//!
//! make hands each line of a recipe to a shell of its own, and `-i` has it go on with
//! the next line past one that fails. The steps of a target are those of all its lines,
//! so a run that goes on has to know which steps the failure of one leaves undone: the
//! rest of its line, and no more.
//!
//! A run is given a plan with none of this left in it ([`settle`]). In one that stops at
//! a failure the steps are one list, whatever line each is of. In one that goes on, each
//! line of a recipe of several is a command that may fail ([`Step::MayFail`]), and the
//! one line of any other recipe fails and is passed over by the run itself.

use super::one_file::OneFile;
use super::step::{Op, Step};
use super::Plan;
use crate::build::recipe::FileOp;

/// Take the ends of lines out of `plan`, for a run that goes on past a line that fails
/// where `goes_on`, and stops there otherwise. The recipes of a mirror and of the module
/// cut from it are recipes as any other's.
pub fn settle(plan: &mut Plan, goes_on: bool) {
    let mirrors = crate::spec::mirror_dir(&plan.variables).to_string();
    // A mirror's recipe that reads an address reads the import's source.
    let address = |source: &str| (source.starts_with("http://") || source.starts_with("https://")).then(|| source.to_string());
    for i in &mut plan.imports {
        let mirror = format!("{mirrors}/{}.owl", i.id);
        settle_steps(&mut i.steps, Some(&mirror), Some(&i.output), goes_on);
        settle_steps(&mut i.mirror_steps, address(&i.source).as_deref(), Some(&mirror), goes_on);
        for b in &mut i.mirror_branches {
            settle_steps(&mut b.mirror_steps, address(&b.source).as_deref(), Some(&mirror), goes_on);
        }
    }
    let targets = plan.artefacts.iter_mut().chain(&mut plan.prerequisites).chain(&mut plan.pattern_targets);
    for a in targets {
        let made = |side_effect_only: bool| (!side_effect_only).then_some(a.target.as_str());
        settle_ways(&mut a.if_one_file, a.input.as_deref(), made(a.side_effect_only), goes_on);
        settle_steps(&mut a.steps, a.input.as_deref(), made(a.side_effect_only), goes_on);
        for b in &mut a.branches {
            settle_ways(&mut b.if_one_file, b.input.as_deref(), made(b.side_effect_only), goes_on);
            settle_steps(&mut b.steps, b.input.as_deref(), made(b.side_effect_only), goes_on);
        }
    }
}

/// [`settle`] for what a target of that `input` and that `target` does where names it needs
/// are one file ([`OneFile`]).
fn settle_ways(ways: &mut [OneFile], input: Option<&str>, target: Option<&str>, goes_on: bool) {
    ways.iter_mut().for_each(|way| settle_steps(&mut way.steps, way.input.as_deref().or(input), target, goes_on));
}

/// [`settle`] for the steps of one recipe, whose pipeline opens on `input`. `target` is
/// the file the recipe makes, where it makes one. Of a target with several rules each is a
/// recipe of its own ([`Step::Rule`]).
fn settle_steps(steps: &mut Vec<Step>, input: Option<&str>, target: Option<&str>, goes_on: bool) {
    let holds_ends = |s: &Step| matches!(s, Step::NextLine) || matches!(s, Step::Rule { if_one_file, .. } if !if_one_file.is_empty());
    if !steps.iter().any(holds_ends) {
        return;
    }
    if matches!(steps.first(), Some(Step::Rule { .. })) {
        let mut rest = std::mem::take(steps).into_iter().peekable();
        while let Some(mut rule) = rest.next() {
            let mut recipe = Vec::new();
            while let Some(step) = rest.next_if(|step| !matches!(step, Step::Rule { .. })) {
                recipe.push(step);
            }
            if let Step::Rule { input, side_effect_only, if_one_file, .. } = &mut rule {
                let target = target.filter(|_| !*side_effect_only);
                settle_ways(if_one_file, input.as_deref(), target, goes_on);
                settle_steps(&mut recipe, input.as_deref(), target, goes_on);
            }
            steps.push(rule);
            steps.extend(recipe);
        }
        return;
    }
    let held = std::mem::take(steps);
    let whole: Vec<Step> = held.iter().filter(|s| !matches!(s, Step::NextLine)).cloned().collect();
    if !goes_on {
        *steps = whole;
        return;
    }
    let mut lines: Vec<Vec<Step>> = held.split(|s| matches!(s, Step::NextLine)).map(<[Step]>::to_vec).collect();
    // What the recipe takes from commands, and what it exports, is taken before its first
    // line.
    while matches!(lines[0].first(), Some(Step::Capture { .. } | Step::Export { .. })) {
        steps.push(lines[0].remove(0));
    }
    let works = |line: &Vec<Step>| line.iter().any(crate::build::works_on_model);
    // The ontology the recipe has in hand at its end is written to the target then. A
    // command that may fail writes the files it makes itself, so the last line to work
    // on one is given that write.
    let written = target.filter(|t| crate::build::writes_its_model(&whole, t));
    if let (Some(target), Some(last)) = (written, lines.iter_mut().rev().find(|line| works(line))) {
        write_at_the_end(last, target);
    }
    // The line that opens on the recipe's input reads it itself, so that what it lacks
    // is its own failure.
    let first = lines.iter_mut().find(|line| works(line));
    if let (Some(input), Some(first)) = (input, first) {
        let at = first.iter().position(crate::build::works_on_model).unwrap_or(0);
        if crate::build::opens_on_input(&first[at..], input) && matches!(first[at], Step::Op(_) | Step::Partial { .. }) {
            first.insert(at, Step::Boundary { input: Some(input.to_string()), catalog: None });
        }
    }
    for line in lines {
        match line.iter().any(is_beyond_a_run) || line.iter().all(cannot_fail) {
            true => steps.extend(line),
            false => steps.push(Step::MayFail(line.into())),
        }
    }
}

/// Leave the end of a line among `steps` where the line can fail and another follows.
/// The rest of them say nothing.
pub fn tidy(steps: &mut Vec<Step>) {
    let mut can_fail = false;
    steps.retain(|s| match s {
        Step::NextLine => std::mem::take(&mut can_fail),
        s => {
            can_fail |= !cannot_fail(s);
            true
        }
    });
    while matches!(steps.last(), Some(Step::NextLine)) {
        steps.pop();
    }
}

/// Have the last ontology step of `line` be the write of `target`.
fn write_at_the_end(line: &mut Vec<Step>, target: &str) {
    let Some(at) = line.iter().rposition(crate::build::works_on_model) else { return };
    match &mut line[at] {
        Step::Op(Op::Convert { output: output @ None, .. }) => *output = Some(target.to_string()),
        _ => line.insert(at + 1, Step::Op(Op::Write { path: target.to_string() })),
    }
}

/// Whether nothing a run finds makes `step` fail.
pub fn cannot_fail(step: &Step) -> bool {
    match step {
        Step::NextLine | Step::MayFail(_) | Step::File(FileOp::Print { dst: None, .. }) => true,
        step => crate::odk::robot::prints_alone(step),
    }
}

/// Whether `step` is one owlmake does not do. No run goes on past it: it is no command
/// that ran and failed.
fn is_beyond_a_run(step: &Step) -> bool {
    match step {
        Step::UnsupportedOptions { .. } | Step::UnsupportedSubcommand(_) | Step::Partial { .. } => true,
        Step::MayFail(crate::plan::step::Tolerated { steps, .. }) | Step::OrElse { steps, .. } => steps.iter().any(is_beyond_a_run),
        Step::Branch { then_steps, else_steps, .. } => then_steps.iter().chain(else_steps).any(is_beyond_a_run),
        _ => false,
    }
}

/// Whether a run given `-i` goes on where one of `steps`, a target's, fails. It does not
/// where the plan does not state how the target is made, which it says by a refusal in
/// place of the steps.
pub fn may_be_passed_over(steps: &[Step]) -> bool {
    !matches!(steps, [Step::Refused { .. }]) && !steps.iter().any(is_beyond_a_run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::odk::robot::parse_command;

    /// The steps a recipe of these lines is stated as.
    fn stated(lines: &[&str]) -> Vec<Step> {
        let mut out = Vec::new();
        for line in lines {
            if !out.is_empty() {
                out.push(Step::NextLine);
            }
            out.extend(parse_command(line, "robot"));
        }
        tidy(&mut out);
        out
    }

    fn shown(steps: &[Step]) -> Vec<String> {
        let one = |s: &Step| match s {
            Step::MayFail(line) => format!("[{}]", line.iter().map(Step::label).collect::<Vec<_>>().join(" | ")),
            s => s.label(),
        };
        steps.iter().map(one).collect()
    }

    /// The end of a line is stated where the line can fail and another follows it.
    #[test]
    fn the_end_of_a_line_is_stated_where_it_says_something() {
        for (lines, ends) in [
            (&["cp a b && cp c d"][..], 0),
            (&["cp a b", "cp c d"][..], 1),
            (&["cp a b || true", "cp c d"][..], 0),
            (&["echo hi", "cp a b", "cp c d"][..], 1),
            (&["cp a b", "echo hi"][..], 1),
        ] {
            let steps = stated(lines);
            assert_eq!(steps.iter().filter(|s| matches!(s, Step::NextLine)).count(), ends, "{lines:?}: {steps:?}");
        }
    }

    /// A run that stops at a failure is given the steps as one list. In one that goes
    /// on, each line is a command that may fail, the line that opens on the recipe's
    /// input reads it, and the last to work on an ontology writes the target.
    #[test]
    fn a_run_that_goes_on_past_a_line_is_given_each_line_as_one_that_may_fail() {
        let steps = stated(&["cp a b && cp c d", "robot relax -i in.owl", "cp e f"]);
        let settled = |goes_on: bool, input: Option<&str>, target: Option<&str>| {
            let mut steps = steps.clone();
            settle_steps(&mut steps, input, target, goes_on);
            assert!(!steps.iter().any(|s| matches!(s, Step::NextLine)));
            shown(&steps)
        };
        assert_eq!(settled(false, Some("in.owl"), Some("t.owl")).len(), 4);
        let went_on = settled(true, Some("in.owl"), Some("t.owl"));
        assert_eq!(went_on.len(), 3, "{went_on:?}");
        assert!(went_on[1].contains("from in.owl") && went_on[1].contains("t.owl"), "{went_on:?}");
        // A recipe that makes no file of its target's name writes none.
        let no_file = settled(true, Some("in.owl"), None);
        assert!(!no_file[1].contains("t.owl"), "{no_file:?}");
        // What owlmake does not do fails every run, and so does a target the plan does
        // not state how to make. A command line its command refuses is one that fails.
        let settled = |step: Step| {
            let mut steps = vec![Step::NextLine, step];
            steps.splice(0..0, stated(&["cp a b"]));
            settle_steps(&mut steps, None, None, true);
            steps
        };
        let refusal = || Step::Refused { message: "no".into() };
        let unread = || Step::UnsupportedOptions { command: "x".into(), options: vec!["--y".into()] };
        assert!(matches!(&settled(refusal())[1], Step::MayFail(_)) && may_be_passed_over(&settled(refusal())));
        assert!(!matches!(&settled(unread())[1], Step::MayFail(_)) && !may_be_passed_over(&settled(unread())));
        assert!(!may_be_passed_over(&[refusal()]) && may_be_passed_over(&stated(&["cp a b"])));
    }
}
