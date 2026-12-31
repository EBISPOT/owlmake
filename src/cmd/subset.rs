//! `subset` — extract a named slice of an ontology and drop the rest. Two modes:
//!
//! - **inSubset mode** (`--subset NAME`): keep the classes tagged with the named
//!   `oboInOwl:inSubset` subset (used e.g. by UBERON's `common-anatomy.owl`).
//! - **query mode** (`--query EXPR`, repeatable): keep the classes matched by one
//!   or more Manchester DL queries — the (transitive) subclasses and equivalents
//!   of each expression, plus its ancestors with `--ancestors true`, plus the
//!   named query class itself. Used by UBERON's `life-stages-minimal.owl` etc.
//!
//! Either way the result is a new ontology of those classes, their axioms and the
//! properties those use; `--fill-gaps true` adds every class they refer to, directly
//! or not.

use std::collections::HashSet;
use std::path::PathBuf;

use anyhow::Result;
use clap::Args as ClapArgs;
use horned_owl::model::{AnnotationSubject, AnnotationValue, Component};

use crate::cmd::select;
use crate::model::Model;

const IN_SUBSET: &str = "http://www.geneontology.org/formats/oboInOwl#inSubset";
const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(short, long)]
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub format: Option<String>,
    /// The inSubset slice to extract (by name, e.g. `common_anatomy`). Required
    /// unless `--query`/`--term` seed the subset instead.
    #[arg(short, long)]
    pub subset: Option<String>,
    /// A Manchester DL query whose matches seed the subset (repeatable).
    #[arg(short = 'q', long = "query")]
    pub query: Vec<String>,
    /// Also include the inferred ancestors of each query's matches (`<bool>`).
    #[arg(short = 'a', long = "ancestors", num_args = 1, default_missing_value = "true")]
    pub ancestors: Option<bool>,
    /// Reasoner for `--query`; owlmake answers it with its EL engine.
    #[arg(short = 'r', long = "reasoner")]
    pub reasoner: Option<String>,
    /// Seed term(s) added to the subset directly (CURIE/IRI, repeatable).
    #[arg(short = 't', long = "term")]
    pub term: Vec<String>,
    /// File(s) of seed terms (repeatable).
    #[arg(short = 'T', long = "term-file")]
    pub term_file: Vec<PathBuf>,
    /// Add the classes the subset refers to, directly or not (`<bool>`, false by
    /// default).
    #[arg(short = 'f', long = "fill-gaps", num_args = 1, default_missing_value = "true")]
    pub fill_gaps: Option<bool>,
    #[command(flatten)]
    pub common: crate::cmd::CommonArgs,
}

pub fn run(args: Args) -> Result<()> {
    step(None, &args)?;
    Ok(())
}

pub fn step(piped: Option<Model>, args: &Args) -> Result<Option<Model>> {
    let mut model = crate::cmd::take_or_load(piped, args.input.as_deref(), &args.common)?;
    args.common.apply(&mut model)?;
    let query_mode = !args.query.is_empty() || !args.term.is_empty() || !args.term_file.is_empty();
    let mut model = if query_mode {
        query_subset(model, args)?
    } else {
        let name = args
            .subset
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("subset requires --subset NAME (or --query/--term)"))?;
        subset(model, name, args.fill_gaps.unwrap_or(false))?
    };
    // `odk:subset` builds a NEW ontology, so it carries none of the input's
    // ontology header — no ontology IRI, no version IRI, no ontology annotations.
    // Threading the input's through left UBERON's fourteen `*-minimal.owl` claiming
    // to BE `…/obo/uberon.owl`, complete with its versionIRI and its 39
    // `IAO_0000700` term-editor annotations; the reference writes a bare
    // `<Ontology/>`. It also decides the whole document's namespaces: with no
    // ontology IRI the OWL namespace takes the default position and every OWL
    // element is written unprefixed, so this one header difference re-prefixed
    // every tag in all fourteen files.
    //
    // Safe for the other caller: `common-anatomy.owl` is `odk:subset … annotate
    // --ontology-iri …`, and the reference's copy carries exactly what that
    // `annotate` sets and nothing from `uberon.owl`.
    let header: Vec<_> = model
        .ont
        .iter()
        .filter(|ac| {
            matches!(
                &ac.component,
                Component::OntologyID(_) | Component::OntologyAnnotation(_)
            )
        })
        .cloned()
        .collect();
    for ac in header {
        use horned_owl::model::MutableOntology;
        model.ont.remove(&ac);
    }

    // Nor has it the namespace declarations of the input's document, the order that
    // wrote its reification blocks in, or the import closure that says which entities of
    // the signature are declared there.
    model.new_document_format();
    model.imports_closure = None;

    // The slice is a new ontology built out of whatever the closure offered, so
    // the terms it kept are its own content and it imports nothing.
    model.detach_import_closure();

    crate::cmd::maybe_save(&mut model, args.output.as_deref(), args.format.as_deref())?;
    Ok(Some(model))
}

/// Query-mode subset: seed from `--query` (Manchester DL queries) plus any
/// `--term`/`--term-file`/`--subset`, then remove the complement.
fn query_subset(model: Model, args: &Args) -> Result<Model> {
    let reasoner = args.reasoner.as_deref().unwrap_or("elk");
    let ancestors = args.ancestors.unwrap_or(false);
    let mut seed: HashSet<String> = HashSet::new();

    for q in &args.query {
        let expression = crate::api::dl_expression(&model, q).map_err(|e| anyhow::anyhow!("subset --query `{q}`: {e}"))?;
        // A query that is a class has it for a member: the reasoner's sets never hold
        // the class that is asked about.
        if let horned_owl::model::ClassExpression::Class(class) = &expression {
            seed.insert(class.0.as_ref().to_string());
        }
        for kind in ["descendants", "equivalent"] {
            seed.extend(
                crate::api::dl_query(&model, q, kind, reasoner)
                    .map_err(|e| anyhow::anyhow!("subset --query `{q}`: {e}"))?,
            );
        }
        if ancestors {
            seed.extend(
                crate::api::dl_query(&model, q, "ancestors", reasoner)
                    .map_err(|e| anyhow::anyhow!("subset --query `{q}`: {e}"))?,
            );
        }
    }
    // Additive seeds: explicit terms and (if given) an inSubset slice.
    seed.extend(select::collect_terms_with_document_prefixes(&model, &args.term, &args.term_file)?);
    if let Some(name) = &args.subset {
        seed.extend(inset_seed(&model, name));
    }
    seed.remove(OWL_THING);
    seed.remove(OWL_NOTHING);
    Ok(fill_gaps_subset(&model, &seed, args.fill_gaps.unwrap_or(false)))
}

/// The classes tagged `oboInOwl:inSubset = subset_name` (by IRI or local name).
fn inset_seed(model: &Model, subset_name: &str) -> HashSet<String> {
    let mut seed: HashSet<String> = HashSet::new();
    for ac in model.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        if aa.ann.ap.0.as_ref() != IN_SUBSET {
            continue;
        }
        let AnnotationSubject::IRI(subj) = &aa.subject else { continue };
        let matches = match &aa.ann.av {
            AnnotationValue::IRI(v) => {
                let v = v.as_ref();
                v == subset_name || local_name(v) == subset_name
            }
            AnnotationValue::Literal(l) => {
                let v = l.literal();
                v == subset_name || local_name(v) == subset_name
            }
            _ => false,
        };
        if matches {
            seed.insert(subj.as_ref().to_string());
        }
    }
    seed
}

/// The local name of an IRI (after the last `#`, `/`, or `_`).
fn local_name(iri: &str) -> &str {
    iri.rsplit(['#', '/']).next().unwrap_or(iri)
}

/// Extract the `subset_name` subset: the classes carrying `oboInOwl:inSubset` with a
/// value naming the subset, and under `fill_gaps` every class those refer to.
pub fn subset(model: Model, subset_name: &str, fill_gaps: bool) -> Result<Model> {
    let seed = inset_seed(&model, subset_name);
    Ok(fill_gaps_subset(&model, &seed, fill_gaps))
}

/// The gap-filling subset closure: expand the seed to every class it refers to,
/// directly or not, then build a NEW ontology holding those classes' axioms,
/// the object/annotation properties those axioms use, and the axioms defining
/// the properties — iterated to a fixpoint, since property axioms (domains,
/// ranges) can pull in further classes.
///
/// The closure over one round's classes adds (a) every named ancestor the
/// reasoner derives and (b) every class referenced from a class's defining
/// axioms, disjointness excluded. A "dangling" class — no defining axiom other
/// than disjointness, and no annotation assertion — is never PULLED IN by the
/// closure, though a seed member is kept however bare it is. A class axiom is
/// included only when every class it references is in the accumulated subset;
/// a property axiom only when every property it references is included and
/// every class it references is non-dangling. Property chains come along only
/// when wholly within the included properties.
/// Build a subset ontology from `seed`: the seed classes' own axioms, the
/// properties those axioms use, and those properties' axioms. Nothing else in
/// the source survives — rules and unused properties included.
///
/// With `fill_gaps` the seed additionally closes over the class hierarchy and
/// the property hierarchies, and the classes that the property axioms name feed
/// a further round; without it the seed is exactly what was asked for.
fn fill_gaps_subset(model: &Model, seed: &HashSet<String>, fill_gaps: bool) -> Model {
    use horned_owl::model::{AnnotatedComponent, MutableOntology, RcStr};
    use std::collections::HashMap;

    type AC = AnnotatedComponent<RcStr>;

    // ---- Indexes over the source, one pass ---------------------------------
    let mut class_axioms: HashMap<String, Vec<&AC>> = HashMap::new(); // defining axioms by named subject
    let mut gcis: Vec<&AC> = Vec::new();
    let mut anns_by_subject: HashMap<String, Vec<&AC>> = HashMap::new();
    let mut obj_axioms: HashMap<String, Vec<&AC>> = HashMap::new();
    let mut ann_prop_axioms: HashMap<String, Vec<&AC>> = HashMap::new();
    let mut chains: Vec<&AC> = Vec::new();

    let named = |ce: &horned_owl::model::ClassExpression<RcStr>| -> Option<String> {
        match ce {
            horned_owl::model::ClassExpression::Class(c) => Some(c.0.as_ref().to_string()),
            _ => None,
        }
    };
    for ac in model.ont.iter() {
        match &ac.component {
            Component::SubClassOf(sc) => match named(&sc.sub) {
                Some(c) => class_axioms.entry(c).or_default().push(ac),
                None => gcis.push(ac),
            },
            Component::EquivalentClasses(eq) => {
                let members: Vec<String> = eq.0.iter().filter_map(named).collect();
                if members.is_empty() {
                    gcis.push(ac);
                }
                for c in members {
                    class_axioms.entry(c).or_default().push(ac);
                }
            }
            Component::DisjointClasses(dj) => {
                let members: Vec<String> = dj.0.iter().filter_map(named).collect();
                if members.is_empty() {
                    gcis.push(ac);
                }
                for c in members {
                    class_axioms.entry(c).or_default().push(ac);
                }
            }
            Component::DisjointUnion(du) => {
                class_axioms.entry(du.0 .0.as_ref().to_string()).or_default().push(ac);
            }
            Component::AnnotationAssertion(aa) => {
                if let AnnotationSubject::IRI(i) = &aa.subject {
                    anns_by_subject.entry(i.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::SubObjectPropertyOf(sp) => {
                use horned_owl::model::{ObjectPropertyExpression as OPE, SubObjectPropertyExpression as SOPE};
                match &sp.sub {
                    SOPE::ObjectPropertyExpression(OPE::ObjectProperty(p)) => {
                        obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac)
                    }
                    SOPE::ObjectPropertyChain(_) => chains.push(ac),
                    _ => {}
                }
            }
            // An axiom belongs to the properties it is ABOUT — its subject for
            // domain/range/characteristics, its members for equivalence/
            // disjointness/inverses — never to a property merely mentioned
            // inside a domain or range expression. Keying those in would let
            // the closure walk from one property into another's domain and pull
            // that domain's whole subtree into the subset.
            Component::ObjectPropertyDomain(d) => {
                if let horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) = &d.ope {
                    obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::ObjectPropertyRange(r) => {
                if let horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) = &r.ope {
                    obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::FunctionalObjectProperty(x) => {
                if let horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) = &x.0 {
                    obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::InverseFunctionalObjectProperty(x) => {
                if let horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) = &x.0 {
                    obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::SymmetricObjectProperty(x) => {
                if let horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) = &x.0 {
                    obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::AsymmetricObjectProperty(x) => {
                if let horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) = &x.0 {
                    obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::ReflexiveObjectProperty(x) => {
                if let horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) = &x.0 {
                    obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::IrreflexiveObjectProperty(x) => {
                if let horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) = &x.0 {
                    obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::TransitiveObjectProperty(x) => {
                if let horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) = &x.0 {
                    obj_axioms.entry(p.0.as_ref().to_string()).or_default().push(ac);
                }
            }
            Component::EquivalentObjectProperties(_)
            | Component::DisjointObjectProperties(_)
            | Component::InverseObjectProperties(_) => {
                for (k, iri) in crate::sig::typed_signature(&ac.component) {
                    if k == crate::sig::kind::OBJECT_PROPERTY {
                        obj_axioms.entry(iri).or_default().push(ac);
                    }
                }
            }
            Component::SubAnnotationPropertyOf(sp) => {
                ann_prop_axioms.entry(sp.sub.0.as_ref().to_string()).or_default().push(ac);
            }
            Component::AnnotationPropertyDomain(d) => {
                ann_prop_axioms.entry(d.ap.0.as_ref().to_string()).or_default().push(ac);
            }
            Component::AnnotationPropertyRange(r) => {
                ann_prop_axioms.entry(r.ap.0.as_ref().to_string()).or_default().push(ac);
            }
            _ => {}
        }
    }

    let dangling = |c: &str| -> bool {
        let defining = class_axioms.get(c).is_some_and(|v| {
            v.iter().any(|ac| !matches!(ac.component, Component::DisjointClasses(_)))
        });
        !defining && !anns_by_subject.contains_key(c)
    };
    let include_class = |c: &str| -> bool { !dangling(c) };

    let sig_of = |ac: &AC, kind: u8| -> Vec<String> {
        let mut out: Vec<String> = crate::sig::typed_signature(&ac.component)
            .into_iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, i)| i)
            .collect();
        out.sort();
        out.dedup();
        out
    };

    // All named STRICT ancestors, from the classified hierarchy. An entailed
    // equivalence is mutual subsumption, and an equivalent class is not an
    // ancestor — UBERON's cross-ontology equivalences would otherwise pull the
    // whole equivalent CL/GO subtree into every subset.
    let reasoner = crate::reason::Reasoner::classify(model);
    let subs: HashSet<(String, String)> = reasoner.all_subsumptions().into_iter().collect();
    let mut ancestors: HashMap<String, Vec<String>> = HashMap::new();
    for (sub, sup) in &subs {
        if sup != OWL_THING && !subs.contains(&(sup.clone(), sub.clone())) {
            ancestors.entry(sub.clone()).or_default().push(sup.clone());
        }
    }

    // ---- The closure -------------------------------------------------------
    let mut axioms: std::collections::BTreeSet<AC> = std::collections::BTreeSet::new();
    let mut work: HashSet<String> = seed.clone();
    let mut round: HashSet<String> = seed.clone();
    let mut first = true;
    loop {
        let before = axioms.len();

        // Classes closure over this round's classes: reasoner ancestors, plus
        // classes referenced from defining axioms (disjointness excluded).
        // Runs to a fixpoint when gap-filling is on, and not at all when it is off:
        // the guard is the mode, the exit is the empty round below.
        #[allow(clippy::while_immutable_condition)]
        while fill_gaps {
            let mut fresh: HashSet<String> = HashSet::new();
            for c in &round {
                for sup in ancestors.get(c).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if !round.contains(sup) && include_class(sup) {
                        fresh.insert(sup.clone());
                    }
                }
                for ac in class_axioms.get(c).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if matches!(ac.component, Component::DisjointClasses(_)) {
                        continue;
                    }
                    for r in sig_of(ac, crate::sig::kind::CLASS) {
                        if !round.contains(&r) && include_class(&r) {
                            fresh.insert(r);
                        }
                    }
                }
            }
            if fresh.is_empty() {
                break;
            }
            round.extend(fresh);
        }
        let closure_added = round.len();
        work.extend(round.iter().cloned());
        // On the first pass the round IS the whole subset, so every seed class
        // gets its axioms; later rounds only visit the classes the property
        // axioms just pulled in.
        if first {
            round = work.clone();
            first = false;
        }

        // Class axioms whose class signature lies wholly in the subset, plus
        // annotations and a declaration for each class of the round.
        let mut class_ax: Vec<&AC> = Vec::new();
        for c in &round {
            let mut pool: Vec<&AC> =
                class_axioms.get(c).map(|v| v.clone()).unwrap_or_default();
            pool.extend(gcis.iter().filter(|ac| {
                sig_of(ac, crate::sig::kind::CLASS).iter().any(|i| i == c)
            }));
            for ac in pool {
                if sig_of(ac, crate::sig::kind::CLASS).iter().all(|i| work.contains(i)) {
                    class_ax.push(ac);
                }
            }
            for ac in anns_by_subject.get(c).map(|v| v.as_slice()).unwrap_or(&[]) {
                class_ax.push(ac);
            }
        }
        for ac in &class_ax {
            axioms.insert((*ac).clone());
        }
        for c in &round {
            axioms.insert(AC::from(Component::DeclareClass(horned_owl::model::DeclareClass(
                model.build.class(c.clone()),
            ))));
        }

        // Properties those axioms use, closed over the property hierarchy
        // (super- and inverse properties, read from the axioms — the reasoner
        // is not consulted for property hierarchies).
        let mut oprops: HashSet<String> = HashSet::new();
        let mut aprops: HashSet<String> = HashSet::new();
        for ac in &class_ax {
            oprops.extend(sig_of(ac, crate::sig::kind::OBJECT_PROPERTY));
            aprops.extend(crate::sig::annotation_properties(&ac.component));
            // An axiom's signature includes its AXIOM ANNOTATIONS: a synonym
            // reification's `hasSynonymType` is a used annotation property and
            // must be carried with its own axioms, not left to the writer's
            // bare-declaration stub. Properties only — an annotation's IRI
            // VALUE names no property.
            fn ann_props(a: &horned_owl::model::Annotation<horned_owl::model::RcStr>, out: &mut HashSet<String>) {
                out.insert(a.ap.0.as_ref().to_string());
                for n in &a.ann {
                    ann_props(n, out);
                }
            }
            for a in &ac.ann {
                ann_props(a, &mut aprops);
            }
        }
        // Runs to a fixpoint when gap-filling is on, and not at all when it is off:
        // the guard is the mode, the exit is the empty round below.
        #[allow(clippy::while_immutable_condition)]
        while fill_gaps {
            let mut fresh: HashSet<String> = HashSet::new();
            for p in &oprops {
                for ac in obj_axioms.get(p).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if matches!(ac.component, Component::DisjointObjectProperties(_)) {
                        continue;
                    }
                    for q in sig_of(ac, crate::sig::kind::OBJECT_PROPERTY) {
                        if !oprops.contains(&q) {
                            fresh.insert(q);
                        }
                    }
                }
            }
            if fresh.is_empty() {
                break;
            }
            oprops.extend(fresh);
        }
        // The property hierarchy is also asked of the reasoner, whose top node
        // caps every answer — so a subset with any object property at all
        // includes (and declares) owl:topObjectProperty.
        if fill_gaps && !oprops.is_empty() {
            oprops.insert("http://www.w3.org/2002/07/owl#topObjectProperty".to_string());
        }
        // Runs to a fixpoint when gap-filling is on, and not at all when it is off:
        // the guard is the mode, the exit is the empty round below.
        #[allow(clippy::while_immutable_condition)]
        while fill_gaps {
            let mut fresh: HashSet<String> = HashSet::new();
            for p in &aprops {
                for ac in ann_prop_axioms.get(p).map(|v| v.as_slice()).unwrap_or(&[]) {
                    for q in crate::sig::annotation_properties(&ac.component) {
                        if !aprops.contains(&q) {
                            fresh.insert(q);
                        }
                    }
                }
                for ac in anns_by_subject.get(p).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if let Component::AnnotationAssertion(aa) = &ac.component {
                        let q = aa.ann.ap.0.as_ref().to_string();
                        if !aprops.contains(&q) {
                            fresh.insert(q);
                        }
                    }
                }
            }
            if fresh.is_empty() {
                break;
            }
            aprops.extend(fresh);
        }

        // Property axioms: wholly within the included properties, touching no
        // dangling class. Their class signatures seed the next round.
        let mut prop_ax: Vec<&AC> = Vec::new();
        for p in &oprops {
            for ac in obj_axioms.get(p).map(|v| v.as_slice()).unwrap_or(&[]) {
                if sig_of(ac, crate::sig::kind::OBJECT_PROPERTY).iter().all(|q| oprops.contains(q))
                    && sig_of(ac, crate::sig::kind::CLASS).iter().all(|c| include_class(c))
                {
                    prop_ax.push(ac);
                }
            }
            for ac in anns_by_subject.get(p).map(|v| v.as_slice()).unwrap_or(&[]) {
                prop_ax.push(ac);
            }
            axioms.insert(AC::from(Component::DeclareObjectProperty(
                horned_owl::model::DeclareObjectProperty(model.build.object_property(p.clone())),
            )));
        }
        for ac in &chains {
            if sig_of(ac, crate::sig::kind::OBJECT_PROPERTY).iter().all(|q| oprops.contains(q)) {
                prop_ax.push(ac);
            }
        }
        for p in &aprops {
            for ac in ann_prop_axioms.get(p).map(|v| v.as_slice()).unwrap_or(&[]) {
                if sig_of(ac, crate::sig::kind::CLASS).iter().all(|c| include_class(c)) {
                    prop_ax.push(ac);
                }
            }
            for ac in anns_by_subject.get(p).map(|v| v.as_slice()).unwrap_or(&[]) {
                prop_ax.push(ac);
            }
            axioms.insert(AC::from(Component::DeclareAnnotationProperty(
                horned_owl::model::DeclareAnnotationProperty(
                    model.build.annotation_property(p.clone()),
                ),
            )));
        }

        let mut next_round: HashSet<String> = HashSet::new();
        let dbg = std::env::var("OM_DEBUG_SUBSET").is_ok();
        for ac in &prop_ax {
            axioms.insert((*ac).clone());
            if !fill_gaps {
                continue;
            }
            for c in sig_of(ac, crate::sig::kind::CLASS) {
                if !work.contains(&c) {
                    if dbg {
                        eprintln!("SUBSET next_round {} via {:?}", c, ac.component);
                    }
                    next_round.insert(c);
                }
            }
        }

        crate::status!(
            "subset: closure round added {} class(es); {} axiom(s) new",
            closure_added,
            axioms.len() - before
        );
        if !fill_gaps || axioms.len() == before {
            break;
        }
        round = next_round;
    }

    let mut ont = horned_owl::ontology::set::SetOntology::new();
    for ac in axioms {
        ont.insert(ac);
    }
    let mut out = Model::of_axioms(ont, &model);
    // Two axioms that name the SAME anonymous expression name the same node, and
    // which expressions are shared that way is a property of the content, not of
    // how it got here — so the subset keeps the source's sharing.
    out.shared_anon = model.shared_anon.clone();
    out.rdf_shared_anon = model.rdf_shared_anon.clone();
    out.owl_shared_owners = model.owl_shared_owners.clone();
    out.span_shared = model.span_shared.clone();
    out.cross_shared = model.cross_shared.clone();
    out.shared_occurrences = model.shared_occurrences.clone();
    // A NEW ontology has a fresh document format: its `rdf:RDF` xmlns block is
    // rebuilt from the entities the subset actually carries, not inherited from
    // the input's declarations.
    out.explicit_prefixes = model.explicit_prefixes.clone();
    out.new_document_format();
    out
}
