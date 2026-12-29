//! How a plan file writes a recipe.
//!
//! A step that is a command line a shell runs, and says nothing else, is the line:
//! `- cut -f1 a.tsv > a.txt`.
//!
//! Where the steps of a target are those of several lines of its recipe, each line is
//! a list of its own: what stands in a list of steps is either steps or lines of them,
//! and never both.
//!
//! [`state`] writes a document that way and [`read`] is its inverse.

use anyhow::{bail, Result};
use serde_json::{json, Value};

/// The keys of a file under which there are steps.
pub const WITH_STEPS: [&str; 3] = ["targets", "imports", "dosdp"];

/// The fields that hold steps, the last two those of a `branch`.
pub const OF_STEPS: [&str; 4] = ["steps", "mirror_steps", "then", "else"];

/// The step that says where a line of a recipe ends. A plan holds it, and a file has
/// the lines themselves.
const NEXT_LINE: &str = "next-line";

/// Write the recipes of `document` as a plan file has them.
pub fn state(document: &mut Value) {
    let stated = each_list_of_steps(document, &mut |steps| {
        steps.iter_mut().for_each(|step| each_step(step, &mut as_a_line));
        let ends_a_line = |step: &Value| step.get("op").is_some_and(|op| op == NEXT_LINE);
        if steps.iter().any(ends_a_line) {
            *steps = steps.split(ends_a_line).map(|line| Value::Array(line.to_vec())).collect();
        }
        Ok(())
    });
    debug_assert!(stated.is_ok(), "stating a recipe refuses nothing");
}

/// Give a document the steps [`state`] writes as lines.
pub fn read(document: &mut Value) -> Result<()> {
    each_list_of_steps(document, &mut |steps| {
        let lines = steps.iter().filter(|step| step.is_array()).count();
        if lines == 0 {
            steps.iter_mut().for_each(|step| each_step(step, &mut as_a_step));
            return Ok(());
        }
        if lines < steps.len() {
            bail!(
                "a list of steps holds both steps and lists of them. A recipe of several lines has a list for \
                 each, one of a single step as well"
            );
        }
        for (n, line) in std::mem::take(steps).into_iter().enumerate() {
            if n > 0 {
                steps.push(json!({ "op": NEXT_LINE }));
            }
            if let Value::Array(line) = line {
                steps.extend(line);
            }
        }
        steps.iter_mut().for_each(|step| each_step(step, &mut as_a_step));
        Ok(())
    })
}

/// Hand `to` a step, or the steps made for each file of a pattern.
fn each_step(step: &mut Value, to: &mut dyn FnMut(&mut Value)) {
    match step.get("each").is_some().then(|| step.get_mut("as")).flatten() {
        Some(Value::Array(made)) => made.iter_mut().for_each(to),
        Some(made) => to(made),
        None => to(step),
    }
}

/// A command line a shell runs, in place of the step that says no more than it.
fn as_a_line(step: &mut Value) {
    let says_more = step.as_object().is_none_or(|step| step.len() != 2 || step.get("op").is_none_or(|op| op != "shell"));
    if let Some(line) = step.get("command").filter(|line| line.is_string() && !says_more) {
        *step = line.clone();
    }
}

/// The step a command line stands for.
fn as_a_step(step: &mut Value) {
    if let Value::String(line) = step {
        *step = json!({ "op": "shell", "command": line });
    }
}

/// Hand `to` every list of steps of `document`, those a step holds first.
fn each_list_of_steps(document: &mut Value, to: &mut dyn FnMut(&mut Vec<Value>) -> Result<()>) -> Result<()> {
    fn within(value: &mut Value, to: &mut dyn FnMut(&mut Vec<Value>) -> Result<()>) -> Result<()> {
        match value {
            Value::Array(items) => items.iter_mut().try_for_each(|item| within(item, to)),
            Value::Object(map) => {
                // A word of a capture has a `then` and an `else` of its own, which hold words.
                let known = if map.get("op").is_some_and(|op| op == "branch") { &OF_STEPS[..] } else { &OF_STEPS[..2] };
                map.iter_mut().try_for_each(|(key, inner)| {
                    within(inner, to)?;
                    match inner.as_array_mut().filter(|_| known.contains(&key.as_str())) {
                        Some(steps) => to(steps),
                        None => Ok(()),
                    }
                })
            }
            _ => Ok(()),
        }
    }
    WITH_STEPS.iter().try_for_each(|key| document.get_mut(key).map_or(Ok(()), |value| within(value, to)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `document` as a file has it, which reads back as the document.
    fn stated(document: Value) -> Value {
        let mut stated = document.clone();
        state(&mut stated);
        let mut back = stated.clone();
        read(&mut back).unwrap();
        assert_eq!(back, document, "written as {stated}");
        stated
    }

    #[test]
    fn a_recipe_of_several_lines_is_a_list_of_them() {
        let (one, other) = (json!({ "op": "relax" }), json!({ "op": "reduce" }));
        let end = json!({ "op": "next-line" });
        let of = |steps: Value| json!({ "targets": [{ "target": "a", "steps": steps }] });
        // The steps of one line stand as they are.
        for whole in [json!([]), json!([one]), json!([one, other])] {
            assert_eq!(stated(of(whole.clone())), of(whole));
        }
        for (steps, lines) in [
            (json!([one, end, other]), json!([[one], [other]])),
            (json!([one, other, end, one, end, other]), json!([[one, other], [one], [other]])),
            (json!([one, end]), json!([[one], []])),
        ] {
            assert_eq!(stated(of(steps)), of(lines));
        }
        // The steps a step holds, and those of a mirror. The words of a capture are none.
        let branch = |steps: Value| json!({ "op": "branch", "then": steps, "else": [one] });
        assert_eq!(
            stated(json!({ "imports": [{ "id": "x", "mirror_steps": [branch(json!([one, end, other])), end, one] }] })),
            json!({ "imports": [{ "id": "x", "mirror_steps": [[branch(json!([[one], [other]]))], [one]] }] })
        );
        let words = json!([{ "op": "capture", "commands": [{ "words": [{ "if": "a", "then": [["b"], "c"] }] }] }]);
        assert_eq!(stated(of(words.clone())), of(words));
    }

    #[test]
    fn a_step_that_is_a_command_line_is_the_line() {
        let of = |steps: Value| json!({ "targets": [{ "target": "a", "steps": steps }] });
        let shell = |command: &str| json!({ "op": "shell", "command": command });
        let needs_one = json!({ "op": "shell", "command": "yq . a", "requires": ["yq"] });
        let end = json!({ "op": "next-line" });
        assert_eq!(
            stated(of(json!([shell("cut -f1 a > b"), needs_one, { "op": "relax" }]))),
            of(json!(["cut -f1 a > b", needs_one, { "op": "relax" }]))
        );
        assert_eq!(stated(of(json!([shell("a"), end, shell("b")]))), of(json!([["a"], ["b"]])));
        // One for each file of a pattern.
        let each = |made: Value| json!({ "each": "q/*.txt", "as": made });
        assert_eq!(
            stated(of(json!([each(shell("wc {each:path}")), each(json!([shell("a"), { "op": "relax" }]))]))),
            of(json!([each(json!("wc {each:path}")), each(json!(["a", { "op": "relax" }]))]))
        );
        // A message is no command line.
        let print = json!([{ "op": "print", "message": "made" }]);
        assert_eq!(stated(of(print.clone())), of(print));
    }

    #[test]
    fn a_list_of_steps_and_lines_is_refused() {
        let mut document = json!({ "targets": [{ "target": "a", "steps": [[{ "op": "relax" }], { "op": "reduce" }] }] });
        assert!(read(&mut document).unwrap_err().to_string().contains("both steps and lists"));
    }
}
