//! One rule over several names, stated once.
//!
//! A build often makes the same thing from each of several names: a term file
//! for each import, a comparison for each source. A plan holds one target for
//! each of them. A plan file states them once: an element of a list may be
//! `each:` the names with `as:` the element made for one name, which holds
//! [`NAME`] where the name stands and [`IN_CAPITALS`] where it does in capitals.
//!
//! [`state`] writes the elements of a list that way, and [`read`] is its
//! inverse. `read` is the first thing done to a file and `state` the last
//! thing done before one is written, so nothing between them meets the form.
//! The names are the file's own words: nothing is read from a directory here,
//! which is what tells this from a pattern ([`crate::plan::listing`]). An
//! element made for a name may hold one: a report on each release runs every
//! query a folder holds, and states the folder's pattern once for all of them.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};

/// What a plan file writes where the name stands.
pub const NAME: &str = "{each:name}";
/// What a plan file writes where the name stands in capitals: the terms of `cl` are
/// those of `http://purl.obolibrary.org/obo/CL_`.
pub const IN_CAPITALS: &str = "{each:NAME}";

/// Replace every element of every list in `value` that is `each:` names with
/// `as:` an element by the element made for each name, in the order of the
/// names.
pub fn read(value: &mut Value) {
    match value {
        Value::Array(items) => {
            let mut read_items = Vec::with_capacity(items.len());
            for mut item in std::mem::take(items) {
                match stated(&item) {
                    Some((names, made)) => read_items.extend(names.iter().map(|name| {
                        let mut element = named(made, name);
                        read(&mut element);
                        element
                    })),
                    None => {
                        read(&mut item);
                        read_items.push(item);
                    }
                }
            }
            *items = read_items;
        }
        Value::Object(map) => map.values_mut().for_each(read),
        _ => {}
    }
}

/// The names and the element made for one, where `item` states them.
fn stated(item: &Value) -> Option<(Vec<&str>, &Value)> {
    let map = item.as_object()?;
    if map.len() != 2 {
        return None;
    }
    let names: Option<Vec<&str>> = map.get("each")?.as_array()?.iter().map(Value::as_str).collect();
    Some((names?, map.get("as")?))
}

/// `made` for one name: every text of it with the name where [`NAME`] stands, and in
/// capitals where [`IN_CAPITALS`] does.
fn named(made: &Value, name: &str) -> Value {
    match made {
        Value::String(text) => Value::String(text.replace(NAME, name).replace(IN_CAPITALS, &name.to_uppercase())),
        Value::Array(items) => Value::Array(items.iter().map(|item| named(item, name)).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(key, inner)| (key.clone(), named(inner, name))).collect())
        }
        other => other.clone(),
    }
}

/// State once the elements of `elements` that are one element made for
/// several names. `named_by` is the field whose text tells one element from
/// the next: an element is one of a group when that field and every other
/// text of it differ from the group's only where its name stands.
///
/// A group stands where its first element stood, and [`read`] gives its
/// elements back together there, in the order they had among themselves.
pub fn state(elements: &mut Vec<Value>, named_by: &str) {
    let shapes: Vec<Option<String>> = elements
        .iter()
        .map(|element| {
            // A pattern target is one for every name of its shape, and is
            // stated on its own, where the build defines it.
            let pattern = element
                .get(named_by)
                .and_then(Value::as_str)
                .is_some_and(crate::plan::stems::holds_stem);
            let plain = element.get(named_by).is_some_and(Value::is_string) && !states_names(element) && !pattern;
            plain.then(|| shape(element))
        })
        .collect();
    let mut alike: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, shape) in shapes.iter().enumerate() {
        if let Some(shape) = shape {
            alike.entry(shape).or_default().push(at);
        }
    }
    let mut grouped = vec![false; elements.len()];
    let mut groups: BTreeMap<usize, Value> = BTreeMap::new();
    for first in 0..elements.len() {
        let Some(shape) = &shapes[first] else { continue };
        if grouped[first] {
            continue;
        }
        let later: Vec<usize> =
            alike[shape.as_str()].iter().copied().filter(|&at| at > first && !grouped[at]).collect();
        // The element may be one of several groups: of two files made for
        // each of eight names, it shares its name with one target and its
        // file with seven. The largest group is the one stated, and the
        // earliest of two as large.
        let mut largest: Option<(Value, Vec<(usize, String)>)> = None;
        let mut met: HashSet<usize> = HashSet::new();
        for &second in &later {
            if met.contains(&second) {
                continue;
            }
            let Some((made, first_name, second_name)) =
                made_for_both(&elements[first], &elements[second], named_by)
            else {
                continue;
            };
            let mut members = vec![(first, first_name), (second, second_name)];
            for &other in later.iter().filter(|&&at| at != second) {
                let text = elements[other][named_by].as_str().unwrap_or_default();
                let name = names_of(made[named_by].as_str().unwrap_or_default(), text)
                    .into_iter()
                    .find(|name| !name.is_empty() && named(&made, name) == elements[other]);
                if let Some(name) = name {
                    if members.iter().all(|(_, taken)| *taken != name) {
                        members.push((other, name));
                    }
                }
            }
            met.extend(members.iter().map(|(at, _)| *at));
            if largest.as_ref().is_none_or(|(_, so_far)| members.len() > so_far.len()) {
                largest = Some((made, members));
            }
        }
        let Some((made, mut members)) = largest else { continue };
        members.sort();
        for (at, _) in &members {
            grouped[*at] = true;
        }
        let names: Vec<Value> = members.into_iter().map(|(_, name)| Value::String(name)).collect();
        let mut group = Map::new();
        group.insert("each".to_string(), Value::Array(names));
        group.insert("as".to_string(), made);
        groups.insert(first, Value::Object(group));
    }
    let all = std::mem::take(elements);
    for (at, element) in all.into_iter().enumerate() {
        match groups.remove(&at) {
            Some(group) => elements.push(group),
            None if grouped[at] => {}
            None => elements.push(element),
        }
    }
}

/// Whether `value` holds [`NAME`] or [`IN_CAPITALS`], or names stated with the element
/// made for one: such an element is left as it is, since reading it back would put a
/// name there. A pattern is neither.
fn states_names(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains(NAME) || text.contains(IN_CAPITALS),
        Value::Array(items) => items.iter().any(states_names),
        Value::Object(map) => stated(value).is_some() || map.values().any(states_names),
        _ => false,
    }
}

/// What two elements must share to be one element made for two names: their
/// fields, the length of their lists, and every value that is not a text.
fn shape(value: &Value) -> String {
    fn write(value: &Value, out: &mut String) {
        match value {
            Value::String(_) => out.push('s'),
            Value::Array(items) => {
                out.push('[');
                items.iter().for_each(|item| write(item, out));
                out.push(']');
            }
            Value::Object(map) => {
                out.push('{');
                for (key, inner) in map {
                    out.push_str(key);
                    out.push(':');
                    write(inner, out);
                    out.push(',');
                }
                out.push('}');
            }
            other => {
                out.push_str(&other.to_string());
                out.push(',');
            }
        }
    }
    let mut out = String::new();
    write(value, &mut out);
    out
}

/// The element two elements are both made from, and the name of each, where
/// there is one: the first is the element made for its name and so is the
/// second.
fn made_for_both(first: &Value, second: &Value, named_by: &str) -> Option<(Value, String, String)> {
    let (first_text, second_text) = (first[named_by].as_str()?, second[named_by].as_str()?);
    for (first_name, second_name) in names_apart(first_text, second_text) {
        if first_name.is_empty() || second_name.is_empty() {
            continue;
        }
        let Some(made) = made_from(first, second, &first_name, &second_name) else { continue };
        let holds_the_name = made[named_by].as_str().is_some_and(|text| text.contains(NAME));
        if holds_the_name && named(&made, &first_name) == *first && named(&made, &second_name) == *second {
            return Some((made, first_name, second_name));
        }
    }
    None
}

/// What two texts hold where they differ, as the names they may be made for:
/// first the whole words the difference sits in, then the difference alone.
/// A word is letters and digits, so `imports/cl_terms.txt` and
/// `imports/chebi_terms.txt` are made for `cl` and `chebi`.
fn names_apart(first: &str, second: &str) -> Vec<(String, String)> {
    let shared_start = first
        .char_indices()
        .zip(second.chars())
        .find(|((_, a), b)| a != b)
        .map_or(first.len().min(second.len()), |((at, _), _)| at);
    let shared_end = first[shared_start..]
        .chars()
        .rev()
        .zip(second[shared_start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    let apart = |start: usize, end: usize| {
        (first[start..first.len() - end].to_string(), second[start..second.len() - end].to_string())
    };
    let mut start = shared_start;
    while let Some(before) = first[..start].chars().next_back().filter(|c| c.is_alphanumeric()) {
        start -= before.len_utf8();
    }
    let mut end = shared_end;
    while let Some(after) = first[first.len() - end..].chars().next().filter(|c| c.is_alphanumeric()) {
        end -= after.len_utf8();
    }
    let mut names = vec![apart(start, end)];
    if (start, end) != (shared_start, shared_end) {
        names.push(apart(shared_start, shared_end));
    }
    names
}

/// The element `first` and `second` are both made from, with [`NAME`] where
/// the first holds `first_name` and the second `second_name`.
fn made_from(first: &Value, second: &Value, first_name: &str, second_name: &str) -> Option<Value> {
    match (first, second) {
        (Value::String(a), Value::String(b)) => text_made_from(a, b, first_name, second_name).map(Value::String),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .map(|(a, b)| made_from(a, b, first_name, second_name))
            .collect::<Option<Vec<Value>>>()
            .map(Value::Array),
        (Value::Object(a), Value::Object(b)) if a.len() == b.len() => a
            .iter()
            .map(|(key, a)| Some((key.clone(), made_from(a, b.get(key)?, first_name, second_name)?)))
            .collect::<Option<Map<String, Value>>>()
            .map(Value::Object),
        (a, b) if a == b => Some(a.clone()),
        _ => None,
    }
}

/// The text `first` and `second` are both made from: what they share, with
/// [`NAME`] where the first holds its name and the second its own.
fn text_made_from(first: &str, second: &str, first_name: &str, second_name: &str) -> Option<String> {
    if first == second {
        return Some(first.to_string());
    }
    let mut made = Vec::new();
    let texts = Texts {
        first: first.as_bytes(),
        second: second.as_bytes(),
        names: [
            (NAME, first_name.to_string(), second_name.to_string()),
            (IN_CAPITALS, first_name.to_uppercase(), second_name.to_uppercase()),
        ],
    };
    if !texts.made_from(0, 0, &mut made, &mut HashSet::new()) {
        return None;
    }
    String::from_utf8(made).ok()
}

struct Texts<'a> {
    first: &'a [u8],
    second: &'a [u8],
    /// What stands for the names, with that of the first text and that of the second.
    names: [(&'static str, String, String); 2],
}

impl Texts<'_> {
    /// Write to `made` what the two texts are made from, from `at` in the
    /// first and `also_at` in the second to their ends. `no_way` holds the
    /// places no text is made from.
    fn made_from(
        &self,
        mut at: usize,
        mut also_at: usize,
        made: &mut Vec<u8>,
        no_way: &mut HashSet<(usize, usize)>,
    ) -> bool {
        let written = made.len();
        let mut passed = Vec::new();
        loop {
            if at == self.first.len() && also_at == self.second.len() {
                return true;
            }
            if no_way.contains(&(at, also_at)) {
                break;
            }
            passed.push((at, also_at));
            // The names, where both stand here: tried before the letters the
            // two texts share, which a name of one may open with.
            for (stands, first_name, second_name) in &self.names {
                if self.first[at..].starts_with(first_name.as_bytes())
                    && self.second[also_at..].starts_with(second_name.as_bytes())
                {
                    let before = made.len();
                    made.extend_from_slice(stands.as_bytes());
                    if self.made_from(at + first_name.len(), also_at + second_name.len(), made, no_way) {
                        return true;
                    }
                    made.truncate(before);
                }
            }
            match (self.first.get(at), self.second.get(also_at)) {
                (Some(a), Some(b)) if a == b => {
                    made.push(*a);
                    at += 1;
                    also_at += 1;
                }
                _ => break,
            }
        }
        no_way.extend(passed);
        made.truncate(written);
        false
    }
}

/// The names `text` may be made for by `made`, a text that holds [`NAME`].
fn names_of(made: &str, text: &str) -> Vec<String> {
    let parts: Vec<&str> = made.split(NAME).collect();
    let (Some(opens), Some(closes)) = (parts.first(), parts.last()) else { return Vec::new() };
    if parts.len() < 2 || text.len() < opens.len() + closes.len() || !text.starts_with(opens) || !text.ends_with(closes)
    {
        return Vec::new();
    }
    let within = &text[opens.len()..text.len() - closes.len()];
    if parts.len() == 2 {
        return vec![within.to_string()];
    }
    // The name stands more than once: it ends where the text between its
    // first two places begins.
    within
        .match_indices(parts[1])
        .map(|(end, _)| within[..end].to_string())
        .filter(|name| !name.is_empty() && made.replace(NAME, name) == text)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn target(name: &str) -> Value {
        json!({
            "target": format!("imports/{name}_terms.txt"),
            "needs": ["imports/seed.txt"],
            "steps": [
                { "op": "shell", "command": format!("grep -hi {name} imports/seed.txt > imports/{name}_terms.txt") },
                { "op": "include", "paths": ["include/all.txt"] }
            ],
            "intermediate": true
        })
    }

    #[test]
    fn a_name_in_capitals_is_stated_as_one() {
        let of = |id: &str, prefix: &str| json!({ "id": id, "base": format!("http://example.org/{prefix}_"), "so": "SO" });
        let mut stated = vec![of("cl", "CL"), of("so", "SO"), of("fbbt", "FBbt")];
        state(&mut stated, "id");
        assert_eq!(
            stated,
            vec![
                json!({ "each": ["cl", "so"], "as": of("{each:name}", "{each:NAME}") }),
                of("fbbt", "FBbt"),
            ]
        );
        let mut read_back = Value::Array(stated);
        read(&mut read_back);
        assert_eq!(read_back, json!([of("cl", "CL"), of("so", "SO"), of("fbbt", "FBbt")]));
        // An element that holds the words is stated as it is.
        let holds_it = vec![of("a", "{each:NAME}"), of("b", "{each:NAME}")];
        let mut stated = holds_it.clone();
        state(&mut stated, "id");
        assert_eq!(stated, holds_it);
    }

    #[test]
    fn one_rule_over_several_names_is_stated_once_and_read_back() {
        let other = json!({ "target": "all", "needs": ["imports/cl_terms.txt"] });
        let written = vec![target("bfo"), other.clone(), target("chebi"), target("cl")];
        let mut stated = written.clone();
        state(&mut stated, "target");
        assert_eq!(
            stated,
            vec![
                json!({
                    "each": ["bfo", "chebi", "cl"],
                    "as": {
                        "target": "imports/{each:name}_terms.txt",
                        "needs": ["imports/seed.txt"],
                        "steps": [
                            {
                                "op": "shell",
                                "command": "grep -hi {each:name} imports/seed.txt > imports/{each:name}_terms.txt"
                            },
                            { "op": "include", "paths": ["include/all.txt"] }
                        ],
                        "intermediate": true
                    }
                }),
                other.clone(),
            ]
        );
        let mut read_back = Value::Array(stated);
        read(&mut read_back);
        assert_eq!(read_back, json!([target("bfo"), target("chebi"), target("cl"), other]));
    }

    #[test]
    fn a_name_is_the_whole_word_two_targets_differ_in() {
        // `cl` and `chebi` open with one letter, and `include` holds `cl`.
        let mut stated = vec![target("cl"), target("chebi")];
        state(&mut stated, "target");
        assert_eq!(stated[0]["each"], json!(["cl", "chebi"]));
        assert_eq!(stated[0]["as"]["steps"][1]["paths"], json!(["include/all.txt"]));
    }

    #[test]
    fn the_largest_group_an_element_is_one_of_is_the_one_stated() {
        let made = |source: &str, kind: &str| {
            json!({ "target": format!("compare/axioms-{source}-{kind}.obo"), "input": format!("mirror/{source}.owl") })
        };
        let mut stated = vec![made("doid", "d"), made("doid", "nd"), made("gard", "d"), made("gard", "nd"), made("mesh", "d")];
        state(&mut stated, "target");
        assert_eq!(
            stated,
            vec![
                json!({
                    "each": ["doid", "gard", "mesh"],
                    "as": { "target": "compare/axioms-{each:name}-d.obo", "input": "mirror/{each:name}.owl" }
                }),
                json!({
                    "each": ["doid", "gard"],
                    "as": { "target": "compare/axioms-{each:name}-nd.obo", "input": "mirror/{each:name}.owl" }
                }),
            ]
        );
    }

    #[test]
    fn elements_that_differ_elsewhere_stay_as_they_are() {
        let mut differs = target("go");
        differs["steps"][0]["command"] = json!("grep -hi GO imports/seed.txt > imports/go_terms.txt");
        let mut kept = target("hp");
        kept["intermediate"] = json!(false);
        let written = vec![target("bfo"), differs, kept];
        let mut stated = written.clone();
        state(&mut stated, "target");
        assert_eq!(stated, written);
    }

    #[test]
    fn a_name_that_opens_with_the_other_is_told_from_the_text_around_it() {
        let made = |name: &str| json!({ "target": format!("mirror/{name}.owl"), "input": format!("robot {name} robot") });
        let mut stated = vec![made("ro"), made("robot")];
        state(&mut stated, "target");
        assert_eq!(
            stated,
            vec![json!({
                "each": ["ro", "robot"],
                "as": { "target": "mirror/{each:name}.owl", "input": "robot {each:name} robot" }
            })]
        );
    }

    /// MONDO's `all_reports_sparqlqc_%` runs the queries of one folder over each
    /// of seven releases.
    #[test]
    fn elements_that_state_one_pattern_are_stated_once() {
        let checked = |name: &str| {
            json!({
                "target": format!("all_reports_{name}"),
                "needs": [{ "each": "data/*.tsv", "as": "{each:path}" }],
                "steps": [{
                    "op": "query",
                    "selects": [{
                        "each": "qc/qc-*.sparql",
                        "as": { "query": "{each:path}", "output": format!("reports/{name}-{{each:stem}}.tsv") }
                    }]
                }]
            })
        };
        let written = vec![checked("2017"), checked("2018"), checked("mondo-owl")];
        let mut stated = written.clone();
        state(&mut stated, "target");
        assert_eq!(stated, vec![json!({ "each": ["2017", "2018", "mondo-owl"], "as": checked("{each:name}") })]);
        // Reading gives the names back and leaves each pattern for its own reader.
        let mut read_back = Value::Array(stated);
        read(&mut read_back);
        assert_eq!(read_back, Value::Array(written));
    }

    #[test]
    fn an_element_that_holds_the_text_of_a_name_is_left_alone() {
        let holds = |name: &str| json!({ "target": format!("tmp/{name}.txt"), "command": "echo {each:name}" });
        let written = vec![holds("a"), holds("b")];
        let mut stated = written.clone();
        state(&mut stated, "target");
        assert_eq!(stated, written);
    }
}
