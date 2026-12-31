//! `runoak statistics --has-prefix PREFIX`: what an ontology's own terms add up to, as YAML.
//!
//! Every count is over the terms with the prefix. What the ontology says of itself and the
//! day the report was made stand ahead of the counts.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Result;
use serde_yaml::{Mapping, Value};

use super::{holes, Ontology, ALIASES, MATCHES};
use crate::emulation::Behaviour;
use crate::sssom::header;

const CONTRIBUTORS: [&str; 4] = ["oio:created_by", "dcterms:contributor", "dcterms:creator", "IAO:0000117"];
/// The terms with a prefix.
const WITH_PREFIX: &str = "IN (SELECT id FROM node_identifier WHERE prefix = ?)";

pub(crate) fn report(input: &str, prefix: &str) -> Result<String> {
    let ontology = Ontology::open(input)?;
    let count = |sql: &str, values: &[&str]| -> Result<i64> { Ok(ontology.rows(sql, values, |row| row.get(0))?[0]) };
    let terms = |distinct: &str, view: &str, further: &str| {
        count(&format!("SELECT count({distinct} id) FROM {view} WHERE id {WITH_PREFIX} {further}"), &[prefix])
    };
    let statements =
        |view: &str| count(&format!("SELECT count(*) FROM {view} WHERE subject {WITH_PREFIX}"), &[prefix]);
    // The count of `what` for each of its values, over the statements with one of `predicates`.
    let of_each = |column: &str, what: &str, predicates: &[&str]| -> Result<Vec<(Option<String>, i64)>> {
        let sql = format!(
            "SELECT {column}, count(DISTINCT {what}) FROM statements \
             WHERE predicate IN ({}) AND subject {WITH_PREFIX} GROUP BY {column}",
            holes(predicates.len())
        );
        let values = [predicates, &[prefix]].concat();
        ontology.rows(&sql, &values, |row| Ok((row.get(0)?, row.get(1)?)))
    };

    let obsolete = "AND id IN (SELECT id FROM deprecated_node)";
    let classes = terms("DISTINCT", "class_node", "")?;
    let obsolete_classes = terms("", "class_node", obsolete)?;
    let defined = terms("", "class_node", "AND id IN (SELECT subject FROM has_text_definition_statement)")?;
    let mut out = Report(Mapping::new());
    out.put("id", "AllOntologies".into());
    out.put("ontologies", Value::Sequence(about(&ontology)?));
    let mut made = Mapping::new();
    made.insert("started_at_time".into(), format!("{}T00:00:00", crate::plan::today()).into());
    made.insert("was_associated_with".into(), "OAK".into());
    if Behaviour::StatisticsNameTheUser.is_reproduced() {
        made.insert("acted_on_behalf_of".into(), "root".into());
    }
    out.put("was_generated_by", made.into());
    out.put("class_count", classes.into());
    out.put("deprecated_class_count", obsolete_classes.into());
    out.put("non_deprecated_class_count", (classes - obsolete_classes).into());
    out.put("class_count_with_text_definitions", defined.into());
    out.put("class_count_without_text_definitions", (classes - defined).into());
    out.put("object_property_count", terms("", "object_property_node", "")?.into());
    out.put("annotation_property_count", terms("", "annotation_property_node", "")?.into());
    out.put("named_individual_count", terms("DISTINCT", "named_individual_node", "")?.into());
    let subsets = of_each("object", "subject", &["oio:inSubset"])?;
    out.put("subset_count", subsets.iter().filter(|(subset, _)| subset.is_some()).count().into());
    out.put("rdf_triple_count", statements("statements")?.into());
    out.put("subclass_of_axiom_count", statements("rdfs_subclass_of_statement")?.into());
    out.put("equivalent_classes_axiom_count", statements("owl_equivalent_class_statement")?.into());
    out.counts("edge_count_by_predicate", edges(&ontology, prefix)?);

    let synonyms = format!("FROM statements WHERE predicate IN ({}) AND subject {WITH_PREFIX}", holes(6));
    let of_synonyms = [&ALIASES[1..], &[prefix]].concat();
    let distinct = count(&format!("SELECT count(*) FROM (SELECT DISTINCT value {synonyms})"), &of_synonyms)?;
    let stated = count(&format!("SELECT count(*) {synonyms}"), &of_synonyms)?;
    out.put("distinct_synonym_count", distinct.into());
    out.put("synonym_statement_count", stated.into());
    out.counts("synonym_statement_count_by_predicate", of_each("predicate", "value", &ALIASES[1..])?);
    out.counts("class_count_by_subset", subsets);
    let target = match Behaviour::MappingsToIrisCountAsNone.is_reproduced() {
        true => "value",
        false => "coalesce(value, object)",
    };
    out.counts("mapping_statement_count_by_predicate", of_each("predicate", target, &MATCHES)?);
    let (by_source, terms_by_source) = mappings_by_source(&ontology, prefix)?;
    out.counts("mapping_statement_count_by_object_source", by_source);
    out.counts("mapping_statement_count_subject_by_object_source", terms_by_source);
    let contributors = contributors(&ontology, prefix)?;
    if !contributors.is_empty() {
        out.put("contributor_summary", contributors.into());
    }
    let merged = format!(
        "SELECT count(*) FROM statements WHERE subject {WITH_PREFIX} AND predicate = 'IAO:0000231' AND object = 'IAO:0000227'"
    );
    out.put("merged_class_query", count(&merged, &[prefix])?.into());
    out.put("deprecated_property_count", terms("", "object_property_node", obsolete)?.into());
    Ok(header::to_yaml_in_order(&out.0))
}

/// What is reported, in the order it was found.
struct Report(Mapping);

impl Report {
    fn put(&mut self, key: &str, value: Value) {
        self.0.insert(key.into(), value);
    }

    /// The counts that stand under a name. One with none is left out.
    fn counts(&mut self, key: &str, counts: Counts) {
        let named = counts.into_iter().filter_map(|(name, count)| Some(facet(&name?, count)));
        let named: Mapping = named.collect();
        if !named.is_empty() {
            self.put(key, named.into());
        }
    }
}

/// `count` under the name of what it counts, which it says again.
fn facet(name: &str, count: i64) -> (Value, Value) {
    let count = [("facet".into(), name.into()), ("filtered_count".into(), count.into())];
    (name.into(), Value::Mapping(count.into_iter().collect()))
}

/// What the ontologies of the database say of themselves.
fn about(ontology: &Ontology) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for id in ontology.rows("SELECT id FROM ontology_node", &[], |row| row.get::<_, String>(0))? {
        let sql = "SELECT predicate, coalesce(value, object) FROM statements WHERE subject = ?";
        let said: Vec<(String, Option<String>)> = ontology.rows(sql, &[&id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut entry = Mapping::new();
        entry.insert("id".into(), id.as_str().into());
        for (key, predicate) in [
            ("description", "dcterms:description"),
            ("title", "dcterms:title"),
            ("version", "owl:versionIRI"),
            ("version_info", "owl:versionInfo"),
        ] {
            if let Some((_, Some(value))) = said.iter().find(|(stated, _)| stated == predicate) {
                entry.insert(key.into(), value.as_str().into());
            }
        }
        out.push(entry.into());
    }
    Ok(out)
}

type Counts = Vec<(Option<String>, i64)>;

/// The relations of the terms by their predicates. The view is read whole, since asking it
/// for the terms of a prefix has SQLite go through it once for each of them.
fn edges(ontology: &Ontology, prefix: &str) -> Result<Counts> {
    let own: Vec<String> =
        ontology.rows("SELECT id FROM node_identifier WHERE prefix = ?", &[prefix], |row| row.get(0))?;
    let own: HashSet<String> = own.into_iter().collect();
    let edges: Vec<(String, String)> =
        ontology.rows("SELECT subject, predicate FROM edge", &[], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    for (subject, predicate) in edges {
        if own.contains(&subject) {
            *counts.entry(predicate).or_default() += 1;
        }
    }
    Ok(counts.into_iter().map(|(predicate, count)| (Some(predicate), count)).collect())
}

/// The mappings by the prefix of what they map to, and the terms that have any of each.
fn mappings_by_source(ontology: &Ontology, prefix: &str) -> Result<(Counts, Counts)> {
    let sql = format!(
        "SELECT subject, coalesce(nullif(value, ''), object) FROM statements WHERE predicate IN ({}) AND subject {WITH_PREFIX}",
        holes(MATCHES.len())
    );
    let values = [&MATCHES[..], &[prefix]].concat();
    let mut sources: Vec<String> = Vec::new();
    let mut terms: HashMap<String, Vec<String>> = HashMap::new();
    for (term, target) in ontology.rows(&sql, &values, |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)))? {
        let target = target.unwrap_or_default();
        let source = target.split(':').next().unwrap_or_default().to_string();
        if !terms.contains_key(&source) {
            sources.push(source.clone());
        }
        terms.entry(source).or_default().push(term);
    }
    let counts = |count: &dyn Fn(&[String]) -> usize| -> Counts {
        sources.iter().map(|source| (Some(source.clone()), count(&terms[source]) as i64)).collect()
    };
    Ok((counts(&|terms| terms.len()), counts(&|terms| terms.iter().collect::<HashSet<_>>().len())))
}

/// Who had a part in the terms, and in how many by each predicate. One given by a name and
/// not by an identifier is called by the Base64 of the name.
fn contributors(ontology: &Ontology, prefix: &str) -> Result<Mapping> {
    let sql = format!(
        "SELECT predicate, object, value, count(DISTINCT subject) FROM statements \
         WHERE predicate IN ({}) AND subject {WITH_PREFIX} GROUP BY predicate, object, value",
        holes(CONTRIBUTORS.len())
    );
    let values = [&CONTRIBUTORS[..], &[prefix]].concat();
    type Row = (String, Option<String>, Option<String>, i64);
    let rows: Vec<Row> = ontology.rows(&sql, &values, |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?;
    let mut out = Mapping::new();
    for (predicate, object, value, count) in rows {
        let name = if object.is_some() { None } else { value };
        let id = match (object, &name) {
            (Some(iri), _) => iri,
            (None, Some(name)) if name.contains(' ') || !name.contains(':') => {
                format!("base64:{}", crate::io::net::base64(name.as_bytes()))
            }
            (None, name) => name.clone().unwrap_or_default(),
        };
        let id = id.strip_prefix('<').and_then(|iri| iri.strip_suffix('>')).unwrap_or(&id).to_string();
        let entry = out.entry(id.as_str().into()).or_insert_with(|| {
            let mut entry = Mapping::new();
            entry.insert("contributor_id".into(), id.as_str().into());
            if let Some(name) = name {
                entry.insert("contributor_name".into(), name.into());
            }
            entry.insert("role_counts".into(), Mapping::new().into());
            entry.into()
        });
        let (role, count) = facet(&predicate, count);
        entry["role_counts"].as_mapping_mut().expect("a mapping of roles").insert(role, count);
    }
    Ok(out)
}
