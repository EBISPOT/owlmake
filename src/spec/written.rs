//! How a plan file writes a recipe.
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
        Ok(())
    })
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
    fn a_list_of_steps_and_lines_is_refused() {
        let mut document = json!({ "targets": [{ "target": "a", "steps": [[{ "op": "relax" }], { "op": "reduce" }] }] });
        assert!(read(&mut document).unwrap_err().to_string().contains("both steps and lists"));
    }
}
