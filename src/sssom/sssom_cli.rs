//! `sssom-cli` — the entry point OBO builds (UBERON) invoke to run a SSSOM/T rule
//! pipeline over mapping sets, as against the table-manipulation subcommands of
//! [`crate::sssom::cli`]. Supports the flags UBERON uses:
//! positional input sets, `-i/--input`, `-o/--output`, `-R/--rule`,
//! `-I/--include`, `-E/--exclude`, `-a/--include-all`, `-p/--prefix-map-from-input`,
//! `--prefix NAME=IRI`, `--mangle-iris`, `--update-from-ontology`, reading from stdin when
//! no set is given. The rules are those of a ruleset ([`owl::transform`]).

use anyhow::{bail, Context, Result};
use horned_owl::model::{AnnotatedComponent, AnnotationValue, Component, Literal};

use crate::sssom::io::HEADER_ORDER;
use crate::sssom::prefixes::{Extended, PrefixMap};
use crate::sssom::{owl, MappingSet, MAPPING_COLUMN_ORDER};

/// Process-style entry point. Returns an exit code.
pub fn main(args: &[String]) -> i32 {
    match run(args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("sssom-cli: {e:#}");
            1
        }
    }
}

#[derive(Default)]
struct Opts {
    inputs: Vec<String>,
    output: Option<String>,
    /// Each rule as it is written, in the order they are given.
    rules: Vec<String>,
    include_all: bool,
    prefix_map_from_input: bool,
    prefixes: Vec<(String, String)>,
    /// `--mangle-iris`: the map that says what namespace an IRI of the input is to be in.
    canonical: Option<Extended>,
    read_stdin: bool,
    no_stdout: bool,
    updates: Vec<OntologyUpdate>,
}

/// `--update-from-ontology FILE[:WHAT,…]`: what the ontology says of the entities of each
/// mapping, written into it. UBERON's biomappings are refreshed with
/// `:subject,label,existence`: the mappings whose subject is still in `uberon-edit.obo`, with
/// its label there.
struct OntologyUpdate {
    path: String,
    /// The sides looked at: both, where neither is named.
    sides: Vec<&'static str>,
    label: bool,
    /// The kind of entity it is, as `subject_type`.
    kind: bool,
    /// The ontology's IRI, as `subject_source`.
    source: bool,
    /// Whether a mapping goes whose entity the ontology does not have, or has as obsolete.
    existence: bool,
}

fn parse_update_spec(spec: &str) -> Result<OntologyUpdate> {
    let (path, what) = spec.split_once(':').unwrap_or((spec, ""));
    let named: Vec<&str> = what.split(',').filter(|name| !name.is_empty()).collect();
    if let Some(name) =
        named.iter().find(|n| !["subject", "object", "label", "type", "source", "existence"].contains(n))
    {
        bail!("--update-from-ontology={spec}: `{name}` is nothing it updates");
    }
    let has = |name: &str| named.contains(&name);
    let mut sides: Vec<&str> = ["subject", "object"].into_iter().filter(|side| has(side)).collect();
    if sides.is_empty() {
        sides = vec!["subject", "object"];
    }
    // One that says nothing to update, updates the label and the source.
    let unsaid = !["label", "type", "source", "existence"].into_iter().any(has);
    Ok(OntologyUpdate {
        path: path.to_string(),
        sides,
        label: unsaid || has("label"),
        kind: has("type"),
        source: unsaid || has("source"),
        existence: has("existence"),
    })
}

/// Apply one `--update-from-ontology` to the set.
fn apply_ontology_update(set: &mut MappingSet, u: &OntologyUpdate) -> Result<()> {
    let path = std::path::Path::new(&u.path);
    let mut model = crate::cmd::load_before_imports(None, Some(path), || crate::io::load(path))
        .with_context(|| format!("reading ontology {}", u.path))?;
    // An ontology is its import closure. A term an edit file gets from a
    // component or a generated pattern file exists just as much as one written
    // in the edit file itself, and its label lives there too, so the closure is
    // resolved before either question is asked of the model.
    crate::cmd::resolve_imports_auto(&mut model, None, Some(path))
        .with_context(|| format!("resolving imports of {}", u.path))?;
    let present = crate::sig::entity_signature(&model);
    // An entity's label is the one in no language, where it has one.
    let in_a_language = |ac: &AnnotatedComponent<_>| match &ac.component {
        Component::AnnotationAssertion(said) => {
            matches!(said.ann.av, AnnotationValue::Literal(Literal::Language { .. }))
        }
        _ => false,
    };
    let (mut labels, obsolete) = owl::labels_and_obsoletes(model.ont.iter());
    labels.extend(owl::labels_and_obsoletes(model.ont.iter().filter(|ac| !in_a_language(ac))).0);
    let ontology = owl::ontology_iri(&model).filter(|_| u.source);
    let kinds = u.kind.then(|| owl::entity_types(&model)).unwrap_or_default();
    set.mappings.retain_mut(|m| {
        let mut exists = true;
        for side in &u.sides {
            let Some(iri) = m.get(&format!("{side}_id")).cloned() else { continue };
            if !present.contains(&iri) {
                exists = false;
                continue;
            }
            exists &= !obsolete.contains(&iri);
            for (slot, value) in [
                ("label", labels.get(&iri).filter(|_| u.label)),
                ("source", ontology.as_ref()),
                ("type", kinds.get(&iri)),
            ] {
                if let Some(value) = value {
                    m.insert(format!("{side}_{slot}"), value.clone());
                }
            }
        }
        exists || !u.existence
    });
    set.recompute_columns();
    Ok(())
}

/// A filter, which has to say something.
fn filter(written: &str) -> Result<&str> {
    if written.trim().is_empty() {
        bail!("`{written}` is no filter");
    }
    Ok(written)
}

fn next_val(args: &[String], i: &mut usize) -> Result<String> {
    let a = args[*i].clone();
    *i += 1;
    args.get(*i).cloned().ok_or_else(|| anyhow::anyhow!("missing value after {a}"))
}

fn run(args: &[String]) -> Result<i32> {
    let mut o = Opts::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].clone();
        match a.as_str() {
            "-o" | "--output" => o.output = Some(next_val(args, &mut i)?),
            "-i" | "--input" => {
                let v = next_val(args, &mut i)?;
                if v == "-" {
                    o.read_stdin = true;
                } else {
                    o.inputs.push(v);
                }
            }
            "-R" | "--rule" => {
                let v = next_val(args, &mut i)?;
                o.rules.push(v);
            }
            "-I" | "--include" => {
                let v = next_val(args, &mut i)?;
                o.rules.push(format!("{} -> include()", filter(&v)?));
            }
            "-E" | "--exclude" => {
                let v = next_val(args, &mut i)?;
                o.rules.push(format!("{} -> stop()", filter(&v)?));
            }
            "-a" | "--include-all" => o.include_all = true,
            "-p" | "--prefix-map-from-input" => o.prefix_map_from_input = true,
            "--prefix" => {
                let v = next_val(args, &mut i)?;
                let (n, p) = v
                    .split_once('=')
                    .or_else(|| v.split_once(':').map(|(a, b)| (a, b.trim_start())))
                    .ok_or_else(|| anyhow::anyhow!("--prefix expects NAME=IRI: {v}"))?;
                o.prefixes.push((n.trim().to_string(), p.trim().to_string()));
            }
            "--mangle-iris" => o.canonical = Some(Extended::named(&next_val(args, &mut i)?)?),
            "--no-stdout" => o.no_stdout = true,
            "-" => o.read_stdin = true,
            "--update-from-ontology" => {
                let v = next_val(args, &mut i)?;
                o.updates.push(parse_update_spec(&v)?);
            }
            s if s.starts_with("--update-from-ontology=") => {
                o.updates.push(parse_update_spec(&s["--update-from-ontology=".len()..])?);
            }
            s if s.starts_with("--") => anyhow::bail!("unsupported sssom-cli option: {s}"),
            s if s.starts_with('-') && s.len() > 1 => {
                anyhow::bail!("unsupported sssom-cli option: {s}")
            }
            // A positional input set (optionally `SET:META`).
            s => o.inputs.push(s.to_string()),
        }
        i += 1;
    }

    // The input sets, one set of all their mappings. A prefix two of them declare is
    // what the later one says it is.
    let mut set = MappingSet::new();
    let mut parts = Vec::new();
    for spec in &o.inputs {
        let (path, meta) = match spec.split_once(':') {
            Some((p, m)) if !p.contains("://") => (p, Some(m)),
            _ => (spec.as_str(), None),
        };
        parts.push(owl::read_set(path, meta.map(std::path::Path::new))?);
    }
    if o.read_stdin || parts.is_empty() {
        use std::io::Read;
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf).context("reading stdin")?;
        if !buf.trim().is_empty() {
            let mut part = crate::sssom::io::read_table(&buf, '\t', None).context("parsing stdin set")?;
            owl::as_declared(&mut part).context("parsing stdin set")?;
            parts.push(part);
        }
    }
    for mut part in parts {
        // What SSSOM has no slot for is no part of a set: a column of a provider's own, a
        // key of the header, and the `extension_definitions` that describe them.
        part.metadata.retain(|slot, _| slot != "extension_definitions" && HEADER_ORDER.contains(&slot.as_str()));
        for m in &mut part.mappings {
            m.retain(|slot, _| MAPPING_COLUMN_ORDER.contains(&slot.as_str()));
        }
        merge_into(&mut set, part);
    }

    if let Some(map) = &o.canonical {
        owl::each_reference(&mut set, map.canonical());
        set.curie_map.extend(map.declared());
    }

    // The rules are read by the prefixes every set has, those of the input where that is
    // asked for, and the ones `--prefix` gives.
    let mut prefixes: Vec<(String, String)> = owl::builtin_prefixes().collect();
    if o.prefix_map_from_input {
        prefixes.extend(set.curie_map.clone());
    }
    prefixes.extend(o.prefixes.iter().cloned());
    if o.include_all {
        o.rules.push(" -> include()".to_string());
    }
    owl::transform(&mut set, &o.rules, prefixes)?;
    set.recompute_columns();

    // …then the ontology updates. AFTER the rules, because UBERON's
    // `object==UBERON:* -> invert()` has to have moved UBERON onto the subject
    // side before `:subject,label,existence` can find it there.
    for u in &o.updates {
        apply_ontology_update(&mut set, u)?;
    }

    // Whatever the rules have made of the set, how many mappings an entity had is no longer
    // said of it.
    for m in &mut set.mappings {
        m.remove("mapping_cardinality");
        m.remove("cardinality_scope");
    }
    set.recompute_columns();

    // Records are ordered by every column in turn, and by what an entity's IRI is rather
    // than its CURIE: `FMA:` stands for `purl.org/sig/ont/fma/fma`, which comes after
    // `obo/MA_`. A record that has no value for a column is ordered by the word `null`, as
    // UBERON:0000106, whose `subject_label` is "zygote stage", comes after the ones of its
    // subject that have no label.
    let columns = set.columns.clone();
    set.mappings.sort_by(|a, b| {
        let cell = |m: &crate::sssom::Mapping, column: &str| -> String {
            m.get(column).filter(|v| !v.is_empty()).cloned().unwrap_or("null".to_string())
        };
        columns.iter().map(|c| cell(a, c).cmp(&cell(b, c))).find(|is| is.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
    });

    // An entity is written by its CURIE: by the prefixes of the input, and those `--prefix`
    // gives in the place of the input's. The map of the set written declares those that it
    // uses and no other.
    set.curie_map.extend(o.prefixes.iter().cloned());
    let shortened = PrefixMap::new(owl::builtin_prefixes().chain(set.curie_map.clone()));
    owl::each_reference(&mut set, |iri| shortened.shorten(iri));
    set.prune_curie_map();
    let text = crate::sssom::io::write_table_styled(
        &set,
        '\t',
        true,
        false,
        crate::sssom::io::MetaStyle::Java,
    )?;
    if let Some(out) = &o.output {
        std::fs::write(out, &text).with_context(|| format!("writing {out}"))?;
        if !o.no_stdout && o.output.is_none() {
            print!("{text}");
        }
    } else if !o.no_stdout {
        print!("{text}");
    }
    Ok(0)
}

/// Add the mappings of `src` to those of `dst`, with what `src` says of them.
///
/// What a set says of all its mappings (`subject_source`, `mapping_date`) each of them says
/// for itself in a set of several: a mapping of UBERON's own and one of FBbt's have
/// different sources. A prefix is what the last set to declare it says it is.
///
/// The rest is said of the set itself, and is what the first set says; a later one adds to
/// its lists, a `creator_id` for one, and has no part in its `mapping_set_description`.
fn merge_into(dst: &mut MappingSet, mut src: MappingSet) {
    src.propagate();
    for slot in crate::sssom::PROPAGATABLE_SLOTS {
        src.metadata.remove(*slot);
    }
    for (k, v) in src.curie_map {
        dst.curie_map.insert(k, v);
    }
    let first = dst.metadata.is_empty();
    for (slot, value) in src.metadata {
        match dst.metadata.get_mut(&slot) {
            _ if first => {
                dst.metadata.insert(slot, value);
            }
            // The items of a list that the sets before it do not have.
            Some(serde_yaml::Value::Sequence(held)) => {
                if let serde_yaml::Value::Sequence(items) = value {
                    for item in items {
                        if !held.contains(&item) {
                            held.push(item);
                        }
                    }
                }
            }
            None if crate::sssom::MULTIVALUED_SLOTS.contains(&slot.as_str()) => {
                dst.metadata.insert(slot, value);
            }
            _ => {}
        }
    }
    dst.mappings.extend(src.mappings);
}
