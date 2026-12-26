//! Module extraction: syntactic locality modules (⊥, ⊤, ⊥⊤*) and MIREOT.
//!
//! Locality-based module extraction (Cuenca Grau, Horrocks, Kazakov, Sattler)
//! computes a subset M of an ontology O that preserves all entailments over a
//! seed signature Σ. An axiom is added to the module iff it is *not local*
//! w.r.t. the current signature; the signature then grows with that axiom's
//! own entities, and the process iterates to a fixpoint.
//!
//! `om extract --method {BOT,TOP,STAR,MIREOT}` chooses between them.

use std::collections::HashSet;

use horned_owl::model::{
    AnnotatedComponent, Annotation, AnnotationAssertion, AnnotationSubject, AnnotationValue,
    ClassExpression as CE, Component, Individual, MutableOntology, OntologyID, RcStr,
};
use horned_owl::ontology::set::SetOntology;

use crate::locality::{Locality, Reading};
use crate::model::Model;
use crate::sig;


/// A signature: TYPED entities, keyed by IRI with a bitmask of the kinds that
/// IRI carries. See [`crate::sig::kind`] for why the typing is load-bearing.
///
/// A map of masks rather than a set of `(kind, IRI)` pairs so that a locality
/// test — millions of them on a CHEBI-sized mirror — is one hash lookup on a
/// borrowed `&str` and allocates nothing.
#[derive(Default, Clone)]
pub(crate) struct Sigma(std::collections::HashMap<String, u8>);

impl Sigma {
    pub(crate) fn has(&self, kind: u8, iri: &str) -> bool {
        self.0.get(iri).is_some_and(|k| k & kind != 0)
    }
    fn add(&mut self, kind: u8, iri: &str) {
        match self.0.get_mut(iri) {
            Some(k) => *k |= kind,
            None => {
                self.0.insert(iri.to_string(), kind);
            }
        }
    }
    fn add_component(&mut self, comp: &Component<RcStr>) {
        for (k, iri) in sig::typed_signature(comp) {
            self.add(k, &iri);
        }
    }
    /// Every IRI in the signature, whatever its kind. Annotation assertions are
    /// matched by subject IRI with no typing, so this untyped view is what
    /// decides which of them the module keeps.
    fn iris(&self) -> HashSet<String> {
        self.0.keys().cloned().collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    /// ⊥-locality (bottom): the smallest module preserving subsumption of the
    /// seed terms by everything; the standard import module.
    Bot,
    /// ⊤-locality (top).
    Top,
    /// ⊥⊤*-locality (star): the nested module, usually the smallest.
    Star,
}

impl Method {
    pub fn parse(s: &str) -> Option<Method> {
        match s.to_ascii_uppercase().as_str() {
            "BOT" | "BOTTOM" => Some(Method::Bot),
            "TOP" => Some(Method::Top),
            "STAR" | "BOT-TOP" => Some(Method::Star),
            _ => None,
        }
    }
}

/// How to treat OWL individuals when assembling a module (`-n,--individuals`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Individuals {
    /// Assertions take part in the extraction as any axiom does (the default).
    Include,
    /// The module is extracted from the ontology without its assertions.
    Exclude,
    /// As `Exclude`, then every individual the ontology gives a class of the
    /// module as its type, with what is said of it.
    Minimal,
    /// As `Exclude`, then every individual a definition of a class of the module
    /// names, or a class expression below one, with what is said of it.
    Definitions,
}

impl Individuals {
    pub fn parse(s: &str) -> Option<Individuals> {
        match s.to_ascii_lowercase().as_str() {
            "include" => Some(Individuals::Include),
            "exclude" => Some(Individuals::Exclude),
            "minimal" => Some(Individuals::Minimal),
            "definitions" => Some(Individuals::Definitions),
            _ => None,
        }
    }
}

/// How to handle intermediate (non-seed) terms in the module
/// (`-N,--intermediates`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Intermediates {
    /// Keep every term the locality module pulls in (the default).
    All,
    /// Collapse the hierarchy so only seed terms remain as named nodes,
    /// re-linking each seed to its nearest seed ancestor (best-effort).
    Minimal,
    /// Drop every non-seed named class, keeping only the seed terms.
    None,
}

impl Intermediates {
    pub fn parse(s: &str) -> Option<Intermediates> {
        match s.to_ascii_lowercase().as_str() {
            "all" => Some(Intermediates::All),
            "minimal" => Some(Intermediates::Minimal),
            "none" => Some(Intermediates::None),
            _ => None,
        }
    }
}

/// Options controlling how a module is assembled, one per post-extraction flag
/// of `om extract`. The defaults are those flags' defaults.
#[derive(Clone)]
pub struct ExtractOptions {
    /// Copy the source ontology's ontology-level annotations into the module
    /// (`-c,--copy-ontology-annotations`).
    pub copy_ontology_annotations: bool,
    /// Say of every entity of the module which ontology defines it
    /// (`-a,--annotate-with-source`, [`annotate_with_source`]).
    pub annotate_with_source: bool,
    /// How to treat individuals.
    pub individuals: Individuals,
    /// How to treat intermediate terms.
    pub intermediates: Intermediates,
    /// Override the module's ontology IRI (`-O,--output-iri`).
    pub output_iri: Option<String>,
    /// The ontology that defines an entity, by the entity, from a `-s,--sources`
    /// file.
    pub sources: std::collections::HashMap<String, String>,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        ExtractOptions {
            copy_ontology_annotations: false,
            annotate_with_source: false,
            individuals: Individuals::Include,
            intermediates: Intermediates::All,
            output_iri: None,
            sources: std::collections::HashMap::new(),
        }
    }
}

/// Extract a locality-based module for `seed` from `model` with default options.
pub fn extract(model: &Model, seed: &HashSet<String>, method: Method) -> Model {
    let opts = ExtractOptions::default();
    let module = select_individuals(model, locality(model, seed, method, &opts), &opts);
    named(annotated(module, model, &opts), &opts)
}

/// Extract a locality-based module, honoring the post-extraction `opts`.
pub fn extract_with(
    model: &Model,
    seed: &HashSet<String>,
    method: Method,
    opts: &ExtractOptions,
) -> anyhow::Result<Model> {
    let module = select_individuals(model, locality(model, seed, method, opts), opts);
    let module = intermediates(annotated(module, model, opts), seed, opts.intermediates)?;
    Ok(named(module, opts))
}

/// The locality-based module of `seed` in `model`, before the options that
/// trim and annotate it.
fn locality(model: &Model, seed: &HashSet<String>, method: Method, opts: &ExtractOptions) -> Model {
    let comps: Vec<Component<RcStr>> = model.ont.iter().map(|ac| ac.component.clone()).collect();

    // `--individuals exclude` is not a post-filter: every ABox axiom leaves the
    // candidate set BEFORE locality is evaluated. That changes the module, not just
    // its output: a `ClassAssertion(C, a)` with C outside the seed is NOT ⊥-local,
    // so leaving it in pulls C into the signature, and then C's own superclasses
    // follow. Filtering afterwards would give MONDO's `imports/merged_import.owl` a
    // whole IAO fragment — `SubClassOf(IAO_0000027 IAO_0000030)` with neither term
    // in the 27,535-term seed — off the curation-status individuals' type
    // assertions.
    let candidate: Vec<usize> = if opts.individuals != Individuals::Include {
        (0..comps.len()).filter(|&i| !is_abox(&comps[i])).collect()
    } else {
        all_indices(&comps)
    };

    // The seed as a TYPED signature: a seed IRI enters as every entity the SOURCE
    // has under it — and an IRI the source never mentions enters as nothing at
    // all.
    let mut source_kinds: Sigma = Sigma::default();
    for c in &comps {
        source_kinds.add_component(c);
    }
    let mut seed_sig = Sigma::default();
    for iri in seed {
        if let Some(&k) = source_kinds.0.get(iri) {
            seed_sig.add(k, iri);
        }
    }

    let module_idx: Vec<usize> = match method {
        Method::Bot => locality_module(&comps, &seed_sig, Locality::Bot, &candidate),
        Method::Top => locality_module(&comps, &seed_sig, Locality::Top, &candidate),
        Method::Star => star_module(&comps, &seed_sig, &candidate),
    };
    let module: HashSet<usize> = module_idx.into_iter().collect();

    build_output(model, &comps, &module, &seed_sig)
}

/// The ⊥⊤*-module of exactly the axioms `comps` for the seed IRIs, as indices
/// into `comps`: the non-local axioms, then every same- and
/// different-individual axiom naming an individual of the seed or of those
/// axioms. Each seed IRI enters as every kind of entity `comps` use it as.
pub(crate) fn star_module_indices(comps: &[Component<RcStr>], seed: &HashSet<String>) -> Vec<usize> {
    let mut source_kinds: Sigma = Sigma::default();
    for c in comps {
        source_kinds.add_component(c);
    }
    let mut seed_sig = Sigma::default();
    for iri in seed {
        if let Some(&k) = source_kinds.0.get(iri) {
            seed_sig.add(k, iri);
        }
    }
    let mut module = star_module(comps, &seed_sig, &all_indices(comps));
    let mut sigma = seed_sig;
    for &i in &module {
        sigma.add_component(&comps[i]);
    }
    let held: HashSet<usize> = module.iter().copied().collect();
    module.extend((0..comps.len()).filter(|i| !held.contains(i) && is_individual_identity_on(&comps[*i], &sigma)));
    module
}

fn all_indices(comps: &[Component<RcStr>]) -> Vec<usize> {
    (0..comps.len()).collect()
}

/// The named individuals in a module's LOGICAL signature, ignoring individual
/// declarations (which are what the caller is deciding) and annotation
/// subjects/values (an annotation subject is an `IRI`, not an entity).
fn individual_signature_of(module: &Model) -> HashSet<String> {
    use horned_owl::model::NamedIndividual;
    use horned_owl::visitor::immutable::{Visit, Walk};

    #[derive(Default)]
    struct Inds(HashSet<String>);
    impl Visit<RcStr> for Inds {
        fn visit_named_individual(&mut self, i: &NamedIndividual<RcStr>) {
            self.0.insert(i.0.as_ref().to_string());
        }
    }
    let mut walk = Walk::new(Inds::default());
    for ac in module.ont.iter() {
        if matches!(ac.component, Component::DeclareNamedIndividual(_)) {
            continue;
        }
        walk.component(&ac.component);
    }
    walk.into_visit().0
}

/// The assertional (ABox) axioms — the ones `--individuals exclude` removes from
/// the candidate set before locality runs.
fn is_abox(comp: &Component<RcStr>) -> bool {
    use horned_owl::model::Component as C;
    matches!(
        comp,
        C::ClassAssertion(_)
            | C::SameIndividual(_)
            | C::DifferentIndividuals(_)
            | C::ObjectPropertyAssertion(_)
            | C::NegativeObjectPropertyAssertion(_)
            | C::DataPropertyAssertion(_)
            | C::NegativeDataPropertyAssertion(_)
    )
}

/// The ⊥⊤*-module: alternate ⊥ and ⊤ extraction over the shrinking candidate
/// set until it stabilizes.
fn star_module(comps: &[Component<RcStr>], seed: &Sigma, start: &[usize]) -> Vec<usize> {
    let mut candidate: Vec<usize> = start.to_vec();
    loop {
        let after_bot = locality_module(comps, seed, Locality::Bot, &candidate);
        let after_top = locality_module(comps, seed, Locality::Top, &after_bot);
        if after_top.len() == candidate.len() {
            return after_top;
        }
        candidate = after_top;
    }
}

/// Compute the locality module: from `candidate` indices, keep iterating,
/// adding any non-local axiom (growing Σ) until fixpoint.
fn locality_module(
    comps: &[Component<RcStr>],
    seed: &Sigma,
    loc: Locality,
    candidate: &[usize],
) -> Vec<usize> {
    let mut sigma: Sigma = seed.clone();
    let mut in_module = vec![false; comps.len()];
    loop {
        let mut changed = false;
        for &i in candidate {
            if in_module[i] {
                continue;
            }
            if !(Reading { sigma: &sigma, locality: loc }).is_local(&comps[i]) {
                in_module[i] = true;
                sigma.add_component(&comps[i]);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    candidate.iter().copied().filter(|&i| in_module[i]).collect()
}

/// Assemble the output ontology from the module axioms, plus declarations and
/// annotation assertions for every entity in the module signature and seed.
fn build_output(
    model: &Model,
    comps: &[Component<RcStr>],
    module: &HashSet<usize>,
    seed: &Sigma,
) -> Model {
    // Module signature: seed + the signature of every locality axiom. The signature
    // of an *annotated* axiom includes the annotation properties of its axiom
    // annotations, so add those too (e.g. `editor note` used as an axiom annotation
    // on a kept domain/range axiom enters the signature, and the annotations
    // describing it are then kept). Drives the declarations of logical entities and
    // the annotations copied onto signature entities.
    let acs: Vec<&horned_owl::model::AnnotatedComponent<RcStr>> = model.ont.iter().collect();
    let mut sigma: Sigma = seed.clone();
    for &i in module {
        sigma.add_component(&comps[i]);
        for a in acs[i].ann.iter() {
            sigma.add(sig::kind::ANNOTATION_PROPERTY, a.ap.0.as_ref());
            for d in literal_datatypes(&a.av) {
                sigma.add(sig::kind::DATATYPE, &d);
            }
        }
        for d in component_literal_datatypes(&comps[i]) {
            sigma.add(sig::kind::DATATYPE, &d);
        }
    }
    // Annotation assertions are matched by SUBJECT IRI, untyped.
    let module_sig: HashSet<String> = sigma.iris();

    let build: horned_owl::model::Build<RcStr> = horned_owl::model::Build::new();
    let mut ont = SetOntology::new();
    // Every annotation property in the retained module's signature is declared (even
    // ones the source left undeclared), but NOT the OWL/RDFS built-in annotation
    // properties. Collect the properties referenced by the *kept* axioms: each kept
    // axiom's inline (axiom) annotations plus the asserted property of each kept
    // annotation assertion.
    let mut declare_props: HashSet<String> = HashSet::new();
    let mut module_sig_props: HashSet<String> = HashSet::new();
    for (i, ac) in model.ont.iter().enumerate() {
        // Keep the ontology IRI, but drop the versionIRI: a module is a subset of one
        // release of its source, not a version of it, so it is emitted un-versioned.
        if let Component::OntologyID(id) = &ac.component {
            ont.insert(Component::OntologyID(OntologyID {
                iri: id.iri.clone(),
                viri: None,
            }));
            continue;
        }
        let keep = module.contains(&i)
            || is_declaration_of(&ac.component, &sigma)
            // Annotations whose subject is a retained module-signature entity are kept
            // (incl. annotations describing an IAO/RO entity that the logical module
            // references), but not annotations on annotation properties that appear
            // only as properties — those are never in the logical signature.
            || is_annotation_on(&ac.component, &module_sig)
            // The last pass over Σ: for every named individual in it, every
            // same- and different-individual axiom naming it comes back.
            || is_individual_identity_on(&ac.component, &sigma)
            || matches!(ac.component, Component::DocIRI(_));
        if keep {
            for a in ac.ann.iter() {
                declare_props.insert(a.ap.0.as_ref().to_string());
                // The MODULE signature, which is what decides whether a built-in
                // annotation property keeps its declaration. The signature grows only
                // from the signature of each non-local LOGICAL axiom — which includes
                // the properties of that axiom's own annotations — and the source's
                // declarations are added afterwards for the entities in it.
                // Annotation ASSERTIONS come back in that same later pass and never
                // extend the signature, so a property used only in assertions does
                // not qualify.
                if module.contains(&i) {
                    module_sig_props.insert(a.ap.0.as_ref().to_string());
                }
            }
            if let Component::AnnotationAssertion(aa) = &ac.component {
                declare_props.insert(aa.ann.ap.0.as_ref().to_string());
            }
            ont.insert(ac.clone());
        }
    }
    // A built-in annotation property is declared in the module exactly when the
    // SOURCE declares it: no declaration is synthesised for the OWL/RDFS vocabulary,
    // but one the source ontology already made is carried through. OBA declares
    // `rdfs:label` and `rdfs:comment` (and not `rdfs:seeAlso`), and its BOT module
    // keeps precisely those two; exempting the built-ins outright would drop both.
    let source_declares: HashSet<&str> = model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::DeclareAnnotationProperty(d) => Some(d.0 .0.as_ref()),
            _ => None,
        })
        .collect();
    // A built-in annotation property is declared only when the source declares it
    // AND it is in the module signature (see above): OBA declares `rdfs:label`,
    // `rdfs:comment` and `owl:deprecated`, and its BOT module keeps the first two —
    // `owl:deprecated` appears only in annotation assertions. UBERON declares
    // `rdfs:label` too, and its module drops it for the same reason.
    for ap in declare_props.iter().filter(|p| {
        !is_builtin_annotation_property(p)
            || (source_declares.contains(p.as_str()) && module_sig_props.contains(p.as_str()))
    }) {
        ont.insert(Component::DeclareAnnotationProperty(
            horned_owl::model::DeclareAnnotationProperty(build.annotation_property(ap.as_str())),
        ));
    }
    let mut out = Model::of_axioms(ont, &model);
    // A module is a subset of the source, so the source's blank-node identity
    // evidence still describes the axioms it keeps; without it the numbering
    // pass has nothing but structural equality to go on.
    out.carry_meta_from(model);
    out
}

/// Apply `--individuals` to a module extracted from `model`: `exclude` declares an
/// individual only where an axiom names it as one, and `minimal` and
/// `definitions` add individuals back with what is said of them.
fn select_individuals(model: &Model, mut module: Model, opts: &ExtractOptions) -> Model {
    if opts.individuals == Individuals::Include {
        return module;
    }
    module = crate::cmd::select::retain(module, |comp| !is_abox(comp));
    if opts.individuals == Individuals::Exclude {
        // An axiom of individuals alone, such as one enumeration below another,
        // says something of them and of nothing else.
        let of_individuals = |comp: &Component<RcStr>| {
            let signature = sig::typed_signature(comp);
            !signature.is_empty() && signature.iter().all(|(kind, _)| *kind == sig::kind::NAMED_INDIVIDUAL)
        };
        module = crate::cmd::select::retain(module, |comp| {
            matches!(comp, Component::DeclareNamedIndividual(_)) || !of_individuals(comp)
        });
        // The LOGICAL signature, not every IRI the module mentions: an individual
        // that is only the SUBJECT of an annotation assertion is not in it (an
        // annotation subject is an `IRI`, not an entity), so ENVO_01001862 — which
        // reaches ECTO's merged import through three annotation assertions and
        // nothing else — keeps no declaration. ECTO's `IAO_0000078 ≡
        // ObjectOneOf(IAO_0000002 …)` does name its members, and the module
        // declares all nine.
        let named = individual_signature_of(&module);
        return crate::cmd::select::retain(module, |comp| match comp {
            Component::DeclareNamedIndividual(d) => named.contains(d.0 .0.as_ref()),
            _ => true,
        });
    }

    let mut classes = Sigma::default();
    for ac in module.ont.iter() {
        classes.add_component(&ac.component);
    }
    let in_module = |ce: &CE<RcStr>| matches!(ce, CE::Class(c) if classes.has(sig::kind::CLASS, c.0.as_ref()));
    let root = || model.ont.iter().filter(|ac| !model.imported_components.contains(*ac));
    let mut individuals: HashSet<Individual<RcStr>> = HashSet::new();
    for ac in root() {
        match (&ac.component, opts.individuals) {
            (Component::ClassAssertion(ax), Individuals::Minimal) if in_module(&ax.ce) => {
                individuals.insert(ax.i.clone());
            }
            (Component::EquivalentClasses(ax), Individuals::Definitions) if ax.0.iter().any(in_module) => {
                individuals.extend(ax.0.iter().flat_map(named_in));
            }
            (Component::SubClassOf(ax), Individuals::Definitions) if in_module(&ax.sup) => {
                individuals.extend(named_in(&ax.sub));
            }
            _ => {}
        }
    }
    for ac in model.ont.iter().filter(|ac| is_about(&ac.component, &individuals)) {
        module.ont.insert(ac.clone());
    }
    for ac in root() {
        if let Component::AnnotationAssertion(ax) = &ac.component {
            if let AnnotationSubject::IRI(iri) = &ax.subject {
                if individuals.contains(&Individual::Named(horned_owl::model::NamedIndividual(iri.clone()))) {
                    module.ont.insert(ac.clone());
                }
            }
        }
    }
    module
}

/// The classes `ce` names.
fn classes_in(ce: &CE<RcStr>) -> Vec<String> {
    use horned_owl::visitor::immutable::{Visit, Walk};
    #[derive(Default)]
    struct Classes(Vec<String>);
    impl Visit<RcStr> for Classes {
        fn visit_class(&mut self, c: &horned_owl::model::Class<RcStr>) {
            self.0.push(c.0.to_string());
        }
    }
    let mut walk = Walk::new(Classes::default());
    walk.class_expression(ce);
    walk.into_visit().0
}

/// The named individuals `ce` names.
fn named_in(ce: &CE<RcStr>) -> Vec<Individual<RcStr>> {
    use horned_owl::visitor::immutable::{Visit, Walk};
    #[derive(Default)]
    struct Named(Vec<Individual<RcStr>>);
    impl Visit<RcStr> for Named {
        fn visit_named_individual(&mut self, i: &horned_owl::model::NamedIndividual<RcStr>) {
            self.0.push(Individual::Named(i.clone()));
        }
    }
    let mut walk = Walk::new(Named::default());
    walk.class_expression(ce);
    walk.into_visit().0
}

/// Whether `comp` is an assertion about one of `individuals`: of its type, of a
/// property it is the subject of, or that it is or is not another.
fn is_about(comp: &Component<RcStr>, individuals: &HashSet<Individual<RcStr>>) -> bool {
    match comp {
        Component::ClassAssertion(ax) => individuals.contains(&ax.i),
        Component::ObjectPropertyAssertion(ax) => individuals.contains(&ax.from),
        Component::NegativeObjectPropertyAssertion(ax) => individuals.contains(&ax.from),
        Component::DataPropertyAssertion(ax) => individuals.contains(&ax.from),
        Component::NegativeDataPropertyAssertion(ax) => individuals.contains(&ax.from),
        Component::SameIndividual(ax) => ax.0.iter().any(|i| individuals.contains(i)),
        Component::DifferentIndividuals(ax) => ax.0.iter().any(|i| individuals.contains(i)),
        _ => false,
    }
}

/// Apply `--intermediates` to a module of the terms `seed`. Under `minimal`
/// the module is collapsed at threshold 2, keeping the terms. Under `none`
/// every class goes but the terms and those a term's superclasses, equivalents
/// and disjoints name, `owl:Thing` like any other, with every axiom naming one
/// that goes, and nothing bridges across them.
fn intermediates(mut module: Model, seed: &HashSet<String>, mode: Intermediates) -> anyhow::Result<Model> {
    match mode {
        Intermediates::All => Ok(module),
        Intermediates::Minimal => {
            use crate::cmd::collapse::{collapse, Passes};
            Ok(collapse(module, 2, seed, Passes::One)?.0)
        }
        Intermediates::None => {
            let of_seed = |ce: &CE<RcStr>| matches!(ce, CE::Class(c) if seed.contains(c.0.as_ref()));
            let mut keep: HashSet<String> = seed.clone();
            let mut classes: HashSet<String> = HashSet::new();
            for ac in module.ont.iter() {
                let named = sig::typed_signature(&ac.component).into_iter().filter(|(k, _)| *k == sig::kind::CLASS);
                classes.extend(named.map(|(_, iri)| iri));
                let beside_seed: &[CE<RcStr>] = match &ac.component {
                    Component::SubClassOf(ax) if of_seed(&ax.sub) => std::slice::from_ref(&ax.sup),
                    Component::EquivalentClasses(ax) if ax.0.iter().any(of_seed) => &ax.0,
                    Component::DisjointClasses(ax) if ax.0.iter().any(of_seed) => &ax.0,
                    _ => &[],
                };
                keep.extend(beside_seed.iter().flat_map(classes_in));
            }
            classes.retain(|c| !keep.contains(c));
            crate::cmd::collapse::remove_classes(&mut module, &classes)?;
            Ok(module)
        }
    }
}

/// Apply the options that annotate a module: the source's ontology annotations
/// copied, and the ontology that defines each entity stated.
fn annotated(mut module: Model, source: &Model, opts: &ExtractOptions) -> Model {
    if opts.copy_ontology_annotations {
        copy_header(&mut module, ontology_annotations(source));
    }
    if opts.annotate_with_source {
        annotate_with_source(&mut module, &opts.sources);
    }
    module
}

/// Apply to a `subset` module the options every module has. `header` is the
/// source's [`ontology_annotations`]. They are copied once the ontology that
/// defines each entity is stated, so none is stated of a property or a
/// datatype only the header names.
pub(crate) fn finish_subset(
    mut module: Model,
    header: Vec<AnnotatedComponent<RcStr>>,
    opts: &ExtractOptions,
) -> Model {
    if opts.annotate_with_source {
        annotate_with_source(&mut module, &opts.sources);
    }
    if opts.copy_ontology_annotations {
        copy_header(&mut module, header);
    }
    named(module, opts)
}

/// The annotations `model` has on the ontology itself.
pub(crate) fn ontology_annotations(model: &Model) -> Vec<AnnotatedComponent<RcStr>> {
    model.ont.iter().filter(|ac| matches!(ac.component, Component::OntologyAnnotation(_))).cloned().collect()
}

/// Give `module` the ontology annotations `header`.
fn copy_header(module: &mut Model, header: Vec<AnnotatedComponent<RcStr>>) {
    for annotation in header {
        module.ont.insert(annotation);
    }
}

const IS_DEFINED_BY: &str = "http://www.w3.org/2000/01/rdf-schema#isDefinedBy";

/// State of every entity `module` names, with an `rdfs:isDefinedBy`, which
/// ontology defines it, unless the module states one: the one `sources` gives it,
/// else the one its IRI says.
fn annotate_with_source(module: &mut Model, sources: &std::collections::HashMap<String, String>) {
    let build: horned_owl::model::Build<RcStr> = horned_owl::model::Build::new();
    let mut entities: HashSet<String> =
        crate::io::entities::signature(module).into_iter().map(|(_, iri)| iri).collect();
    for ac in module.ont.iter() {
        if let Component::AnnotationAssertion(aa) = &ac.component {
            if let AnnotationSubject::IRI(subject) = &aa.subject {
                if aa.ann.ap.0.as_ref() == IS_DEFINED_BY {
                    entities.remove(subject.as_ref());
                }
            }
        }
    }
    for entity in entities {
        let Some(source) = sources.get(&entity).cloned().or_else(|| defining_ontology(&entity)) else {
            status!("extract: the ontology that defines {entity} cannot be told from its IRI");
            continue;
        };
        module.ont.insert(Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(build.iri(entity)),
            ann: Annotation {
                ann: Default::default(),
                ap: build.annotation_property(IS_DEFINED_BY),
                av: AnnotationValue::IRI(build.iri(source)),
            },
        }));
    }
}

/// The ontology an entity's IRI says it is from: what comes before its last `#`,
/// `_` or `/`, in lower case, as an `.owl` document.
fn defining_ontology(entity: &str) -> Option<String> {
    let by = ['#', '_', '/'].into_iter().find(|by| entity.contains(*by))?;
    let base = entity[..entity.rfind(by)?].to_lowercase();
    Some(if by == '#' && entity.contains(".owl#") { base } else { format!("{base}.owl") })
}

/// Give a module the ontology IRI `-O,--output-iri` names.
fn named(mut module: Model, opts: &ExtractOptions) -> Model {
    // A fresh IRI builder; interned IRIs compare by value across `Build`s.
    let build: horned_owl::model::Build<RcStr> = horned_owl::model::Build::new();

    // -O,--output-iri: set the module's ontology IRI.
    if let Some(iri) = &opts.output_iri {
        let kept: Vec<_> = module
            .ont
            .iter()
            .filter(|ac| !matches!(ac.component, Component::OntologyID(_)))
            .cloned()
            .collect();
        let mut ont = SetOntology::new();
        for ac in kept {
            ont.insert(ac);
        }
        ont.insert(Component::OntologyID(OntologyID {
            iri: crate::model::ontology_iri_as_made(&build, iri),
            viri: None,
        }));
        let carried = std::mem::replace(&mut module, Model::new());
        module = Model::of_axioms(ont, &carried);
        // Setting `-O` rebuilds the ontology set; it must not also discard the
        // carried state (blank-node sharing, reification order, prefixes) that the
        // module reached here with.
        module.carry_meta_from(&carried);
    }

    module
}

/// The ontology IRI of `model`, if it declares one.
fn ontology_iri(model: &Model) -> Option<String> {
    for ac in model.ont.iter() {
        if let Component::OntologyID(id) = &ac.component {
            if let Some(iri) = &id.iri {
                return Some(iri.as_ref().to_string());
            }
        }
    }
    None
}

/// The datatype IRI of a typed literal annotation value. A literal's datatype is
/// part of its axiom's signature, so a datatype the source DECLARES and then uses
/// only as the type of an annotation literal — `xsd:boolean` on
/// `owl:deprecated "true"` — belongs in the module signature and keeps its
/// declaration. Without it the module drops the declaration and its Datatypes
/// section loses that entry — and in EFO's import modules `xsd:boolean` is the
/// only declared datatype, so the section and its banner go with it.
fn literal_datatypes(av: &horned_owl::model::AnnotationValue<RcStr>) -> Vec<String> {
    match av {
        horned_owl::model::AnnotationValue::Literal(
            horned_owl::model::Literal::Datatype { datatype_iri, .. },
        ) => vec![datatype_iri.as_ref().to_string()],
        _ => Vec::new(),
    }
}

/// The same, over a component's own annotation assertions.
fn component_literal_datatypes(comp: &Component<RcStr>) -> Vec<String> {
    match comp {
        Component::AnnotationAssertion(aa) => literal_datatypes(&aa.ann.av),
        _ => Vec::new(),
    }
}

/// Whether `comp` is an entity declaration.
fn is_declaration(comp: &Component<RcStr>) -> bool {
    matches!(
        comp,
        Component::DeclareClass(_)
            | Component::DeclareObjectProperty(_)
            | Component::DeclareDataProperty(_)
            | Component::DeclareAnnotationProperty(_)
            | Component::DeclareNamedIndividual(_)
            | Component::DeclareDatatype(_)
    )
}

/// The named individuals a component mentions as individuals: the individual part
/// of its typed signature.
fn named_individuals(comp: &Component<RcStr>) -> Vec<String> {
    use horned_owl::model::Component as C;
    let one = |i: &horned_owl::model::Individual<RcStr>| individual_iri(i).into_iter().collect();
    match comp {
        C::DeclareNamedIndividual(d) => vec![d.0 .0.as_ref().to_string()],
        C::ClassAssertion(ax) => one(&ax.i),
        C::ObjectPropertyAssertion(ax) => {
            individual_iri(&ax.from).into_iter().chain(individual_iri(&ax.to)).collect()
        }
        C::NegativeObjectPropertyAssertion(ax) => {
            individual_iri(&ax.from).into_iter().chain(individual_iri(&ax.to)).collect()
        }
        C::DataPropertyAssertion(ax) => one(&ax.from),
        C::NegativeDataPropertyAssertion(ax) => one(&ax.from),
        C::SameIndividual(ax) => ax.0.iter().filter_map(individual_iri).collect(),
        C::DifferentIndividuals(ax) => ax.0.iter().filter_map(individual_iri).collect(),
        _ => Vec::new(),
    }
}

/// The IRI of a named individual (anonymous individuals yield none).
fn individual_iri(i: &horned_owl::model::Individual<RcStr>) -> Option<String> {
    match i {
        horned_owl::model::Individual::Named(n) => Some(n.0.as_ref().to_string()),
        horned_owl::model::Individual::Anonymous(_) => None,
    }
}

/// The OWL 2 / RDFS built-in annotation properties, which never get a synthesised
/// `Declaration` — they are part of the language, not the ontology's vocabulary.
/// An extracted module declares every *other* annotation property it references
/// and skips these.
fn is_builtin_annotation_property(iri: &str) -> bool {
    matches!(
        iri,
        "http://www.w3.org/2000/01/rdf-schema#label"
            | "http://www.w3.org/2000/01/rdf-schema#comment"
            | "http://www.w3.org/2000/01/rdf-schema#seeAlso"
            | "http://www.w3.org/2000/01/rdf-schema#isDefinedBy"
            | "http://www.w3.org/2002/07/owl#deprecated"
            | "http://www.w3.org/2002/07/owl#versionInfo"
            | "http://www.w3.org/2002/07/owl#backwardCompatibleWith"
            | "http://www.w3.org/2002/07/owl#incompatibleWith"
            | "http://www.w3.org/2002/07/owl#priorVersion"
    )
}

fn is_declaration_of(comp: &Component<RcStr>, sigma: &Sigma) -> bool {
    if !matches!(
        comp,
        Component::DeclareClass(_)
            | Component::DeclareObjectProperty(_)
            | Component::DeclareDataProperty(_)
            | Component::DeclareAnnotationProperty(_)
            | Component::DeclareNamedIndividual(_)
            | Component::DeclareDatatype(_)
    ) {
        return false;
    }
    // Declarations are taken from the SOURCE per TYPED entity of Σ, so
    // `Declaration(Class(X))` comes back only where X is in Σ as a class — not
    // where X reached Σ as the individual it is also punned as.
    sig::typed_signature(comp).iter().any(|(k, iri)| sigma.has(*k, iri))
}

fn is_annotation_on(comp: &Component<RcStr>, sig: &HashSet<String>) -> bool {
    match comp {
        Component::AnnotationAssertion(aa) => match &aa.subject {
            horned_owl::model::AnnotationSubject::IRI(iri) => sig.contains(iri.as_ref()),
            _ => false,
        },
        _ => false,
    }
}

/// Whether `comp` is a same/different-individual axiom naming an individual of
/// the module signature. Locality ignores every such axiom, so these are added
/// back once the signature is known.
fn is_individual_identity_on(comp: &Component<RcStr>, sigma: &Sigma) -> bool {
    matches!(
        comp,
        Component::SameIndividual(_) | Component::DifferentIndividuals(_)
    ) && named_individuals(comp)
        .iter()
        .any(|i| sigma.has(sig::kind::NAMED_INDIVIDUAL, i))
}

// --- MIREOT --------------------------------------------------------------

/// The MIREOT module of `model` (see [`crate::mireot`]): the `lower` terms with
/// their ancestors up to the `upper` terms, and the `branch` terms with their
/// descendants, each IRI naming every entity it is in `model`'s own signature.
/// Lower terms given, even ones `model` does not name, give the module
/// `model`'s ontology IRI and version IRI; branch terms alone give it none.
/// Under `copy_ontology_annotations` it takes `model`'s ontology annotations
/// and declares each property they use but the built-in ones.
pub fn mireot(
    model: &Model,
    lower: &[String],
    upper: &[String],
    branch: &[String],
    copy_ontology_annotations: bool,
    intermediates: Intermediates,
) -> anyhow::Result<Model> {
    let closure = crate::mireot::closure_of(model)?;
    let source = crate::mireot::Source::new(closure.as_ref().unwrap_or(model), model);
    let (lower_terms, upper_terms, branch_terms) = (source.resolve(lower), source.resolve(upper), source.resolve(branch));
    let spec = crate::mireot::Spec {
        lower: &lower_terms,
        upper: &upper_terms,
        branch: &branch_terms,
        only_annotations: None,
        intermediates,
    };
    let mut ont = crate::mireot::module(&source, &spec)?;
    let build: horned_owl::model::Build<RcStr> = horned_owl::model::Build::new();
    for ac in source.root() {
        match &ac.component {
            Component::OntologyID(_) if !lower.is_empty() => {
                ont.insert(ac.component.clone());
            }
            Component::OntologyAnnotation(oa) if copy_ontology_annotations => {
                ont.insert((*ac).clone());
                if !is_builtin_annotation_property(oa.0.ap.0.as_ref()) {
                    ont.insert(Component::DeclareAnnotationProperty(horned_owl::model::DeclareAnnotationProperty(
                        build.annotation_property(oa.0.ap.0.as_ref()),
                    )));
                }
            }
            _ => {}
        }
    }
    Ok(Model::of_axioms(ont, &model))
}
