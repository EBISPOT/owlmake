//! How a plan file writes a recipe, and what it is made from.
//!
//! The `input` of a target is the first of its `needs` that is not one of its
//! `order_only`. A file says so of a target whose input is another file, and `null` of
//! one that has none though it needs one. It is so for a branch of a target, and for
//! each `rule` of a target that has several.
//!
//! A step that is a command line a shell runs, and says nothing else, is the line:
//! `- cut -f1 a.tsv > a.txt`.
//!
//! Where the steps of a target are those of several lines of its recipe, each line is
//! a list of its own: what stands in a list of steps is either steps or lines of them,
//! and never both.
//!
//! An import may be stated in parts. The entries of `imports` that have one `id` are one
//! import, each of its fields is in one of them, and the imports are in the order their
//! ids are first named in. So what all of them have alike is stated once, for all their
//! names, and what some have alike once for those.
//!
//! [`state`] writes a document that way. [`read`] and then [`read_inputs`] are its
//! inverse: whether a need is one the target only waits for is told by its path, which is
//! spelled one way between the two.

use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};

/// The keys of a file under which there are steps.
pub const WITH_STEPS: [&str; 3] = ["targets", "imports", "dosdp"];

/// The fields that hold steps, the last two those of a `branch`.
pub const OF_STEPS: [&str; 4] = ["steps", "mirror_steps", "then", "else"];

/// The step that says where a line of a recipe ends. A plan holds it, and a file has
/// the lines themselves.
const NEXT_LINE: &str = "next-line";

/// Write the recipes of `document` as a plan file has them.
pub fn state(document: &mut Value) {
    if let Some(imports) = document.get_mut("imports").and_then(Value::as_array_mut) {
        in_parts(imports);
    }
    each_rule(document, &mut |rule| {
        let Some(first) = first_need(rule) else { return };
        match rule.get("input") {
            Some(input) if *input == first => drop(rule.shift_remove("input")),
            Some(_) => {}
            None => drop(rule.insert("input".to_string(), Value::Null)),
        }
    });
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

/// Give a document the imports and the steps [`state`] writes in another way.
pub fn read(document: &mut Value) -> Result<()> {
    if let Some(imports) = document.get_mut("imports").and_then(Value::as_array_mut) {
        put_together(imports)?;
    }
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

/// Give each rule of a document the input [`state`] leaves out of it.
pub fn read_inputs(document: &mut Value) {
    each_rule(document, &mut |rule| match rule.get("input") {
        Some(Value::Null) => drop(rule.shift_remove("input")),
        Some(_) => {}
        None => {
            if let Some(first) = first_need(rule) {
                rule.insert("input".to_string(), first);
            }
        }
    });
}

/// State the imports in parts, where that is shorter: first the fields all of them have
/// alike, for every id in order, and then the others.
fn in_parts(imports: &mut Vec<Value>) {
    // The part of every import that has the fields `held`, alike ones stated once.
    let parts = |held: &dyn Fn(&str) -> bool| {
        let part = |import: &Value| {
            let fields = import.as_object()?.iter().filter(|(key, _)| *key == "id" || held(key));
            let part: Map<String, Value> = fields.map(|(key, value)| (key.clone(), value.clone())).collect();
            (part.len() > 1).then_some(Value::Object(part))
        };
        let mut parts: Vec<Value> = imports.iter().filter_map(part).collect();
        crate::plan::names::state(&mut parts, "id");
        parts
    };
    let Some(first) = imports.first().and_then(Value::as_object) else { return };
    let of_all = |key: &&String| *key != "id" && imports.iter().all(|import| import.get(*key).is_some());
    let alike: Vec<&String> = first.keys().filter(of_all).filter(|key| parts(&|held| held == *key).len() == 1).collect();
    let mut stated = parts(&|key| alike.iter().any(|alike| *alike == key));
    // Imports whose ids have nothing between them that is one name are left whole.
    if stated.len() != 1 {
        return;
    }
    stated.extend(parts(&|key| !alike.iter().any(|alike| *alike == key)));
    let length = |imports: &Vec<Value>| serde_json::to_string(imports).map_or(usize::MAX, |text| text.len());
    if length(&stated) < length(imports) {
        *imports = stated;
    }
}

/// Make one import of the entries that have one `id`.
fn put_together(imports: &mut Vec<Value>) -> Result<()> {
    let mut whole: Vec<Value> = Vec::new();
    for part in std::mem::take(imports) {
        let id = part.get("id").and_then(Value::as_str).map(str::to_string);
        let of_its_id = |import: &&mut Value| id.is_some() && import.get("id").and_then(Value::as_str) == id.as_deref();
        let import = whole.iter_mut().find(of_its_id).and_then(Value::as_object_mut);
        let (Some(import), Some(id), Value::Object(fields)) = (import, &id, &part) else {
            whole.push(part);
            continue;
        };
        for (key, value) in fields.iter().filter(|(key, _)| *key != "id") {
            if import.insert(key.clone(), value.clone()).is_some() {
                bail!(
                    "import `{id}` states its `{key}` twice: the entries of `imports` with one `id` are one import, \
                     and each of its fields is in one of them"
                );
            }
        }
    }
    *imports = whole;
    Ok(())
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

/// Hand `to` each target of `document`, each of its branches and each `rule` among their
/// steps. A target that adds to the standard one of its name has no input to say.
fn each_rule(document: &mut Value, to: &mut dyn FnMut(&mut Map<String, Value>)) {
    let targets = document.get_mut("targets").and_then(Value::as_array_mut);
    for target in targets.into_iter().flatten().filter_map(Value::as_object_mut) {
        let branches = target.get_mut("branches").and_then(Value::as_array_mut);
        for branch in branches.into_iter().flatten().filter_map(Value::as_object_mut) {
            each_rule_of(branch, to);
        }
        if target.get("extends").is_none_or(|extends| *extends == false) {
            each_rule_of(target, to);
        }
    }
}

fn each_rule_of(target: &mut Map<String, Value>, to: &mut dyn FnMut(&mut Map<String, Value>)) {
    let steps = target.get_mut("steps").and_then(Value::as_array_mut).into_iter().flatten();
    for rule in steps.filter_map(Value::as_object_mut).filter(|step| step.get("op").is_some_and(|op| op == "rule")) {
        to(rule);
    }
    to(target);
}

/// The first need of a rule that is not one it only waits for. Of the files a pattern
/// names, it is the first.
fn first_need(rule: &Map<String, Value>) -> Option<Value> {
    let waited_for = rule.get("order_only").and_then(Value::as_array);
    let needs = rule.get("needs")?.as_array()?;
    let mut first = needs.iter().find(|need| waited_for.is_none_or(|waited_for| !waited_for.contains(need)))?.clone();
    if let Some(each) = first.as_object_mut() {
        let made = match each.shift_remove("as")? {
            Value::Array(of_one) => of_one.into_iter().next()?,
            made => made,
        };
        each.insert("first".to_string(), true.into());
        each.insert("as".to_string(), made);
    }
    Some(first)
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
    for key in WITH_STEPS {
        match document.get_mut(key) {
            Some(Value::Array(entries)) => {
                for entry in entries {
                    let name = ["target", "id"].iter().find_map(|field| entry.get(field)?.as_str());
                    let name = name.unwrap_or_default().to_string();
                    within(entry, to).with_context(|| format!("`{name}`, in `{key}`"))?;
                }
            }
            Some(value) => within(value, to).with_context(|| format!("in `{key}`"))?,
            None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `document` as a file has it, which reads back as the document.
    fn stated(document: Value) -> Value {
        let mut stated = document.clone();
        state(&mut stated);
        let mut back = stated.clone();
        crate::plan::names::read(&mut back);
        read(&mut back).unwrap();
        read_inputs(&mut back);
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
    fn an_input_is_said_where_it_is_not_the_first_need() {
        let of = |target: Value| json!({ "targets": [target] });
        for (plan, file) in [
            (json!({ "needs": ["b", "c"], "input": "b" }), json!({ "needs": ["b", "c"] })),
            (json!({ "needs": ["b", "c"], "input": "c" }), json!({ "needs": ["b", "c"], "input": "c" })),
            (json!({ "needs": ["b", "c"] }), json!({ "needs": ["b", "c"], "input": null })),
            (json!({ "target": "a" }), json!({ "target": "a" })),
            (json!({ "input": "b" }), json!({ "input": "b" })),
            // What the target only waits for is no input.
            (
                json!({ "needs": ["dir", "b"], "order_only": ["dir"], "input": "b" }),
                json!({ "needs": ["dir", "b"], "order_only": ["dir"] }),
            ),
            (json!({ "needs": ["dir"], "order_only": ["dir"] }), json!({ "needs": ["dir"], "order_only": ["dir"] })),
            // The first of the files a pattern names.
            (
                json!({
                    "needs": [{ "each": "t/*.tsv", "as": "{each:path}" }],
                    "input": { "each": "t/*.tsv", "first": true, "as": "{each:path}" }
                }),
                json!({ "needs": [{ "each": "t/*.tsv", "as": "{each:path}" }] }),
            ),
            (
                json!({ "needs": [{ "each": "t/*.tsv", "as": ["a/{each:stem}", "b/{each:stem}"] }],
                    "input": { "each": "t/*.tsv", "first": true, "as": "a/{each:stem}" } }),
                json!({ "needs": [{ "each": "t/*.tsv", "as": ["a/{each:stem}", "b/{each:stem}"] }] }),
            ),
            // One that adds to the standard target has none.
            (json!({ "needs": ["b"], "extends": true }), json!({ "needs": ["b"], "extends": true })),
            (
                json!({ "needs": ["b"], "input": "b", "branches": [{ "needs": ["c"], "input": "c" }, { "needs": ["d"] }] }),
                json!({ "needs": ["b"], "branches": [{ "needs": ["c"] }, { "needs": ["d"], "input": null }] }),
            ),
            (
                json!({ "steps": [{ "op": "rule", "needs": ["b"], "input": "b" }, { "op": "rule", "needs": ["c"] }] }),
                json!({ "steps": [{ "op": "rule", "needs": ["b"] }, { "op": "rule", "needs": ["c"], "input": null }] }),
            ),
        ] {
            assert_eq!(stated(of(plan)), of(file));
        }
    }

    #[test]
    fn what_imports_have_alike_is_stated_once() {
        let import = |id: &str, url: &str| {
            json!({
                "id": id,
                "source": "<custom mirror script>",
                "output": format!("imports/{id}_import.owl"),
                "steps": [{ "op": "extract", "method": "BOT", "term_files": [format!("imports/{id}_terms.txt")] }],
                "mirror_steps": [{ "op": "fetch", "url": url, "dst": format!("mirror/{id}.owl") }],
            })
        };
        let at = |id: &str| import(id, &format!("http://example.org/{id}.owl"));
        let mut own = import("hp", "http://example.org/releases/hp-base.owl");
        own["mirror_inputs"] = json!(["hp_version.txt"]);
        // The order the imports are merged in is that of the first entry.
        assert_eq!(
            stated(json!({ "imports": [at("ro"), own, at("cl")] })),
            json!({ "imports": [
                {
                    "each": ["ro", "hp", "cl"],
                    "as": {
                        "id": "{each:name}",
                        "source": "<custom mirror script>",
                        "output": "imports/{each:name}_import.owl",
                        "steps": [
                            { "op": "extract", "method": "BOT", "term_files": ["imports/{each:name}_terms.txt"] }
                        ]
                    }
                },
                {
                    "each": ["ro", "cl"],
                    "as": {
                        "id": "{each:name}",
                        "mirror_steps": [
                            { "op": "fetch", "url": "http://example.org/{each:name}.owl", "dst": "mirror/{each:name}.owl" }
                        ]
                    }
                },
                {
                    "id": "hp",
                    "mirror_steps": [
                        { "op": "fetch", "url": "http://example.org/releases/hp-base.owl", "dst": "mirror/hp.owl" }
                    ],
                    "mirror_inputs": ["hp_version.txt"]
                }
            ] })
        );
        // One import, and two that have little alike, are stated whole.
        for whole in [
            json!({ "imports": [at("ro")] }),
            json!({ "imports": [
                { "id": "ro", "source": "a.owl", "mirror_inputs": ["pin"] }, { "id": "cl", "source": "b.owl" }
            ] }),
        ] {
            assert_eq!(stated(whole.clone()), whole);
        }
    }

    #[test]
    fn an_import_that_states_a_field_twice_is_refused() {
        let mut document = json!({ "imports": [{ "id": "ro", "output": "a.owl" }, { "id": "ro", "output": "a.owl" }] });
        let refused = read(&mut document).unwrap_err().to_string();
        assert!(refused.contains("import `ro` states its `output` twice"), "{refused}");
    }

    #[test]
    fn a_list_of_steps_and_lines_is_refused() {
        let mut document = json!({ "targets": [{ "target": "a", "steps": [[{ "op": "relax" }], { "op": "reduce" }] }] });
        let refused = format!("{:#}", read(&mut document).unwrap_err());
        assert!(refused.contains("`a`, in `targets`") && refused.contains("both steps and lists"), "{refused}");
    }
}
