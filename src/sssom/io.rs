//! Reading and writing SSSOM mapping sets.
//!
//! Primary format is SSSOM/TSV: a YAML metadata header (each line prefixed with
//! `# `) carrying `curie_map` plus mapping-set metadata, followed by a TSV table
//! of mapping records. We also read/write SSSOM JSON, emit RDF/Turtle and an OWL
//! (reified-axiom) RDF rendering, and parse OBO Graphs JSON and Alignment-API XML
//! inputs for `sssom parse`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{bail, Context, Result};

use super::{Mapping, MappingSet, BUILTIN_PREFIXES, MAPPING_JUSTIFICATION_UNSPECIFIED};
use crate::emulation::Behaviour;

/// Separator for a serialisation name (`csv` → comma, everything else → tab).
pub fn separator(serialisation: &str) -> char {
    if serialisation == "csv" {
        ','
    } else {
        '\t'
    }
}

// ───────────────────────────── TSV/CSV reading ──────────────────────────────

/// Whether a cell's text is one of the null markers of a table: the text `None` in an
/// `object_label` column is an absent label, not a label spelled "None".
fn is_na_cell(val: &str) -> bool {
    matches!(
        val,
        "#N/A" | "#N/A N/A" | "#NA" | "-1.#IND" | "-1.#QNAN" | "-NaN" | "-nan" | "1.#IND"
            | "1.#QNAN" | "<NA>" | "N/A" | "NA" | "NULL" | "NaN" | "None" | "n/a" | "nan" | "null"
    )
}

/// The slots `yaml` gives a date, written as one and not as a text in quotes.
fn dates_in(yaml: &str) -> impl Iterator<Item = String> + '_ {
    static DATE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?m)^([a-z_]+): +[0-9]{4}-[0-9]{2}-[0-9]{2} *(?: #.*)?\r?$").unwrap());
    DATE.captures_iter(yaml).map(|c| c[1].to_string())
}

/// The value `text` states in YAML. A map that gives one key two values is refused, or has
/// the last of them where `lost`, the fault of the tool that reads it so, is reproduced.
pub(crate) fn yaml_value(text: &str, lost: Behaviour) -> serde_yaml::Result<serde_yaml::Value> {
    if lost.is_reproduced() {
        return serde_yaml::from_str::<LastOfEachKey>(text).map(|read| read.0);
    }
    serde_yaml::from_str(text)
}

/// A YAML value in whose maps a key may stand more than once.
struct LastOfEachKey(serde_yaml::Value);

impl<'de> serde::Deserialize<'de> for LastOfEachKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Read;
        impl<'de> serde::de::Visitor<'de> for Read {
            type Value = serde_yaml::Value;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any YAML value")
            }
            fn visit_bool<E>(self, value: bool) -> std::result::Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_i64<E>(self, value: i64) -> std::result::Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_u64<E>(self, value: u64) -> std::result::Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_f64<E>(self, value: f64) -> std::result::Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_unit<E>(self) -> std::result::Result<Self::Value, E> {
                Ok(serde_yaml::Value::Null)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut items: A) -> std::result::Result<Self::Value, A::Error> {
                let mut read = Vec::new();
                while let Some(LastOfEachKey(item)) = items.next_element()? {
                    read.push(item);
                }
                Ok(serde_yaml::Value::Sequence(read))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut entries: A) -> std::result::Result<Self::Value, A::Error> {
                let mut read = serde_yaml::Mapping::new();
                while let Some((LastOfEachKey(key), LastOfEachKey(value))) = entries.next_entry()? {
                    read.insert(key, value);
                }
                Ok(serde_yaml::Value::Mapping(read))
            }
            fn visit_enum<A: serde::de::EnumAccess<'de>>(self, tagged: A) -> std::result::Result<Self::Value, A::Error> {
                use serde::de::VariantAccess;
                let (tag, value) = tagged.variant::<String>()?;
                let LastOfEachKey(value) = value.newtype_variant()?;
                let tag = serde_yaml::value::Tag::new(tag);
                Ok(serde_yaml::Value::Tagged(Box::new(serde_yaml::value::TaggedValue { tag, value })))
            }
        }
        deserializer.deserialize_any(Read).map(LastOfEachKey)
    }
}

/// Parse a SSSOM table (TSV or CSV) from `text`. An external metadata YAML may be
/// supplied (used when the table has no embedded `# ` header, or to override it).
pub fn read_table(text: &str, sep: char, external_meta: Option<&str>) -> Result<MappingSet> {
    let mut header_yaml = String::new();
    let mut body = text;
    while let Some(line) = body.strip_prefix('#') {
        let (line, after) = line.split_once('\n').unwrap_or((line, ""));
        let line = line.strip_suffix('\r').unwrap_or(line);
        header_yaml.push_str(line);
        header_yaml.push('\n');
        body = after;
    }

    // A header line is `#` or `# ` followed by the YAML line. Where some have the space and
    // some have not, the space belongs to the YAML; and where that makes none, to neither.
    let unspaced: String = header_yaml.lines().map(|line| line.strip_prefix(' ').unwrap_or(line).to_string() + "\n").collect();
    let all_spaced = header_yaml.lines().all(|line| line.is_empty() || line.starts_with(' '));
    if all_spaced || yaml_value(&header_yaml, Behaviour::KeyStatedTwiceIsLostInParse).is_err() {
        header_yaml = unspaced;
    }

    let mut ms = MappingSet::new();

    // What the set says of itself comes before what a metadata file says of it, slot by
    // slot, and so does the namespace it gives a prefix.
    let mut meta_map: serde_yaml::Mapping = serde_yaml::Mapping::new();
    if !header_yaml.trim().is_empty() {
        let v = yaml_value(&header_yaml, Behaviour::KeyStatedTwiceIsLostInParse).context("parsing embedded SSSOM metadata header")?;
        if let serde_yaml::Value::Mapping(m) = v {
            meta_map = m;
        }
    }
    let stated: Vec<String> = meta_map.keys().map(super::value_to_cell).collect();
    if let Some(ext) = external_meta {
        let v = yaml_value(ext, Behaviour::KeyStatedTwiceIsLostInParse).context("parsing external SSSOM metadata file")?;
        if let serde_yaml::Value::Mapping(m) = v {
            for (k, val) in m {
                match (meta_map.get_mut(&k), val) {
                    (None, val) => {
                        meta_map.insert(k, val);
                    }
                    (Some(serde_yaml::Value::Mapping(own)), serde_yaml::Value::Mapping(prefixes)) => {
                        for (prefix, namespace) in prefixes {
                            own.entry(prefix).or_insert(namespace);
                        }
                    }
                    (Some(_), _) => {}
                }
            }
        }
    }
    apply_metadata(&mut ms, meta_map);
    ms.dates.extend(dates_in(&header_yaml));
    let of_the_file = external_meta.into_iter().flat_map(dates_in);
    ms.dates.extend(of_the_file.filter(|slot| !stated.contains(slot)));

    // Body: first non-comment line is the column header.
    let mut rows = rows_of(body, sep).into_iter();
    if let Some(columns) = rows.next() {
        for cells in rows {
            let given = columns.iter().cloned().zip(cells).filter(|(_, cell)| !cell.is_empty());
            let mapping: BTreeMap<String, String> = given.collect();
            if !mapping.is_empty() {
                ms.mappings.push(mapping);
            }
        }
        ms.columns = columns;
    }
    Ok(ms)
}

/// The rows of a table and their cells. A cell that opens with a quotation mark goes on to
/// the one that closes it, over separators and line breaks, with two of them for one of its
/// text; a mark that nothing closes, and one inside a cell, is text. A line with nothing on
/// it is no row.
pub(super) fn rows_of(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut cell = String::new();
        if let Some((quoted, after)) = rest.strip_prefix('"').and_then(quoted_text) {
            cell = quoted;
            rest = after;
        }
        let end = rest.find([sep, '\n']).unwrap_or(rest.len());
        let ends_row = !rest[end..].starts_with(sep);
        let text = &rest[..end];
        cell.push_str(if ends_row { text.strip_suffix('\r').unwrap_or(text) } else { text });
        rest = rest[end..].strip_prefix([sep, '\n']).unwrap_or("");
        row.push(cell);
        if ends_row {
            if row.iter().any(|cell| !cell.is_empty()) || row.len() > 1 {
                rows.push(std::mem::take(&mut row));
            }
            row.clear();
        }
    }
    if !row.is_empty() {
        // The text ends behind a separator, which has an empty cell after it.
        row.push(String::new());
        rows.push(row);
    }
    rows
}

/// The text up to the quotation mark that closes it, and what follows that.
fn quoted_text(text: &str) -> Option<(String, &str)> {
    let mut quoted = String::new();
    let mut rest = text;
    loop {
        let (part, after) = rest.split_once('"')?;
        quoted.push_str(part);
        match after.strip_prefix('"') {
            Some(after) => {
                quoted.push('"');
                rest = after;
            }
            None => return Some((quoted, after)),
        }
    }
}

/// Distribute a parsed metadata YAML mapping into `curie_map` and `metadata`.
fn apply_metadata(ms: &mut MappingSet, map: serde_yaml::Mapping) {
    for (k, v) in map {
        let key = match k {
            serde_yaml::Value::String(s) => s,
            other => super::value_to_cell(&other),
        };
        if key == "curie_map" {
            if let serde_yaml::Value::Mapping(cm) = v {
                for (pk, pv) in cm {
                    if let (serde_yaml::Value::String(p), serde_yaml::Value::String(n)) = (pk, pv) {
                        ms.curie_map.insert(p, n);
                    }
                }
            }
        } else if key == "mappings" {
            // Inline mappings (JSON-style) are handled by the JSON reader.
        } else if key == "global_metadata"
            || key == "source_metadata"
            || key == "relations"
            || key == "subject_prefixes"
            || key == "object_prefixes"
        {
            // Configuration for how a multi-source ingest would merge metadata,
            // not header content: a parsed set's header carries neither block,
            // and the license/id defaults below stand unless the input itself
            // states them.
        } else {
            ms.metadata.insert(key, v);
        }
    }
}

// ───────────────────────────── TSV/CSV writing ──────────────────────────────

/// Serialize a mapping set as a SSSOM table: a header, its slots by their names, each line
/// behind `# `, and the rows. `condense` lifts constant propagatable columns; `sort` puts the
/// columns and the rows in order.
pub fn write_table(ms: &MappingSet, sep: char, condense: bool, sort: bool) -> Result<String> {
    let mut ms = ms.clone();
    if condense {
        ms.condense();
    }
    if sort {
        crate::sssom::table::Table::read(&ms).into_set(&mut ms);
    }

    let mut meta: BTreeMap<String, serde_yaml::Value> = ms.metadata.clone();
    if !ms.curie_map.is_empty() {
        let prefixes = ms.curie_map.iter().map(|(p, n)| (serde_yaml::Value::from(p.clone()), serde_yaml::Value::from(n.clone())));
        meta.insert("curie_map".to_string(), serde_yaml::Value::Mapping(prefixes.collect()));
    }
    let mut out = String::new();
    if !meta.is_empty() {
        let meta = meta.into_iter().map(|(k, v)| (serde_yaml::Value::String(k), v)).collect();
        let unicode = !crate::emulation::Behaviour::HeaderEscapesUnicode.is_reproduced();
        let yaml = super::header::to_yaml(&meta, |slot| ms.dates.contains(slot), unicode);
        for line in yaml.lines().filter(|line| !line.is_empty() && *line != "---") {
            out.push_str("# ");
            out.push_str(line);
            out.push('\n');
        }
    }

    out.push_str(&ms.columns.join(&sep.to_string()));
    out.push('\n');
    for m in &ms.mappings {
        let cells: Vec<String> =
            ms.columns.iter().map(|c| escape_cell(m.get(c).map(String::as_str).unwrap_or(""), sep)).collect();
        out.push_str(&cells.join(&sep.to_string()));
        out.push('\n');
    }
    Ok(out)
}

/// Whether a text written plain would be read by a YAML 1.1 reader as a value
/// of another kind: a truth value, a number (an integer in any base, with
/// underscores or sexagesimal, a float, an infinity or not-a-number), a date
/// or a time, nothing, a merge key or `=`.
pub(super) fn reads_as_a_value_in_yaml_1_1(text: &str) -> bool {
    static KINDS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            "^(?:",
            "yes|Yes|YES|no|No|NO|true|True|TRUE|false|False|FALSE|on|On|ON|off|Off|OFF",
            r"|[-+]?[0-9][0-9_]*\.[0-9_]*(?:[eE][-+][0-9]+)?",
            r"|\.[0-9][0-9_]*(?:[eE][-+][0-9]+)?",
            r"|[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+\.[0-9_]*",
            r"|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN)",
            r"|[-+]?0b[0-1_]+|[-+]?0[0-7_]+|[-+]?(?:0|[1-9][0-9_]*)|[-+]?0x[0-9a-fA-F_]+",
            r"|[-+]?[1-9][0-9_]*(?::[0-5]?[0-9])+",
            "|<<|~|null|Null|NULL|=",
            "|[0-9]{4}-[0-9]{2}-[0-9]{2}",
            r"|[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}(?:[Tt]|[ \t]+)[0-9]{1,2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]*)?",
            r"(?:[ \t]*(?:Z|[-+][0-9]{1,2}(?::[0-9]{2})?))?",
            ")$"
        ))
        .unwrap()
    });
    KINDS.is_match(text)
}

fn escape_cell(v: &str, sep: char) -> String {
    if v.contains([sep, '"', '\n', '\r']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v.to_string()
    }
}

// ───────────────────────────────── JSON ─────────────────────────────────────

/// Serialize a mapping set as SSSOM JSON (a JSON object with mapping-set metadata,
/// `curie_map`, and a `mappings` array).
pub fn to_json(ms: &MappingSet, condense: bool) -> Result<String> {
    let mut ms = ms.clone();
    if condense {
        ms.condense();
    }
    let mut obj = serde_json::Map::new();
    for (k, v) in &ms.metadata {
        obj.insert(k.clone(), yaml_to_json(v));
    }
    if !ms.curie_map.is_empty() {
        let cm: serde_json::Map<String, serde_json::Value> = ms
            .curie_map
            .iter()
            .map(|(p, n)| (p.clone(), serde_json::Value::String(n.clone())))
            .collect();
        obj.insert("curie_map".into(), serde_json::Value::Object(cm));
    }
    let maps: Vec<serde_json::Value> = ms
        .mappings
        .iter()
        .map(|m| {
            let mut row = serde_json::Map::new();
            for (k, v) in m.iter().filter(|(_, v)| !v.is_empty()) {
                if super::is_multivalued(k) {
                    row.insert(
                        k.clone(),
                        serde_json::Value::Array(
                            super::split_multivalued(v)
                                .into_iter()
                                .map(serde_json::Value::String)
                                .collect(),
                        ),
                    );
                } else {
                    row.insert(k.clone(), serde_json::Value::String(v.clone()));
                }
            }
            serde_json::Value::Object(row)
        })
        .collect();
    obj.insert("mappings".into(), serde_json::Value::Array(maps));
    Ok(serde_json::to_string_pretty(&serde_json::Value::Object(obj))?)
}

/// Parse SSSOM JSON into a mapping set.
pub fn read_json(text: &str) -> Result<MappingSet> {
    let v: serde_json::Value = serde_json::from_str(text).context("parsing SSSOM JSON")?;
    let obj = v.as_object().context("SSSOM JSON: expected a top-level object")?;
    let mut ms = MappingSet::new();
    for (k, val) in obj {
        match k.as_str() {
            "mappings" => {
                if let Some(arr) = val.as_array() {
                    for m in arr {
                        if let Some(row) = m.as_object() {
                            let mut rec = BTreeMap::new();
                            for (rk, rv) in row {
                                rec.insert(rk.clone(), json_cell(rv));
                            }
                            ms.mappings.push(rec);
                        }
                    }
                }
            }
            "curie_map" => {
                if let Some(cm) = val.as_object() {
                    for (p, n) in cm {
                        if let Some(ns) = n.as_str() {
                            ms.curie_map.insert(p.clone(), ns.to_string());
                        }
                    }
                }
            }
            _ => {
                ms.metadata.insert(k.clone(), json_to_yaml(val));
            }
        }
    }
    ms.recompute_columns();
    Ok(ms)
}

fn json_cell(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Array(a) => {
            let parts: Vec<String> = a.iter().map(json_scalar).collect();
            super::join_multivalued(&parts)
        }
        other => json_scalar(other),
    }
}
fn json_scalar(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub(super) fn yaml_to_json(v: &serde_yaml::Value) -> serde_json::Value {
    match v {
        serde_yaml::Value::Null => serde_json::Value::Null,
        serde_yaml::Value::Bool(b) => serde_json::Value::Bool(*b),
        serde_yaml::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                serde_json::Value::from(i)
            } else if let Some(f) = n.as_f64() {
                serde_json::Value::from(f)
            } else {
                serde_json::Value::String(n.to_string())
            }
        }
        serde_yaml::Value::String(s) => serde_json::Value::String(s.clone()),
        serde_yaml::Value::Sequence(seq) => {
            serde_json::Value::Array(seq.iter().map(yaml_to_json).collect())
        }
        serde_yaml::Value::Mapping(m) => serde_json::Value::Object(
            m.iter()
                .map(|(k, v)| (super::value_to_cell(k), yaml_to_json(v)))
                .collect(),
        ),
        serde_yaml::Value::Tagged(t) => yaml_to_json(&t.value),
    }
}
fn json_to_yaml(v: &serde_json::Value) -> serde_yaml::Value {
    match v {
        serde_json::Value::Null => serde_yaml::Value::Null,
        serde_json::Value::Bool(b) => serde_yaml::Value::Bool(*b),
        serde_json::Value::Number(n) => serde_yaml::from_str(&n.to_string()).unwrap_or(serde_yaml::Value::String(n.to_string())),
        serde_json::Value::String(s) => serde_yaml::Value::String(s.clone()),
        serde_json::Value::Array(a) => serde_yaml::Value::Sequence(a.iter().map(json_to_yaml).collect()),
        serde_json::Value::Object(o) => serde_yaml::Value::Mapping(
            o.iter()
                .map(|(k, v)| (serde_yaml::Value::String(k.clone()), json_to_yaml(v)))
                .collect(),
        ),
    }
}

// ────────────────────────── alternative input parsers ───────────────────────

/// Read mappings out of an OBO Graphs document.
///
/// Three sources of mappings, in this order per graph: each node's
/// `meta.xrefs` (as `oboInOwl:hasDbXref`) and the `meta.basicPropertyValues`
/// whose predicate is a mapping predicate; then each `edge` whose predicate is
/// one (`is_a` reading as `rdfs:subClassOf`, which is not one, so plain
/// subclass edges never become mappings); then every ORDERED pair drawn from
/// each `equivalentNodesSets` entry.
///
/// The predicate set is the four SKOS `*Match` predicates, `relatedMatch`,
/// `oboInOwl:hasDbXref` and `owl:equivalentClass`, and nothing else. Taking
/// every non-`is_a` edge instead fills MONDO's mapping set with `RO:0002162`
/// "in taxon" assertions.
///
/// Every id is compressed to a CURIE through the chained converter (see
/// [`crate::sssom::converter`]); a field whose IRI no prefix covers is left
/// OUT of the record, and any record then missing a required slot is dropped.
/// Labels come from the nodes' own `lbl`.
///
/// `predicates` replaces that set where it names any, as a CURIE, an IRI or a file with one on
/// each line: OBA takes `BFO:0000051`, "has part". What is none of these is refused by name.
pub fn parse_obographs_json(text: &str, external_meta: Option<&str>, predicates: &[String]) -> Result<MappingSet> {
    use crate::sssom::converter::Converter;

    const MAPPING_PREDICATES: &[&str] = &[
        "http://www.w3.org/2004/02/skos/core#exactMatch",
        "http://www.w3.org/2004/02/skos/core#closeMatch",
        "http://www.w3.org/2004/02/skos/core#broadMatch",
        "http://www.w3.org/2004/02/skos/core#narrowMatch",
        "http://www.geneontology.org/formats/oboInOwl#hasDbXref",
        "http://www.w3.org/2004/02/skos/core#relatedMatch",
        "http://www.w3.org/2002/07/owl#equivalentClass",
    ];
    const HAS_DB_XREF: &str = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";
    const EQUIVALENT_CLASS: &str = "http://www.w3.org/2002/07/owl#equivalentClass";
    const SUBCLASS_OF: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";

    let v: serde_json::Value = serde_json::from_str(text).context("parsing OBO Graphs JSON")?;
    let mut ms = MappingSet::new();
    if let Some(ext) = external_meta {
        let y = yaml_value(ext, Behaviour::KeyStatedTwiceIsLostInParse).context("parsing external SSSOM metadata file")?;
        if let serde_yaml::Value::Mapping(m) = y {
            apply_metadata(&mut ms, m);
        }
        ms.dates.extend(dates_in(ext));
    }
    let converter = Converter::merged_with_metadata(&ms.curie_map, crate::emulation::Emulation::current());
    let taken: BTreeSet<String> = match predicates {
        [] => MAPPING_PREDICATES.iter().map(|p| p.to_string()).collect(),
        _ => predicate_iris(predicates, &converter)?,
    };

    let Some(graphs) = v.get("graphs").and_then(|g| g.as_array()) else {
        bail!("obographs-json: no `graphs` array found");
    };

    // One label table over ALL graphs, built before any mapping is made.
    let empty = Vec::new();
    let mut labels: BTreeMap<&str, &str> = BTreeMap::new();
    for g in graphs {
        for n in g.get("nodes").and_then(|n| n.as_array()).unwrap_or(&empty) {
            if let (Some(id), Some(lbl)) =
                (n.get("id").and_then(|x| x.as_str()), n.get("lbl").and_then(|x| x.as_str()))
            {
                labels.insert(id, lbl);
            }
        }
    }

    // `_make_mdict` + `_add_valid_mapping_to_list`: compress each of the three
    // ids, omitting any that will not compress, then keep the record only if
    // every required slot survived.
    let mut curies: HashMap<String, Option<String>> = HashMap::new();
    let mut curie = |id: &str| match curies.get(id) {
        Some(curie) => curie.clone(),
        None => curies.entry(id.to_string()).or_insert(converter.safe_compress(id)).clone(),
    };
    let mut push = |ms: &mut MappingSet, subject: &str, predicate: &str, object: &str| {
        let mut row: Mapping = BTreeMap::new();
        row.insert("mapping_justification".into(), MAPPING_JUSTIFICATION_UNSPECIFIED.to_string());
        let (s, p, o) = (curie(subject), curie(predicate), curie(object));
        if let Some(s) = &s {
            row.insert("subject_id".into(), s.clone());
        }
        if let Some(p) = &p {
            row.insert("predicate_id".into(), p.clone());
        }
        if let Some(o) = &o {
            row.insert("object_id".into(), o.clone());
        }
        if let Some(l) = labels.get(subject) {
            row.insert("subject_label".into(), (*l).to_string());
        }
        if let Some(l) = labels.get(object) {
            row.insert("object_label".into(), (*l).to_string());
        }
        if s.is_none() || p.is_none() || o.is_none() {
            return;
        }
        ms.mappings.push(row);
    };

    for g in graphs {
        for n in g.get("nodes").and_then(|n| n.as_array()).unwrap_or(&empty) {
            let Some(id) = n.get("id").and_then(|x| x.as_str()) else { continue };
            let Some(meta) = n.get("meta") else { continue };
            let xrefs = meta.get("xrefs").and_then(|x| x.as_array()).filter(|_| taken.contains(HAS_DB_XREF));
            for x in xrefs.unwrap_or(&empty) {
                if let Some(val) = x.get("val").and_then(|v| v.as_str()) {
                    push(&mut ms, id, HAS_DB_XREF, val);
                }
            }
            for bpv in meta.get("basicPropertyValues").and_then(|x| x.as_array()).unwrap_or(&empty)
            {
                let (Some(pred), Some(val)) = (
                    bpv.get("pred").and_then(|v| v.as_str()),
                    bpv.get("val").and_then(|v| v.as_str()),
                ) else {
                    continue;
                };
                if taken.contains(pred) {
                    push(&mut ms, id, pred, val);
                }
            }
        }
        for e in g.get("edges").and_then(|e| e.as_array()).unwrap_or(&empty) {
            let (Some(sub), Some(pred), Some(obj)) = (
                e.get("sub").and_then(|x| x.as_str()),
                e.get("pred").and_then(|x| x.as_str()),
                e.get("obj").and_then(|x| x.as_str()),
            ) else {
                continue;
            };
            let pred = if pred == "is_a" { SUBCLASS_OF } else { pred };
            if taken.contains(pred) {
                push(&mut ms, sub, pred, obj);
            }
        }
        let sets = g.get("equivalentNodesSets").and_then(|x| x.as_array()).filter(|_| taken.contains(EQUIVALENT_CLASS));
        for set in sets.unwrap_or(&empty) {
            let Some(ids) = set.get("nodeIds").and_then(|x| x.as_array()) else { continue };
            let ids: Vec<&str> = ids.iter().filter_map(|x| x.as_str()).collect();
            for s in &ids {
                for o in &ids {
                    if s != o {
                        push(&mut ms, s, EQUIVALENT_CLASS, o);
                    }
                }
            }
        }
    }

    // The written `curie_map` is the converter's binding for every prefix the
    // records actually use — not the metadata file's map, which declares
    // prefixes the set never mentions and omits the ones the EPM supplied.
    ms.curie_map.clear();
    for m in &ms.mappings {
        for k in ["subject_id", "predicate_id", "object_id"] {
            if let Some((p, _)) = m.get(k).and_then(|v| v.split_once(':')) {
                if !ms.curie_map.contains_key(p) {
                    if let Some(ns) = converter.uri_prefix(p) {
                        ms.curie_map.insert(p.to_string(), ns.to_string());
                    }
                }
            }
        }
    }
    ms.recompute_columns();
    Ok(ms)
}

/// The IRIs of the predicates `given` names: each is a CURIE, an IRI, or a file with one on
/// each line.
fn predicate_iris(given: &[String], converter: &crate::sssom::converter::Converter) -> Result<BTreeSet<String>> {
    let mut iris = BTreeSet::new();
    for name in given {
        if Path::new(name).is_file() {
            let text = std::fs::read_to_string(name).with_context(|| format!("reading {name}"))?;
            let lines: Vec<String> = text.lines().map(str::to_string).collect();
            iris.extend(predicate_iris(&lines, converter)?);
            continue;
        }
        let iri = converter.safe_compress(name).and_then(|curie| converter.expand(&curie));
        iris.insert(iri.with_context(|| format!("`{name}` is no predicate: no file, and no IRI or CURIE of a known prefix"))?);
    }
    Ok(iris)
}

/// Parse Alignment-API XML (the `<map><Cell>` form) into SSSOM mappings.
pub fn parse_alignment_xml(text: &str) -> Result<MappingSet> {
    // Lightweight, dependency-free scan of `<Cell>` blocks. The Alignment format
    // is regular enough that we can extract entity1/entity2/relation/measure
    // without a full XML parser.
    let mut ms = MappingSet::new();
    for cell in split_between(text, "<Cell", "</Cell>") {
        let e1 = attr_value(&cell, "entity1");
        let e2 = attr_value(&cell, "entity2");
        let rel = tag_text(&cell, "relation").unwrap_or_else(|| "=".to_string());
        let measure = tag_text(&cell, "measure");
        if let (Some(s), Some(o)) = (e1, e2) {
            let predicate = match rel.trim() {
                "=" => "skos:exactMatch",
                "<" => "skos:broadMatch",
                ">" => "skos:narrowMatch",
                _ => "skos:relatedMatch",
            };
            let mut row = mapping_row(&s, predicate, &o);
            if let Some(c) = measure {
                row.insert("confidence".into(), c.trim().to_string());
            }
            ms.mappings.push(row);
        }
    }
    ms.recompute_columns();
    Ok(ms)
}

fn mapping_row(s: &str, p: &str, o: &str) -> BTreeMap<String, String> {
    let mut row = BTreeMap::new();
    row.insert("subject_id".into(), s.to_string());
    row.insert("predicate_id".into(), p.to_string());
    row.insert("object_id".into(), o.to_string());
    row.insert("mapping_justification".into(), MAPPING_JUSTIFICATION_UNSPECIFIED.to_string());
    row
}

fn split_between(text: &str, open: &str, close: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(open) {
        let after = &rest[start..];
        if let Some(end) = after.find(close) {
            out.push(after[..end].to_string());
            rest = &after[end + close.len()..];
        } else {
            break;
        }
    }
    out
}
fn attr_value(s: &str, attr: &str) -> Option<String> {
    // Matches `attr="..."` or `attr='...'` (rdf:resource for entity1/entity2).
    for marker in [format!("{attr} rdf:resource=\""), format!("{attr}=\"")] {
        if let Some(i) = s.find(&marker) {
            let after = &s[i + marker.len()..];
            if let Some(end) = after.find('"') {
                return Some(after[..end].to_string());
            }
        }
    }
    None
}
fn tag_text(s: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let i = s.find(&open)?;
    let after = &s[i + open.len()..];
    let end = after.find(&close)?;
    Some(after[..end].to_string())
}

// ─────────────────────────── file convenience ──────────────────────────────

/// The format a mapping set at `path` is read as: the one named, else the one its
/// extension names, else a table.
pub fn format_of(path: &Path, format: Option<&str>) -> String {
    format
        .or_else(|| path.extension().and_then(|e| e.to_str()))
        .unwrap_or("tsv")
        .to_string()
}

/// Read a mapping set as [`read_path`] does, and where it is a table take the null
/// markers (see [`is_na_cell`]) out of its cells, as the set commands read one. The mappings
/// of an OBO Graphs document are those of `predicates`.
pub fn read_path_without_null_markers(
    path: &Path,
    format: Option<&str>,
    metadata: Option<&Path>,
    predicates: &[String],
) -> Result<MappingSet> {
    let mut ms = read_path_for(path, format, metadata, predicates)?;
    if matches!(format_of(path, format).as_str(), "tsv" | "csv") {
        for mapping in &mut ms.mappings {
            mapping.retain(|_, cell| !is_na_cell(cell));
        }
        ms.mappings.retain(|mapping| !mapping.is_empty());
    }
    Ok(ms)
}

/// Read a mapping set from a path, dispatching on the (optional) input format,
/// else the file extension.
pub fn read_path(path: &Path, format: Option<&str>, metadata: Option<&Path>) -> Result<MappingSet> {
    read_path_for(path, format, metadata, &[])
}

/// [`read_path`], where the mappings of an OBO Graphs document are those of `predicates`
/// ([`parse_obographs_json`]).
fn read_path_for(path: &Path, format: Option<&str>, metadata: Option<&Path>, predicates: &[String]) -> Result<MappingSet> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?;
    let fmt = format_of(path, format);
    let ext_meta = match metadata {
        Some(p) => Some(
            std::fs::read_to_string(p).with_context(|| format!("reading metadata {}", p.display()))?,
        ),
        None => None,
    };
    match fmt.as_str() {
        "tsv" => read_table(&text, '\t', ext_meta.as_deref()),
        "csv" => read_table(&text, ',', ext_meta.as_deref()),
        "json" => read_json(&text),
        "obographs-json" => parse_obographs_json(&text, ext_meta.as_deref(), predicates),
        "alignment-api-xml" => parse_alignment_xml(&text),
        "rdf" => bail!("sssom: rdf input parsing is not yet supported"),
        other => bail!("sssom: unknown input format '{other}'"),
    }
}

/// Built-in prefix lookup (used by validation).
pub fn builtin_namespace(prefix: &str) -> Option<&'static str> {
    BUILTIN_PREFIXES.iter().find(|(p, _)| *p == prefix).map(|(_, n)| *n)
}
