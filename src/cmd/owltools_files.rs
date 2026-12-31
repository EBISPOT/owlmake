//! The `owltools` operations that write files of their own beside the ontology:
//!
//! - [`create_slim`] — `--create-slim` (NCBITaxon's `taxslim.owl`);
//! - [`taxon_disjoints`] — `--create-taxon-disjoint-over-in-taxon`;
//! - [`extract_bridges`] — `--extract-bridge-ontologies`;
//! - [`write_external_mappings`] — `--external-mappings-files` (GO's `external2go`);
//! - [`verify_changes`] — `--verify-changes` (GO's `change-report.txt`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;

use anyhow::{Context as _, Result};
use horned_owl::model::{
    AnnotatedComponent, AnnotationSubject, AnnotationValue, ClassExpression as CE, Component, DeclareObjectProperty,
    DisjointClasses, Import, MutableOntology as _, ObjectPropertyExpression as OPE, OntologyID,
};

use crate::cmd::owltools_ops::{entities_of, owltools_labels, text_of, write_ontology};
use crate::cmd::owltools_subset::{extract_ontology_subset, Gaps, Subset};
use crate::io::imports::Origin;
use crate::io::obo::iri_identifier;
use crate::io::Format;
use crate::model::{Model, Str};
use crate::sig::kind;

const OBO: &str = "http://purl.obolibrary.org/obo/";
const OBO_IN_OWL: &str = "http://www.geneontology.org/formats/oboInOwl#";

/// What ontologies say of the classes they name.
struct Terms {
    /// Each class, by its identifier.
    classes: BTreeMap<String, String>,
    obsolete: HashSet<String>,
    labels: HashMap<String, String>,
    /// Of each entity, the values of a property of OBO's, by the property's name.
    values: HashMap<(String, &'static str), BTreeSet<String>>,
}

impl Terms {
    const ALT_ID: &'static str = "hasAlternativeId";
    const XREF: &'static str = "hasDbXref";
    const SYNONYMS: [&'static str; 4] = ["hasExactSynonym", "hasRelatedSynonym", "hasBroadSynonym", "hasNarrowSynonym"];

    fn of(models: &[&Model]) -> Self {
        let mut terms =
            Terms { classes: BTreeMap::new(), obsolete: HashSet::new(), labels: HashMap::new(), values: HashMap::new() };
        for model in models {
            for (iri, label) in owltools_labels(model) {
                terms.labels.entry(iri).or_insert(label);
            }
            for ac in model.ont.iter() {
                for class in entities_of(&ac.component, kind::CLASS) {
                    terms.classes.entry(iri_identifier(&class)).or_insert(class);
                }
                let Component::AnnotationAssertion(aa) = &ac.component else { continue };
                let AnnotationSubject::IRI(subject) = &aa.subject else { continue };
                let property = aa.ann.ap.0.as_ref();
                if property == "http://www.w3.org/2002/07/owl#deprecated" && crate::model::asserts_deprecated(&aa.ann.av) {
                    terms.obsolete.insert(subject.to_string());
                }
                let of_obo = [Self::ALT_ID, Self::XREF].into_iter().chain(Self::SYNONYMS);
                let Some(name) = of_obo.into_iter().find(|name| property.strip_prefix(OBO_IN_OWL) == Some(*name)) else {
                    continue;
                };
                let value = match &aa.ann.av {
                    AnnotationValue::Literal(text) => text.literal().to_string(),
                    AnnotationValue::IRI(iri) => iri_identifier(iri),
                    AnnotationValue::AnonymousIndividual(_) => continue,
                };
                terms.values.entry((subject.to_string(), name)).or_default().insert(value);
            }
        }
        terms
    }

    fn values(&self, iri: &str, name: &'static str) -> impl Iterator<Item = &String> {
        self.values.get(&(iri.to_string(), name)).into_iter().flatten()
    }

    /// The entity that has the alternative identifier `id`.
    fn by_alt_id(&self) -> HashMap<&String, &String> {
        let stated = self.values.iter().filter(|((_, name), _)| *name == Self::ALT_ID);
        stated.flat_map(|((iri, _), ids)| ids.iter().map(move |id| (id, iri))).collect()
    }
}

/// What `--create-slim` is given.
#[derive(Default)]
pub(crate) struct Slim {
    /// `-i|--ids FILE`: a list of identifiers, a line that starts with `#` left out.
    pub ids: String,
    /// `--old-owl FILE` and `--old-obo FILE`: a slim whose classes are in this one too.
    pub old: Vec<String>,
    /// `--iri IRI`.
    pub iri: String,
    /// `--output-owl FILE` and `--output-obo FILE`.
    pub owl: Option<String>,
    pub obo: Option<String>,
}

/// `--create-slim`: write the ontology of the classes that have the identifiers
/// listed, or have one of them as an alternative, and of every class above them.
pub(crate) fn create_slim(model: &Model, support: &[&Model], slim: &Slim) -> Result<()> {
    let all: Vec<&Model> = std::iter::once(model).chain(support.iter().copied()).collect();
    let terms = Terms::of(&all);
    let alternatives = terms.by_alt_id();
    let listed = crate::io::text::read(std::path::Path::new(&slim.ids)).with_context(|| format!("owltools: reading {}", slim.ids))?;
    let mut ids: Vec<String> = Vec::new();
    ids.extend(listed.lines().filter(|line| !line.starts_with('#')).map(|line| line.trim().to_string()));
    for old in &slim.old {
        let old = crate::io::load(Path::new(old)).with_context(|| format!("owltools: loading {old}"))?;
        ids.extend(old.ont.iter().flat_map(|ac| entities_of(&ac.component, kind::CLASS)).map(|class| iri_identifier(&class)));
    }
    ids.retain(|id| !id.is_empty());
    ids.sort();
    ids.dedup();
    let mut found: Vec<String> = Vec::new();
    for id in ids {
        let alternative = alternatives.get(&id).map(|iri| iri_identifier(iri));
        if alternative.is_none() || terms.classes.contains_key(&id) {
            found.push(id);
        }
        found.extend(alternative);
    }
    let subset = Subset { name: None, ids: found, iri: Some(slim.iri.clone()) };
    let made = extract_ontology_subset(model.clone(), support, &subset, Gaps::Filled);
    if let Some(file) = &slim.obo {
        write_ontology(made.clone(), file, Format::Obo, true)?;
    }
    if let Some(file) = &slim.owl {
        write_ontology(made, file, Format::RdfXml, true)?;
    }
    Ok(())
}

/// `--create-taxon-disjoint-over-in-taxon --root ID [-s] [-o FILE]`: an ontology that
/// says of every two taxa directly under the same one, from `root` down, that they are
/// disjoint, and that being in the one is disjoint with being in the other
/// ([`disjoint_taxa`]). It imports NCBITaxon's `taxslim.owl`.
pub(crate) fn taxon_disjoints(model: &Model, taxa: &Taxa) -> Result<Model> {
    const SUBSETS: &str = "http://purl.obolibrary.org/obo/ncbitaxon/subsets/";
    let build = &model.build;
    let mut ont = crate::model::Onto::new();
    ont.insert(Component::OntologyID(OntologyID {
        iri: Some(build.iri(format!("{SUBSETS}taxslim-disjoint-over-in-taxon.owl"))),
        viri: None,
    }));
    ont.insert(Component::Import(Import(build.iri(format!("{SUBSETS}taxslim.owl")))));
    for axiom in disjoint_taxa(model, taxa)? {
        ont.insert(axiom);
    }
    let mut out = Model::from_parts(ont, Default::default());
    out.new_document_format();
    // What it imports is not read, and is `model` where that is what `model` is called.
    match crate::build::model_ontology_id(model).0.filter(|iri| crate::cmd::imports_of(&out).contains(iri)) {
        Some(iri) => {
            let mut held = crate::identity::Held::of(out.ont.iter());
            let source = crate::model::ImportSource { origin: Origin::Web(iri.clone()), iri, direct: true };
            crate::cmd::lend_import(&mut out, &mut held, source, model);
            crate::cmd::finish_lending(&mut out);
        }
        None => out.leave_imports_unread(),
    }
    Ok(out)
}

/// Which taxa `--create-taxon-disjoint-over-in-taxon` goes through, and what it says of them.
pub(crate) struct Taxa {
    /// `-r|--root`: the taxon it starts from.
    pub root: String,
    /// `-s`: each taxon is in itself.
    pub itself: bool,
    /// `--compact`: the taxa under one are disjoint in one axiom, and not two by two.
    pub compact: bool,
}

/// The axioms by which every two taxa directly under the same one, from the root down, are
/// disjoint, and being in the one is with being in the other.
pub(crate) fn disjoint_taxa(model: &Model, taxa: &Taxa) -> Result<Vec<Component<Str>>> {
    let root = crate::io::obo::expand_obo_id(&taxa.root);
    let own = || model.ont.iter().filter(|ac| !model.imported_components.contains(*ac));
    if !own().any(|ac| matches!(&ac.component, Component::DeclareClass(c) if *c.0 .0 == *root)) {
        anyhow::bail!("owltools --create-taxon-disjoint-over-in-taxon: there is no class <{root}>");
    }
    let mut below: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for ac in own() {
        if let Component::SubClassOf(sc) = &ac.component {
            if let (CE::Class(sub), CE::Class(sup)) = (&sc.sub, &sc.sup) {
                below.entry(sup.0.as_ref()).or_default().insert(sub.0.as_ref());
            }
        }
    }
    let build = &model.build;
    let in_taxon = build.object_property("http://purl.obolibrary.org/obo/RO_0002162");
    let class = |iri: &str| CE::Class(build.class(iri));
    let within = |iri: &str| CE::ObjectSomeValuesFrom {
        ope: OPE::ObjectProperty(in_taxon.clone()),
        bce: Box::new(class(iri)),
    };
    let label = crate::cmd::owltools_ops::RDFS_LABEL;
    let mut axioms = vec![
        Component::DeclareObjectProperty(DeclareObjectProperty(in_taxon.clone())),
        Component::AnnotationAssertion(text_of(build, in_taxon.0.as_ref(), label, "in taxon".to_string())),
    ];
    let mut waiting: VecDeque<&str> = VecDeque::from([root.as_str()]);
    let mut done: HashSet<&str> = HashSet::new();
    while let Some(taxon) = waiting.pop_front() {
        if !done.insert(taxon) {
            continue;
        }
        let siblings: Vec<&str> = below.get(taxon).into_iter().flatten().copied().collect();
        waiting.extend(&siblings);
        let mut disjoint = |of: &[&str]| {
            axioms.push(Component::DisjointClasses(DisjointClasses(of.iter().map(|taxon| class(taxon)).collect())));
            axioms.push(Component::DisjointClasses(DisjointClasses(of.iter().map(|taxon| within(taxon)).collect())));
        };
        if !taxa.compact {
            for (i, a) in siblings.iter().enumerate() {
                siblings[i + 1..].iter().for_each(|b| disjoint(&[a, b]));
            }
        } else if siblings.len() > 1 {
            disjoint(&siblings);
        }
        if taxa.itself {
            axioms.push(Component::SubClassOf(horned_owl::model::SubClassOf { sub: class(taxon), sup: within(taxon) }));
        }
    }
    Ok(axioms)
}

/// `--extract-bridge-ontologies -s ID [-d DIR] [-x]`: write, for each set of other
/// ontologies whose classes and individuals an axiom of this one names, the axioms
/// that name those: `DIR/bridge/ID-bridge-to-A-and-B.owl`. An entity belongs to the
/// ontology its id space is of, `cl` for `CL_0000001`, and `id` is this one's. An
/// object property such an axiom names is declared there and stands with what this
/// ontology says of it. `DIR/importer.owl` imports them all and the ontology's core.
///
/// With `cut` the axioms go from the ontology itself.
pub(crate) fn extract_bridges(model: &mut Model, id: &str, dir: &str, cut: bool) -> Result<()> {
    let mut bridges: BTreeMap<String, BTreeSet<AnnotatedComponent<Str>>> = BTreeMap::new();
    let mut about: HashMap<String, Vec<&AnnotatedComponent<Str>>> = HashMap::new();
    let own: Vec<&AnnotatedComponent<Str>> =
        model.ont.iter().filter(|ac| !model.imported_components.contains(*ac)).collect();
    for ac in &own {
        for property in crate::cmd::owltools_ops::described_property(&ac.component) {
            about.entry(property).or_default().push(ac);
        }
    }
    let mut gone: Vec<AnnotatedComponent<Str>> = Vec::new();
    for ac in own.iter().filter(|ac| crate::cmd::select::is_logical(&ac.component)) {
        let named = [kind::CLASS, kind::NAMED_INDIVIDUAL].into_iter().flat_map(|kind| entities_of(&ac.component, kind));
        let others: BTreeSet<String> = named.map(|iri| ontology_of(&iri)).filter(|of| of != id).collect();
        if others.is_empty() {
            continue;
        }
        let name = format!("{id}-bridge-to-{}", others.into_iter().collect::<Vec<_>>().join("-and-"));
        let bridge = bridges.entry(name).or_default();
        bridge.insert((*ac).clone());
        for property in entities_of(&ac.component, kind::OBJECT_PROPERTY) {
            let declared = DeclareObjectProperty(model.build.object_property(property.as_str()));
            bridge.insert(Component::DeclareObjectProperty(declared).into());
            bridge.extend(about.get(&property).into_iter().flatten().map(|ac| (*ac).clone()));
        }
        gone.push((*ac).clone());
    }
    let new = |iri: String| {
        let mut ont = crate::model::Onto::new();
        ont.insert(Component::OntologyID(OntologyID { iri: Some(model.build.iri(iri)), viri: None }));
        ont
    };
    let write = |ont: crate::model::Onto, file: String| -> Result<()> {
        if let Some(folder) = Path::new(&file).parent() {
            std::fs::create_dir_all(folder).with_context(|| format!("owltools: making {}", folder.display()))?;
        }
        let mut out = Model::from_parts(ont, Default::default());
        out.leave_imports_unread();
        out.new_document_format();
        write_ontology(out, &file, Format::RdfXml, true)
    };
    let mut importer = new(format!("{OBO}{id}/importer.owl"));
    importer.insert(Component::Import(Import(model.build.iri(format!("{OBO}{id}/core.owl")))));
    for (name, axioms) in bridges {
        let iri = format!("{OBO}{id}/bridge/{name}.owl");
        importer.insert(Component::Import(Import(model.build.iri(iri.as_str()))));
        let mut bridge = new(iri);
        for axiom in axioms {
            bridge.insert(axiom);
        }
        write(bridge, format!("{dir}/bridge/{name}.owl"))?;
    }
    write(importer, format!("{dir}/importer.owl"))?;
    if cut {
        crate::cmd::owltools_subset::on_its_own(model, |model| {
            for ac in &gone {
                model.ont.remove(ac);
            }
        });
    }
    Ok(())
}

/// The ontology the entity `iri` is of, by its name: what is after the last `/`,
/// without each `_` and the digits after it, in lower case.
fn ontology_of(iri: &str) -> String {
    let name = iri.rsplit('/').next().unwrap_or(iri);
    let mut of = String::new();
    let mut rest = name;
    while let Some(at) = rest.find('_') {
        let digits = rest[at + 1..].bytes().take_while(u8::is_ascii_digit).count();
        of.push_str(&rest[..at]);
        if digits == 0 {
            of.push('_');
        }
        rest = &rest[at + 1 + digits..];
    }
    of.push_str(rest);
    of.to_lowercase()
}

/// What `--external-mappings-files` writes, and where.
pub(crate) struct ExternalMappings {
    /// `-o`: a folder that is there.
    pub folder: String,
    /// `--externals DB… //`.
    pub databases: Vec<String>,
    /// `--label-prefix` and `--comment-prefix`.
    pub label_prefix: String,
    pub comment_prefix: String,
}

/// `--external-mappings-files`: a file for each database, `ec2go` for `EC`, with a line
/// for each cross-reference of a class to it: the reference, up to a blank, the label
/// of the class and its identifier. A class that is obsolete has none. The files say
/// what they were made from, and when.
pub(crate) fn write_external_mappings(model: &Model, support: &[&Model], to: &ExternalMappings) -> Result<()> {
    let all: Vec<&Model> = std::iter::once(model).chain(support.iter().copied()).collect();
    let terms = Terms::of(&all);
    let (iri, version) = crate::build::model_ontology_id(model);
    let mut header = format!("{} Generated on {}", to.comment_prefix, jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%MZ"));
    if let Some(iri) = &iri {
        header.push_str(&format!(" from the ontology '{}'", crate::io::obo::ontology_name(iri)));
        if let Some(version) = crate::io::obo::data_version(Some(iri), version.as_deref()) {
            header.push_str(&format!(" with data version: '{version}'"));
        }
    }
    header.push_str(&format!("\n{}\n", to.comment_prefix));
    for database in &to.databases {
        let prefix = format!("{database}:");
        let mut lines: BTreeMap<Vec<u16>, (String, Vec<&String>)> = BTreeMap::new();
        for class in terms.classes.values().filter(|class| !terms.obsolete.contains(*class)) {
            for xref in terms.values(class, Terms::XREF).filter(|xref| xref.starts_with(&prefix)) {
                let xref = xref.split(' ').next().unwrap_or_default().to_string();
                let line = lines.entry(xref.encode_utf16().collect()).or_insert_with(|| (xref, Vec::new()));
                if !line.1.contains(&class) {
                    line.1.push(class);
                }
            }
        }
        let mut text = header.clone();
        for (_, (xref, mut classes)) in lines {
            classes.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
            for class in classes {
                let label = terms.labels.get(class).map_or("null", String::as_str);
                text.push_str(&format!("{xref} > {}{label} ; {}\n", to.label_prefix, iri_identifier(class)));
            }
        }
        let file = Path::new(&to.folder).join(format!("{}2go", database.to_lowercase()));
        std::fs::write(&file, text).with_context(|| format!("owltools: writing {}", file.display()))?;
    }
    Ok(())
}

/// `--verify-changes -p FILE [-o REPORT] [--id-prefix-filter PREFIX]
/// [--check-missing-labels]`: whether every class identifier of the previous version is
/// still that of a class, obsolete or not, or an alternative one, and so for its
/// alternative and its obsolete identifiers; and with `labels`, whether what a class
/// that was merged away was called is still a name of the class it went into. The
/// report has a line for each that is missing; there is none where nothing is.
pub(crate) fn verify_changes(
    models: &[&Model],
    previous: &Model,
    prefix: Option<&str>,
    labels: bool,
    report: Option<&str>,
) -> Result<bool> {
    let (now, before) = (Terms::of(models), Terms::of(&[previous]));
    // The identifiers of the classes there are, of the obsolete ones, and the
    // alternative ones.
    let ids = |terms: &Terms| {
        let (mut valid, mut obsolete, mut alternative) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for (id, iri) in terms.classes.iter().filter(|(id, _)| prefix.is_none_or(|prefix| id.starts_with(prefix))) {
            if matches!(iri.as_str(), "http://www.w3.org/2002/07/owl#Thing" | "http://www.w3.org/2002/07/owl#Nothing") {
                continue;
            }
            alternative.extend(terms.values(iri, Terms::ALT_ID).cloned());
            let of = if terms.obsolete.contains(iri) { &mut obsolete } else { &mut valid };
            of.insert(id.clone());
        }
        (valid, obsolete, alternative)
    };
    let (valid, obsolete, alternative) = ids(&now);
    let (was_valid, was_obsolete, was_alternative) = ids(&before);
    let mut lines = String::new();
    for id in was_valid.iter().filter(|id| ![&valid, &obsolete, &alternative].iter().any(|now| now.contains(*id))) {
        lines.push_str(&format!("MISSING-ID\t{id}\n"));
    }
    for id in was_alternative.difference(&alternative) {
        lines.push_str(&format!("MISSING-ALT_ID\t{id}\n"));
    }
    for id in was_obsolete.iter().filter(|id| !obsolete.contains(*id) && !valid.contains(*id)) {
        lines.push_str(&format!("MISSING-OBSOLETE_ID\t{id}\n"));
    }
    if labels {
        let merged = now.by_alt_id();
        let mut missing: Vec<(&String, &String)> = Vec::new();
        for id in was_valid.intersection(&alternative) {
            let (Some(into), Some(was)) = (merged.get(id), before.labels.get(&before.classes[id])) else { continue };
            let Some(is) = now.labels.get(*into) else { continue };
            let is_name = Terms::SYNONYMS.into_iter().any(|kind| now.values(into, kind).any(|name| name == was));
            if is != was && !is_name {
                missing.push((id, was));
            }
        }
        let hashes: Vec<i32> = missing.iter().map(|(id, _)| crate::owlapi_hash::java_string_hash(id)).collect();
        for at in crate::owlapi_hash::hashset_order(&hashes) {
            lines.push_str(&format!("MISSING-LABEL\t{}\t{}\n", missing[at].1, missing[at].0));
        }
    }
    if let Some(report) = report {
        match lines.is_empty() {
            true if !Path::new(report).exists() => {}
            true => std::fs::remove_file(report).with_context(|| format!("owltools: removing {report}"))?,
            false => std::fs::write(report, &lines).with_context(|| format!("owltools: writing {report}"))?,
        }
    }
    if !lines.is_empty() {
        eprint!("owltools --verify-changes: the verification failed\n{lines}");
    }
    Ok(lines.is_empty())
}
