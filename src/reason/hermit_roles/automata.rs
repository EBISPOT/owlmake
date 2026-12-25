//! The role automata of `--reasoner hermit` where it emulates HermiT.
//!
//! The automaton of a role `R` accepts role words, and `∀R.C` is propagated
//! along exactly the words it accepts. HermiT assembles one per role from the
//! told role inclusions: a skeleton per role with a chain or a transitivity,
//! and then, walking down from the roles nothing is above, each role's
//! automaton with the automata of the roles below it spliced in.
//!
//! The walk stores an automaton for a role and for its inverse as soon as it
//! has built either, and a role that has one is not built again. Where a role
//! has a declared inverse, both `R` and `Inv(R)` can be reached from the top,
//! and the one reached first decides: entered through `Inv(R)`, whose only told
//! sub-role is the declared inverse, `R` gets an automaton without the words of
//! its own complex sub-roles. So `∃R.C` misses what a chain on such a sub-role
//! entails. Which is reached first is the iteration order of a hash table over
//! the roles, that is, a function of how the properties' IRIs are spelled and
//! of how many roles the table holds. The tables here ([`Table`]) iterate in
//! that order.
//!
//! The order of the role inclusions decides only between two roles in one
//! bucket of a table ([`super::role_axioms`] has the order they are given in).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::owlapi_hash::{object_inverse_hash, object_property_hash};

/// An object property or the inverse of one, with the hash of each.
#[derive(Clone, Copy, Debug)]
pub(super) struct Role {
    /// Twice the property's number, plus one for its inverse.
    id: u32,
    hash: i32,
    inverse_hash: i32,
}

impl PartialEq for Role {
    fn eq(&self, other: &Role) -> bool {
        self.id == other.id
    }
}
impl Eq for Role {}
impl Ord for Role {
    fn cmp(&self, other: &Role) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
}
impl PartialOrd for Role {
    fn partial_cmp(&self, other: &Role) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl std::hash::Hash for Role {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state)
    }
}

impl Role {
    /// The property numbered `number`, whose IRI is `iri`.
    pub(super) fn named(number: usize, iri: &str) -> Role {
        let hash = object_property_hash(iri);
        Role { id: 2 * number as u32, hash, inverse_hash: object_inverse_hash(hash) }
    }

    pub(super) fn inverse(self) -> Role {
        Role { id: self.id ^ 1, hash: self.inverse_hash, inverse_hash: self.hash }
    }

    pub(super) fn is_inverse(self) -> bool {
        self.id & 1 == 1
    }

    /// The number of the property this is, or is the inverse of.
    pub(super) fn property(self) -> usize {
        (self.id / 2) as usize
    }
}

/// A `java.util.HashMap` over roles, for its iteration order: ascending bucket,
/// and the order of insertion within a bucket, which a growing table keeps.
#[derive(Clone, Debug)]
struct Table<V> {
    buckets: Vec<Vec<(Role, V)>>,
    len: usize,
}

type RoleSet = Table<()>;

impl<V> Table<V> {
    fn new() -> Table<V> {
        Table { buckets: Vec::new(), len: 0 }
    }

    fn bucket(&self, role: Role) -> usize {
        let h = role.hash as u32;
        (h ^ (h >> 16)) as usize & (self.buckets.len() - 1)
    }

    fn get(&self, role: Role) -> Option<&V> {
        if self.buckets.is_empty() {
            return None;
        }
        self.buckets[self.bucket(role)].iter().find(|(r, _)| *r == role).map(|(_, v)| v)
    }

    fn contains(&self, role: Role) -> bool {
        self.get(role).is_some()
    }

    fn grow(&mut self) {
        let capacity = (2 * self.buckets.len()).max(16);
        let old = std::mem::replace(&mut self.buckets, (0..capacity).map(|_| Vec::new()).collect());
        for (role, value) in old.into_iter().flatten() {
            let bucket = self.bucket(role);
            self.buckets[bucket].push((role, value));
        }
    }

    /// Whether `role` was absent. A role already held keeps its place and takes
    /// the new value.
    fn put(&mut self, role: Role, value: V) -> bool {
        if self.buckets.is_empty() {
            self.grow();
        }
        let bucket = self.bucket(role);
        if let Some(held) = self.buckets[bucket].iter_mut().find(|(r, _)| *r == role) {
            held.1 = value;
            return false;
        }
        self.buckets[bucket].push((role, value));
        self.len += 1;
        // A ninth role in one bucket grows a table of fewer than 64.
        if self.buckets[bucket].len() > 8 && self.buckets.len() < 64 {
            self.grow();
        }
        if self.len > self.buckets.len() * 3 / 4 {
            self.grow();
        }
        true
    }

    fn remove(&mut self, role: Role) {
        if self.buckets.is_empty() {
            return;
        }
        let bucket = self.bucket(role);
        let before = self.buckets[bucket].len();
        self.buckets[bucket].retain(|(r, _)| *r != role);
        self.len -= before - self.buckets[bucket].len();
    }

    /// The roles held, in iteration order.
    fn roles(&self) -> Vec<Role> {
        self.buckets.iter().flatten().map(|(r, _)| *r).collect()
    }
}

impl<V: Default> Table<V> {
    /// The value at `role`, a default one put there when it has none.
    fn entry(&mut self, role: Role) -> &mut V {
        if !self.contains(role) {
            self.put(role, V::default());
        }
        let bucket = self.bucket(role);
        &mut self.buckets[bucket].iter_mut().find(|(r, _)| *r == role).expect("just put").1
    }
}

impl<V> Default for Table<V> {
    fn default() -> Table<V> {
        Table::new()
    }
}

impl RoleSet {
    fn add(&mut self, role: Role) -> bool {
        !self.contains(role) && self.put(role, ())
    }
}

/// A directed graph over roles.
#[derive(Clone, Debug, Default)]
struct Graph {
    elements: RoleSet,
    successors: Table<RoleSet>,
}

impl Graph {
    fn add_edge(&mut self, from: Role, to: Role) {
        self.successors.entry(from).add(to);
        self.elements.add(from);
        self.elements.add(to);
    }

    fn successors(&self, role: Role) -> Vec<Role> {
        self.successors.get(role).map(RoleSet::roles).unwrap_or_default()
    }

    fn has_edge(&self, from: Role, to: Role) -> bool {
        self.successors.get(from).is_some_and(|s| s.contains(to))
    }

    fn transitively_close(&mut self) {
        for from in self.successors.roles() {
            let mut pending = self.successors(from);
            while let Some(on_path) = pending.pop() {
                for next in self.successors(on_path) {
                    if self.successors.entry(from).add(next) {
                        pending.push(next);
                    }
                }
            }
        }
    }

    /// A graph with the same edges, its tables filled in this one's order.
    fn copy(&self) -> Graph {
        let mut result = Graph::default();
        for role in self.elements.roles() {
            result.elements.add(role);
        }
        for from in self.successors.roles() {
            for to in self.successors(from) {
                result.add_edge(from, to);
            }
        }
        result
    }

    fn inverted(&self) -> Graph {
        let mut result = Graph::default();
        for from in self.successors.roles() {
            for to in self.successors(from) {
                result.add_edge(to, from);
            }
        }
        result
    }

    /// Drop `roles` and the edges out of them. An edge into one stays.
    fn remove(&mut self, roles: &HashSet<Role>) {
        for role in roles {
            self.elements.remove(*role);
            self.successors.remove(*role);
        }
    }
}

/// A finite automaton over roles, with one initial and one terminal state. A
/// transition without a role is an ε transition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Automaton {
    pub(super) states: usize,
    pub(super) initial: usize,
    pub(super) terminal: usize,
    pub(super) transitions: Vec<(usize, Option<Role>, usize)>,
}

impl Automaton {
    /// The automaton of the one-role word `role`.
    fn of(role: Role) -> Automaton {
        Automaton { states: 2, initial: 0, terminal: 1, transitions: vec![(0, Some(role), 1)] }
    }

    fn add_state(&mut self) -> usize {
        self.states += 1;
        self.states - 1
    }

    fn add(&mut self, from: usize, role: Option<Role>, to: usize) {
        if !self.transitions.contains(&(from, role, to)) {
            self.transitions.push((from, role, to));
        }
    }

    /// The path `roles` from `from` to `to`, through states of its own.
    fn add_path(&mut self, mut from: usize, roles: &[Role], to: usize) {
        for (i, role) in roles.iter().enumerate() {
            let next = if i + 1 == roles.len() { to } else { self.add_state() };
            self.add(from, Some(*role), next);
            from = next;
        }
    }

    /// The automaton of the inverse role: every word reversed, each role in it
    /// inverted.
    fn mirrored(&self) -> Automaton {
        Automaton {
            states: self.states,
            initial: self.terminal,
            terminal: self.initial,
            transitions: self.transitions.iter().map(|(s, r, t)| (*t, r.map(Role::inverse), *s)).collect(),
        }
    }

    /// The smallest automaton found for the same words: the minimal
    /// deterministic one, with a terminal state of its own where words may end
    /// at several.
    fn reduced(&self) -> Automaton {
        let Some(minimal) = self.minimal(MOST_STATES) else { return self.clone() };
        let ends: Vec<usize> = (0..minimal.terminal.len()).filter(|s| minimal.terminal[*s]).collect();
        let mut reduced = Automaton { states: minimal.terminal.len(), initial: 0, terminal: 0, transitions: Vec::new() };
        for (from, row) in minimal.transitions.iter().enumerate() {
            reduced.transitions.extend(row.iter().map(|(role, to)| (from, Some(*role), *to)));
        }
        match ends.as_slice() {
            [end] => reduced.terminal = *end,
            _ => {
                reduced.terminal = reduced.add_state();
                reduced.transitions.extend(ends.iter().map(|end| (*end, None, reduced.terminal)));
            }
        }
        reduced
    }

    /// Let every word of `other` lead from `from` to `to`.
    ///
    /// The copy made of `other` is never entered or left but at its ends, so a
    /// reduced one does. `other` itself stays as it was assembled: what is
    /// spliced into it later goes between its own initial and terminal state,
    /// and what that adds depends on how the two are connected.
    fn splice(&mut self, other: &Automaton, from: usize, to: usize) {
        let other = other.reduced();
        let offset = self.states;
        self.states += other.states;
        self.transitions.extend(other.transitions.iter().map(|(s, r, t)| (s + offset, *r, t + offset)));
        self.add(from, None, other.initial + offset);
        self.add(other.terminal + offset, None, to);
    }

    /// Let every word of `other` lead from the initial to the terminal state.
    fn splice_whole(&mut self, other: &Automaton) {
        self.splice(other, self.initial, self.terminal);
    }
}

/// The most states an automaton is made deterministic through. One that takes
/// more stays as it was assembled. Those of real ontologies take a few dozen.
pub(super) const MOST_STATES: usize = 4096;

/// A deterministic automaton over roles, its initial state numbered 0.
#[derive(Clone, Debug, Default)]
pub(super) struct Deterministic {
    /// Whether a word may end at each state.
    pub(super) terminal: Vec<bool>,
    /// The state each role leads to from each state.
    pub(super) transitions: Vec<BTreeMap<Role, usize>>,
}

impl Automaton {
    /// The smallest deterministic automaton accepting the same words, or `None`
    /// where making one takes more than `limit` states on the way.
    ///
    /// How many it takes depends on the end of the words it is made from. Made
    /// from their start, it is then merged. Where that takes too many, making
    /// one of the reversed words, and then one of those reversed again, gives
    /// the smallest at once.
    pub(super) fn minimal(&self, limit: usize) -> Option<Deterministic> {
        if let Some(made) = deterministic(self.states, &[self.initial], &[self.terminal], &self.transitions, limit) {
            return Some(made.merged());
        }
        let turn = |(from, role, to): &(usize, Option<Role>, usize)| (*to, *role, *from);
        let turned: Vec<_> = self.transitions.iter().map(turn).collect();
        let reversed = deterministic(self.states, &[self.terminal], &[self.initial], &turned, limit)?;
        let states = reversed.terminal.len();
        let ends: Vec<usize> = (0..states).filter(|state| reversed.terminal[*state]).collect();
        let turned: Vec<_> = (0..)
            .zip(&reversed.transitions)
            .flat_map(|(from, row)| row.iter().map(move |(role, to)| (*to, Some(*role), from)))
            .collect();
        deterministic(states, &ends, &[0], &turned, limit)
    }
}

/// The deterministic automaton of the words that lead from one of `initial` to
/// one of `terminal` over `transitions`, by the subset construction, or `None`
/// where it has more than `limit` states.
fn deterministic(
    states: usize,
    initial: &[usize],
    terminal: &[usize],
    transitions: &[(usize, Option<Role>, usize)],
    limit: usize,
) -> Option<Deterministic> {
    let mut epsilon: Vec<Vec<usize>> = vec![Vec::new(); states];
    let mut labelled: Vec<Vec<(Role, usize)>> = vec![Vec::new(); states];
    for (from, label, to) in transitions {
        match label {
            None => epsilon[*from].push(*to),
            Some(role) => labelled[*from].push((*role, *to)),
        }
    }
    let close = |mut states: BTreeSet<usize>| {
        let mut pending: Vec<usize> = states.iter().copied().collect();
        while let Some(state) = pending.pop() {
            pending.extend(epsilon[state].iter().filter(|to| states.insert(**to)));
        }
        states
    };
    let first = close(initial.iter().copied().collect());
    let mut numbers: HashMap<BTreeSet<usize>, usize> = HashMap::from([(first.clone(), 0)]);
    let mut subsets = vec![first];
    let mut made = Deterministic::default();
    while let Some(subset) = subsets.get(made.terminal.len()) {
        made.terminal.push(terminal.iter().any(|end| subset.contains(end)));
        let mut reached: BTreeMap<Role, BTreeSet<usize>> = BTreeMap::new();
        for (role, to) in subset.iter().flat_map(|state| &labelled[*state]) {
            reached.entry(*role).or_default().insert(*to);
        }
        let mut row = BTreeMap::new();
        for (role, states) in reached {
            let states = close(states);
            let number = *numbers.entry(states.clone()).or_insert_with(|| {
                subsets.push(states);
                subsets.len() - 1
            });
            row.insert(role, number);
        }
        made.transitions.push(row);
        if subsets.len() > limit {
            return None;
        }
    }
    Some(made)
}

impl Deterministic {
    /// This automaton with the states no word tells apart made one.
    fn merged(&self) -> Deterministic {
        let mut class: Vec<usize> = self.terminal.iter().map(|t| usize::from(*t)).collect();
        let mut count = 0;
        loop {
            // Numbered as they are met, so the initial state's class is 0.
            let mut signatures: HashMap<(usize, Vec<(Role, usize)>), usize> = HashMap::new();
            let refined: Vec<usize> = (0..class.len())
                .map(|state| {
                    let row = self.transitions[state].iter().map(|(role, to)| (*role, class[*to])).collect();
                    let next = signatures.len();
                    *signatures.entry((class[state], row)).or_insert(next)
                })
                .collect();
            class = refined;
            if signatures.len() == count {
                break;
            }
            count = signatures.len();
        }
        let mut merged = Deterministic::default();
        for state in 0..class.len() {
            if class[state] == merged.terminal.len() {
                merged.terminal.push(self.terminal[state]);
                merged.transitions.push(self.transitions[state].iter().map(|(role, to)| (*role, class[*to])).collect());
            }
        }
        merged
    }
}

/// The told role inclusions, each list in the order [`super::role_axioms`]
/// takes the axioms.
#[derive(Clone, Debug, Default)]
pub(super) struct RoleInclusions {
    /// `sub ⊑ sup` between single roles.
    pub(super) simple: Vec<(Role, Role)>,
    /// `s1 ∘ … ∘ sn ⊑ sup` for `n > 1`; a transitivity is `r ∘ r ⊑ r`.
    pub(super) chains: Vec<(Vec<Role>, Role)>,
    /// The two properties of each inverse-properties axiom.
    pub(super) inverses: Vec<(Role, Role)>,
}

/// The role inclusions are not regular, so no automata exist.
#[derive(Debug)]
pub(super) struct Irregular;

/// The automaton of every role that has one, and which roles are complex: may
/// hold along a chain, so may not be counted, made reflexive-free and the like.
pub(super) struct RoleAutomata {
    automata: Table<Automaton>,
    complex: HashSet<Role>,
}

impl RoleAutomata {
    pub(super) fn of(&self, role: Role) -> Option<&Automaton> {
        self.automata.get(role)
    }

    pub(super) fn is_complex(&self, role: Role) -> bool {
        self.complex.contains(&role)
    }
}

/// The automata under construction. Two roles, or a role's skeleton and its
/// complete automaton, can be one automaton here, so that what is spliced into
/// it later reaches both; a table holds its index in `automata`.
struct Builder<'a> {
    inclusions: &'a RoleInclusions,
    automata: Vec<Automaton>,
    /// The skeleton of each role with a chain below it, and of the top role.
    individual: Table<usize>,
    complete: Table<usize>,
    /// The roles each role is declared the inverse of.
    inverses: Table<RoleSet>,
    symmetric: HashSet<Role>,
    transitive: HashSet<Role>,
    /// The told sub-roles of each role.
    below: Graph,
}

/// The automata HermiT builds for `inclusions`, `top` being the top role.
pub(super) fn role_automata(inclusions: &RoleInclusions, top: Role) -> Result<RoleAutomata, Irregular> {
    let equivalents = equivalent_roles(&inclusions.simple);
    let is_equivalent = |a: Role, b: Role| equivalents.get(a).is_some_and(|e| e.contains(b));

    let mut dependencies = role_order(inclusions, &is_equivalent)?;
    check_regular(&dependencies, &is_equivalent)?;

    let mut builder = Builder {
        inclusions,
        automata: Vec::new(),
        individual: Table::new(),
        complete: Table::new(),
        inverses: declared_inverses(inclusions),
        symmetric: HashSet::new(),
        transitive: HashSet::new(),
        below: Graph::default(),
    };
    for (sub, sup) in &inclusions.simple {
        if sup.inverse() == *sub {
            builder.symmetric.insert(*sub);
            builder.symmetric.insert(sub.inverse());
        }
    }
    let mut complex_dependencies = dependencies.copy();
    builder.skeletons(&mut complex_dependencies, top, &equivalents);
    let simple = simple_roles(&complex_dependencies, &builder.individual);
    dependencies.remove(&simple);
    complex_dependencies.remove(&simple);

    let mut complex: HashSet<Role> = complex_dependencies.elements.roles().into_iter().collect();
    for (sub, sup) in &inclusions.simple {
        if let (true, Some(&id)) = (complex.contains(sub), builder.individual.get(*sup)) {
            let automaton = &mut builder.automata[id];
            automaton.add(automaton.initial, Some(*sub), automaton.terminal);
        }
    }
    let inverted: Vec<Role> = complex.iter().map(|r| r.inverse()).collect();
    complex.extend(inverted);

    builder.connect(&dependencies);

    // A role equivalent to one with an automaton has a copy of it.
    let mut extra: Table<Automaton> = Table::new();
    for role in builder.complete.roles() {
        let Some(equivalent) = equivalents.get(role) else { continue };
        let automaton = &builder.automata[*builder.complete.get(role).expect("held")];
        for equivalent in equivalent.roles() {
            if equivalent != role && !builder.complete.contains(equivalent) {
                extra.put(equivalent, automaton.clone());
                complex.insert(equivalent);
            }
            let inverse = equivalent.inverse();
            if inverse != role && !builder.complete.contains(inverse) {
                extra.put(inverse, automaton.mirrored());
                complex.insert(inverse);
            }
        }
    }
    let mut automata: Table<Automaton> = Table::new();
    for role in builder.complete.roles() {
        automata.put(role, builder.automata[*builder.complete.get(role).expect("held")].clone());
    }
    for (role, automaton) in extra.buckets.into_iter().flatten() {
        automata.put(role, automaton);
    }
    Ok(RoleAutomata { automata, complex })
}

/// For each role that is above itself or its inverse through `simple`, the
/// other roles above it that lead back to one of the two.
fn equivalent_roles(simple: &[(Role, Role)]) -> Table<RoleSet> {
    let mut graph = Graph::default();
    for (sub, sup) in simple {
        if sub != sup && *sub != sup.inverse() {
            graph.add_edge(*sub, *sup);
        }
    }
    graph.transitively_close();
    let mut result: Table<RoleSet> = Table::new();
    for role in graph.elements.roles() {
        if graph.has_edge(role, role) || graph.has_edge(role, role.inverse()) {
            let mut equivalents = RoleSet::new();
            for above in graph.successors(role) {
                if above != role && (graph.has_edge(above, role) || graph.has_edge(above, role.inverse())) {
                    equivalents.add(above);
                }
            }
            result.put(role, equivalents);
        }
    }
    result
}

/// The roles each role is the inverse of: the declared pairs, and `R` and `S`
/// where `R ⊑ Inv(S)` is told with `S ⊑ Inv(R)`, or with `Inv(R) ⊑ S`.
fn declared_inverses(inclusions: &RoleInclusions) -> Table<RoleSet> {
    let mut result: Table<RoleSet> = Table::new();
    for (first, second) in &inclusions.inverses {
        result.entry(*first).add(*second);
        result.entry(*second).add(*first);
    }
    let across: Vec<(Role, Role)> = inclusions
        .simple
        .iter()
        .copied()
        .filter(|(sub, sup)| sub.is_inverse() != sup.is_inverse())
        .collect();
    let told: HashSet<(Role, Role)> = across.iter().copied().collect();
    for (sub, sup) in across {
        let (role, inverse, other_half) = if sup.is_inverse() {
            (sub, sup.inverse(), (sup.inverse(), sub.inverse()))
        } else {
            (sup, sub.inverse(), (sub.inverse(), sup.inverse()))
        };
        if told.contains(&other_half) {
            result.entry(role).add(inverse);
            result.entry(inverse).add(role);
        }
    }
    result
}

/// The graph from each role to the roles told above it, less the inclusions
/// between equivalent roles.
fn role_order(
    inclusions: &RoleInclusions,
    is_equivalent: &impl Fn(Role, Role) -> bool,
) -> Result<Graph, Irregular> {
    let mut graph = Graph::default();
    for (sub, sup) in &inclusions.simple {
        if sub != sup && *sub != sup.inverse() && !is_equivalent(*sub, *sup) {
            graph.add_edge(*sub, *sup);
        }
    }
    for (chain, sup) in &inclusions.chains {
        let (first, last) = (0, chain.len() - 1);
        if chain.len() != 2 && chain[first] == *sup && chain[last] == *sup {
            return Err(Irregular);
        }
        for (i, sub) in chain.iter().enumerate() {
            let inside = chain.len() != 2 && i > first && i < last;
            if inside && (sub == sup || is_equivalent(*sup, *sub)) || sub.inverse() == *sup {
                return Err(Irregular);
            }
            if sub != sup {
                graph.add_edge(*sub, *sup);
            }
        }
    }
    Ok(graph)
}

/// Whether no role depends on itself or its inverse, equivalent roles counting
/// as one.
fn check_regular(dependencies: &Graph, is_equivalent: &impl Fn(Role, Role) -> bool) -> Result<(), Irregular> {
    let mut graph = dependencies.copy();
    loop {
        let mut trimmed = false;
        let held = graph.copy();
        for role in held.elements.roles() {
            for above in held.successors(role) {
                if is_equivalent(role, above) {
                    for next in held.successors(above) {
                        if role != next {
                            graph.add_edge(role, next);
                        }
                    }
                    trimmed = true;
                    graph.successors.entry(role).remove(above);
                }
            }
        }
        if !trimmed {
            break;
        }
    }
    graph.transitively_close();
    let cyclic = |r: Role| graph.has_edge(r, r) || graph.has_edge(r, r.inverse());
    if graph.elements.roles().into_iter().any(cyclic) {
        return Err(Irregular);
    }
    Ok(())
}

/// The roles with no skeleton at them or below them, inverses counted.
fn simple_roles(dependencies: &Graph, individual: &Table<usize>) -> HashSet<Role> {
    let has_skeleton = |r: Role| individual.contains(r) || individual.contains(r.inverse());
    let mut closed = dependencies.copy();
    for role in dependencies.elements.roles() {
        for above in dependencies.successors(role) {
            closed.add_edge(role.inverse(), above.inverse());
        }
    }
    let mut below = closed.inverted();
    below.transitively_close();
    below
        .elements
        .roles()
        .into_iter()
        .filter(|r| !has_skeleton(*r) && !below.successors(*r).into_iter().any(has_skeleton))
        .collect()
}

impl Builder<'_> {
    fn automaton(&mut self, automaton: Automaton) -> usize {
        self.automata.push(automaton);
        self.automata.len() - 1
    }

    fn mirrored(&mut self, id: usize) -> usize {
        let mirrored = self.automata[id].mirrored();
        self.automaton(mirrored)
    }

    /// Build the skeleton of every role a chain is told below: the role itself,
    /// and a path for each chain. The role at the start of its own chain makes
    /// the path start at the terminal state, and at the end, end at the initial
    /// one.
    fn skeletons(&mut self, dependencies: &mut Graph, top: Role, equivalents: &Table<RoleSet>) {
        for (chain, sup) in &self.inclusions.chains {
            let id = match self.individual.get(*sup) {
                Some(&id) => id,
                None => {
                    self.automata.push(Automaton::of(*sup));
                    self.automata.len() - 1
                }
            };
            let automaton = &mut self.automata[id];
            let (initial, terminal) = (automaton.initial, automaton.terminal);
            let last = chain.len() - 1;
            // A role equivalent to the chain's super-role stands for it.
            let label = |r: &Role| if equivalents.get(*sup).is_some_and(|e| e.contains(*r)) { *sup } else { *r };
            let labels: Vec<Role> = chain.iter().map(label).collect();
            if last == 1 && chain[0] == *sup && chain[1] == *sup {
                automaton.add(terminal, None, initial);
                self.transitive.insert(*sup);
            } else if chain[0] == *sup {
                automaton.add_path(terminal, &labels[1..], terminal);
            } else if chain[last] == *sup {
                automaton.add_path(initial, &labels[..last], initial);
            } else {
                automaton.add_path(initial, &labels, terminal);
            }
            self.individual.put(*sup, id);
        }
        // A transitive role nothing depends on has its inverse's skeleton too.
        for (chain, sup) in &self.inclusions.chains {
            if chain.len() == 2
                && chain[0] == *sup
                && chain[1] == *sup
                && !dependencies.elements.contains(*sup)
                && !self.individual.contains(sup.inverse())
            {
                dependencies.add_edge(*sup, *sup);
                let mirrored = self.mirrored(*self.individual.get(*sup).expect("built above"));
                self.individual.put(sup.inverse(), mirrored);
            }
        }
        if !self.individual.contains(top) {
            let mut automaton = Automaton::of(top);
            automaton.add(automaton.terminal, None, automaton.initial);
            let id = self.automaton(automaton);
            self.individual.put(top, id);
        }
    }

    /// Build the complete automaton of every role, from the roles nothing is
    /// above down.
    fn connect(&mut self, dependencies: &Graph) {
        let mut closed = dependencies.copy();
        closed.transitively_close();
        let mut topmost = RoleSet::new();
        for role in closed.elements.roles() {
            if closed.successors(role).is_empty() {
                topmost.add(role);
            }
        }
        self.below = dependencies.inverted();
        for role in topmost.roles() {
            self.build(role);
        }

        for role in self.individual.roles() {
            if self.complete.contains(role) {
                continue;
            }
            let id = *self.individual.get(role).expect("held");
            let inverse = role.inverse();
            if (self.complete.contains(inverse) && self.below.elements.contains(inverse))
                || self.individual.contains(inverse)
            {
                let other = self.complete.get(inverse).or(self.individual.get(inverse));
                self.splice_mirrored(id, *other.expect("one of the two holds it"));
            }
            self.complete.put(role, id);
        }

        let mut extra: Table<usize> = Table::new();
        for role in self.complete.roles() {
            if !self.complete.contains(role.inverse()) {
                let mirrored = self.mirrored(*self.complete.get(role).expect("held"));
                extra.put(role.inverse(), mirrored);
            }
        }
        self.complete_all(extra);

        let mut extra: Table<usize> = Table::new();
        for role in self.complete.roles() {
            let Some(inverses) = self.inverses.get(role).map(RoleSet::roles) else { continue };
            let id = *self.complete.get(role).expect("held");
            for inverse in inverses {
                match self.complete.get(inverse) {
                    Some(&other) => {
                        self.splice_mirrored(id, other);
                        extra.put(role, id);
                    }
                    None => {
                        let mirrored = self.mirrored(id);
                        extra.put(inverse, mirrored);
                    }
                }
            }
        }
        self.complete_all(extra);
    }

    fn complete_all(&mut self, extra: Table<usize>) {
        for (role, id) in extra.buckets.into_iter().flatten() {
            self.complete.put(role, id);
        }
    }

    /// Give the automaton `id` of a role the words of `inverse`, the automaton
    /// of an inverse of it.
    fn splice_mirrored(&mut self, id: usize, inverse: usize) {
        let mirrored = self.automata[inverse].mirrored();
        self.automata[id].splice_whole(&mirrored);
    }

    fn splice_whole(&mut self, id: usize, other: usize) {
        let other = self.automata[other].clone();
        self.automata[id].splice_whole(&other);
    }

    /// The complete automaton of `role`.
    fn build(&mut self, role: Role) -> usize {
        if let Some(&id) = self.complete.get(role) {
            return id;
        }
        let inverse = role.inverse();
        if let (Some(&id), false) = (self.complete.get(inverse), self.individual.contains(role)) {
            let mirrored = self.mirrored(id);
            self.complete.put(role, mirrored);
            return mirrored;
        }
        if self.below.successors(role).is_empty() && self.below.successors(inverse).is_empty() {
            self.build_leaf(role)
        } else {
            self.build_inner(role)
        }
    }

    /// The complete automaton of a role with nothing below it or its inverse.
    fn build_leaf(&mut self, role: Role) -> usize {
        if let Some(&id) = self.individual.get(role) {
            return self.with_inverse(role, id);
        }
        match self.inverses.get(role).map(RoleSet::roles) {
            Some(inverses) => {
                for other in inverses {
                    if self.individual.contains(other) && other != role {
                        let built = self.build(other);
                        let mirrored = self.mirrored(built);
                        self.complete.put(role, mirrored);
                        return mirrored;
                    }
                }
            }
            None => {
                if self.individual.contains(role.inverse()) {
                    let built = self.build(role.inverse());
                    let mirrored = self.mirrored(built);
                    if let Some(&id) = self.complete.get(role) {
                        return id;
                    }
                    self.complete.put(role, mirrored);
                    return mirrored;
                }
            }
        }
        let id = self.automaton(Automaton::of(role));
        self.store(role, id);
        id
    }

    /// The complete automaton of a role with something below it or its inverse.
    fn build_inner(&mut self, role: Role) -> usize {
        let below = self.below.successors(role);
        let id = match self.individual.get(role) {
            None => {
                let id = self.automaton(Automaton::of(role));
                for sub in below {
                    let sub_id = self.build(sub);
                    self.splice_whole(id, sub_id);
                    let automaton = &mut self.automata[id];
                    automaton.add(automaton.initial, Some(sub), automaton.terminal);
                }
                self.with_inverse(role, id)
            }
            Some(&id) => {
                for sub in below {
                    let labelled: Vec<(usize, usize)> = self.automata[id]
                        .transitions
                        .iter()
                        .filter(|(_, label, _)| *label == Some(sub))
                        .map(|(from, _, to)| (*from, *to))
                        .collect();
                    for (from, to) in &labelled {
                        let sub_id = self.build(sub);
                        if self.automata[sub_id].transitions.len() != 1 {
                            let other = self.automata[sub_id].clone();
                            self.automata[id].splice(&other, *from, *to);
                        }
                    }
                    if labelled.is_empty() {
                        let sub_id = self.build(sub);
                        self.splice_whole(id, sub_id);
                    }
                }
                id
            }
        };
        self.with_inverse(role, id)
    }

    /// Give the automaton `id` of `role` the words its inverses' skeletons add,
    /// and store it unless building one of those stored one for `role`.
    fn with_inverse(&mut self, role: Role, id: usize) -> usize {
        let inverse = role.inverse();
        // Only a named role's inverse is an inverse expression.
        if inverse.is_inverse() && self.individual.contains(inverse) {
            let built = self.build(inverse);
            // What is spliced in is the mirror of the mirror: the automaton of
            // the inverse as it is.
            self.splice_whole(id, built);
        } else {
            match self.inverses.get(role).map(RoleSet::roles) {
                Some(inverses) => {
                    for other in inverses {
                        if let (Some(&skeleton), true) = (self.individual.get(other), other != role) {
                            self.splice_mirrored(id, skeleton);
                        }
                    }
                }
                None => {
                    if let Some(&skeleton) = self.individual.get(inverse) {
                        self.splice_mirrored(id, skeleton);
                    }
                }
            }
        }
        if let Some(&stored) = self.complete.get(role) {
            return stored;
        }
        self.store(role, id);
        id
    }

    /// Store `id` as the complete automaton of `role`, and its mirror as that
    /// of the inverse.
    fn store(&mut self, role: Role, id: usize) {
        let automaton = &mut self.automata[id];
        if self.transitive.contains(&role.inverse()) {
            automaton.add(automaton.terminal, None, automaton.initial);
        }
        if self.symmetric.contains(&role) {
            let mirrored = automaton.mirrored();
            automaton.splice_whole(&mirrored);
        }
        let mirrored = self.mirrored(id);
        self.complete.put(role, id);
        self.complete.put(role.inverse(), mirrored);
    }
}
