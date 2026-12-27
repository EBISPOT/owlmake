//! Which key of a plan file nothing reads, and where the file holds it.
//!
//! The schema says that a value fits none of the forms it may have, which names
//! neither the key nor the form that was meant. This says both, for a file the
//! schema has refused.

use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

use super::{PlanFormat, EACH_NAME, EACH_OF};

/// One step into a document: a key of a map, or a place in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum At {
    Key(String),
    Index(usize),
}

/// What `document`, read from `text`, says that `schema` has no place for: each such
/// key, with its line and what holds it. Nothing where every key is a known one.
pub(super) fn unknown(schema: &Value, document: &Value, text: &str, format: PlanFormat) -> Vec<String> {
    let mut found = Vec::new();
    unread(schema, schema, document, &mut Vec::new(), &mut found);
    let mut found: Vec<_> = found.iter().map(|path| (line_of(text, format, path), described(document, path))).collect();
    found.sort_by_key(|(line, _)| *line);
    found
        .into_iter()
        .map(|(line, key)| line.map(|line| format!("line {line}: ")).unwrap_or_default() + &key)
        .collect()
}

/// Take out of `document` every key that `schema` has no place for. Returns them, each
/// with the keys it stands under (`import_group.products.use_variant`), once.
pub(super) fn leave_out_unknown(schema: &Value, document: &mut Value) -> Vec<String> {
    let mut found = Vec::new();
    unread(schema, schema, document, &mut Vec::new(), &mut found);
    let mut left_out = Vec::new();
    for path in &found {
        let Some((At::Key(unknown), holds_it)) = path.split_last() else { continue };
        let holder = holds_it.iter().try_fold(&mut *document, |value, at| match at {
            At::Key(key) => value.get_mut(key),
            At::Index(n) => value.get_mut(n),
        });
        if let Some(fields) = holder.and_then(Value::as_object_mut) {
            fields.shift_remove(unknown);
        }
        let keys: Vec<&str> = path.iter().filter_map(|at| if let At::Key(key) = at { Some(key.as_str()) } else { None }).collect();
        let named = keys.join(".");
        if !left_out.contains(&named) {
            left_out.push(named);
        }
    }
    left_out
}

/// Add to `found` the path of every key of `value` that `node`, a part of `schema`,
/// does not know. Returns how many of the value's own keys it does.
fn unread(schema: &Value, node: &Value, value: &Value, at: &mut Vec<At>, found: &mut Vec<Vec<At>>) -> usize {
    let node = resolved(schema, node);
    // Of the forms a value may have, the one meant is the one that knows most of its
    // keys, and of those the one that refuses fewest.
    if let Some(forms) = forms_of(node) {
        let mut meant: Option<(usize, Vec<Vec<At>>)> = None;
        for form in forms.iter().filter(|form| may_be(schema, form, value)) {
            let mut refused = Vec::new();
            let known = unread(schema, form, value, at, &mut refused);
            // What is made for each of several names is an element of the same list.
            if let Some(made) = value.get("as").filter(|_| states_each(form)) {
                at.push(At::Key("as".into()));
                match made {
                    Value::Array(_) => unread(schema, &serde_json::json!({ "items": node }), made, at, &mut refused),
                    one => unread(schema, node, one, at, &mut refused),
                };
                at.pop();
            }
            if meant.as_ref().is_none_or(|(most, fewest)| known > *most || (known == *most && refused.len() < fewest.len())) {
                meant = Some((known, refused));
            }
        }
        let (known, refused) = meant.unwrap_or_default();
        found.extend(refused);
        return known;
    }
    match value {
        Value::Array(elements) => {
            if let Some(items) = node.get("items") {
                for (n, element) in elements.iter().enumerate() {
                    at.push(At::Index(n));
                    unread(schema, items, element, at, found);
                    at.pop();
                }
            }
            0
        }
        Value::Object(fields) => {
            let mut known = 0;
            for (key, field) in fields {
                at.push(At::Key(key.clone()));
                match (node.get("properties").and_then(|known| known.get(key)), node.get("additionalProperties")) {
                    (Some(property), _) => {
                        known += 1;
                        unread(schema, property, field, at, found);
                    }
                    (None, Some(Value::Bool(false))) => found.push(at.clone()),
                    (None, Some(any)) => {
                        unread(schema, any, field, at, found);
                    }
                    (None, None) => {}
                }
                at.pop();
            }
            known
        }
        _ => 0,
    }
}

/// Whether `form` is one that `value` may have been meant as: of its type, and for a
/// step, of its `op`.
fn may_be(schema: &Value, form: &Value, value: &Value) -> bool {
    let form = resolved(schema, form);
    let named = form.pointer("/properties/op/enum").and_then(Value::as_array);
    is_of_type(schema, form, value) && named.is_none_or(|ops| value.get("op").is_some_and(|op| ops.contains(op)))
}

/// Whether `form`, or one of the forms it stands for, is of the type of `value`, a list
/// or a map.
fn is_of_type(schema: &Value, form: &Value, value: &Value) -> bool {
    let form = resolved(schema, form);
    if let Some(forms) = forms_of(form) {
        return forms.iter().any(|form| is_of_type(schema, form, value));
    }
    let of_type = match value {
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        _ => return false,
    };
    match form.get("type") {
        Some(Value::String(one)) => one == of_type,
        Some(Value::Array(several)) => several.iter().any(|one| one == of_type),
        _ => true,
    }
}

/// The definition `node` refers to, or `node` itself.
fn resolved<'a>(schema: &'a Value, node: &'a Value) -> &'a Value {
    let definition = node.get("$ref").and_then(Value::as_str);
    definition.and_then(|definition| schema.pointer(definition.trim_start_matches('#'))).unwrap_or(node)
}

/// The forms a value of `node` may have, where it says that there are several.
fn forms_of(node: &Value) -> Option<&Vec<Value>> {
    ["anyOf", "oneOf", "allOf"].iter().find_map(|of| node.get(of)).and_then(Value::as_array)
}

/// Whether `form` is an element stated once for several names, or for the files of a
/// pattern.
fn states_each(form: &Value) -> bool {
    let named = form.get("$ref").and_then(Value::as_str).and_then(|definition| definition.rsplit('/').next());
    named.is_some_and(|name| name == EACH_OF || name == EACH_NAME)
}

/// The unknown key `path` ends in, with the step and the target that hold it.
fn described(document: &Value, path: &[At]) -> String {
    let (mut target, mut op, mut fields) = (None, None, Vec::new());
    let (mut value, mut unknown) = (document, "");
    for at in path {
        match at {
            At::Index(n) => value = &value[*n],
            At::Key(key) => {
                fields.push(key.as_str());
                unknown = key;
                value = &value[key.as_str()];
            }
        }
        for (names, held) in [("target", &mut target), ("op", &mut op)] {
            if let Some(name) = value.get(names).and_then(Value::as_str) {
                *held = Some(name);
                fields.clear();
            }
        }
    }
    fields.pop();
    let mut held_by = Vec::new();
    if !fields.is_empty() {
        held_by.push(format!("in `{}`", fields.join(".")));
    }
    if let Some(op) = op {
        held_by.push(format!("{} the `{op}` step", if held_by.is_empty() { "in" } else { "of" }));
    }
    if let Some(target) = target {
        held_by.push(format!("{} target `{target}`", if held_by.is_empty() { "in" } else { "of" }));
    }
    format!("unknown key `{unknown}` {}", held_by.join(" "))
}

/// The line of `text` the key at the end of `path` stands on.
///
/// The document is read again as far as that key, where the reading is stopped: a
/// reader that is stopped says where it was.
fn line_of(text: &str, format: PlanFormat, path: &[At]) -> Option<usize> {
    match format {
        PlanFormat::Yaml => {
            let stopped = StopAt(path).deserialize(serde_yaml::Deserializer::from_str(text)).err()?;
            stopped.to_string().contains(REACHED).then(|| stopped.location().map(|at| at.line()))?
        }
        PlanFormat::Json => {
            let stopped = StopAt(path).deserialize(&mut serde_json::Deserializer::from_str(text)).err()?;
            stopped.to_string().contains(REACHED).then(|| stopped.line())
        }
    }
}

/// What the reading of [`StopAt`] ends with where it reaches the key.
const REACHED: &str = "reached the key";

/// Reads a document along a path and fails on reaching the key it ends in.
struct StopAt<'a>(&'a [At]);

impl<'de> DeserializeSeed<'de> for StopAt<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<(), D::Error> {
        reader.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for StopAt<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list or a map")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut elements: A) -> Result<(), A::Error> {
        let Some((At::Index(wanted), rest)) = self.0.split_first() else { return Ok(()) };
        for _ in 0..*wanted {
            elements.next_element::<IgnoredAny>()?;
        }
        elements.next_element_seed(StopAt(rest)).map(|_| ())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<(), A::Error> {
        let Some((At::Key(wanted), rest)) = self.0.split_first() else { return Ok(()) };
        while let Some(found) = fields.next_key_seed(KeySeed { wanted, last: rest.is_empty() })? {
            match found {
                true => return fields.next_value_seed(StopAt(rest)),
                false => fields.next_value::<IgnoredAny>()?,
            };
        }
        Ok(())
    }
}

/// Reads a key and says whether it is the `wanted` one, or fails there where that is
/// the `last` of the path.
struct KeySeed<'a> {
    wanted: &'a str,
    last: bool,
}

impl<'de> DeserializeSeed<'de> for KeySeed<'_> {
    type Value = bool;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<bool, D::Error> {
        reader.deserialize_str(self)
    }
}

impl Visitor<'_> for KeySeed<'_> {
    type Value = bool;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a key")
    }

    fn visit_str<E: Error>(self, key: &str) -> Result<bool, E> {
        match key == self.wanted {
            true if self.last => Err(E::custom(REACHED)),
            is_wanted => Ok(is_wanted),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with a wrong key, `not_*`, in each kind of place one may stand in, and
    /// what is said of each.
    const WRONG: [(&str, &str); 27] = [
        ("captures:", ""),
        ("- name: a", ""),
        ("  command: date", ""),
        ("  not_capture: true", "in `captures`"),
        ("parameters: {WHO: {default: b, not_parameter: 1}}", "in `parameters.WHO`"),
        ("exported: {FOO: {value: x, not_exported: 1}}", "in `exported.FOO`"),
        ("recipe_assignments: [{TSV: [{each: '*.tsv', as: '{each:path}', not_listing: 1}]}]", "in `recipe_assignments.TSV`"),
        ("imports: [{id: ro, product: {id: ro, not_import: x}}]", "in `imports.product`"),
        ("import_group: {products: [{id: ro, not_product: x}]}", "in `import_group.products`"),
        ("components: {products: [{each: [a, b], as: {filename: '{each:name}.owl', not_component: x}}]}", "in `components.products.as`"),
        ("report: {fail_on: none, not_report: 1}", "in `report`"),
        ("documentation: {not_documentation: mkdocs}", "in `documentation`"),
        ("targets:", ""),
        ("- target: y", ""),
        ("  not_target: [b]", "in target `y`"),
        ("  steps:", ""),
        ("  - {op: copy-file, src: [b], dst: y, not_step: true}", "in the `copy-file` step of target `y`"),
        ("  - {op: extract-mingraph, not_bare_step: 1}", "in the `extract-mingraph` step of target `y`"),
        ("  - {op: capture, commands: [{words: [{newer: [a], not_word: 1}]}]}", "in `commands.words` of the `capture` step of target `y`"),
        ("  - {op: boundary, input: {not_input: b}}", "in `input` of the `boundary` step of target `y`"),
        ("  - {op: merge, inputs: [a, {not_matching: '*.owl'}]}", "in `inputs` of the `merge` step of target `y`"),
        ("  - {op: may-fail, steps: [{op: jq, args: [a], not_within: b}]}", "in the `jq` step of target `y`"),
        ("  branches: [{group: BRI, value: 'true', steps: [{op: touch, paths: [a], not_branch: b}]}]", "in the `touch` step of target `y`"),
        ("- {each: [a, b], as: {target: '{each:name}.txt', not_named: x}}", "in target `{each:name}.txt`"),
        ("- {each: 't/*.tsv', as: [{target: '{each:stem}.txt', not_made: x}]}", "in target `{each:stem}.txt`"),
        ("- {each: 't/*.tsv', not_each: [a], as: {target: '{each:stem}'}}", "in `targets`"),
        ("- {target: z, steps: [{op: touch, paths: [a, {each: '*.t', as: '{each:path}', not_path: 1}]}]}", "in `paths` of the `touch` step of target `z`"),
    ];

    /// The word of `line` that opens with `not_`.
    fn wrong_key(line: &str) -> Option<&str> {
        let from = &line[line.find("not_")?..];
        from.split(':').next()
    }

    #[test]
    fn a_key_nothing_reads_is_named_with_its_line() {
        let text: String = WRONG.iter().map(|(line, _)| format!("{line}\n")).collect();
        let document: Value = serde_yaml::from_str(&text).unwrap();
        let schema = super::super::schema_value();
        let expected: Vec<String> = WRONG
            .iter()
            .enumerate()
            .filter_map(|(n, (line, held_by))| Some(format!("line {}: unknown key `{}` {held_by}", n + 1, wrong_key(line)?)))
            .collect();
        assert_eq!(unknown(&schema, &document, &text, PlanFormat::Yaml), expected);

        // The same document as JSON, one key to a line.
        let text = serde_json::to_string_pretty(&document).unwrap();
        let said = unknown(&schema, &document, &text, PlanFormat::Json);
        assert_eq!(said.len(), expected.len());
        for (n, line) in text.lines().enumerate() {
            if let Some(key) = wrong_key(line) {
                let key = key.trim_end_matches('"');
                let opens = format!("line {}: unknown key `{key}` ", n + 1);
                assert!(said.iter().any(|said| said.starts_with(&opens)), "nothing opens with `{opens}`: {said:#?}");
            }
        }
    }

    /// The names of a map of names (`variables`, `exported`) are the file's, and its
    /// top-level keys are held to what is known of them when it is read
    /// ([`super::super::OwlmakeSpec::check`]). Every other map has the keys the schema
    /// gives it and no others, so that a new step, or a new form of an old one, is held
    /// to its own.
    #[test]
    fn every_map_of_a_plan_file_has_its_own_keys_alone() {
        fn open(node: &Value, at: &str, found: &mut Vec<String>) {
            match node {
                Value::Object(fields) => {
                    let is_a_map = fields.get("properties").is_some_and(|p| p.is_object()) && fields.contains_key("type");
                    if is_a_map && fields.get("additionalProperties") != Some(&Value::Bool(false)) {
                        found.push(at.to_string());
                    }
                    fields.iter().for_each(|(key, inner)| open(inner, &format!("{at}/{key}"), found));
                }
                Value::Array(nodes) => {
                    nodes.iter().enumerate().for_each(|(n, inner)| open(inner, &format!("{at}/{n}"), found));
                }
                _ => {}
            }
        }
        let mut found = Vec::new();
        open(&super::super::schema_value(), "", &mut found);
        assert_eq!(found, [""], "these take a key that nothing reads: give each `deny_unknown_fields`");
    }
}
