//! `rename` — give entities new IRIs.
//!
//! `--mappings` names a table, TSV or TXT or CSV, whose header row is followed
//! by rows of old IRI, new IRI and, optionally, a new label for the renamed
//! entity; `--mapping OLD NEW` adds one pair. `--prefix-mappings` names a table
//! of old and new bases. Every IRI is read with the command line's prefixes.
//!
//! The pairs are kept as a `java.util.HashMap` keyed on the old IRI as written,
//! and renamed one at a time in that map's order, each over the ontology the
//! renames before it left ([`Renamer::change_iri`]). The prefix renames come
//! after, over the same map with the prefix pairs put into it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;
use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationProperty, AnnotationSubject,
    AnnotationValue, Build, Class, ClassExpression, Component, DataProperty, Datatype, Literal, MutableOntology,
    NamedIndividual, ObjectProperty, RcStr, Variable, IRI,
};
use horned_owl::visitor::immutable::{Visit, Walk};
use horned_owl::visitor::mutable::{VisitMut, WalkMut};

use crate::cmd::select;
use crate::emulation::Behaviour;
use crate::io::lone_members;
use crate::model::{BannerDoc, DocLabel, DocLabels, Model};
use crate::owlapi_hash::{hashset_order, iri_hash, java_hashset_capacity, java_string_hash};

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(short, long)]
    pub format: Option<String>,
    /// A single OLD NEW IRI/CURIE mapping. Repeatable.
    #[arg(long, num_args = 2, value_names = ["OLD", "NEW"])]
    pub mapping: Vec<String>,
    /// A table of `old`, `new` and optional `label` columns under a header row:
    /// TSV for a `.tsv` or `.txt` file, CSV for a `.csv` one.
    #[arg(short = 'm', long)]
    pub mappings: Option<PathBuf>,
    /// Allow mappings for entities that do not appear in the ontology
    /// (default false). `<bool>`.
    #[arg(short = 'M', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::BoolParser)]
    pub allow_missing_entities: Option<bool>,
    /// Allow two or more rows of the `--mappings` table to give the same new
    /// IRI (default false). `<bool>`.
    #[arg(short = 'd', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::BoolParser)]
    pub allow_duplicates: Option<bool>,
    /// A table of `old base`, `new base` columns under a header row: every
    /// entity whose IRI starts with an old base gets the IRI that starts with the
    /// new one in its place.
    #[arg(short = 'r', long = "prefix-mappings", value_name = "FILE")]
    pub prefix_mappings: Option<PathBuf>,

    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(piped: Option<Model>, args: &Args) -> anyhow::Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load_no_imports(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    if args.mappings.is_none() && args.prefix_mappings.is_none() && args.mapping.is_empty() {
        bail!("MISSING MAPPINGS ERROR either a --mappings or a --prefix-mappings file must be specified.");
    }
    let allow_duplicates = args.allow_duplicates.unwrap_or(false);
    let allow_missing = args.allow_missing_entities.unwrap_or(false);
    let mut mappings = JavaMap::default();
    if args.mappings.is_some() || !args.mapping.is_empty() {
        let mut labels: HashMap<String, String> = HashMap::new();
        if let Some(path) = &args.mappings {
            for row in read_table(path, allow_duplicates)? {
                mappings.put(&row.old, &row.new);
                if let Some(label) = row.label {
                    labels.insert(select::expand(&model, &row.new), label);
                }
            }
        }
        for pair in args.mapping.chunks(2) {
            if let [old, new] = pair {
                mappings.put(old, new);
            }
        }
        rename_full(&mut model, &mappings, &labels, allow_missing)?;
    }
    if let Some(path) = &args.prefix_mappings {
        for row in read_table(path, true)? {
            mappings.put(&row.old, &row.new);
        }
        rename_prefixes(&mut model, &mappings);
    }
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// Rename each pair's entity, in the map's order: the old IRI must name an
/// entity of the ontology, unless `allow_missing`; a pair with a label then
/// replaces the renamed entity's `rdfs:label`s with it.
pub(crate) fn rename_full(
    model: &mut Model,
    mappings: &JavaMap,
    labels: &HashMap<String, String>,
    allow_missing: bool,
) -> Result<()> {
    let mut renamer = Renamer::new(model);
    for (old, new) in mappings.entries() {
        let Some(old_iri) = select::iri(model, old) else {
            bail!("iri cannot be null");
        };
        if !renamer.names_entity(&old_iri) {
            if !allow_missing {
                bail!("MISSING ENTITY ERROR entity to rename ('{old_iri}') does not exist.");
            }
            status!("rename: entity {old_iri} is in the map, but does not exist in the ontology");
        }
        let Some(new_iri) = select::iri(model, new) else {
            bail!("NEW IRI ERROR failed to generate an IRI for '{new}'.");
        };
        renamer.change_iri(&old_iri, &new_iri);
        if let Some(label) = labels.get(&new_iri) {
            renamer.relabel(model, &new_iri, label)?;
        }
    }
    renamer.finish(model);
    Ok(())
}

/// Rename, for each pair of the map in its order, every entity whose IRI starts
/// with the old base as written: to the IRI that starts with the new one in its
/// place. The entities are those of the ontology before the first of these
/// renames, taken in the order of a `java.util.HashSet` of their IRIs.
fn rename_prefixes(model: &mut Model, mappings: &JavaMap) {
    let everywhere = Behaviour::RenameReplacesABaseAnywhere.is_reproduced();
    let mut renamer = Renamer::new(model);
    let all: Vec<String> = renamer.entity_iris();
    for (old_base, new_base) in mappings.entries() {
        let matched: Vec<&String> = all.iter().filter(|iri| iri.starts_with(old_base.as_str())).collect();
        if matched.is_empty() {
            status!("rename: no entities with prefix '{old_base}' to rename");
            continue;
        }
        for iri in iri_set_order(&matched, all.len()) {
            let renamed = match iri.strip_prefix(old_base.as_str()) {
                Some(rest) if !everywhere => format!("{new_base}{rest}"),
                _ => iri.replace(old_base.as_str(), new_base),
            };
            let new_iri = select::expand(model, &renamed);
            renamer.change_iri(iri, &new_iri);
        }
    }
    renamer.finish(model);
}

/// `iris` in the order a `java.util.HashSet` collected from a set of `total`
/// IRIs holds them: by bucket of their IRI hashes, ties by the larger set's
/// bucket, then by IRI.
fn iri_set_order<'a>(iris: &[&'a String], total: usize) -> Vec<&'a String> {
    let hashes: Vec<i32> = iris.iter().map(|i| iri_hash(i)).collect();
    let small = java_hashset_capacity(iris.len()) as u32;
    let large = java_hashset_capacity(total) as u32;
    let spread = |h: i32| {
        let h = h as u32;
        h ^ (h >> 16)
    };
    let mut idx: Vec<usize> = (0..iris.len()).collect();
    idx.sort_by(|&a, &b| {
        let (ha, hb) = (spread(hashes[a]), spread(hashes[b]));
        (ha & (small - 1), ha & (large - 1), iris[a]).cmp(&(hb & (small - 1), hb & (large - 1), iris[b]))
    });
    idx.into_iter().map(|i| iris[i]).collect()
}

/// The pairs of a `java.util.HashMap<String, String>`, in the order they were
/// first put: putting a key again replaces its value and keeps its place.
#[derive(Default)]
pub(crate) struct JavaMap {
    pairs: Vec<(String, String)>,
}

impl JavaMap {
    pub(crate) fn put(&mut self, key: &str, value: &str) {
        match self.pairs.iter_mut().find(|(k, _)| k == key) {
            Some(pair) => pair.1 = value.to_string(),
            None => self.pairs.push((key.to_string(), value.to_string())),
        }
    }

    /// The pairs in the map's iteration order: by bucket of the keys' string
    /// hashes, in the order they were put within a bucket.
    fn entries(&self) -> Vec<(&String, &String)> {
        let hashes: Vec<i32> = self.pairs.iter().map(|(k, _)| java_string_hash(k)).collect();
        hashset_order(&hashes).into_iter().map(|i| (&self.pairs[i].0, &self.pairs[i].1)).collect()
    }
}

/// One row of a mappings table.
struct Row {
    old: String,
    new: String,
    label: Option<String>,
}

/// The rows of a mappings table, in the order of a `java.util.HashMap` keyed
/// on their old IRIs. The header must have two or three values and every row
/// two or three; an old IRI given twice is refused, and so is a new IRI given
/// twice unless `allow_duplicates`.
fn read_table(path: &Path, allow_duplicates: bool) -> Result<Vec<Row>> {
    let name = path.to_string_lossy();
    let delim = if name.ends_with(".tsv") || name.ends_with(".txt") {
        '\t'
    } else if name.ends_with(".csv") {
        ','
    } else {
        bail!("FILE FORMAT ERROR the mappings file ('{name}') must be a CSV or TSV/TXT file.");
    };
    if !path.exists() {
        bail!("MISSING FILE ERROR mappings file '{name}' does not exist.");
    }
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {name}"))?;
    let mut records = crate::table::read_instructions(&text, delim)
        .map_err(|e| anyhow::anyhow!("mappings file '{name}': {e}"))?
        .into_iter();
    let header = records.next().unwrap_or_default();
    if !(2..=3).contains(&header.len()) {
        bail!("COLUMN COUNT ERROR file '{name}' must have 2 or 3 header values");
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut olds: std::collections::HashSet<String> = Default::default();
    let mut news: std::collections::HashSet<String> = Default::default();
    for (i, record) in records.enumerate() {
        let line = i + 2;
        if !(2..=3).contains(&record.len()) {
            bail!("COLUMN COUNT ERROR line {line} in file '{name}' must contain exactly {} values.", header.len());
        }
        let (old, new) = (record[0].clone(), record[1].clone());
        let label = record.get(2).filter(|l| !l.trim().is_empty()).cloned();
        if !olds.insert(old.clone()) {
            bail!("DUPLICATE MAPPING ERROR line {line} in file '{name}' contains a duplicate mapping for value '{old}'.");
        }
        if !news.insert(new.clone()) {
            if !allow_duplicates {
                bail!("DUPLICATE RENAME ERROR line {line} in file '{name}' contains a duplicate rename for value '{new}'");
            }
            status!("rename: IRI '{new}' will be used for two or more entities");
        }
        rows.push(Row { old, new, label });
    }
    let hashes: Vec<i32> = rows.iter().map(|r| java_string_hash(&r.old)).collect();
    let order = hashset_order(&hashes);
    let mut rows: Vec<Option<Row>> = rows.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|i| rows[i].take()).collect())
}

/// The ontology's components, held while they are renamed one IRI at a time,
/// each in a slot, with the slots each IRI is named from.
///
/// Renaming an IRI rewrites the axioms that name an entity with it — in the
/// axiom or in an annotation on it, at any depth — and the annotation
/// assertions about it; and the ontology annotations that hold it anywhere. In
/// each, every occurrence of the IRI is replaced: as an entity, an annotation
/// subject or value, a literal's datatype or a rule variable. An axiom that
/// holds the IRI only as an annotation value keeps it. The ontology's IRI,
/// version IRI and imports are not renamed.
struct Renamer {
    slots: Vec<Option<AnnotatedComponent<RcStr>>>,
    /// The components no rename touches: the ontology's IRIs and imports.
    fixed: Vec<AnnotatedComponent<RcStr>>,
    /// For each IRI, the slots a rename of it rewrites.
    rewrites: HashMap<String, BTreeSet<usize>>,
    /// For each entity, as its kind and IRI, the slots that name it: the
    /// ontology's signature. An ontology annotation names only its annotation
    /// properties.
    signature: HashMap<(u8, String), BTreeSet<usize>>,
    /// Each rename made, in order.
    made: Vec<(String, String)>,
    /// The slots a rename rewrote.
    rewritten: BTreeSet<usize>,
    build: Build<RcStr>,
    order: crate::io::natural_order::NaturalOrder,
    /// [`Model::stated_order`], each entry that of the axiom as it is renamed.
    stated_order: crate::io::stated_order::StatedOrder,
    /// The slots of [`Model::made_of_one`], and of what the renames have made of the kind.
    made_of_one: HashSet<usize>,
}

impl Renamer {
    fn new(model: &mut Model) -> Renamer {
        let ont = std::mem::take(&mut model.ont);
        let mut renamer = Renamer {
            slots: Vec::new(),
            fixed: Vec::new(),
            rewrites: HashMap::new(),
            signature: HashMap::new(),
            made: Vec::new(),
            rewritten: BTreeSet::new(),
            build: Build::new(),
            order: model.natural_order(),
            stated_order: std::mem::take(&mut model.stated_order),
            made_of_one: HashSet::new(),
        };
        let made = std::mem::take(&mut model.made_of_one);
        for ac in ont.into_iter() {
            match ac.component {
                Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) => renamer.fixed.push(ac),
                _ => {
                    if !made.is_empty() && lone_members::once(&ac).is_some_and(|once| made.contains(&once)) {
                        renamer.made_of_one.insert(renamer.slots.len());
                    }
                    renamer.add(ac);
                }
            }
        }
        renamer
    }

    fn add(&mut self, ac: AnnotatedComponent<RcStr>) {
        let slot = self.slots.len();
        self.index(slot, &ac, true);
        self.slots.push(Some(ac));
    }

    /// Enter (or, without `enter`, withdraw) `slot`, holding `ac`, under every
    /// IRI and entity it is indexed by.
    fn index(&mut self, slot: usize, ac: &AnnotatedComponent<RcStr>, enter: bool) {
        let named = Named::of(ac);
        for iri in named.rewrites {
            let slots = self.rewrites.entry(iri).or_default();
            if enter {
                slots.insert(slot);
            } else {
                slots.remove(&slot);
            }
        }
        for entity in named.entities {
            let slots = self.signature.entry(entity).or_default();
            if enter {
                slots.insert(slot);
            } else {
                slots.remove(&slot);
            }
        }
    }

    /// Whether an entity of the ontology has the IRI.
    fn names_entity(&self, iri: &str) -> bool {
        self.kinds(iri) > 0
    }

    /// How many kinds of entity of the ontology have the IRI.
    fn kinds(&self, iri: &str) -> usize {
        use crate::sig::kind::*;
        [CLASS, OBJECT_PROPERTY, DATA_PROPERTY, NAMED_INDIVIDUAL, DATATYPE, ANNOTATION_PROPERTY]
            .into_iter()
            .filter(|&k| self.signature.get(&(k, iri.to_string())).is_some_and(|s| !s.is_empty()))
            .count()
    }

    /// The IRI of every entity of the ontology, each once.
    fn entity_iris(&self) -> Vec<String> {
        let iris: BTreeSet<&String> =
            self.signature.iter().filter(|(_, slots)| !slots.is_empty()).map(|((_, iri), _)| iri).collect();
        iris.into_iter().cloned().collect()
    }

    /// Rename `old` to `new`.
    fn change_iri(&mut self, old: &str, new: &str) {
        self.made.push((old.to_string(), new.to_string()));
        if old == new {
            return;
        }
        let slots: Vec<usize> = self.rewrites.get(old).map(|s| s.iter().copied().collect()).unwrap_or_default();
        let rename: HashMap<String, String> = HashMap::from([(old.to_string(), new.to_string())]);
        for slot in slots {
            let Some(mut ac) = self.slots[slot].take() else { continue };
            self.index(slot, &ac, false);
            let (place, annotations) = self.stated_order.take(&ac);
            // An annotation is renamed as one of the axiom is.
            let renamed = |a: Annotation<RcStr>| {
                let mut alone = AnnotatedComponent { component: ac.component.clone(), ann: BTreeSet::from([a]) };
                replace_iris(&mut alone, &rename, &self.build);
                alone.ann
            };
            let annotations = annotations.into_iter().map(|list| list.into_iter().flat_map(renamed).collect()).collect();
            let was_of_one = lone_members::once(&ac).is_some();
            replace_iris(&mut ac, &rename, &self.build);
            if !was_of_one && lone_members::once(&ac).is_some() {
                self.made_of_one.insert(slot);
            }
            if let Component::Rule(rule) = &mut ac.component {
                crate::owlapi_hash::rehash_atoms(&mut rule.body, self.order);
                crate::owlapi_hash::rehash_atoms(&mut rule.head, self.order);
            }
            self.stated_order.put(&ac, place, annotations);
            self.index(slot, &ac, true);
            self.slots[slot] = Some(ac);
            self.rewritten.insert(slot);
        }
    }

    /// Replace the `rdfs:label`s of the entity `iri` with `label`. The IRI must
    /// name exactly one entity.
    fn relabel(&mut self, model: &Model, iri: &str, label: &str) -> Result<()> {
        match self.kinds(iri) {
            0 => bail!("MISSING ENTITY ERROR ontology does not contain entity: {iri}"),
            1 => {}
            _ => bail!("MULTIPLE ENTITIES ERROR multiple entities represented by: {iri}"),
        }
        const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
        let labels: Vec<usize> = self
            .rewrites
            .get(iri)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&slot| {
                matches!(
                    self.slots[slot].as_ref().map(|ac| &ac.component),
                    Some(Component::AnnotationAssertion(aa))
                        if aa.ann.ap.0.as_ref() == RDFS_LABEL
                            && matches!(&aa.subject, AnnotationSubject::IRI(s) if s.as_ref() == iri)
                )
            })
            .collect();
        for slot in labels {
            if let Some(ac) = self.slots[slot].take() {
                self.index(slot, &ac, false);
            }
        }
        let b = &model.build;
        let assertion = AnnotationAssertion {
            subject: AnnotationSubject::IRI(b.iri(iri)),
            ann: Annotation {
                ap: AnnotationProperty(b.iri(RDFS_LABEL)),
                av: AnnotationValue::Literal(Literal::Datatype {
                    literal: label.to_string(),
                    datatype_iri: b.iri("http://www.w3.org/2001/XMLSchema#string"),
                }),
                ann: Default::default(),
            },
        };
        self.add(AnnotatedComponent { component: Component::AnnotationAssertion(assertion), ann: Default::default() });
        Ok(())
    }

    /// Put the renamed components back, each once, and take from what the model
    /// keeps of the blank nodes they shared what the renames ended.
    fn finish(self, model: &mut Model) {
        let mut rewritten: HashSet<AnnotatedComponent<RcStr>> =
            self.rewritten.iter().filter_map(|&slot| self.slots[slot].clone()).collect();
        for (slot, ac) in self.slots.iter().enumerate() {
            if let Some(ac) = ac.as_ref().filter(|_| !self.rewritten.contains(&slot)) {
                rewritten.remove(ac);
            }
        }
        if !self.made_of_one.is_empty() {
            let (slots, by_a_rename) = (&self.slots, &self.made_of_one);
            let of_one = |made: bool| {
                let slots = slots.iter().enumerate().filter(move |(slot, _)| by_a_rename.contains(slot) == made);
                slots.filter_map(|(_, ac)| lone_members::once(ac.as_ref()?))
            };
            model.made_of_one = of_one(true).collect();
            of_one(false).for_each(|stated| _ = model.made_of_one.remove(&stated));
        }
        for ac in self.fixed.into_iter().chain(self.slots.into_iter().flatten()) {
            model.ont.insert(ac);
        }
        model.stated_order = self.stated_order;
        let renamed: HashMap<String, String> = self.made.into_iter().filter(|(old, new)| old != new).collect();
        separate_rewritten(model, &renamed, &rewritten);
    }
}

/// The IRIs a component is indexed by.
#[derive(Default)]
struct Named {
    /// The IRIs a rename rewrites the component for.
    rewrites: BTreeSet<String>,
    /// The entities it names, by kind and IRI.
    entities: BTreeSet<(u8, String)>,
}

impl Named {
    fn of(ac: &AnnotatedComponent<RcStr>) -> Named {
        if let Component::OntologyAnnotation(oa) = &ac.component {
            // An ontology annotation is rewritten for any IRI it holds, and
            // names only its annotation properties.
            let mut walk = Walk::new(Every::default());
            walk.annotation(&oa.0);
            let every = walk.into_visit();
            let entities = every.properties.into_iter().map(|p| (crate::sig::kind::ANNOTATION_PROPERTY, p)).collect();
            return Named { rewrites: every.iris, entities };
        }
        let mut walk = Walk::new(Entities::default());
        walk.annotated_component(ac);
        let entities = walk.into_visit();
        let mut rewrites: BTreeSet<String> = entities.0.iter().map(|(_, iri)| iri.clone()).collect();
        if let Component::AnnotationAssertion(aa) = &ac.component {
            if let AnnotationSubject::IRI(s) = &aa.subject {
                rewrites.insert(s.as_ref().to_string());
            }
        }
        Named { rewrites, entities: entities.0 }
    }
}

/// The entities a component names, in it and in its annotations, by kind and
/// IRI: a literal names its datatype.
#[derive(Default)]
struct Entities(BTreeSet<(u8, String)>);

impl Visit<RcStr> for Entities {
    fn visit_class(&mut self, e: &Class<RcStr>) {
        self.0.insert((crate::sig::kind::CLASS, e.0.as_ref().to_string()));
    }
    fn visit_object_property(&mut self, e: &ObjectProperty<RcStr>) {
        self.0.insert((crate::sig::kind::OBJECT_PROPERTY, e.0.as_ref().to_string()));
    }
    fn visit_data_property(&mut self, e: &DataProperty<RcStr>) {
        self.0.insert((crate::sig::kind::DATA_PROPERTY, e.0.as_ref().to_string()));
    }
    fn visit_named_individual(&mut self, e: &NamedIndividual<RcStr>) {
        self.0.insert((crate::sig::kind::NAMED_INDIVIDUAL, e.0.as_ref().to_string()));
    }
    fn visit_datatype(&mut self, e: &Datatype<RcStr>) {
        self.0.insert((crate::sig::kind::DATATYPE, e.0.as_ref().to_string()));
    }
    fn visit_annotation_property(&mut self, e: &AnnotationProperty<RcStr>) {
        self.0.insert((crate::sig::kind::ANNOTATION_PROPERTY, e.0.as_ref().to_string()));
    }
    fn visit_literal(&mut self, l: &Literal<RcStr>) {
        if let Literal::Datatype { datatype_iri, .. } = l {
            self.0.insert((crate::sig::kind::DATATYPE, datatype_iri.as_ref().to_string()));
        }
    }
}

/// Every IRI a component or annotation holds, a rule variable's among them,
/// and its annotation properties.
#[derive(Default)]
struct Every {
    iris: BTreeSet<String>,
    properties: BTreeSet<String>,
}

impl Visit<RcStr> for Every {
    fn visit_iri(&mut self, iri: &IRI<RcStr>) {
        self.iris.insert(iri.as_ref().to_string());
    }
    fn visit_variable(&mut self, v: &Variable<RcStr>) {
        self.iris.insert(v.0.as_ref().to_string());
    }
    fn visit_annotation_property(&mut self, e: &AnnotationProperty<RcStr>) {
        self.properties.insert(e.0.as_ref().to_string());
    }
}

/// Replace every IRI of a component that `rename` maps, wherever it occurs.
fn replace_iris(ac: &mut AnnotatedComponent<RcStr>, rename: &HashMap<String, String>, build: &Build<RcStr>) {
    struct Replace<'a> {
        rename: &'a HashMap<String, String>,
        build: &'a Build<RcStr>,
    }
    impl VisitMut<RcStr> for Replace<'_> {
        fn visit_iri(&mut self, iri: &mut IRI<RcStr>) {
            if let Some(new) = self.rename.get(iri.as_ref()) {
                *iri = self.build.iri(new.as_str());
            }
        }
        fn visit_variable(&mut self, v: &mut Variable<RcStr>) {
            self.visit_iri(&mut v.0);
        }
    }
    let mut walk = WalkMut::new(Replace { rename, build });
    walk.annotated_component(ac);
}

/// Rename every entity `map` maps, all at once, as [`Renamer::change_iri`]
/// renames one: a component is rewritten when it names one of the entities,
/// when it is an annotation assertion about one, or when it is an ontology
/// annotation that holds one of their IRIs; and then every IRI of it that `map`
/// maps is replaced. A component `keep` holds is left as it is, and so are the
/// ontology's IRI, version IRI and imports.
pub(crate) fn rename_entities_at_once(
    model: &mut Model,
    map: &HashMap<String, String>,
    keep: impl Fn(&AnnotatedComponent<RcStr>) -> bool,
) {
    let map: HashMap<String, String> = map.iter().filter(|(old, new)| old != new).map(|(o, n)| (o.clone(), n.clone())).collect();
    if map.is_empty() {
        return;
    }
    let order = model.natural_order();
    let renamed: Vec<AnnotatedComponent<RcStr>> = model
        .ont
        .iter()
        .filter(|ac| !matches!(ac.component, Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_)))
        .filter(|ac| !keep(ac))
        .filter(|ac| Named::of(ac).rewrites.iter().any(|iri| map.contains_key(iri)))
        .cloned()
        .collect();
    let mut rewritten = HashSet::new();
    for before in renamed {
        model.ont.remove(&before);
        let mut ac = before.clone();
        replace_iris(&mut ac, &map, &model.build);
        if let Component::Rule(rule) = &mut ac.component {
            crate::owlapi_hash::rehash_atoms(&mut rule.body, order);
            crate::owlapi_hash::rehash_atoms(&mut rule.head, order);
        }
        let is_new = model.assert_own(ac.clone());
        lone_members::note_made(&mut model.made_of_one, &before, &ac, is_new);
        if is_new {
            rewritten.insert(ac);
        }
    }
    separate_rewritten(model, &map, &rewritten);
}

/// How many labels `components` give each entity `map` renames another to.
pub(crate) fn labels_of<'a>(
    components: impl Iterator<Item = &'a AnnotatedComponent<RcStr>>,
    map: &HashMap<String, String>,
) -> HashMap<String, usize> {
    let mut labels: HashMap<String, usize> = map.values().map(|new| (new.clone(), 0)).collect();
    for ac in components {
        if let Some(count) = crate::io::entities::label_subject(ac).and_then(|subject| labels.get_mut(subject)) {
            *count += 1;
        }
    }
    labels
}

/// Rename the entities `map` maps in what `model` holds of the ontologies it imports beside
/// their axioms: the labels they give and the entities they name, which decide how the
/// ontology is written.
///
/// Which of several labels an ontology names an entity by depends on what the entity is
/// called. Where the imports have come to give an entity more than one, as `labels` counts
/// them, the labels of the ontology that named it are those it has read again, with what
/// `changes` says was done to it.
pub(crate) fn rename_what_imports_say(
    model: &mut Model,
    map: &HashMap<String, String>,
    labels: &HashMap<String, usize>,
    changes: &crate::model::ImportsChanged,
) {
    let renamed = |labels: &DocLabels| -> HashMap<String, DocLabel> {
        let mut out = (**labels).clone();
        let mut old: Vec<&String> = labels.keys().filter(|iri| map.contains_key(*iri)).collect();
        old.sort();
        for iri in old {
            if let Some(label) = out.remove(iri) {
                out.entry(map[iri].clone()).or_insert(label);
            }
        }
        out
    };
    let touched = |doc: &BannerDoc| !doc.root && doc.labels.keys().any(|iri| map.contains_key(iri));
    let several = |iri: &String| map.get(iri).is_some_and(|new| labels.get(new).is_some_and(|&n| n > 1));
    let changes = std::rc::Rc::new(changes.clone());
    let mut opened: Vec<&mut BannerDoc> = model.banner_docs.iter_mut().filter(|doc| touched(doc)).collect();
    let closure = model.imports_closure.iter_mut();
    for (source, doc) in closure.flat_map(|closure| closure.documents.iter().zip(&mut closure.labels)) {
        if !touched(doc) {
            continue;
        }
        let carried = renamed(&doc.labels);
        let new = if doc.labels.keys().any(several) {
            let (source, changes) = (source.clone(), changes.clone());
            DocLabels::later(move || match source.read() {
                Ok(mut ontology) => {
                    changes.give(&source, &mut ontology);
                    crate::cmd::doc_labels(&ontology)
                }
                Err(e) => {
                    status!("warning: the labels of <{}> are those it had before a rename: {e:#}", source.iri);
                    carried
                }
            })
        } else {
            carried.into()
        };
        for same in opened.extract_if(.., |opened| **opened == *doc) {
            same.labels = new.clone();
        }
        doc.labels = new;
    }
    for doc in opened {
        doc.labels = renamed(&doc.labels).into();
    }
    let Some(mut closure) = model.imports_closure.take() else { return };
    // Each entity stands under its kind and its IRI.
    let named = |entity: String| match entity.split_once('\u{0}') {
        Some((kind, iri)) if map.contains_key(iri) => format!("{kind}\u{0}{}", map[iri]),
        _ => entity,
    };
    for entities in [&mut closure.signature, &mut closure.declared] {
        *entities = std::mem::take(entities).into_iter().map(named).collect();
    }
    for ontology in &mut closure.naming {
        ontology.undeclared = std::mem::take(&mut ontology.undeclared).into_iter().map(named).collect();
    }
    model.imports_closure = Some(closure);
}

/// Replace every IRI `map` maps, wherever it occurs in the ontology's axioms and
/// ontology annotations, all at once; the ontology's IRI, version IRI and
/// imports are kept.
pub fn rename_model(mut model: Model, map: &HashMap<String, String>) -> Result<Model> {
    let map: HashMap<String, String> = map.iter().filter(|(old, new)| old != new).map(|(o, n)| (o.clone(), n.clone())).collect();
    if map.is_empty() {
        return Ok(model);
    }
    let renamed: Vec<AnnotatedComponent<RcStr>> = model
        .ont
        .iter()
        .filter(|ac| !matches!(ac.component, Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_)))
        .filter(|ac| {
            let mut walk = Walk::new(Every::default());
            walk.annotated_component(ac);
            walk.into_visit().iris.iter().any(|iri| map.contains_key(iri))
        })
        .cloned()
        .collect();
    let mut rewritten = HashSet::new();
    for before in renamed {
        model.ont.remove(&before);
        let mut ac = before.clone();
        replace_iris(&mut ac, &map, &model.build);
        let is_new = model.ont.insert(ac.clone());
        lone_members::note_made(&mut model.made_of_one, &before, &ac, is_new);
        if is_new {
            rewritten.insert(ac);
        }
    }
    separate_rewritten(&mut model, &map, &rewritten);
    Ok(model)
}

/// Take from the model's evidence of blank nodes that axioms share what a rename
/// ends. An axiom the rename rewrites holds copies of its expressions, with nodes
/// of their own, and `rewritten` is each as it now is, but for one the ontology
/// had already. `renamed` are the IRIs renamed, whose classes keep no axiom as it
/// was.
///
/// A label a rename gives an entity is one the ontology has come to have
/// ([`Model::labels_since`]).
///
/// A class shares a node within itself while two axioms that were not rewritten
/// hold it. With other classes it shares the node its section writes, which is
/// that of the first of its axioms to hold the expression: it does so while that
/// axiom was not rewritten.
fn separate_rewritten(
    model: &mut Model,
    renamed: &HashMap<String, String>,
    rewritten: &HashSet<AnnotatedComponent<RcStr>>,
) {
    model.is_given_axioms(None);
    model.has_come_to_have(rewritten.iter());
    let none = model.owl_shared_owners.is_empty() && model.shared_anon.is_empty() && model.cross_shared.is_empty();
    if renamed.is_empty() || none {
        return;
    }
    let owners: HashSet<&str> = rewritten.iter().flat_map(|ac| owners(&ac.component)).collect();
    // For each expression in the axioms of those classes, by class: how often the
    // axioms left as they were hold it, under the key a source's nodes go by and
    // by signature, and the first axiom to hold it.
    let mut keys: HashMap<(&str, String), usize> = HashMap::new();
    let mut signatures: HashMap<(&str, u64), usize> = HashMap::new();
    let mut first: HashMap<(&str, String), &AnnotatedComponent<RcStr>> = HashMap::new();
    for ac in model.ont.iter() {
        let holders: Vec<&str> = self::owners(&ac.component).into_iter().filter(|o| owners.contains(o)).collect();
        if holders.is_empty() {
            continue;
        }
        let mut walk = Walk::new(Expressions::default());
        walk.component(&ac.component);
        for (key, signature) in walk.into_visit().0 {
            for owner in &holders {
                if !rewritten.contains(ac) {
                    *keys.entry((owner, key.clone())).or_default() += 1;
                    *signatures.entry((owner, signature)).or_default() += 1;
                }
                let before = first.entry((owner, key.clone())).or_insert(ac);
                if crate::io::genid::cmp_annotated_axiom(ac, before).is_lt() {
                    *before = ac;
                }
            }
        }
    }
    let within = |owner: &str, key: &str| {
        !renamed.contains_key(owner)
            && (!owners.contains(owner) || keys.get(&(owner, key.to_string())).is_some_and(|&times| times >= 2))
    };
    let across = |owner: &str, key: &str| {
        !renamed.contains_key(owner)
            && (!owners.contains(owner)
                || first.get(&(owner, key.to_string())).is_some_and(|ac| !rewritten.contains(*ac)))
    };
    model.owl_shared_owners.retain(|owner, shared| {
        shared.retain(|key| within(owner, key));
        !shared.is_empty()
    });
    model.shared_anon.retain(|owner, shared| {
        shared.retain(|signature| {
            !renamed.contains_key(owner)
                && (!owners.contains(owner.as_str())
                    || signatures.get(&(owner.as_str(), *signature)).is_some_and(|&times| times >= 2))
        });
        !shared.is_empty()
    });
    model.cross_shared.retain(|k, _| k.split_once('\u{1}').is_some_and(|(owner, key)| {
        across(owner, crate::io::shared_key::of_entry(key))
    }));
}

/// The classes whose sections state an axiom about classes.
fn owners(component: &Component<RcStr>) -> Vec<&str> {
    let operands: &[ClassExpression<RcStr>] = match component {
        Component::SubClassOf(ax) => std::slice::from_ref(&ax.sub),
        Component::EquivalentClasses(ax) => &ax.0,
        Component::DisjointClasses(ax) => &ax.0,
        Component::DisjointUnion(ax) => return vec![ax.0 .0.as_ref()],
        _ => return Vec::new(),
    };
    operands
        .iter()
        .filter_map(|ce| match ce {
            ClassExpression::Class(c) => Some(c.0.as_ref()),
            _ => None,
        })
        .collect()
}

/// The anonymous class expressions of an axiom, at any depth: the key each has
/// ([`crate::io::shared_key`]), `*` where its form has none, and its signature.
#[derive(Default)]
struct Expressions(Vec<(String, u64)>);

impl Visit<RcStr> for Expressions {
    fn visit_class_expression(&mut self, ce: &ClassExpression<RcStr>) {
        if !matches!(ce, ClassExpression::Class(_)) {
            let key = crate::io::shared_key::of(ce).unwrap_or_else(|| "*".to_string());
            self.0.push((key, crate::io::anon_sig_hash(&crate::io::genid::ce_sig(ce))));
        }
    }
}
