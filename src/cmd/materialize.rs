//! `materialize` — assert the existential restrictions a class is entailed to
//! hold, so `C ⊑ ∃R.D` becomes an asserted axiom and a consumer that does no
//! reasoning still sees the relation.

use std::collections::HashSet;
use std::path::PathBuf;

use anyhow::Result;
use clap::Args as ClapArgs;
use horned_owl::model::{
    AnnotatedComponent, ClassExpression as CE, Component, MutableOntology, ObjectPropertyExpression as OPE, SubClassOf,
};

use crate::cmd::reason::ReasonerKind;
use crate::cmd::select;
use crate::emulation::Behaviour;
use crate::reason::Reasoner;

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(short, long)]
    pub format: Option<String>,
    /// Object properties to materialize over (IRIs/CURIEs, repeatable). If no
    /// properties are given, all properties are materialized.
    #[arg(short = 't', long)]
    pub term: Vec<String>,
    /// Load properties to materialize over from a file, one per line. Blank
    /// lines and `#` comments are ignored.
    #[arg(short = 'T', long = "term-file", value_name = "FILE")]
    pub term_file: Vec<PathBuf>,
    /// Reasoner the ontology is checked and classified with: `elk`, `hermit`,
    /// `jfact`, `whelk`, `structural`, or `owlmake` (the built-in EL reasoner
    /// with union-elimination).
    #[arg(short = 'r', long, default_value = "elk")]
    pub reasoner: String,
    /// Any value. Changes nothing: what materialize asserts is never annotated.
    #[arg(short = 'a', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub annotate_inferred_axioms: Option<bool>,
    /// Output a NEW ontology containing only the materialized axioms (`true` or
    /// `yes` in any case).
    #[arg(short = 'n', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub create_new_ontology: Option<bool>,
    /// Any value. Changes nothing: materialize removes no axiom.
    #[arg(short = 's', long, num_args = 1, default_missing_value = "true", value_parser = crate::cmd::parse_option_true)]
    pub remove_redundant_subclass_axioms: Option<bool>,

    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> anyhow::Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(
    piped: Option<crate::model::Model>,
    args: &Args,
) -> anyhow::Result<Option<crate::model::Model>> {
    // A reasoner name that is no reasoner fails before anything is loaded.
    let kind = ReasonerKind::parse_without_emr(&args.reasoner)?;
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;

    let props = properties(&model, &args.term, &args.term_file)?;

    let mut model = materialize_with(model, &props, kind, args.create_new_ontology.unwrap_or(false))?;
    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// The properties `--term` and `--term-file` ask for ([`select::collect_terms`]). None
/// asks for every object property, and so do terms none of which names an IRI.
pub(crate) fn properties(
    model: &crate::model::Model,
    terms: &[String],
    term_files: &[PathBuf],
) -> Result<HashSet<String>> {
    let named = select::collect_terms(model, terms, term_files)?;
    if named.is_empty() && !terms.is_empty() {
        status!("materialize: no --term names an IRI, so every object property is materialized");
    }
    Ok(named)
}

/// Check `model` with `kind`, then assert the direct superclass expressions
/// `kind` infers over `props` (all the ontology's object properties when
/// empty). An inconsistent ontology fails, as does one with an unsatisfiable
/// class or object property. With `create_new_ontology` they are asserted in an
/// ontology of their own, which has the IRI and the annotations of `model` and
/// none of its axioms ([`crate::cmd::reason::emptied`]).
///
/// The ontologies `model` imports are materialized before it, each as an ontology
/// of its own ([`materialize_imports`]).
pub fn materialize_with(
    mut model: crate::model::Model,
    props: &HashSet<String>,
    kind: ReasonerKind,
    create_new_ontology: bool,
) -> Result<crate::model::Model> {
    let _unions = crate::reason::el::eliminate_unions(kind == ReasonerKind::Owlmake);
    if kind == ReasonerKind::Owlmake {
        status!("materialize: using the built-in EL reasoner with union-elimination");
    }
    // What the ontology states and imports is materialized, so no closure that
    // outlives its imports.
    crate::cmd::end_outliving_closure(&mut model);
    let thrown_away = create_new_ontology && Behaviour::MaterializedIsThrownAway.is_reproduced();
    materialize_imports(&mut model, props, kind, thrown_away)?;
    if crate::cmd::reason::changed_to_classify(&model, kind.property_check(true), true) {
        model.mark_root_changed();
    }
    if let Some(superclasses) = superclasses(&model, props, kind, thrown_away)? {
        let (existential, named) = (superclasses.relations.len(), superclasses.named.len());
        if create_new_ontology {
            let mut new = crate::cmd::reason::emptied(&model);
            assert_superclasses(&mut new, superclasses);
            crate::cmd::reason::carry_what_was_read(&mut new, &model, true);
            model = new;
        } else {
            assert_superclasses(&mut model, superclasses);
        }
        status!("materialize: asserted {existential} existential restriction(s), {named} named subsumption(s)");
    }
    Ok(model)
}

/// Materialize each ontology `model` imports, directly or not, over what that
/// ontology imports itself, as [`materialize_with`] does `model`. They are taken in
/// the order an imports closure is walked in, and one that imports another taken
/// before it reasons over what that one has come to state.
///
/// What an import gains is the import's: `model` holds it with the rest of what its
/// imports lend it, so it is neither stated of `model` again nor written with it.
fn materialize_imports(
    model: &mut crate::model::Model,
    props: &HashSet<String>,
    kind: ReasonerKind,
    create_new_ontology: bool,
) -> Result<()> {
    use crate::cmd::merge::{closure_order, nested_imports};
    if model.import_sources.is_empty() {
        return Ok(());
    }
    let mut documents = crate::cmd::imported_documents(model)?;
    let nested = nested_imports(&documents);
    let root = crate::build::model_ontology_id(model);
    for i in closure_order(documents.iter().map(|(_, document)| document)) {
        let (source, document) = &documents[i];
        // An ontology its own imports import is no import of itself.
        if root.0.is_some() && crate::build::model_ontology_id(document) == root {
            continue;
        }
        let mut import = document.clone();
        let mut held = crate::identity::Held::of(import.ont.iter());
        for &j in &nested[i] {
            let (source, document) = &documents[j];
            crate::cmd::lend_import(&mut import, &mut held, source.clone(), document);
        }
        let Some(superclasses) = superclasses(&import, props, kind, create_new_ontology)? else { continue };
        let source = source.clone();
        let gained: Vec<_> = assert_superclasses(model, superclasses)
            .into_iter()
            .map(|(axiom, lent)| {
                if lent {
                    model.imported_components.insert(axiom.clone());
                } else if !model.imported_components.contains(&axiom) {
                    model.also_imported.insert(axiom.clone());
                }
                axiom
            })
            .collect();
        for axiom in &gained {
            documents[i].1.ont.insert(axiom.clone());
        }
        model.imports_changed.add(source, gained);
    }
    Ok(())
}

/// Assert inferred existential restrictions over `props` (all when empty),
/// once the ontology is checked with `elk` (see [`materialize_with`]).
pub fn materialize(model: crate::model::Model, props: &HashSet<String>) -> Result<crate::model::Model> {
    materialize_with(model, props, ReasonerKind::Elk, false)
}

/// The direct superclasses an ontology does not state of the classes it defines.
struct Superclasses {
    /// The existential restrictions, as `(class, property, filler)`.
    relations: Vec<(String, String, String)>,
    /// The named classes, as `(class, superclass)`.
    named: Vec<(String, String)>,
}

fn subclass_of(
    model: &crate::model::Model,
    sub: &str,
    sup: CE<crate::model::Str>,
) -> AnnotatedComponent<crate::model::Str> {
    Component::SubClassOf(SubClassOf { sub: CE::Class(model.build.class(sub)), sup }).into()
}

fn some_values_from(model: &crate::model::Model, r: &str, d: &str) -> CE<crate::model::Str> {
    CE::ObjectSomeValuesFrom {
        ope: OPE::ObjectProperty(model.build.object_property(r)),
        bce: Box::new(CE::Class(model.build.class(d))),
    }
}

/// Assert `superclasses`, and give each axiom with whether `model` did not hold it.
fn assert_superclasses(
    model: &mut crate::model::Model,
    superclasses: Superclasses,
) -> Vec<(AnnotatedComponent<crate::model::Str>, bool)> {
    let mut asserted = Vec::with_capacity(superclasses.relations.len() + superclasses.named.len());
    if !superclasses.relations.is_empty() {
        let mut restrictions = NewRestrictions::of(model);
        for (c, r, d) in superclasses.relations {
            let new = restrictions.assert(model, &c, &r, &d, Default::default());
            asserted.push((subclass_of(model, &c, some_values_from(model, &r, &d)), new));
        }
    }
    for (sub, sup) in superclasses.named {
        let axiom = subclass_of(model, &sub, CE::Class(model.build.class(sup)));
        asserted.push((axiom.clone(), model.ont.insert(axiom)));
    }
    asserted
}

/// Fail where one of `defined`, the classes the ontology's own axioms define, is told
/// equal to `owl:Nothing`. That is all the structural reasoner knows of an unsatisfiable
/// class: one told only that it is below `owl:Nothing` passes. It knows it only where no
/// property is materialized: the classes that stand for restrictions leave `owl:Nothing`
/// alone in its node ([`Told::with_ends_apart`](crate::reason::told::Told::with_ends_apart)).
fn validate_told(model: &crate::model::Model, defined: &HashSet<String>) -> Result<()> {
    let told = crate::reason::told::Told::of(model);
    let unsat: Vec<String> =
        told.bottom.iter().filter(|c| c.as_str() != OWL_NOTHING && defined.contains(*c)).cloned().collect();
    crate::cmd::reason::validate(&crate::cmd::reason::Validation {
        consistent: true,
        unsatisfiable: &crate::cmd::reason::unsatisfiable_in_node_order(ReasonerKind::Structural, &unsat, Vec::new),
        unsatisfiable_properties: &[],
        dump: None,
        allow_incoherent: None,
    })
}

/// Check `model` with `kind`, then, unless `only_check`, find the direct superclass
/// expressions `kind` infers over `props` (all the ontology's object properties when
/// empty) that neither the ontology nor its imports state. Under an EL reasoner the
/// classification that finds them is the one that checks the ontology, as `elk`
/// wrapped for materialization does.
fn superclasses(
    model: &crate::model::Model,
    props: &HashSet<String>,
    kind: ReasonerKind,
    only_check: bool,
) -> Result<Option<Superclasses>> {
    if only_check || !matches!(kind, ReasonerKind::Elk | ReasonerKind::Owlmake) {
        crate::cmd::reason::validate_model(model, kind, true)?;
    }
    // Directness is a question the CLASS HIERARCHY answers, so it is computed
    // in a synthetic space: one named class per (property, filler) pair,
    // equivalent to the restriction it stands for, classified together with the
    // ontology and its imports. A restriction with anything between it and the
    // class — another materialized property's restriction included, or a named
    // class — is not direct, and only direct superclasses are asserted. The
    // named direct subsumptions come from the same augmented hierarchy.
    //
    // The fillers are the classes the ontology's own axioms name, and with no
    // property given the properties are the object properties they name. A
    // class gains superclasses only where the ontology's own axioms define it:
    // a `SubClassOf` it is the subclass of, or an equivalence, disjointness or
    // disjoint union it is a member of.
    let mut classes: std::collections::BTreeSet<String> = Default::default();
    let mut all_props: std::collections::BTreeSet<String> = Default::default();
    let mut defined: HashSet<String> = HashSet::new();
    // A named superclass is a class of the ontology or its imports: a nominal
    // the reasoner classifies as a class of its own is none.
    let mut known: HashSet<String> = HashSet::new();
    for ac in model.ont.iter() {
        let own = !model.imported_components.contains(ac);
        for (k, iri) in crate::sig::typed_signature(&ac.component) {
            if k == crate::sig::kind::CLASS {
                if own {
                    classes.insert(iri.clone());
                }
                known.insert(iri);
            } else if k == crate::sig::kind::OBJECT_PROPERTY && own {
                all_props.insert(iri);
            }
        }
        if own {
            defined.extend(defined_classes(&ac.component));
        }
    }
    classes.remove(OWL_THING);
    classes.remove(OWL_NOTHING);
    let prop_list: Vec<String> = if props.is_empty() {
        all_props.into_iter().collect()
    } else {
        let mut v: Vec<String> = props.iter().cloned().collect();
        v.sort();
        v
    };
    if kind == ReasonerKind::Structural && prop_list.is_empty() {
        validate_told(model, &defined)?;
    }
    if only_check {
        return Ok(None);
    }
    let Existentials { mut relations, mut named_subs, unsat, consistent } =
        existential_relations(model, &prop_list, &classes, kind)?;
    relations.retain(|(c, _, _)| defined.contains(c));
    named_subs.retain(|(c, d)| defined.contains(c) && known.contains(d));
    if kind.is_builtin_el() {
        let listed = crate::cmd::reason::unsatisfiable_in_node_order(ReasonerKind::Elk, &unsat, || {
            crate::reason::elk_order::class_queue(&model.ont, model.natural_order())
        });
        let told = crate::cmd::reason::told_unsatisfiable_properties(model);
        crate::cmd::reason::validate(&crate::cmd::reason::Validation {
            consistent,
            unsatisfiable: &listed,
            unsatisfiable_properties: &told,
            dump: None,
            allow_incoherent: None,
        })?;
    }

    // Reflexive self-edges `C ⊑ ∃R.C` (e.g. a part_of self-loop falling out of
    // a cycle) are not asserted: they restate a class in terms of itself and
    // tell a consumer nothing.
    let stated = |c: &str, sup| model.ont.i().contains(&subclass_of(model, c, sup));
    relations.retain(|(c, r, d)| c != d && !stated(c, some_values_from(model, r, d)));
    // Materialization asserts every DIRECT superclass *expression* of a class,
    // which covers named direct superclasses as well as the existentials above.
    // After a relax, some named direct subsumptions become newly derivable (e.g. a
    // genus edge from a relaxed cardinality definition) that a `reason` before it
    // could not assert.
    named_subs.retain(|(c, d)| !stated(c, CE::Class(model.build.class(d.as_str()))));
    Ok(Some(Superclasses { relations, named: named_subs }))
}

/// The existential restrictions an inference asserts, each of them one object
/// however many classes get it.
pub(crate) struct NewRestrictions {
    /// The restrictions the ontology asserts WITH axiom annotations: the
    /// reification points at a labeled node, and an inferred twin at the same
    /// owner shares that node instead of joining the cross-owner group.
    annotated: HashSet<(String, String, String)>,
    /// One restriction OBJECT per (property, filler), however many classes get
    /// it: every newly-asserted `C ⊑ ∃R.D` with the same (R, D) is the same
    /// object, so it takes ONE blank node across all of them. Each owner
    /// references it once, so it renders inline at each — `span_shared` is the
    /// carrier for that, and only the numbering moves. An ANNOTATED assertion is
    /// different: its reification has to point at a labeled node, so the group
    /// renders as `rdf:nodeID` and belongs in `cross_shared`. An axiom that was
    /// ALREADY asserted keeps the node it came with and joins no group.
    groups: std::collections::HashMap<(String, String), u64>,
    next_group: u64,
}

impl NewRestrictions {
    pub(crate) fn of(model: &crate::model::Model) -> NewRestrictions {
        let annotated = model
            .ont
            .iter()
            .filter(|ac| !ac.ann.is_empty())
            .filter_map(|ac| existential(&ac.component))
            .collect();
        let groups = model.cross_shared.values().chain(model.span_shared.values());
        let next_group = groups.copied().max().map_or(0, |m| m + 1);
        NewRestrictions { annotated, groups: Default::default(), next_group }
    }

    /// Assert `c ⊑ ∃r.d` with `ann`. Whether the ontology did not state it.
    pub(crate) fn assert(
        &mut self,
        model: &mut crate::model::Model,
        c: &str,
        r: &str,
        d: &str,
        ann: std::collections::BTreeSet<horned_owl::model::Annotation<crate::model::Str>>,
    ) -> bool {
        let restriction = CE::ObjectSomeValuesFrom {
            ope: OPE::ObjectProperty(model.build.object_property(r)),
            bce: Box::new(CE::Class(model.build.class(d))),
        };
        let sig = crate::io::genid::ce_sig(&restriction);
        let annotated = !ann.is_empty();
        let component = Component::SubClassOf(SubClassOf { sub: CE::Class(model.build.class(c)), sup: restriction });
        if !crate::strings::insert(&mut model.ont, horned_owl::model::AnnotatedComponent { component, ann }) {
            return false;
        }
        let next = &mut self.next_group;
        let group = *self.groups.entry((r.to_string(), d.to_string())).or_insert_with(|| {
            *next += 1;
            *next - 1
        });
        if annotated || self.annotated.contains(&(c.to_string(), r.to_string(), d.to_string())) {
            // A reification points at a labeled node, so the minted object
            // renders as ONE `rdf:nodeID` across every class that received
            // it: an annotated sibling of this class's new twin adopts the
            // node. A class whose annotated axiom predates this step (its
            // twin was NOT inserted here) keeps its own node — the sibling
            // share there stays per-class.
            model.cross_shared.insert(format!("{c}\u{1}{r}\u{1}{d}"), group);
        } else {
            model.span_shared.insert(format!("{c}\u{1}{sig}"), group);
        }
        true
    }
}

/// The class, property and filler of `C ⊑ ∃R.D`.
pub(crate) fn existential(component: &Component<crate::model::Str>) -> Option<(String, String, String)> {
    let Component::SubClassOf(SubClassOf {
        sub: CE::Class(c),
        sup: CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce },
    }) = component
    else {
        return None;
    };
    let CE::Class(d) = bce.as_ref() else { return None };
    Some((c.0.to_string(), p.0.to_string(), d.0.to_string()))
}

/// The classes above `owl:Nothing` and every other class, beside the ones a
/// classification alone finds, as `emr` gives them.
pub(crate) struct ExpressionSuperclasses {
    /// The existential superclasses of each class, as `(class, property, filler)`.
    pub relations: Vec<(String, String, String)>,
    /// The named classes above `owl:Nothing`.
    pub above_nothing: Vec<String>,
}

/// The superclasses `emr` gives each class of `model` over every object property
/// and class the ontology's own axioms name: the direct ones, or all of them.
/// Directly above `owl:Nothing` are the classes no other satisfiable class is
/// below; they are found only `with_nothing`.
///
/// Each restriction is a class of its own in what is classified. What is above
/// `owl:Nothing` takes one for every property and class; what is above any other
/// class takes only those that some class of the ontology is below.
pub(crate) fn expression_superclasses(
    model: &crate::model::Model,
    direct: bool,
    with_nothing: bool,
) -> ExpressionSuperclasses {
    let mut classes = std::collections::BTreeSet::new();
    let mut properties = std::collections::BTreeSet::new();
    for ac in model.ont.iter().filter(|ac| !model.imported_components.contains(*ac)) {
        for (k, iri) in crate::sig::typed_signature(&ac.component) {
            if k == crate::sig::kind::CLASS && iri != OWL_THING && iri != OWL_NOTHING {
                classes.insert(iri);
            } else if k == crate::sig::kind::OBJECT_PROPERTY {
                properties.insert(iri);
            }
        }
    }
    let _unions = crate::reason::el::eliminate_unions(false);
    let (named, restrictions) = if with_nothing {
        with_restriction_classes(model, properties.iter().flat_map(|p| classes.iter().map(move |c| (p, c))))
    } else {
        let reasoner = Reasoner::classify_linked(model);
        let held = reasoner.restrictions_held();
        let held = held.iter().filter_map(|(p, c)| Some((properties.get(*p)?, classes.get(*c)?)));
        with_restriction_classes(model, held.collect::<std::collections::BTreeSet<_>>())
    };
    let reasoner = Reasoner::classify(&named);
    let subsumptions = if direct { reasoner.direct_subsumptions() } else { reasoner.all_subsumptions() };
    let unsat: HashSet<String> = reasoner.unsatisfiable().into_iter().collect();
    let pairs: HashSet<(&str, &str)> = subsumptions.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    // The members of a class's own node are no superclass of it.
    let above = |a: &str, b: &str| pairs.contains(&(a, b)) && !pairs.contains(&(b, a));
    let mut relations = Vec::new();
    let mut has_a_subclass: HashSet<&str> = HashSet::new();
    for (sub, sup) in subsumptions.iter().filter(|(a, b)| !unsat.contains(a) && above(a, b)) {
        has_a_subclass.insert(sup);
        if let (None, Some((r, d))) = (restrictions.get(sub), restrictions.get(sup)) {
            relations.push((sub.clone(), r.clone(), d.clone()));
        }
    }
    let mut above_nothing = Vec::new();
    let mut every: Vec<String> = if with_nothing { signature(&named) } else { Vec::new() };
    every.retain(|c| c != OWL_THING && c != OWL_NOTHING && !unsat.contains(c));
    for class in every.into_iter().filter(|c| !direct || !has_a_subclass.contains(c.as_str())) {
        match restrictions.get(&class) {
            Some((r, d)) => relations.push((OWL_NOTHING.to_string(), r.clone(), d.clone())),
            None => above_nothing.push(class),
        }
    }
    relations.sort();
    relations.dedup();
    ExpressionSuperclasses { relations, above_nothing }
}

/// The classes `model` names.
fn signature(model: &crate::model::Model) -> Vec<String> {
    let classes: std::collections::BTreeSet<String> = model
        .ont
        .iter()
        .flat_map(|ac| crate::sig::typed_signature(&ac.component))
        .filter(|(k, _)| *k == crate::sig::kind::CLASS)
        .map(|(_, iri)| iri)
        .collect();
    classes.into_iter().collect()
}

/// `model` with one class for each of `restrictions`, a property and a class,
/// equivalent to the restriction it stands for, and what each stands for.
fn with_restriction_classes<'a>(
    model: &crate::model::Model,
    restrictions: impl IntoIterator<Item = (&'a String, &'a String)>,
) -> (crate::model::Model, std::collections::HashMap<String, (String, String)>) {
    let mut aux = model.clone();
    let mut aux_map: std::collections::HashMap<String, (String, String)> = Default::default();
    for (r, c) in restrictions {
        let iri = format!("{c}__{}", r.replace([':', '/'], "_"));
        aux.ont.insert(Component::EquivalentClasses(horned_owl::model::EquivalentClasses(vec![
            CE::Class(aux.build.class(iri.clone())),
            CE::ObjectSomeValuesFrom {
                ope: OPE::ObjectProperty(aux.build.object_property(r.clone())),
                bce: Box::new(CE::Class(aux.build.class(c.clone()))),
            },
        ])));
        aux_map.insert(iri, (r.clone(), c.clone()));
    }
    (aux, aux_map)
}

/// What the classification behind materialize finds (see
/// [`existential_relations`]).
pub(crate) struct Existentials {
    /// The direct existential superclasses, as `(class, property, filler)`.
    pub relations: Vec<(String, String, String)>,
    /// The direct named subsumptions.
    pub named_subs: Vec<(String, String)>,
    /// The named classes of the ontology that are unsatisfiable.
    pub unsat: Vec<String>,
    pub consistent: bool,
}

/// The DIRECT existential superclasses `kind` infers for every named class
/// over `props`, as `(class, property, filler)`, with the direct named
/// subsumptions, the named classes of the ontology that are unsatisfiable, and
/// whether it is consistent. Only an EL reasoner reports the last two here;
/// any other has checked the ontology before.
///
/// Directness is a question the CLASS HIERARCHY answers, so it is computed in
/// a synthetic space: one named class per (property, filler) pair,
/// equivalent to the restriction it stands for, classified together with the
/// ontology. A restriction with anything between it and the class — another
/// materialized property's restriction included, or a named class — is not
/// direct. Every class of a direct superclass's node counts, so a restriction
/// equivalent to a named direct superclass is direct too — except under
/// `whelk`, which takes one class of each node (see
/// [`crate::cmd::reason::direct_superclass_nodes`]).
///
/// The class standing for `∃r.c` is `<c>__<r>`, with every `:` and `/` of `r`
/// written `_`: under `whelk` its IRI decides where it falls in the walk that
/// picks a node's class.
pub(crate) fn existential_relations(
    model: &crate::model::Model,
    prop_list: &[String],
    classes: &std::collections::BTreeSet<String>,
    kind: ReasonerKind,
) -> Result<Existentials> {
        let (aux, aux_map) =
            with_restriction_classes(model, prop_list.iter().flat_map(|p| classes.iter().map(move |c| (p, c))));
        if !kind.is_builtin_el() {
            let direct =
                crate::cmd::reason::direct_superclass_nodes(&aux, kind, kind.datatypes(true), !aux_map.is_empty())?;
            let mut relations: Vec<(String, String, String)> = Vec::new();
            let mut named_subs: Vec<(String, String)> = Vec::new();
            for (sub, sup) in direct {
                if aux_map.contains_key(&sub) {
                    continue;
                }
                match aux_map.get(&sup) {
                    Some((r, d)) => relations.push((sub, r.clone(), d.clone())),
                    None => named_subs.push((sub, sup)),
                }
            }
            relations.sort();
            relations.dedup();
            named_subs.sort();
            named_subs.dedup();
            return Ok(Existentials { relations, named_subs, unsat: Vec::new(), consistent: true });
        }
        let reasoner = Reasoner::classify(&aux);
        // The classes standing for restrictions say nothing of the ontology's
        // own: a restriction on an unsatisfiable filler is unsatisfiable with it.
        let unsat: Vec<String> = reasoner
            .unsatisfiable()
            .into_iter()
            .map(|u| u.to_string())
            .filter(|u| !aux_map.contains_key(u))
            .collect();
        let direct = reasoner.direct_subsumptions();
        let mutual: std::collections::HashSet<(&str, &str)> =
            direct.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let mut relations: Vec<(String, String, String)> = Vec::new();
        let mut named_subs: Vec<(String, String)> = Vec::new();
        for (sub, sup) in &direct {
            if aux_map.contains_key(sub) {
                continue;
            }
            match aux_map.get(sup) {
                Some((r, d)) => {
                    // An equivalent restriction is the class's own node, not a
                    // superclass.
                    if mutual.contains(&(sup.as_str(), sub.as_str())) {
                        continue;
                    }
                    relations.push((sub.clone(), r.clone(), d.clone()));
                }
                None => named_subs.push((sub.clone(), sup.clone())),
            }
        }
        relations.sort();
        relations.dedup();
        named_subs.sort();
        named_subs.dedup();
        Ok(Existentials { relations, named_subs, unsat, consistent: reasoner.is_consistent() })
}

/// The classes a class axiom defines: the subclass of a `SubClassOf` that is
/// a named class, and the named members of an equivalence or a disjointness,
/// or the class a disjoint union defines.
fn defined_classes(c: &Component<horned_owl::model::RcStr>) -> Vec<String> {
    let named = |ces: &[CE<horned_owl::model::RcStr>]| -> Vec<String> {
        ces.iter()
            .filter_map(|ce| match ce {
                CE::Class(c) => Some(c.0.to_string()),
                _ => None,
            })
            .collect()
    };
    match c {
        Component::SubClassOf(SubClassOf { sub: CE::Class(c), .. }) => vec![c.0.to_string()],
        Component::EquivalentClasses(eq) => named(&eq.0),
        Component::DisjointClasses(dc) => named(&dc.0),
        Component::DisjointUnion(du) => vec![du.0.0.to_string()],
        _ => Vec::new(),
    }
}
