//! `runoak lexmatch`: the pairs of terms of one ontology that share a name, as an SSSOM set.
//!
//! A name is a label, a synonym, what the term is mapped to, or the identifier of a term
//! that has a mapping, in lower case and with one blank where several stand. Every pair
//! is a close match with confidence 0.5, and has a row for each two of its names that are
//! alike. Obsolete terms have no part in it.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{bail, Result};
use sha1::{Digest, Sha1};

use super::Ontology;
use crate::emulation::Behaviour;
use crate::sssom::{self, MappingSet};

/// The predicate of the identifier of a term.
const IDENTIFIER: &str = "rdf:ID";
/// The prefixes a set declares whether or not it uses them.
const DECLARED: [&str; 6] = ["owl", "rdf", "rdfs", "semapv", "skos", "sssom"];

/// The most mappings a set is made of. All of them are in memory until the set is written.
const MOST: u64 = 5_000_000;

/// A name of a term, by the predicate that gives it.
struct Name<'a> {
    term: &'a str,
    predicate: String,
}

/// The names of each term, by predicate.
type Names = HashMap<String, Vec<(String, String)>>;

pub(crate) fn mappings(input: &str) -> Result<String> {
    let ontology = Ontology::open(input)?;
    let terms = ontology.terms()?;
    let named = names(&ontology, &terms)?;
    let mut labels: HashMap<&str, String> = HashMap::new();
    for term in &terms {
        if let Some(label) = ontology.label(term)? {
            labels.insert(term, label);
        }
    }

    let mut alike: BTreeMap<String, Vec<Name>> = BTreeMap::new();
    for term in terms.iter().filter(|term| is_shortened(term)) {
        let label = labels.get(term.as_str()).map(|label| ("rdfs:label".to_string(), label.clone()));
        for (predicate, name) in label.iter().chain(named.get(term).into_iter().flatten()) {
            if !name.is_empty() {
                alike.entry(normal(name)).or_default().push(Name { term, predicate: predicate.clone() });
            }
        }
    }

    let pairs = |holders: &Vec<Name>| -> u64 {
        let mut of_each: HashMap<&str, u64> = HashMap::new();
        holders.iter().for_each(|holder| *of_each.entry(holder.term).or_default() += 1);
        let all = holders.len() as u64;
        (all * all - of_each.values().map(|count| count * count).sum::<u64>()) / 2
    };
    let count: u64 = alike.values().map(pairs).sum();
    if count > MOST {
        let (name, holders) = alike.iter().max_by_key(|(_, holders)| pairs(holders)).expect("a name some terms share");
        bail!(
            "the terms of `{input}` have {count} pairs of names that are alike, more than the {MOST} one set can have: \
             {} are of the name `{name}`",
            pairs(holders)
        );
    }

    let mut set = MappingSet::default();
    let text = |text: &str| text.to_string();
    for (name, holders) in &alike {
        for subject in holders {
            for object in holders.iter().filter(|object| subject.term < object.term) {
                let mut row = sssom::Mapping::new();
                for (slot, value) in [
                    ("subject_id", text(subject.term)),
                    ("subject_label", labels.get(subject.term).cloned().unwrap_or_default()),
                    ("predicate_id", text("skos:closeMatch")),
                    ("object_id", text(object.term)),
                    ("object_label", labels.get(object.term).cloned().unwrap_or_default()),
                    ("mapping_justification", text("semapv:LexicalMatching")),
                    ("mapping_tool", text("oaklib")),
                    ("confidence", text("0.5")),
                    ("subject_match_field", subject.predicate.clone()),
                    ("object_match_field", object.predicate.clone()),
                    ("match_string", name.clone()),
                ] {
                    if !value.is_empty() {
                        row.insert(slot.to_string(), value);
                    }
                }
                set.mappings.push(row);
            }
        }
    }
    set.recompute_columns();
    set.curie_map = ontology.prefixes()?.into_iter().collect();
    for prefix in DECLARED {
        if let Some(namespace) = sssom::io::builtin_namespace(prefix) {
            set.curie_map.insert(prefix.to_string(), namespace.to_string());
        }
    }
    let used = set.prefixes_used();
    set.curie_map.retain(|prefix, _| used.contains(prefix) || DECLARED.contains(&prefix.as_str()));
    let mut metadata = |slot: &str, value: String| {
        set.metadata.insert(slot.to_string(), serde_yaml::Value::String(value));
    };
    metadata("license", "https://w3id.org/sssom/license/unspecified".to_string());
    // The set is called by what is in it, so one ontology always gives one file.
    let mut content = Sha1::new();
    for (name, holders) in &alike {
        for holder in holders {
            content.update(format!("{name}\t{}\t{}\n", holder.term, holder.predicate));
        }
    }
    let id = crate::cmd::runoak_diff::uuid_of(content);
    metadata("mapping_set_id", format!("https://w3id.org/sssom/mappings/{id}"));
    sssom::io::write_table(&set, '\t', !Behaviour::SharedSlotsStayWhereTheyAre.is_reproduced(), true)
}

/// Whether the database has a term by a prefix and not by its whole IRI, which stands in
/// angle brackets.
fn is_shortened(term: &str) -> bool {
    !term.starts_with('<') && term.contains(':')
}

/// The synonyms of each term and what it is mapped to. A term that is mapped is there by its
/// identifier as well, and one that another is mapped to by that other's.
fn names(ontology: &Ontology, terms: &[String]) -> Result<Names> {
    let mut named = Names::new();
    let synonyms: Vec<(String, String, Option<String>)> = ontology.rows(
        "SELECT subject, predicate, value FROM has_synonym_statement",
        &[],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    for (term, predicate, name) in synonyms {
        named.entry(term).or_default().push((predicate, name.unwrap_or_default()));
    }
    let terms: HashSet<&String> = terms.iter().collect();
    for (term, predicate, target) in ontology.mappings()? {
        if terms.contains(&term) {
            named.entry(target.clone()).or_default().push((format!("{predicate}-INVERSE"), term.clone()));
            named.entry(term.clone()).or_default().extend([(predicate, target), (IDENTIFIER.to_string(), term)]);
        }
    }
    Ok(named)
}

/// `name` in lower case, with no blank at its ends and one where several stand together.
fn normal(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.to_lowercase().trim().chars() {
        if c != ' ' || !out.ends_with(' ') {
            out.push(c);
        }
    }
    out
}
