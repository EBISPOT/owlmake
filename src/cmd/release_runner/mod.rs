//! `ontology-release-runner`: a whole ontology release from one command.
//!
//! The command reads one ontology with its imports, reasons over it, and writes
//! up to four variants of it into `--outdir`, each as RDF/XML, OWL/XML, OBO and
//! OBO graphs:
//!
//!  * **non-classified** (`--asserted`, `<id>-non-classified.*`): the ontology as
//!    it was read.
//!  * **main** (`<id>.*`): with each restriction of a definition asserted as a
//!    superclass, each inferred direct named superclass asserted, and each
//!    asserted named superclass that another one implies taken out. Definitions
//!    stay.
//!  * **relaxed** (`--relaxed`, `<id>-relaxed.*`): main, without equivalence
//!    axioms.
//!  * **simple** (`--simple`, `<id>-simple.*`): relaxed, without its imports,
//!    holding only what is about the classes of the ontology's own id space, and
//!    no axiom annotation OBO has no tag for.
//!
//! Beside each variant stands a table of counts ([`metadata`]), and beside the
//! release what the reasoner found (`<id>-reasoner-report.txt`). Unless
//! `--no-subsets` is given, every subset the ontology uses is written as an
//! ontology of its own under `subsets/`.
//!
//! The files are written to `<outdir>/staging` first and reach their places, and
//! `<outdir>/releases/<version>`, once every one of them is written ([`outdir`]),
//! so a run that stops leaves the release before it as it was.

mod graph;
mod metadata;
mod options;
mod outdir;
mod reasoning;
mod render;
mod subset;

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use anyhow::{bail, Context, Result};
use horned_owl::model::{AnnotatedComponent, AnnotationSubject, ClassExpression as CE, Component, MutableOntology};

use crate::io::entities::Kind;
use crate::io::Format;
use crate::model::{Model, Str};
use options::Options;
use outdir::Outdir;
use render::{obo_id, Names};

type Axiom = AnnotatedComponent<Str>;

const OBO: &str = "http://purl.obolibrary.org/obo/";
const OIO: &str = "http://www.geneontology.org/formats/oboInOwl#";
const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";
const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";

/// The command's name, which a recipe, a script or a launcher starts it by.
pub(crate) const NAME: &str = "ontology-release-runner";

/// What `args`, the arguments of an `ontology-release-runner` command, ask for
/// that owlmake does not implement: each option as the command line has it.
pub(crate) fn unread(args: &[String]) -> Vec<String> {
    options::CommandLine::read(args).unread
}

/// The command line, given to this binary as `ontology-release-runner …`.
pub fn main(args: &[String]) -> i32 {
    // An OBO file of a release has frames for classes and properties alone, and
    // what it states of an individual stands among its `owl-axioms`.
    crate::io::obo::set_instance_frames(false);
    match Options::parse(args).and_then(|o| crate::io::obo::reading_456(|| run(&o))) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("ontology-release-runner: {e:#}");
            255
        }
    }
}

/// An ontology being released.
struct Release<'o> {
    options: &'o Options,
    out: &'o Outdir,
    /// The ontology itself, without what it imports.
    root: Model,
    /// Every ontology it imports, directly or not. They are read with it and
    /// reasoned with, and a graph is written of each, also once the simple
    /// variant imports nothing.
    imports: Vec<Model>,
    /// The ontology's id: its IRI without the OBO namespace and `.owl`.
    id: String,
    version: String,
}

fn run(options: &Options) -> Result<()> {
    let out = Outdir::open(&options.outdir, options.allow_overwrite, options.ignore_lock)?;
    let result = Release::read(options, &out).and_then(Release::write_all);
    out.unlock();
    result
}

impl<'o> Release<'o> {
    fn read(options: &'o Options, out: &'o Outdir) -> Result<Release<'o>> {
        let (mut root, imports) = read(options)?;
        let (iri, version_iri) = crate::cmd::annotate::ontology_iris(&root);
        let iri = iri.context("the ontology has no IRI, and a release is named by it")?;
        let id = ontology_id(&iri);
        let version = match version_iri {
            Some(v) => version_of(&v).unwrap_or(v),
            None => {
                let today = crate::plan::today();
                name(&mut root, None, &format!("{OBO}{id}/releases/{today}/{id}.owl"))?;
                today
            }
        };
        Ok(Release { options, out, root, imports, id, version })
    }

    fn write_all(mut self) -> Result<()> {
        self.check()?;
        if self.options.asserted {
            self.save_variant("non-classified")?;
        }
        if let Some(reasoner) = self.options.reasoner {
            self.reason(reasoner)?;
        }
        self.save(&self.root, &self.id, false)?;
        if self.options.subsets {
            for (subset, classes) in self.subsets() {
                let name = format!("subsets/{subset}");
                let ontology = self.subset(&classes, &format!("{OBO}{}/{name}.owl", self.id))?;
                self.save(&ontology, &name, true)?;
            }
        }
        if self.options.relaxed {
            self.drop_definitions();
            self.save_variant("relaxed")?;
        }
        if self.options.simple {
            self.simplify();
            self.save_variant("simple")?;
        }
        self.out.commit(self.options.release_folder.then_some(self.version.as_str()))
    }

    /// The ontology and all it imports as one.
    fn closure(&self) -> Model {
        let mut all = self.root.clone();
        for import in &self.imports {
            for ac in import.ont.iter().filter(|ac| is_axiom(&ac.component)) {
                all.ont.insert(ac.clone());
            }
        }
        all
    }

    fn all(&self) -> impl Iterator<Item = &Model> {
        std::iter::once(&self.root).chain(&self.imports)
    }

    /// Refuse an ontology whose definitions cannot stand: a class defined by
    /// itself, or an obsolete class in what is stated about one that is not.
    fn check(&self) -> Result<()> {
        let names = Names::of(&self.closure());
        let mut found: Vec<String> = Vec::new();
        for ac in self.root.ont.iter() {
            let Component::EquivalentClasses(eq) = &ac.component else { continue };
            for class in named_members(&eq.0) {
                let own = |ce: &&CE<Str>| {
                    !matches!(ce, CE::Class(_)) && class_signature(ce).contains(class)
                };
                for _ in eq.0.iter().filter(own) {
                    found.push(format!("class {} is part of its own definition: {}", names.id(class), names.axiom(ac)));
                }
            }
        }
        let obsolete: HashSet<&str> = self
            .all()
            .flat_map(|m| m.ont.iter())
            .filter_map(|ac| match &ac.component {
                Component::AnnotationAssertion(aa)
                    if aa.ann.ap.0.as_ref() == OWL_DEPRECATED && crate::model::asserts_deprecated(&aa.ann.av) =>
                {
                    match &aa.subject {
                        AnnotationSubject::IRI(i) => Some(i.as_ref()),
                        AnnotationSubject::AnonymousIndividual(_) => None,
                    }
                }
                _ => None,
            })
            .collect();
        for ac in self.all().flat_map(|m| m.ont.iter()) {
            for class in about(&ac.component) {
                if obsolete.contains(class) || class == OWL_THING || class == OWL_NOTHING {
                    continue;
                }
                for part in axiom_classes(&ac.component).iter().filter(|c| obsolete.contains(c.as_str())) {
                    found.push(format!("obsolete class {} in {}", names.entity(part), names.axiom(ac)));
                }
            }
        }
        if found.is_empty() {
            return Ok(());
        }
        found.sort();
        let finding = format!("the check of {} found {} error(s):\n{}", self.id, found.len(), found.join("\n"));
        if self.options.force {
            eprintln!("ontology-release-runner: {finding}\nand --force releases it all the same");
            return Ok(());
        }
        bail!(finding)
    }

    /// Take out every equivalence axiom.
    fn drop_definitions(&mut self) {
        self.remove(|ac| matches!(ac.component, Component::EquivalentClasses(_)));
    }

    /// Take out of the ontology itself every axiom `doomed` holds of.
    fn remove(&mut self, doomed: impl Fn(&Axiom) -> bool) {
        let gone: Vec<Axiom> = self.root.ont.iter().filter(|ac| doomed(ac)).cloned().collect();
        for ac in &gone {
            self.root.ont.remove(ac);
        }
    }

    /// Make the ontology the simple variant of itself.
    fn simplify(&mut self) {
        self.remove(|ac| matches!(ac.component, Component::Import(_)));
        self.root.import_order.clear();
        self.root.imports_closure = None;
        let spaces = if self.options.prefixes.is_empty() {
            BTreeSet::from([self.id.to_lowercase()])
        } else {
            self.options.prefixes.clone()
        };
        let classes: BTreeSet<String> = crate::io::entities::signature(&self.root)
            .into_iter()
            .filter(|(k, _)| *k == Kind::Class)
            .map(|(_, iri)| iri)
            .collect();
        let foreign: HashSet<String> = classes.iter().filter(|c| !spaces.contains(&id_space(c))).cloned().collect();
        if foreign.len() == classes.len() {
            eprintln!(
                "ontology-release-runner: no class is in the id space {}, so the simple ontology holds every class",
                spaces.into_iter().collect::<Vec<_>>().join(", ")
            );
        } else {
            self.remove(|ac| match &ac.component {
                Component::AnnotationAssertion(aa) => {
                    matches!(&aa.subject, AnnotationSubject::IRI(i) if foreign.contains(i.as_ref()))
                }
                c => about(c).iter().any(|class| foreign.contains(*class)),
            });
            drop_dangling(&mut self.root);
        }
        self.drop_definitions();
        drop_dangling(&mut self.root);
        let annotated: Vec<Axiom> = self.root.ont.iter().filter(|ac| !ac.ann.is_empty()).cloned().collect();
        for ac in annotated {
            let kept: BTreeSet<_> = ac.ann.iter().filter(|a| has_obo_tag(a.ap.0.as_ref())).cloned().collect();
            if kept.len() < ac.ann.len() {
                self.root.ont.remove(&ac);
                self.root.ont.insert(AnnotatedComponent { component: ac.component, ann: kept });
            }
        }
    }

    /// Write the ontology as it now is as the variant `variant` of the release.
    fn save_variant(&self, variant: &str) -> Result<()> {
        self.save(&self.root, &format!("{}-{variant}", self.id), true)
    }

    /// Write `ontology` in every format as `file`, with the table of counts of
    /// the ontology being released. With `renamed`, the two OWL documents carry
    /// an ontology and a version IRI made of `file`; the others carry the
    /// ontology's own all the same.
    fn save(&self, ontology: &Model, file: &str, renamed: bool) -> Result<()> {
        let mut owl = ontology.clone();
        if renamed {
            let (id, version) = (&self.id, &self.version);
            name(&mut owl, Some(&format!("{OBO}{id}/{file}.owl")), &format!("{OBO}{id}/{version}/{file}.owl"))?;
        }
        // Each document is written with a prefix map of its own and not the one
        // of the file the ontology was read from, and repeats a class
        // expression wherever it stands.
        owl.new_document_format();
        owl.owlapi_456 = true;
        for (format, name) in [(Format::RdfXml, "owl"), (Format::OwlXml, "owx")] {
            if self.options.writes(name) {
                crate::io::save_as(&mut owl, &self.out.staged(&format!("{file}.{name}"))?, format)?;
            }
        }
        if self.options.writes("obo") {
            let mut obo = ontology.clone();
            obo.new_document_format();
            obo.owlapi_456 = true;
            crate::io::save_as(&mut obo, &self.out.staged(&format!("{file}.obo"))?, Format::Obo)?;
        }
        if self.options.writes("json") {
            let path = self.out.staged(&format!("{file}.json"))?;
            // A subset is an ontology of its own, which imports nothing.
            let imports: &[Model] = if std::ptr::eq(ontology, &self.root) { &self.imports } else { &[] };
            let made = std::fs::File::create(&path)
                .map(std::io::BufWriter::new)
                .and_then(|mut w| graph::write(ontology, imports, &mut w))
                .with_context(|| format!("writing {}", path.display()))?;
            if !made {
                eprintln!("ontology-release-runner: {file}.json is empty: an axiom of the ontology fits no OBO graph");
            }
        }
        if self.options.writes("metadata") {
            let table = metadata::table(&self.root, &self.imports, &Names::of(&self.closure()));
            let path = self.out.staged(&format!("{file}-metadata.txt"))?;
            std::fs::write(&path, table).with_context(|| format!("writing {}", path.display()))?;
        }
        Ok(())
    }
}

/// The ontology a run names and every ontology it imports. An import is read
/// where `--catalog-xml` maps it and from its own IRI where nothing does: a
/// catalog beside the ontology is not one the run names.
fn read(options: &Options) -> Result<(Model, Vec<Model>)> {
    use crate::io::{anon_counter, set_anon_counter};
    let input = options.input.as_str();
    let fetched = ["http:", "https:"].iter().any(|scheme| input.starts_with(scheme));
    let path = crate::io::file_iri_path(input).unwrap_or_else(|| input.into());
    let read_root = || {
        let none = Default::default();
        crate::io::imports::through(&none, || match fetched {
            true => crate::io::load_iri(input, None),
            false => crate::io::load(&path),
        })
    };
    let first = anon_counter();
    let mut root = read_root()?;
    let catalog = match &options.catalog {
        Some(c) => crate::cmd::parse_catalog(c).with_context(|| format!("reading catalog {}", c.display()))?,
        None => Default::default(),
    };
    let rule =
        |iri: &str| Ok(crate::cmd::catalog_resolve(&catalog, iri).or_else(|| crate::io::file_iri_path(iri)));
    let mut documents = Vec::new();
    let mut imports = Vec::new();
    let own = anon_counter();
    crate::cmd::for_each_import(crate::cmd::imports_of(&root), &rule, |source, imported, _| {
        documents.push(source);
        imports.push(imported);
        Ok(())
    })?;
    // The ontology's blank nodes are numbered after those of what it imports,
    // which it names ahead of everything it states.
    let imported = anon_counter() - own;
    if imported > 0 && root.ont.iter().any(|ac| !crate::io::genid::referenced_anonymous(ac).is_empty()) {
        set_anon_counter(first + imported);
        root = read_root()?;
    }
    if !fetched && matches!(crate::io::format_of(&path)?, Format::Functional | Format::Obo) {
        order_rule_atoms(&mut root);
    }
    for (source, imported) in documents.into_iter().zip(&imports) {
        root.imports_closure.get_or_insert_with(Default::default).add(source, imported);
    }
    Ok((root, imports))
}

/// Put the atoms of each rule's body and head in the order a release writes
/// them: that of the hash table a document in functional syntax is read with.
/// The axioms an OBO document holds in functional syntax are read as one; the
/// other formats keep the order the document has them in.
fn order_rule_atoms(model: &mut Model) {
    use horned_owl::model::{Atom, Rule};
    let order = model.natural_order();
    let ordered = |atoms: &[Atom<Str>]| -> Vec<Atom<Str>> {
        let hashes: Vec<i32> = atoms.iter().map(|a| crate::owlapi_hash::swrl_atom_hash(a, order)).collect();
        crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|i| atoms[i].clone()).collect()
    };
    let rules: Vec<Axiom> =
        model.ont.iter().filter(|ac| matches!(ac.component, Component::Rule(_))).cloned().collect();
    for ac in rules {
        model.ont.remove(&ac);
        if let Component::Rule(rule) = &ac.component {
            let rule = Rule { body: ordered(&rule.body), head: ordered(&rule.head) };
            model.ont.insert(AnnotatedComponent { component: Component::Rule(rule), ann: ac.ann });
        }
    }
}

/// The id of the ontology `iri`: `wbbt` for `…/obo/wbbt.owl` and for
/// `…/obo/wbbt.obo.owl`, and an IRI outside the OBO namespace as it stands.
fn ontology_id(iri: &str) -> String {
    let id = match iri.strip_prefix(OBO) {
        Some(rest) => rest.strip_suffix(".owl").unwrap_or(rest),
        None => iri,
    };
    id.strip_suffix(".obo").unwrap_or(id).to_string()
}

/// The version a version IRI names: what stands between the ontology's own
/// folder and the file, `2018-10-19` in `…/obo/wbbt/2018-10-19/wbbt.owl`.
fn version_of(version_iri: &str) -> Option<String> {
    use std::sync::LazyLock;
    static VERSION: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^http://purl.obolibrary.org/obo/[^ \t\n\x0B\f\r]+/(.+)/[^ \t\n\x0B\f\r]+\.owl$").unwrap());
    VERSION.captures(version_iri).map(|c| c[1].to_string())
}

/// Give `ontology` a version IRI and, with one given, an ontology IRI.
fn name(ontology: &mut Model, iri: Option<&str>, version_iri: &str) -> Result<()> {
    let named = crate::cmd::annotate::annotate(std::mem::take(ontology), iri, Some(version_iri), &[], &[], false)?;
    *ontology = named;
    Ok(())
}

/// The id space of a class: what its id has before the first `:`, in lower case.
fn id_space(iri: &str) -> String {
    let id = obo_id(iri);
    id.split(':').next().unwrap_or(&id).to_lowercase()
}

fn is_axiom(c: &Component<Str>) -> bool {
    !matches!(
        c,
        Component::OntologyID(_) | Component::DocIRI(_) | Component::OntologyAnnotation(_) | Component::Import(_)
    )
}

fn named_members(members: &[CE<Str>]) -> Vec<&str> {
    members.iter().filter_map(|m| if let CE::Class(c) = m { Some(c.0.as_ref()) } else { None }).collect()
}

/// The named classes a class axiom is about: the subclass of a `SubClassOf`,
/// each member of an equivalence or a disjointness, the union a `DisjointUnion`
/// states. Any other axiom is about none.
fn about(c: &Component<Str>) -> Vec<&str> {
    match c {
        Component::SubClassOf(x) => named_members(std::slice::from_ref(&x.sub)),
        Component::EquivalentClasses(x) => named_members(&x.0),
        Component::DisjointClasses(x) => named_members(&x.0),
        Component::DisjointUnion(x) => vec![x.0 .0.as_ref()],
        _ => Vec::new(),
    }
}

/// The classes an axiom names.
fn axiom_classes(c: &Component<Str>) -> BTreeSet<String> {
    crate::sig::typed_signature(c)
        .into_iter()
        .filter(|(k, _)| *k == crate::sig::kind::CLASS)
        .map(|(_, iri)| iri)
        .collect()
}

/// The classes a class expression names.
fn class_signature(ce: &CE<Str>) -> BTreeSet<String> {
    axiom_classes(&Component::EquivalentClasses(horned_owl::model::EquivalentClasses(vec![ce.clone()])))
}

/// Take out every axiom that names a class, an individual or an object property
/// nothing in the ontology annotates.
fn drop_dangling(model: &mut Model) {
    use crate::sig::kind::{CLASS, NAMED_INDIVIDUAL, OBJECT_PROPERTY};
    let annotated: HashSet<&str> = model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) => match &aa.subject {
                AnnotationSubject::IRI(i) => Some(i.as_ref()),
                AnnotationSubject::AnonymousIndividual(_) => None,
            },
            _ => None,
        })
        .collect();
    let gone: Vec<Axiom> = model
        .ont
        .iter()
        .filter(|ac| {
            is_axiom(&ac.component)
                && crate::sig::typed_signature(&ac.component).iter().any(|(k, iri)| {
                    [CLASS, NAMED_INDIVIDUAL, OBJECT_PROPERTY].contains(k) && !annotated.contains(iri.as_str())
                })
        })
        .cloned()
        .collect();
    for ac in &gone {
        model.ont.remove(ac);
    }
}

/// Whether OBO has a tag for an annotation property. The simple variant's axioms
/// keep the annotations of these properties and no other.
fn has_obo_tag(iri: &str) -> bool {
    const IN_OBO: [&str; 5] = ["IAO_0000115", "IAO_0000424", "IAO_0000425", "IAO_0000427", "IAO_0100001"];
    const IN_OIO: [&str; 21] = [
        "NamespaceIdRule",
        "SubsetProperty",
        "SynonymTypeProperty",
        "consider",
        "hasBroadSynonym",
        "hasDbXref",
        "hasExactSynonym",
        "hasNarrowSynonym",
        "hasOBOFormatVersion",
        "hasOBONamespace",
        "hasRelatedSynonym",
        "hasScope",
        "inSubset",
        "logical-definition-view-relation",
        "shorthand",
        "treat-xrefs-as-equivalent",
        "treat-xrefs-as-genus-differentia",
        "treat-xrefs-as-has-subclass",
        "treat-xrefs-as-is_a",
        "treat-xrefs-as-relationship",
        "treat-xrefs-as-reverse-genus-differentia",
    ];
    const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
    iri == OWL_DEPRECATED
        || iri.strip_prefix(RDFS).is_some_and(|name| ["label", "comment"].contains(&name))
        || iri.strip_prefix(OBO).is_some_and(|name| IN_OBO.contains(&name))
        || iri.strip_prefix(OIO).is_some_and(|name| IN_OIO.contains(&name))
}
