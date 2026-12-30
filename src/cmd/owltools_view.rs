//! `owltools --build-property-view-ontology` (`--bpvo`): the view of an ontology over one
//! object property.
//!
//! The view over `P` has, for every class `C` of the ontology, a class that stands for
//! `P some C`, called by `C`'s identifier and `P`'s (`UBERON_0000955-BFO-0000050`) and
//! labelled with `C`'s label between a prefix and a suffix (`brain part`). What the view
//! says of them is what a reasoner finds: which are equivalent, and which are directly
//! below which.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::Result;
use horned_owl::model::{
    Annotation, AnnotationAssertion, AnnotationValue, Class, ClassAssertion, ClassExpression as CE, Component,
    DeclareClass, EquivalentClasses, Individual, Literal, MutableOntology as _, ObjectPropertyExpression as OPE,
    SubClassOf, SubObjectPropertyExpression,
};

use crate::model::{Model, Str};

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
/// The IRI of the view before a reasoner has worked on it.
const ASSERTED_VIEW: &str = "http://x.org/assertedViewOntology";

/// The options of `--bpvo`.
pub(crate) struct Options {
    /// `-p PROPERTY`, by its label, its identifier or its IRI.
    pub property: Option<String>,
    /// `-r NAME`, or what an operation before it named.
    pub reasoner: String,
    /// `--no-reasoner`: the view is the one no reasoner has worked on.
    pub unreasoned: bool,
    /// `--prefix STR` and `--suffix STR`: what a label has before and after it.
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    /// `--filter-unused`: only what something of the support ontology is under.
    pub filter_unused: bool,
    /// `--view-iri IRI`.
    pub iri: String,
    /// `--avfile FILE`: where the view no reasoner has worked on is written.
    pub asserted_file: Option<String>,
    /// `-o FILE`: where the view is written.
    pub output: Option<String>,
    /// `--replace`: the view is the ontology from here on.
    pub replace: bool,
}

impl Options {
    /// The options `args` gives, from after `--bpvo`, and how many arguments they are.
    /// They end at the first argument that is none of them. `reasoner` is the one named
    /// before.
    ///
    /// `-o FILE` is an option of the view, which takes no format: `-o -f ttl x.ttl` right
    /// after them writes the view to a file called `-f`, so it is refused. `--reflexive`
    /// is taken and says nothing: the view is the same with it and without it.
    pub fn read(args: &[String], reasoner: &str) -> Result<(Options, usize)> {
        use anyhow::Context;
        let mut read = Options {
            property: None,
            reasoner: reasoner.to_string(),
            unreasoned: false,
            prefix: None,
            suffix: None,
            filter_unused: false,
            iri: "http://example.org/".to_string(),
            asserted_file: None,
            output: None,
            replace: false,
        };
        let mut i = 0;
        while let Some(option) = args.get(i) {
            let mut value = || {
                i += 1;
                args.get(i).cloned().with_context(|| format!("owltools --bpvo: nothing follows {option}"))
            };
            match option.as_str() {
                "-p" => read.property = Some(value()?),
                "-r" => read.reasoner = value()?,
                "--no-reasoner" => read.unreasoned = true,
                "--prefix" => read.prefix = Some(value()?),
                "--suffix" => read.suffix = Some(value()?),
                "--view-iri" => read.iri = value()?,
                "--avfile" => read.asserted_file = Some(value()?),
                "-o" => read.output = Some(value()?),
                "--filter-unused" => read.filter_unused = true,
                "--reflexive" => {}
                "--replace" => read.replace = true,
                _ => break,
            }
            i += 1;
        }
        if let Some(file) = read.output.iter().chain(&read.asserted_file).find(|file| file.starts_with('-')) {
            anyhow::bail!(
                "owltools --bpvo: `{file}` is no name of a file. `-o` right after the options of the view is one of \
                 them and takes a file alone"
            );
        }
        Ok((read, i))
    }
}

/// The views over a property: as it is made, and as a reasoner has worked it out.
pub(crate) struct Views {
    pub asserted: Model,
    /// `None` where no reasoner is to work on it.
    pub inferred: Option<Model>,
}

/// The view of `source`, which holds its own axioms alone, over the object property
/// `property`. `elements` is what else is classified under the view's classes, and
/// `imported` the classes of what `source` imports, none of which is the view's.
pub(crate) fn build(
    source: &Model,
    elements: Option<&Model>,
    imported: &HashSet<String>,
    property: &str,
    options: &Options,
) -> Result<Views> {
    let (asserted, root) = asserted_view(source, elements, property, options);
    if options.unreasoned {
        return Ok(Views { asserted, inferred: None });
    }
    let found = Classified::by(&options.reasoner, &asserted)?;
    let mut own = classes_of(source);
    own.extend(imported.iter().cloned());
    let inferred = inferred_view(&asserted, &found, &root, &own, elements, options);
    Ok(Views { asserted, inferred: Some(inferred) })
}

/// The view with no reasoner's work in it, and the class in it that stands for
/// `property some owl:Thing`: the axioms of `source` and of `elements`, and for each class
/// of `source` its class of the view, equivalent to the restriction it stands for. Where a
/// chain of properties makes `property`, that class is below the chain as well.
fn asserted_view(source: &Model, elements: Option<&Model>, property: &str, options: &Options) -> (Model, String) {
    let mut ont = crate::model::Onto::new();
    for ac in [Some(source), elements].into_iter().flatten().flat_map(|model| model.ont.iter()) {
        if !matches!(
            ac.component,
            Component::OntologyID(_) | Component::DocIRI(_) | Component::Import(_) | Component::OntologyAnnotation(_)
        ) {
            ont.insert(ac.clone());
        }
    }
    let b = &source.build;
    let labels = crate::cmd::owltools_ops::owltools_labels(source);
    let chains = chains_of(source, property);
    let affix = |affix: &Option<String>| affix.clone().unwrap_or_else(|| "null".to_string());
    let (prefix, suffix) = (affix(&options.prefix), affix(&options.suffix));
    let some = |p: OPE<Str>, filler: CE<Str>| CE::ObjectSomeValuesFrom { ope: p, bce: Box::new(filler) };

    let mut classes = classes_of(source);
    classes.insert(OWL_THING.to_string());
    for class in &classes {
        let viewed = view_class(class, property);
        let label = labels.get(class).cloned().unwrap_or_else(|| name_of(class));
        ont.insert(label_of(b, &viewed, format!("{prefix}{label}{suffix}")));
        let (viewed, class) = (CE::Class(b.class(viewed)), CE::Class(b.class(class.as_str())));
        let restriction = some(OPE::ObjectProperty(b.object_property(property)), class.clone());
        ont.insert(Component::EquivalentClasses(EquivalentClasses(vec![viewed.clone(), restriction])));
        for chain in &chains {
            let sup = chain.iter().rev().fold(class.clone(), |filler, p| some(p.clone(), filler));
            ont.insert(Component::SubClassOf(SubClassOf { sub: viewed.clone(), sup }));
        }
    }
    (new_ontology(ont, ASSERTED_VIEW), view_class(OWL_THING, property))
}

/// The view as `found` has it: each class below the view's root `root` that is none of
/// `own`, with its label, the classes it is equivalent to and those it is directly below;
/// and, where `elements` has individuals, the classes of the view each is directly of.
fn inferred_view(
    asserted: &Model,
    found: &Classified,
    root: &str,
    own: &HashSet<String>,
    elements: Option<&Model>,
    options: &Options,
) -> Model {
    let mut viewed: BTreeSet<String> = found.below(root).into_iter().filter(|class| !own.contains(class)).collect();
    let individuals: HashSet<String> = elements.map(individuals_of).unwrap_or_default();
    let mut types: BTreeMap<&str, &Vec<String>> = Default::default();
    if !individuals.is_empty() {
        types = found.types.iter().map(|(i, classes)| (i.as_str(), classes)).collect();
    }
    if options.filter_unused {
        types.retain(|i, _| individuals.contains(*i));
        let mut used: HashSet<String> = elements.map(classes_of).unwrap_or_default();
        used.extend(used.iter().flat_map(|class| found.above(class)).collect::<Vec<_>>());
        for class in types.values().copied().flatten() {
            used.insert(class.clone());
            used.extend(found.above(class));
        }
        viewed.retain(|class| used.contains(class));
    }

    let b = &asserted.build;
    let class = |iri: &str| CE::Class(b.class(iri));
    let labels = crate::cmd::owltools_ops::owltools_labels(asserted);
    let mut ont = crate::model::Onto::new();
    for iri in &viewed {
        ont.insert(Component::DeclareClass(DeclareClass(Class(b.iri(iri.as_str())))));
        if let Some(label) = labels.get(iri) {
            ont.insert(label_of(b, iri, label.clone()));
        }
        for other in found.equivalents(iri).filter(|other| iri < *other && viewed.contains(*other)) {
            ont.insert(Component::EquivalentClasses(EquivalentClasses(vec![class(iri), class(other)])));
        }
        for sup in found.directly_above(iri).filter(|sup| viewed.contains(*sup)) {
            ont.insert(Component::SubClassOf(SubClassOf { sub: class(iri), sup: class(sup) }));
        }
    }
    for (i, classes) in types {
        for ty in classes.iter().filter(|ty| viewed.contains(*ty)) {
            let i = Individual::Named(b.named_individual(i));
            ont.insert(Component::ClassAssertion(ClassAssertion { ce: class(ty), i }));
        }
    }
    new_ontology(ont, &options.iri)
}

/// The classes of an ontology and the types of its individuals, as a reasoner has them.
struct Classified {
    /// Every class and those directly above it, none of them equivalent to it. A class
    /// with no members is in none.
    up: HashMap<String, Vec<String>>,
    /// The same, from above.
    down: HashMap<String, Vec<String>>,
    equivalent: HashMap<String, Vec<String>>,
    /// The classes with no members, and those directly above them: the ones with members
    /// that nothing with members is below.
    empty: BTreeSet<String>,
    lowest: Vec<String>,
    /// Every class with members.
    held: Vec<String>,
    /// The most specific classes of each individual.
    types: BTreeMap<String, Vec<String>>,
}

impl Classified {
    fn by(reasoner: &str, model: &Model) -> Result<Classified> {
        let has_individuals = !individuals_of(model).is_empty();
        let (consistent, empty, direct, equivalent, types) = match reasoner {
            "elk" | "welk" => {
                let found = crate::reason::Reasoner::classify(model);
                let consistent = found.is_consistent();
                (
                    consistent,
                    found.unsatisfiable(),
                    found.direct_subsumptions(),
                    found.equivalent_class_pairs(),
                    if consistent && has_individuals { found.class_assertions() } else { Vec::new() },
                )
            }
            "hermit" => {
                let found = crate::reason::DlReasoner::classify(model);
                let consistent = found.try_consistent().map_err(|e| anyhow::anyhow!("owltools --bpvo: {e}"))?;
                if consistent {
                    found.try_classify().map_err(|e| anyhow::anyhow!("owltools --bpvo: {e}"))?;
                    (
                        true,
                        found.unsatisfiable(),
                        found.direct_subsumptions(),
                        found.equivalent_class_pairs(),
                        if has_individuals { found.class_assertions() } else { Vec::new() },
                    )
                } else {
                    (false, Vec::new(), Vec::new(), Vec::new(), Vec::new())
                }
            }
            other => anyhow::bail!("owltools --bpvo: `{other}` is no reasoner a view is worked out with (elk, hermit)"),
        };
        if !consistent {
            anyhow::bail!("owltools --bpvo: the ontology is inconsistent, so no class of it has members");
        }
        let empty: BTreeSet<String> = empty.into_iter().collect();
        let mut same: HashMap<String, Vec<String>> = HashMap::new();
        for (a, b) in equivalent.into_iter().filter(|(a, b)| !empty.contains(a) && !empty.contains(b)) {
            same.entry(a.clone()).or_default().push(b.clone());
            same.entry(b).or_default().push(a);
        }
        for class in &empty {
            same.insert(class.clone(), empty.iter().filter(|other| *other != class).cloned().collect());
        }
        let (mut up, mut down): (HashMap<String, Vec<String>>, HashMap<String, Vec<String>>) = Default::default();
        for (sub, sup) in direct {
            if same.get(&sub).is_some_and(|same| same.contains(&sup)) {
                continue;
            }
            up.entry(sub.clone()).or_default().push(sup.clone());
            down.entry(sup).or_default().push(sub);
        }
        let held: Vec<String> = classes_of(model)
            .into_iter()
            .filter(|class| !empty.contains(class) && class != OWL_THING && !class.ends_with("owl#Nothing"))
            .collect();
        let lowest = held.iter().filter(|class| !down.contains_key(*class)).cloned().collect();
        let mut by_individual: BTreeMap<String, Vec<String>> = Default::default();
        for (i, class) in types {
            by_individual.entry(i).or_default().push(class);
        }
        Ok(Classified { up, down, equivalent: same, empty, lowest, held, types: by_individual })
    }

    fn equivalents(&self, class: &str) -> impl Iterator<Item = &String> {
        self.equivalent.get(class).into_iter().flatten()
    }

    fn directly_above(&self, class: &str) -> impl Iterator<Item = &String> {
        match self.empty.contains(class) {
            true => Some(&self.lowest),
            false => self.up.get(class),
        }
        .into_iter()
        .flatten()
    }

    /// Every class above `class` and not equivalent to it.
    fn above(&self, class: &str) -> Vec<String> {
        match self.empty.contains(class) {
            true => self.held.clone(),
            false => reached(&self.up, class),
        }
    }

    /// Every class below `class` and not equivalent to it, those with no members among
    /// them.
    fn below(&self, class: &str) -> Vec<String> {
        if self.empty.contains(class) {
            return Vec::new();
        }
        let mut below = reached(&self.down, class);
        below.extend(self.empty.iter().cloned());
        below
    }
}

/// Every class `edges` leads to from `class`.
fn reached(edges: &HashMap<String, Vec<String>>, class: &str) -> Vec<String> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut waiting = vec![class];
    while let Some(at) = waiting.pop() {
        for next in edges.get(at).into_iter().flatten() {
            if seen.insert(next) {
                waiting.push(next);
            }
        }
    }
    seen.into_iter().map(str::to_string).collect()
}

/// The chains of properties that make `property` in `model`, and those they are made of
/// in turn. A chain that has `property` in it is not taken further.
fn chains_of(model: &Model, property: &str) -> BTreeSet<Vec<OPE<Str>>> {
    let stated: Vec<(&str, &Vec<OPE<Str>>)> = model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::SubObjectPropertyOf(a) => match (&a.sub, &a.sup) {
                (SubObjectPropertyExpression::ObjectPropertyChain(chain), OPE::ObjectProperty(p)) => {
                    Some((p.0.as_ref(), chain))
                }
                _ => None,
            },
            _ => None,
        })
        .collect();
    /// The chains that make `property`, where those of each of `open` are being asked for.
    fn of(stated: &[(&str, &Vec<OPE<Str>>)], property: &str, open: &mut Vec<String>) -> BTreeSet<Vec<OPE<Str>>> {
        let mut chains = BTreeSet::new();
        if open.iter().any(|p| p == property) {
            return chains;
        }
        open.push(property.to_string());
        for (_, chain) in stated.iter().filter(|(made, _)| *made == property) {
            chains.insert((*chain).clone());
            if chain.iter().any(|p| matches!(p, OPE::ObjectProperty(p) if &*p.0 == property)) {
                continue;
            }
            // Every way to put a chain that makes it in the place of each property.
            let mut ways: Vec<Vec<OPE<Str>>> = vec![Vec::new()];
            for p in chain.iter() {
                let made_of = match p {
                    OPE::ObjectProperty(p) => of(stated, &p.0, open),
                    OPE::InverseObjectProperty(_) => BTreeSet::new(),
                };
                let made_of = if made_of.is_empty() { BTreeSet::from([vec![p.clone()]]) } else { made_of };
                ways = ways.iter().flat_map(|way| made_of.iter().map(move |part| [&way[..], &part[..]].concat())).collect();
            }
            chains.extend(ways);
        }
        open.pop();
        chains
    }
    of(&stated, property, &mut Vec::new())
}

/// The IRI of the class of the view over `property` that stands for `class`:
/// `UBERON:0000955` and `BFO:0000050` give `obo:UBERON_0000955-BFO-0000050`.
fn view_class(class: &str, property: &str) -> String {
    let class = crate::io::obo::iri_identifier(class).replace(':', "_");
    let property = crate::io::obo::iri_identifier(property).replace(['_', ':'], "-");
    format!("http://purl.obolibrary.org/obo/{class}-{property}")
}

/// What a class with no label is called: the name its IRI ends in.
fn name_of(iri: &str) -> String {
    crate::owlapi_hash::iri_split(iri).1.to_string()
}

fn label_of(b: &horned_owl::model::Build<Str>, iri: &str, label: String) -> Component<Str> {
    Component::AnnotationAssertion(AnnotationAssertion {
        subject: b.iri(iri).into(),
        ann: Annotation {
            ap: b.annotation_property(RDFS_LABEL),
            av: AnnotationValue::Literal(Literal::Datatype { literal: label, datatype_iri: b.iri(XSD_STRING) }),
            ann: Default::default(),
        },
    })
}

/// The ontology `iri` with the axioms `ont`.
fn new_ontology(ont: crate::model::Onto, iri: &str) -> Model {
    let mut model = Model::from_parts(ont, Default::default());
    model.new_document_format();
    crate::cmd::owltools_ops::set_ontology_id(&mut model, iri, None);
    model
}

/// The classes `model` names.
pub(crate) fn classes_of(model: &Model) -> HashSet<String> {
    entities_of(model, crate::sig::kind::CLASS)
}

fn individuals_of(model: &Model) -> HashSet<String> {
    entities_of(model, crate::sig::kind::NAMED_INDIVIDUAL)
}

fn entities_of(model: &Model, kind: u8) -> HashSet<String> {
    let entities = model.ont.iter().flat_map(|ac| crate::sig::typed_signature(&ac.component));
    entities.filter(|(k, _)| *k == kind).map(|(_, iri)| iri).collect()
}
