//! `runoak diff-via-mappings`: how the relations of two ontologies agree, by the terms a set
//! of mappings says are the same.
//!
//! Each relation of the one ontology is compared with the relations the other has between
//! the terms its two ends are mapped to, and of those comparisons the ones of the best kind
//! are written. Then it is done the other way round, for what the first pass has not told.
//! A mapping counts whatever its predicate. The report has a YAML document for each.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, Result};
use serde_yaml::{Mapping, Value};

use super::Ontology;
use crate::emulation::Behaviour;
use crate::sssom;

const IDENTICAL: &str = "Identical";
const LEFT_ENTAILED: &str = "LeftEntailedByRight";
const NOT_ENTAILED: &str = "NonEntailedRelationship";
const NO_RELATIONSHIP: &str = "NoRelationship";
/// The kinds of comparison, the best first.
const KINDS: [&str; 4] = [IDENTICAL, LEFT_ENTAILED, NOT_ENTAILED, NO_RELATIONSHIP];

/// What each term is mapped to, either way, in the order of the set.
type Mapped = HashMap<String, Vec<String>>;

/// One comparison: a relation, and the two terms of the other ontology it is held against.
struct Comparison {
    left: [String; 3],
    right: Option<[String; 2]>,
    kind: &'static str,
    predicates: Vec<String>,
    subjects: usize,
    objects: Option<usize>,
}

impl Comparison {
    /// The four terms, by which one pass knows what the other has told.
    fn ends(&self) -> [Option<&str>; 4] {
        let right = |i: usize| self.right.as_ref().map(|ends| ends[i].as_str());
        [Some(&self.left[0]), Some(&self.left[2]), right(0), right(1)]
    }
}

pub(crate) fn report(left: &str, right: &str, mappings: &str) -> Result<String> {
    let mapped = mapped(mappings)?;
    let left = Ontology::open(left)?;
    let right = Ontology::open(right)?;
    let forth = compare(&left, &right, &mapped)?;
    let told: HashSet<[Option<&str>; 4]> = forth.iter().map(Comparison::ends).collect();
    let mut documents = Vec::new();
    for comparison in &forth {
        documents.push(document(comparison, &left, &right)?);
    }
    for comparison in &compare(&right, &left, &mapped)? {
        let [a, b, c, d] = comparison.ends();
        if !told.contains(&[a, b, c, d]) && !told.contains(&[c, d, a, b]) {
            documents.push(document(comparison, &right, &left)?);
        }
    }
    if documents.is_empty() {
        bail!("neither ontology has a relation to compare");
    }
    Ok(documents.join("\n---\n"))
}

fn mapped(path: &str) -> Result<Mapped> {
    let set = sssom::io::read_path(std::path::Path::new(path), None, None)?;
    let mut mapped = Mapped::new();
    for row in &set.mappings {
        let (Some(subject), Some(object)) = (row.get("subject_id"), row.get("object_id")) else { continue };
        for (term, to) in [(subject, object), (object, subject)] {
            let terms = mapped.entry(term.clone()).or_default();
            if !terms.contains(to) {
                terms.push(to.clone());
            }
        }
    }
    Ok(mapped)
}

/// The relations of `left`, each compared with those of `right`.
fn compare(left: &Ontology, right: &Ontology, mapped: &Mapped) -> Result<Vec<Comparison>> {
    let (left_states, right_states) = (Stated::of(left)?, Stated::of(right)?);
    let none = Vec::new();
    let mut out = Vec::new();
    for subject in left.terms()? {
        for (predicate, object) in by_predicate(left_states.relations(&subject)?) {
            if subject == object {
                continue;
            }
            let subjects = mapped.get(&subject).unwrap_or(&none);
            let objects = mapped.get(&object).unwrap_or(&none);
            let base = |right, kind, predicates, objects| Comparison {
                left: [subject.clone(), predicate.clone(), object.clone()],
                right,
                kind,
                predicates,
                subjects: subjects.len(),
                objects,
            };
            let mut found: Vec<Comparison> = Vec::new();
            for other_subject in subjects {
                let direct = right_states.relations(other_subject)?;
                for other_object in objects.iter().filter(|object| *object != other_subject) {
                    let entailed = entailed(right, other_subject, other_object)?;
                    let same = |(p, o): &(String, String)| p == &predicate && o == other_object;
                    let (kind, predicates) = if entailed.is_empty() {
                        (NO_RELATIONSHIP, Vec::new())
                    } else if direct.iter().any(same) {
                        (IDENTICAL, vec![predicate.clone()])
                    } else if entailed.contains(&predicate) {
                        (LEFT_ENTAILED, entailed)
                    } else {
                        (NOT_ENTAILED, entailed)
                    };
                    let count = match Behaviour::ObjectsAreCountedAsSubjects.is_reproduced() {
                        true => (!found.is_empty()).then_some(subjects.len()),
                        false => Some(objects.len()),
                    };
                    found.push(base(Some([other_subject.clone(), other_object.clone()]), kind, predicates, count));
                }
            }
            if found.is_empty() {
                let count = (!Behaviour::ObjectsAreCountedAsSubjects.is_reproduced()).then_some(objects.len());
                out.push(base(None, "MissingMapping", Vec::new(), count));
                continue;
            }
            let best = KINDS.iter().find(|kind| found.iter().any(|c| c.kind == **kind)).unwrap();
            out.extend(found.into_iter().filter(|comparison| comparison.kind == *best));
        }
    }
    Ok(out)
}

/// The relations of `subject` in the order its predicates first come in.
fn by_predicate(relations: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut first: Vec<String> = Vec::new();
    for (predicate, _) in &relations {
        if !first.contains(predicate) {
            first.push(predicate.clone());
        }
    }
    let mut relations = relations;
    relations.sort_by_key(|(predicate, _)| first.iter().position(|p| p == predicate));
    relations
}

/// What an ontology says of its terms, with what is asked of every one of them read once.
struct Stated<'o> {
    ontology: &'o Ontology,
    classes: HashSet<String>,
    properties: HashSet<String>,
    /// The classes stated to be equivalent to one.
    equivalent_to: HashMap<String, Vec<String>>,
}

impl Stated<'_> {
    fn of(ontology: &Ontology) -> Result<Stated<'_>> {
        let ids = |view: &str| -> Result<HashSet<String>> {
            let ids: Vec<Option<String>> = ontology.rows(&format!("SELECT id FROM {view}"), &[], |row| row.get(0))?;
            Ok(ids.into_iter().flatten().collect())
        };
        let mut equivalent_to: HashMap<String, Vec<String>> = HashMap::new();
        let sql = "SELECT subject, object FROM statements \
                   WHERE predicate = 'owl:equivalentClass' AND object IS NOT NULL ORDER BY rowid";
        for (subject, object) in ontology.rows(sql, &[], |row| Ok((row.get(0)?, row.get(1)?)))? {
            equivalent_to.entry(object).or_default().push(subject);
        }
        Ok(Stated { ontology, classes: ids("class_node")?, properties: ids("object_property_node")?, equivalent_to })
    }

    /// The relations `subject` is stated to have to other things with an identifier: those
    /// between classes, those a property has to its domain, its range and its inverse, and
    /// those between individuals.
    fn relations(&self, subject: &str) -> Result<Vec<(String, String)>> {
        let pairs = |sql: &str| -> Result<Vec<(String, String)>> {
            let rows: Vec<(String, Option<String>)> =
                self.ontology.rows(sql, &[subject], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok(rows.into_iter().filter_map(|(predicate, object)| Some((predicate, object?))).collect())
        };
        let stated = pairs("SELECT predicate, object FROM statements WHERE subject = ? ORDER BY predicate, object")?;
        let to_a_class = |of: &'static str| {
            stated.iter().filter(move |(predicate, object)| predicate == of && self.classes.contains(object)).cloned()
        };
        // The rows of the view `edge` in its order, whose test for a class reads them all.
        let mut out = pairs(
            "SELECT predicate, object FROM owl_subclass_of_some_values_from WHERE subject = ?1 \
             UNION SELECT predicate, object FROM rdfs_subclass_of_named_statement WHERE subject = ?1 \
             UNION SELECT predicate, object FROM rdfs_subproperty_of_statement WHERE subject = ?1",
        )?;
        out.extend(to_a_class("rdf:type"));
        out.sort();
        out.dedup();
        out.retain(|(_, object)| object != "owl:Thing" && subject != "owl:Nothing");
        out.extend(to_a_class("owl:equivalentClass"));
        if self.classes.contains(subject) {
            let equivalent = self.equivalent_to.get(subject).into_iter().flatten();
            out.extend(equivalent.map(|other| ("owl:equivalentClass".to_string(), other.clone())));
        }
        out.extend(pairs(
            "SELECT predicate, object FROM statements \
             WHERE predicate IN ('rdfs:range', 'owl:inverseOf', 'rdfs:domain') AND subject = ?",
        )?);
        out.extend(to_a_class("rdf:type"));
        out.extend(pairs(
            "SELECT owl_has_value.on_property, owl_has_value.filler FROM rdfs_subclass_of_statement \
             JOIN owl_has_value ON rdfs_subclass_of_statement.object = owl_has_value.id \
             WHERE rdfs_subclass_of_statement.subject = ?",
        )?);
        out.extend(stated.iter().filter(|(predicate, _)| self.properties.contains(predicate)).cloned());
        out.retain(|(_, object)| !object.starts_with("_:"));
        Ok(out)
    }
}

/// The predicates of every relation that follows from the ontology between the two terms.
fn entailed(ontology: &Ontology, subject: &str, object: &str) -> Result<Vec<String>> {
    let sql = "SELECT predicate FROM entailed_edge WHERE subject = ? AND object = ?";
    let mut predicates: Vec<String> = Vec::new();
    for predicate in ontology.rows(sql, &[subject, object], |row| row.get::<_, String>(0))? {
        if !predicates.contains(&predicate) {
            predicates.push(predicate);
        }
    }
    Ok(predicates)
}

fn document(comparison: &Comparison, left: &Ontology, right: &Ontology) -> Result<String> {
    let mut out = Mapping::new();
    let mut put = |key: &str, value: Option<String>| {
        if let Some(value) = value {
            out.insert(key.into(), value.into());
        }
    };
    let [subject, predicate, object] = &comparison.left;
    put("left_subject_id", Some(subject.clone()));
    put("left_object_id", Some(object.clone()));
    put("left_predicate_id", Some(predicate.clone()));
    put("category", Some(comparison.kind.to_string()));
    put("left_subject_label", left.label(subject)?);
    put("left_object_label", left.label(object)?);
    if let Some([subject, object]) = &comparison.right {
        put("right_subject_id", Some(subject.clone()));
        put("right_object_id", Some(object.clone()));
        if !comparison.predicates.is_empty() {
            let predicates = comparison.predicates.iter().map(|predicate| Value::from(predicate.as_str()));
            out.insert("right_predicate_ids".into(), Value::Sequence(predicates.collect()));
        }
        let mut put = |key: &str, value: Option<String>| {
            if let Some(value) = value {
                out.insert(key.into(), value.into());
            }
        };
        put("right_subject_label", right.label(subject)?);
        put("right_object_label", right.label(object)?);
    }
    // One mapping goes without saying.
    for (key, count) in [
        ("subject_mapping_cardinality", Some(comparison.subjects)),
        ("object_mapping_cardinality", comparison.objects),
    ] {
        match count {
            Some(0) => out.insert(key.into(), "1:0".into()),
            Some(2..) => out.insert(key.into(), "1:n".into()),
            _ => None,
        };
    }
    Ok(sssom::header::to_yaml(&out, |_| false, false))
}
