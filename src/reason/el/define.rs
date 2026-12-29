//! Definitions put on top of a saturated ontology, one at a time.
//!
//! A command that asks one ontology about many classes of its own making —
//! `merge-species`, which defines "part of the human" and then "part of the
//! mouse" to see what each is a superclass of — saturates the ontology once.
//! Each definition is added to the saturated state, saturation goes on from
//! there, and the definition is taken out again before the next.
//!
//! The answers are those of classifying the ontology and the definition
//! together. Saturation only ever adds conclusions, and what it ends with is
//! the least set the rules are closed over, whatever order they fire in; so
//! starting from what the ontology alone concludes reaches the same set.
//! Union elimination is outside that argument, since what it concludes depends on
//! the order it draws conclusions in; a [`Definable`] is classified without it.

use std::cell::UnsafeCell;
use std::ops::Deref;

use super::*;

/// A classified ontology that takes on one definition at a time.
pub struct Definable {
    /// The interning tables the definition's normal forms are made with. The
    /// names of concepts and roles are in `classified` instead, except while a
    /// definition is being normalized.
    builder: Builder,
    ax: Axioms,
    /// The saturated state. Its subsumer sets are in `classified` while they
    /// are being read.
    shared: Shared,
    classified: Reasoner,
    /// The roles of the ontology a definition can be over.
    roles: Vec<RId>,
}

impl Definable {
    /// Classify `model`, to take definitions over `roles`.
    pub fn of<'r>(model: &Model, roles: impl IntoIterator<Item = &'r str>) -> Definable {
        let _unions = eliminate_unions(false);
        let _mem_guard = spawn_mem_watchdog();
        let t0 = crate::time::Instant::now();
        let timing = std::env::var_os("OWLMAKE_TIMING").is_some();
        let mut builder = Reasoner::normalize(model, &[], None, t0, timing);
        builder.inline_passthrough_conjunctions(timing);
        let roles: Vec<RId> =
            roles.into_iter().filter_map(|r| builder.role_to_rid.get(r).copied()).collect();
        let ax = builder.index(Links::Read(&roles));
        builder.nfs = Vec::new();
        let n_classes = builder.class_iri.len();
        let mut individuals: Vec<CId> = builder.individuals.iter().copied().collect();
        individuals.sort_unstable();
        let workers = workers_for(n_classes);
        let shared = if workers > 1 {
            saturate_parallel(
                &ax,
                n_classes,
                &builder.asked_about(),
                &builder.top_roles,
                &individuals,
                workers,
            )
        } else {
            let shared = Shared::new(n_classes);
            let mut agenda = Vec::new();
            let mut push = |m| agenda.push(m);
            for c in builder.asked_about() {
                open_context(&ax, c, &mut push);
            }
            seed_universal_role(&ax, &builder.top_roles, &individuals, &mut push);
            saturate_shared(&ax, &shared, agenda, &mut ());
            shared
        };
        if timing {
            status!("el: saturated in {:.1}s [RSS {} MB]", t0.elapsed().as_secs_f64(), vmrss_mb());
        }
        let classified = builder.classified(State::default(), false);
        Definable { builder, ax, shared, classified, roles }
    }

    /// The classification of the ontology with `name ≡ role some filler` in it,
    /// until the value returned is dropped. `role` is one of those given to
    /// [`Self::of`]: the links of another may have been left out.
    pub fn define(&mut self, name: &str, role: &str, filler: &str) -> Defined<'_> {
        if let Some(r) = self.builder.role_to_rid.get(role) {
            assert!(self.roles.contains(r), "a definition over <{role}>, which was not given to be defined over");
        }
        let before = Before {
            concepts: self.classified.class_iri.len(),
            roles: self.classified.role_iri.len(),
            named: self.classified.named.len(),
        };
        let build = horned_owl::model::Build::new_rc();
        self.lend_names();
        self.builder.process_tbox(&Component::EquivalentClasses(horned_owl::model::EquivalentClasses(vec![
            CE::Class(build.class(name)),
            CE::ObjectSomeValuesFrom {
                ope: OPE::ObjectProperty(build.object_property(role)),
                bce: Box::new(CE::Class(build.class(filler))),
            },
        ])));
        let forms = std::mem::take(&mut self.builder.nfs);
        self.lend_names();

        let concepts = self.classified.class_iri.len();
        for c in before.concepts..concepts {
            let named = self.classified.class_iri[c].is_some();
            self.classified.is_named.push(named);
            if named {
                self.classified.named.push(c as CId);
            }
        }
        self.shared.resize(concepts);

        // What the new contexts start from, and what the new normal forms
        // conclude in the contexts already saturated.
        let mut added = Undo::default();
        let mut agenda = Vec::new();
        let mut indexed = Vec::new();
        for form in forms {
            indexed.push(self.index_form(form, before.concepts, &mut added));
            self.conclude(form, before.concepts, &mut agenda);
        }
        for &c in &self.classified.named[before.named..] {
            open_context(&self.ax, c, &mut |m| agenda.push(m));
        }
        saturate_shared(&self.ax, &self.shared, agenda, &mut added);
        self.lend_subsumers();
        Defined { ontology: self, before, indexed, added }
    }

    /// Hand the concept and role names from the classification to the builder,
    /// or back.
    fn lend_names(&mut self) {
        std::mem::swap(&mut self.builder.class_iri, &mut self.classified.class_iri);
        std::mem::swap(&mut self.builder.iri_to_cid, &mut self.classified.iri_to_cid);
        std::mem::swap(&mut self.builder.role_iri, &mut self.classified.role_iri);
    }

    /// Hand the subsumer sets from the saturated state to the classification.
    fn lend_subsumers(&mut self) {
        let s = std::mem::take(&mut self.shared.s);
        self.classified.state.s = s.into_iter().map(UnsafeCell::into_inner).collect();
    }

    /// Hand the subsumer sets back.
    fn return_subsumers(&mut self) {
        let s = std::mem::take(&mut self.classified.state.s);
        self.shared.s = s.into_iter().map(UnsafeCell::new).collect();
    }

    /// The contexts among the first `concepts` that `d` subsumes.
    fn subsumed_by(&self, d: CId, concepts: usize) -> Vec<CId> {
        if d as usize >= concepts {
            return Vec::new();
        }
        // SAFETY: nothing is saturating, so no cell is being written.
        (0..concepts as CId).filter(|&c| unsafe { &*self.shared.s[c as usize].get() }.contains(&d)).collect()
    }

    /// Index a normal form, so that saturation applies it.
    fn index_form(&mut self, form: Nf, concepts: usize, added: &mut Undo) -> Indexed {
        let ax = &mut self.ax;
        let mut indexed = Indexed { form, new_role: false, new_pair: false, new_filler: false, first: false };
        match form {
            Nf::Sub(a, b) => ax.sub.entry(a).or_default().push(b),
            Nf::And(a, b, c) => {
                ax.conj.entry(a).or_default().push((b, c));
                ax.conj.entry(b).or_default().push((a, c));
            }
            Nf::SomeSup(a, r, b) => ax.some_sup.entry(a).or_default().push((r, b)),
            Nf::Decomp(c, a) => ax.decomp.entry(c).or_default().push(a),
            Nf::SomeSub(r, a, b) => {
                ax.some_sub.entry((r, a)).or_default().push(b);
                indexed.first = !std::mem::replace(&mut ax.some_sub_any, true);
                indexed.new_role = ax.some_sub_roles.insert(r);
                let fillers = ax.some_sub_fillers.entry(r).or_default();
                if let Err(at) = fillers.binary_search(&a) {
                    fillers.insert(at, a);
                    indexed.new_pair = true;
                }
                indexed.new_filler = ax.filler_concepts.insert(a);
                if indexed.new_filler {
                    // Saturation keeps the fillers of a context as they enter
                    // it, so one that is already there is recorded here.
                    for c in self.subsumed_by(a, concepts) {
                        self.shared.fillsubs[c as usize].get_mut().push(a);
                        added.filler(c);
                    }
                }
            }
        }
        indexed
    }

    /// Take a normal form out of the index: the last one [`Self::index_form`]
    /// put there.
    fn unindex_form(&mut self, indexed: Indexed) {
        fn pop<K: std::hash::Hash + Eq, V>(map: &mut HashMap<K, Vec<V>>, key: K) {
            if let Some(v) = map.get_mut(&key) {
                v.pop();
                if v.is_empty() {
                    map.remove(&key);
                }
            }
        }
        let ax = &mut self.ax;
        match indexed.form {
            Nf::Sub(a, _) => pop(&mut ax.sub, a),
            Nf::And(a, b, _) => {
                pop(&mut ax.conj, b);
                pop(&mut ax.conj, a);
            }
            Nf::SomeSup(a, ..) => pop(&mut ax.some_sup, a),
            Nf::Decomp(c, _) => pop(&mut ax.decomp, c),
            Nf::SomeSub(r, a, _) => {
                pop(&mut ax.some_sub, (r, a));
                if indexed.new_pair {
                    if let Some(fillers) = ax.some_sub_fillers.get_mut(&r) {
                        fillers.retain(|&f| f != a);
                    }
                }
                if indexed.new_role {
                    ax.some_sub_roles.remove(&r);
                    ax.some_sub_fillers.remove(&r);
                }
                if indexed.new_filler {
                    ax.filler_concepts.remove(&a);
                }
                if indexed.first {
                    ax.some_sub_any = false;
                }
            }
        }
    }

    /// What a normal form concludes in the first `concepts` contexts, from what
    /// is saturated there already.
    fn conclude(&self, form: Nf, concepts: usize, agenda: &mut Vec<PMsg>) {
        // SAFETY (here and below): nothing is saturating, so no cell is being
        // written.
        let subsumers = |c: CId| unsafe { &*self.shared.s[c as usize].get() };
        match form {
            Nf::Sub(a, b) => {
                agenda.extend(self.subsumed_by(a, concepts).into_iter().map(|x| PMsg::Sub(x, b)));
            }
            Nf::And(a, b, c) => agenda.extend(
                self.subsumed_by(a, concepts)
                    .into_iter()
                    .filter(|&x| subsumers(x).contains(&b))
                    .map(|x| PMsg::SubC(x, c)),
            ),
            Nf::Decomp(c, a) => {
                if (c as usize) < concepts {
                    agenda.push(PMsg::Sub(c, a));
                }
            }
            Nf::SomeSup(a, r, f) => {
                for x in self.subsumed_by(a, concepts) {
                    for &s in role_supers(&self.ax, &r) {
                        agenda.push(PMsg::Back(f, s, x));
                        if self.ax.chain_second_roles.contains(&s) {
                            agenda.push(PMsg::Fwd(x, s, f));
                        }
                    }
                }
            }
            Nf::SomeSub(r, a, e) => {
                for y in self.subsumed_by(a, concepts) {
                    let back = unsafe { &*self.shared.back[y as usize].get() };
                    if let Some(xs) = back.get(&r) {
                        xs.each(|x| agenda.push(PMsg::Sub(x, e)));
                    }
                }
            }
        }
    }
}

/// Apply every conclusion on `agenda`, and those that follow, on this thread.
fn saturate_shared(ax: &Axioms, shared: &Shared, mut agenda: Vec<PMsg>, added: &mut impl Additions) {
    let (mut inserted, mut links) = (0, 0);
    while let Some(m) = agenda.pop() {
        process_pmsg(m, 0, 1, shared, ax, &mut agenda, &mut [], &mut inserted, &mut links, added);
    }
}

/// An ontology classified with one definition in it (see [`Definable::define`]).
/// Dropping it takes the definition out.
pub struct Defined<'a> {
    ontology: &'a mut Definable,
    before: Before,
    indexed: Vec<Indexed>,
    added: Undo,
}

impl Deref for Defined<'_> {
    type Target = Reasoner;

    fn deref(&self) -> &Reasoner {
        &self.ontology.classified
    }
}

impl Drop for Defined<'_> {
    fn drop(&mut self) {
        let Before { concepts, roles, named } = self.before;
        let o = &mut *self.ontology;
        o.return_subsumers();
        o.shared.resize(concepts);
        std::mem::take(&mut self.added).undo(&mut o.shared);
        while let Some(form) = self.indexed.pop() {
            o.unindex_form(form);
        }
        for iri in o.classified.class_iri.drain(concepts..).flatten() {
            o.classified.iri_to_cid.remove(&iri);
        }
        for iri in o.classified.role_iri.drain(roles..) {
            o.builder.role_to_rid.remove(&iri);
        }
        o.classified.named.truncate(named);
        o.classified.is_named.truncate(concepts);
        o.builder.kind.truncate(concepts);
        o.builder.expr_memo.retain(|_, c| (*c as usize) < concepts);
    }
}

/// How many concepts, roles and named classes there were before a definition.
#[derive(Clone, Copy)]
struct Before {
    concepts: usize,
    roles: usize,
    named: usize,
}

/// A normal form put in the index, and what of the index it was the first to
/// state.
struct Indexed {
    form: Nf,
    new_role: bool,
    new_pair: bool,
    new_filler: bool,
    first: bool,
}

/// What saturating a definition added to the state, to be taken out with it.
#[derive(Default)]
struct Undo {
    subsumers: Vec<(CId, CId)>,
    fillers: Vec<CId>,
    back: Vec<(CId, RId, CId)>,
    fwd: Vec<(CId, RId, CId)>,
    union_subs: Vec<(CId, CId)>,
}

impl Additions for Undo {
    fn subsumer(&mut self, c: CId, d: CId) {
        self.subsumers.push((c, d));
    }
    fn filler(&mut self, c: CId) {
        self.fillers.push(c);
    }
    fn back(&mut self, c: CId, r: RId, x: CId) {
        self.back.push((c, r, x));
    }
    fn fwd(&mut self, c: CId, r: RId, z: CId) {
        self.fwd.push((c, r, z));
    }
    fn union_sub(&mut self, d: CId, x: CId) {
        self.union_subs.push((d, x));
    }
}

impl Undo {
    /// Take the additions out of `shared`, which no longer holds the contexts
    /// that came with the definition.
    fn undo(self, shared: &mut Shared) {
        for (c, d) in self.subsumers {
            if let Some(s) = shared.s.get_mut(c as usize) {
                s.get_mut().remove(&d);
            }
        }
        for c in self.fillers {
            if let Some(fillers) = shared.fillsubs.get_mut(c as usize) {
                fillers.get_mut().pop();
            }
        }
        for (links, added) in [(&mut shared.back, self.back), (&mut shared.fwd, self.fwd)] {
            for (c, r, x) in added {
                if let Some(of_role) = links.get_mut(c as usize).and_then(|l| l.get_mut().get_mut(&r)) {
                    of_role.remove(x);
                }
            }
        }
        for (d, x) in self.union_subs {
            if let Some(subs) = shared.usubs.get_mut(d as usize) {
                subs.get_mut().remove(&x);
            }
        }
    }
}

impl Shared {
    /// Hold `n` contexts: new ones are empty, and those from the `n`th on are
    /// dropped.
    fn resize(&mut self, n: usize) {
        self.s.resize_with(n, Default::default);
        self.back.resize_with(n, Default::default);
        self.fwd.resize_with(n, Default::default);
        self.usubs.resize_with(n, Default::default);
        self.fillsubs.resize_with(n, Default::default);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horned_owl::model::{
        Build, ClassAssertion, DisjointClasses, EquivalentClasses, MutableOntology, ObjectPropertyAssertion,
        ObjectPropertyDomain, ObjectPropertyRange, ReflexiveObjectProperty, SubClassOf, SubObjectPropertyOf,
        TransitiveObjectProperty,
    };

    /// What a caller reads off a classification. An unsatisfiable class is below
    /// every class, and which of them a classification records under it is not
    /// settled, so only that it is unsatisfiable counts.
    #[derive(Debug, PartialEq)]
    struct Answers {
        all: Vec<(String, String)>,
        direct: Vec<(String, String)>,
        equivalent: Vec<(String, String)>,
        unsatisfiable: Vec<String>,
        below: Vec<String>,
        /// Each individual's types, or nothing for an inconsistent ontology.
        types: Option<Vec<(String, String)>>,
    }

    fn answers(r: &Reasoner, of: &str) -> Answers {
        let unsatisfiable = r.unsatisfiable();
        let satisfiable = |c: &String| !unsatisfiable.contains(c);
        let below: Vec<String> = r.subclasses(of).into_iter().filter(satisfiable).collect();
        assert_eq!(
            r.direct_subsumptions_of(&below),
            r.direct_subsumptions().into_iter().filter(|(c, _)| below.contains(c)).collect::<Vec<_>>()
        );
        for c in &below {
            assert!(r.superclasses(c).any(|s| s == of));
        }
        Answers {
            all: r.all_subsumptions().into_iter().filter(|(c, _)| satisfiable(c)).collect(),
            direct: r.direct_subsumptions(),
            equivalent: r.equivalent_class_pairs().into_iter().filter(|(c, _)| satisfiable(c)).collect(),
            types: r.is_consistent().then(|| r.instance_types()),
            below,
            unsatisfiable,
        }
    }

    /// A stream of small numbers, the same for the same seed.
    struct Numbers(u64);

    impl Numbers {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
    }

    struct Made {
        b: Build<RcStr>,
        n: Numbers,
    }

    impl Made {
        fn class(&mut self) -> CE<RcStr> {
            let i = self.n.below(9);
            CE::Class(self.b.class(format!("urn:c{i}")))
        }

        fn role(&mut self) -> OPE<RcStr> {
            let i = self.n.below(4);
            OPE::ObjectProperty(self.b.object_property(format!("urn:r{i}")))
        }

        fn individual(&mut self) -> Individual<RcStr> {
            let i = self.n.below(3);
            Individual::Named(self.b.named_individual(format!("urn:i{i}")))
        }

        fn expression(&mut self, depth: u64) -> CE<RcStr> {
            match self.n.below(if depth == 0 { 3 } else { 8 }) {
                0..=2 => self.class(),
                7 if self.n.below(2) == 0 => CE::ObjectHasSelf(self.role()),
                7 => CE::ObjectUnionOf(vec![self.class(), self.expression(depth - 1)]),
                3..=5 => {
                    let ope = self.role();
                    CE::ObjectSomeValuesFrom { ope, bce: Box::new(self.expression(depth - 1)) }
                }
                _ => {
                    let members = 2 + self.n.below(3);
                    CE::ObjectIntersectionOf((0..members).map(|_| self.expression(depth - 1)).collect())
                }
            }
        }

        fn axiom(&mut self) -> Component<RcStr> {
            match self.n.below(18) {
                0..=6 => SubClassOf { sub: self.expression(1), sup: self.expression(2) }.into(),
                7..=9 => EquivalentClasses(vec![self.class(), self.expression(2)]).into(),
                10 => DisjointClasses(vec![self.class(), self.class()]).into(),
                11 => ObjectPropertyDomain { ope: self.role(), ce: self.class() }.into(),
                12 => ObjectPropertyRange { ope: self.role(), ce: self.class() }.into(),
                13 => match self.n.below(4) {
                    0 => ReflexiveObjectProperty(self.role()).into(),
                    _ => TransitiveObjectProperty(self.role()).into(),
                },
                14 => SubObjectPropertyOf {
                    sub: SOPE::ObjectPropertyExpression(self.role()),
                    sup: self.role(),
                }
                .into(),
                15 => ClassAssertion { ce: self.expression(1), i: self.individual() }.into(),
                16 => ObjectPropertyAssertion { ope: self.role(), from: self.individual(), to: self.individual() }
                    .into(),
                _ => {
                    let links = 2 + self.n.below(2);
                    SubObjectPropertyOf {
                        sub: SOPE::ObjectPropertyChain((0..links).map(|_| self.role()).collect()),
                        sup: self.role(),
                    }
                    .into()
                }
            }
        }
    }

    /// A small ontology, the same for the same seed, and what it was made with.
    fn ontology(seed: u64) -> (Model, Made) {
        let mut made = Made { b: Build::new_rc(), n: Numbers(seed) };
        let mut model = Model::new();
        for _ in 0..4 + made.n.below(16) {
            let axiom = made.axiom();
            model.ont.insert(axiom);
        }
        (model, made)
    }

    /// Over many small ontologies: the hierarchy is the same whether the role
    /// links nothing reads are concluded or left out.
    #[test]
    fn leaving_out_unread_links_leaves_the_hierarchy_as_it_is() {
        for seed in 0..4000 {
            let (model, _) = ontology(seed);
            let linked = answers(&Reasoner::classify_linked(&model), "urn:c0");
            assert_eq!(answers(&Reasoner::classify(&model), "urn:c0"), linked, "seed {seed}");
        }
    }

    /// `model` normalized, with its indexes.
    fn normalized(model: &Model) -> (Builder, Axioms) {
        let mut builder = Reasoner::normalize(model, &[], None, crate::time::Instant::now(), false);
        builder.inline_passthrough_conjunctions(false);
        let ax = builder.index(Links::Read(&[]));
        (builder, ax)
    }

    /// The classification of `builder`'s ontology that `shared` holds saturated.
    fn read_off(mut builder: Builder, shared: Shared) -> Reasoner {
        let s = shared.s.into_iter().map(UnsafeCell::into_inner).collect();
        builder.classified(State { s, ..State::default() }, false)
    }

    /// Over many small ontologies: the hierarchy is the same whether the subsumers
    /// of every concept are found or those of the named ones and of what they lead
    /// to, one worker at a time or several at once.
    #[test]
    fn contexts_opened_as_they_are_reached_leave_the_hierarchy_as_it_is() {
        let _unions = eliminate_unions(false);
        let mut left_closed = 0;
        for seed in 0..4000 {
            let (model, _) = ontology(seed);
            let (builder, ax) = normalized(&model);
            let individuals: Vec<CId> = builder.individuals.iter().copied().collect();
            let concepts = builder.class_iri.len();
            let shared = Shared::new(concepts);
            let mut agenda = Vec::new();
            (0..concepts as CId).for_each(|c| open_context(&ax, c, &mut |m| agenda.push(m)));
            seed_universal_role(&ax, &builder.top_roles, &individuals, &mut |m| agenda.push(m));
            saturate_shared(&ax, &shared, agenda, &mut ());
            let whole = answers(&read_off(builder, shared), "urn:c0");

            let classified = Reasoner::classify(&model);
            left_closed += classified.state.s.iter().filter(|s| s.is_empty()).count();
            assert_eq!(answers(&classified, "urn:c0"), whole, "seed {seed}");
            let mut definable = Definable::of(&model, []);
            definable.lend_subsumers();
            assert_eq!(answers(&definable.classified, "urn:c0"), whole, "seed {seed}, to be defined over");
            if seed % 400 == 0 {
                let (builder, ax) = normalized(&model);
                let shared =
                    saturate_parallel(&ax, concepts, &builder.asked_about(), &builder.top_roles, &individuals, 3);
                assert_eq!(answers(&read_off(builder, shared), "urn:c0"), whole, "seed {seed}, three workers");
            }
        }
        assert!(left_closed > 4000, "{left_closed} contexts were never opened");
    }

    /// Conjunctions that start alike share the concept of what they start with: a
    /// class that is a `q` and an `m` holds one concept of the two, however many
    /// definitions are of a `q` and an `m` and something else.
    #[test]
    fn definitions_that_start_alike_share_a_concept() {
        let b: Build<RcStr> = Build::new_rc();
        let class = |iri: String| CE::Class(b.class(iri));
        let start = || vec![class("urn:q".into()), class("urn:m".into())];
        let mut model = Model::new();
        model.ont.insert(SubClassOf { sub: class("urn:c".into()), sup: CE::ObjectIntersectionOf(start()) });
        for i in 0..50 {
            let of_its_own = CE::ObjectSomeValuesFrom {
                ope: OPE::ObjectProperty(b.object_property("urn:r")),
                bce: Box::new(class(format!("urn:x{i}"))),
            };
            let definition = CE::ObjectIntersectionOf(start().into_iter().chain([of_its_own]).collect());
            model.ont.insert(EquivalentClasses(vec![class(format!("urn:d{i}")), definition]));
        }
        let r = Reasoner::classify(&model);
        let subsumers = &r.state.s[r.iri_to_cid["urn:c"] as usize];
        let unnamed = subsumers.iter().filter(|&&d| !r.is_named[d as usize]).count();
        assert_eq!(unnamed, 1, "of {} subsumers", subsumers.len());
    }

    /// Over many small ontologies: each definition answers as a classification
    /// of the ontology and the definition does, whether or not the ontology
    /// names the class, the role and the filler, and leaves nothing behind for
    /// the next.
    #[test]
    fn a_definition_answers_as_the_ontology_classified_with_it_does() {
        let mut seen_below = 0;
        let mut seen_unsatisfiable = 0;
        for seed in 0..400 {
            let (model, mut made) = ontology(seed);
            // A definition is over one of the roles given and no other.
            let roles: Vec<String> = (0..1 + made.n.below(2)).map(|_| format!("urn:r{}", made.n.below(5))).collect();
            let mut ontology = Definable::of(&model, roles.iter().map(String::as_str));
            for _ in 0..4 {
                // One past those the ontology's axioms are made of, for a name
                // it may not have.
                let name = if made.n.below(4) == 0 { "urn:c1".to_string() } else { "urn:defined".to_string() };
                let role = roles[made.n.below(roles.len() as u64) as usize].clone();
                let filler = format!("urn:c{}", made.n.below(10));
                let definition: AnnotatedComponent<RcStr> = Component::EquivalentClasses(EquivalentClasses(vec![
                    CE::Class(made.b.class(name.as_str())),
                    CE::ObjectSomeValuesFrom {
                        ope: OPE::ObjectProperty(made.b.object_property(role.as_str())),
                        bce: Box::new(CE::Class(made.b.class(filler.as_str()))),
                    },
                ]))
                .into();
                let mut whole = Model::new();
                for ac in model.ont.iter() {
                    whole.ont.insert(ac.clone());
                }
                whole.ont.insert(definition);
                let expected = answers(&Reasoner::classify(&whole), &name);
                let defined = answers(&ontology.define(&name, &role, &filler), &name);
                assert_eq!(defined, expected, "seed {seed}: {name} ≡ {role} some {filler}");
                seen_below += usize::from(!expected.below.is_empty());
                seen_unsatisfiable += usize::from(!expected.unsatisfiable.is_empty());
            }
        }
        // The ontologies are ones the answers differ over.
        assert!(seen_below > 200 && seen_unsatisfiable > 20, "{seen_below} {seen_unsatisfiable}");
    }
}
