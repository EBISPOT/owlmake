//! The words HermiT leaves each property with.
//!
//! A chain of properties below `R` is a word of the automaton of `R`. HermiT makes the
//! automaton of a property out of those of the properties below it and beside it, and it
//! adds to one after others were made of it, so these have not what was added. Which words
//! are lost that way depends on the order the properties come in, and that is the order of
//! a hash table: it goes by the hashes of their IRIs. [`automata`] makes the automata in
//! that order, step for step.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::hash_table;

/// A property, or its inverse: twice the place of the property among the names, and one
/// more for the inverse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Role(u32);

impl Role {
    fn of(name: usize, inverse: bool) -> Role {
        Role(name as u32 * 2 + u32::from(inverse))
    }

    /// The role that has this place among all roles.
    pub(super) fn numbered(number: usize) -> Role {
        Role(number as u32)
    }

    /// The place among all roles.
    pub(super) fn number(self) -> usize {
        self.0 as usize
    }

    /// The place of the property among the names.
    pub(super) fn name(self) -> usize {
        self.number() / 2
    }

    fn is_inverse(self) -> bool {
        self.0 % 2 == 1
    }

    pub(super) fn inverse(self) -> Role {
        Role(self.0 ^ 1)
    }

    /// What a set of roles is sorted by: the properties, then the inverses.
    pub(super) fn by_name(self) -> (bool, usize) {
        (self.is_inverse(), self.name())
    }
}

/// What the axioms say of the properties, in the order they say it.
#[derive(Default)]
pub(super) struct RoleBox {
    /// The IRIs of the properties, in their order.
    names: Vec<String>,
    /// Each property that is below another, and that other.
    pub(super) below: Vec<(Role, Role)>,
    /// Each chain, and the property it is below. That of a transitive property is the
    /// property twice.
    pub(super) chains: Vec<(Vec<Role>, Role)>,
    /// The two properties of each axiom that states them inverse.
    pub(super) inverses: Vec<(Role, Role)>,
}

impl RoleBox {
    /// One that says nothing yet of the properties with these names. The property that
    /// relates everything ([`TOP`]) is to be one.
    pub(super) fn of(names: impl IntoIterator<Item = String>) -> RoleBox {
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
        RoleBox { names, ..RoleBox::default() }
    }

    pub(super) fn names(&self) -> &[String] {
        &self.names
    }

    pub(super) fn role(&self, name: &str, inverse: bool) -> Option<Role> {
        let place = self.names.binary_search_by(|known| crate::owlapi_hash::iri_cmp(known, name)).ok()?;
        Some(Role::of(place, inverse))
    }

    pub(super) fn top(&self) -> Role {
        self.role(TOP, false).expect("a role box names the property that relates everything")
    }
}

/// The hash of each role, by its number.
fn role_hashes(names: &[String]) -> Vec<i32> {
    names.iter().flat_map(|name| [false, true].map(|inverse| crate::owlapi_hash::role_hash(name, inverse))).collect()
}

/// Values by role, which come back in the order of a hash table.
#[derive(Clone)]
struct Table<'a, V> {
    hashes: &'a [i32],
    /// The slots it had when it was last empty.
    slots: usize,
    /// The roles in the order they were put in.
    put: Vec<Role>,
    values: HashMap<Role, V>,
}

type Set<'a> = Table<'a, ()>;

impl<'a, V> Table<'a, V> {
    fn new(hashes: &'a [i32]) -> Table<'a, V> {
        Table { hashes, slots: 16, put: Vec::new(), values: HashMap::new() }
    }

    fn put(&mut self, role: Role, value: V) {
        if self.values.insert(role, value).is_none() {
            self.put.push(role);
        }
    }

    fn get(&self, role: Role) -> Option<&V> {
        self.values.get(&role)
    }

    fn has(&self, role: Role) -> bool {
        self.values.contains_key(&role)
    }

    fn read_back(&self) -> hash_table::ReadBack {
        let hashes: Vec<i32> = self.put.iter().map(|role| self.hashes[role.0 as usize]).collect();
        hash_table::read_back_from(self.slots, &hashes)
    }

    fn roles(&self) -> Vec<Role> {
        self.read_back().order.into_iter().map(|at| self.put[at]).filter(|role| self.has(*role)).collect()
    }

    /// Take everything out. The slots stay as many as there are.
    fn clear(&mut self) {
        self.slots = self.read_back().slots;
        self.put.clear();
        self.values.clear();
    }
}

/// Which roles are below which.
struct Graph<'a> {
    roles: Set<'a>,
    above: Table<'a, Set<'a>>,
}

impl<'a> Graph<'a> {
    fn new(hashes: &'a [i32]) -> Graph<'a> {
        Graph { roles: Table::new(hashes), above: Table::new(hashes) }
    }

    fn add(&mut self, from: Role, to: Role) {
        if !self.above.has(from) {
            self.above.put(from, Table::new(self.roles.hashes));
        }
        self.above.values.get_mut(&from).expect("the set put in above").put(to, ());
        self.roles.put(from, ());
        self.roles.put(to, ());
    }

    fn above(&self, role: Role) -> Vec<Role> {
        self.above.get(role).map(Table::roles).unwrap_or_default()
    }

    fn is_above(&self, role: Role, of: Role) -> bool {
        self.above.get(of).is_some_and(|above| above.has(role))
    }

    fn has_none_above(&self, role: Role) -> bool {
        self.above.get(role).is_none_or(|above| above.values.is_empty())
    }

    fn close(&mut self) {
        for from in self.above.roles() {
            let mut left = self.above(from);
            while let Some(role) = left.pop() {
                for to in self.above(role) {
                    let above = self.above.values.get_mut(&from).expect("a role of the table");
                    if !above.has(to) {
                        above.put(to, ());
                        left.push(to);
                    }
                }
            }
        }
    }

    fn inverted(&self) -> Graph<'a> {
        let mut inverted = Graph::new(self.roles.hashes);
        for from in self.above.roles() {
            for to in self.above(from) {
                inverted.add(to, from);
            }
        }
        inverted
    }

    fn copy(&self) -> Graph<'a> {
        let mut copy = Graph::new(self.roles.hashes);
        for role in self.roles.roles() {
            copy.roles.put(role, ());
        }
        for from in self.above.roles() {
            for to in self.above(from) {
                copy.add(from, to);
            }
        }
        copy
    }

    fn remove(&mut self, roles: &HashSet<Role>) {
        for role in roles {
            self.roles.values.remove(role);
            self.above.values.remove(role);
        }
    }
}

pub(super) type State = u32;
/// From one state to another by a role, or by nothing.
pub(super) type Step = (State, Option<Role>, State);

/// An automaton of one first state and one last.
#[derive(Clone, Debug, Default)]
struct Automaton {
    states: State,
    first: State,
    last: State,
    steps: Vec<Step>,
    stepped: HashSet<Step>,
}

impl Automaton {
    /// The automaton whose word is `role`.
    fn of(role: Role) -> Automaton {
        let mut automaton = Automaton { states: 2, last: 1, ..Automaton::default() };
        automaton.step(0, Some(role), 1);
        automaton
    }

    fn state(&mut self) -> State {
        self.states += 1;
        self.states - 1
    }

    fn step(&mut self, from: State, by: Option<Role>, to: State) {
        if self.stepped.insert((from, by, to)) {
            self.steps.push((from, by, to));
        }
    }

    /// The words read backwards, by the inverses.
    fn mirrored(&self) -> Automaton {
        let mut mirrored = Automaton { states: self.states, first: self.last, last: self.first, ..Automaton::default() };
        for &(from, by, to) in &self.steps {
            mirrored.step(to, by.map(Role::inverse), from);
        }
        mirrored
    }

    /// Take in the words of `other` on the way from one state to another.
    fn take_in(&mut self, other: &Automaton, from: State, to: State) {
        let base = self.states;
        self.states += other.states;
        for &(start, by, end) in &other.steps {
            self.step(base + start, by, base + end);
        }
        self.step(from, None, base + other.first);
        self.step(base + other.last, None, to);
    }
}

/// The places of the automata, which several tables hold and one step adds to for all of
/// them.
type Place = usize;

struct Construction<'a> {
    made: Vec<Automaton>,
    /// The automata the chains give.
    own: Table<'a, Place>,
    complete: Table<'a, Place>,
    inverses: Table<'a, Set<'a>>,
    /// Which roles are above which.
    below: Graph<'a>,
    symmetric: HashSet<Role>,
    transitive: HashSet<Role>,
    /// How many roles are being built, each for the one before.
    depth: usize,
    /// The steps that may still be made.
    left: usize,
}

/// The most roles that are built, each for the one before, and the most steps that are
/// made. A role box that needs more has HermiT build one role for another and that one for
/// the first until it runs out of memory.
const MOST_ROLES: usize = 1000;
const MOST_STEPS: usize = 4_000_000;

impl Construction<'_> {
    /// Whether what is built is still of use: [`automata`] gives none where it is not.
    fn goes_on(&self) -> bool {
        self.depth < MOST_ROLES && self.left > 0
    }

    fn make(&mut self, automaton: Automaton) -> Place {
        self.left = self.left.saturating_sub(automaton.steps.len());
        self.made.push(automaton);
        self.made.len() - 1
    }

    fn mirrored(&mut self, place: Place) -> Place {
        let mirrored = self.made[place].mirrored();
        self.make(mirrored)
    }

    fn take_in(&mut self, into: Place, other: Place) {
        let other = self.made[other].clone();
        self.take_in_whole(into, &other);
    }

    fn take_in_mirrored(&mut self, into: Place, other: Place) {
        let other = self.made[other].mirrored();
        self.take_in_whole(into, &other);
    }

    fn take_in_whole(&mut self, into: Place, other: &Automaton) {
        let (from, to) = (self.made[into].first, self.made[into].last);
        self.take_in_between(into, other, from, to);
    }

    fn take_in_between(&mut self, into: Place, other: &Automaton, from: State, to: State) {
        if self.goes_on() {
            self.left = self.left.saturating_sub(other.steps.len());
            self.made[into].take_in(other, from, to);
        }
    }

    /// Whether the inverse of the named property `role` has chains of its own.
    fn has_inverse_of_its_own(&self, role: Role) -> bool {
        !role.is_inverse() && self.own.has(role.inverse())
    }

    fn take_in_stated_inverses(&mut self, role: Role, place: Place) {
        match self.inverses.get(role) {
            Some(inverses) => {
                for inverse in inverses.roles() {
                    if let Some(&of_inverse) = self.own.get(inverse).filter(|_| inverse != role) {
                        self.take_in_mirrored(place, of_inverse);
                    }
                }
            }
            None => {
                if let Some(&of_inverse) = self.own.get(role.inverse()) {
                    self.take_in_mirrored(place, of_inverse);
                }
            }
        }
    }

    fn finish(&mut self, role: Role, place: Place) {
        let automaton = &mut self.made[place];
        if self.transitive.contains(&role.inverse()) {
            automaton.step(automaton.last, None, automaton.first);
        }
        if self.symmetric.contains(&role) {
            self.take_in_mirrored(place, place);
        }
        self.complete.put(role, place);
        let mirrored = self.mirrored(place);
        self.complete.put(role.inverse(), mirrored);
    }

    /// [`Self::finish`], unless that is done: the automaton of `role` then.
    fn finish_once(&mut self, role: Role, place: Place) -> Place {
        match self.complete.get(role) {
            Some(&complete) => complete,
            None => {
                self.finish(role, place);
                place
            }
        }
    }

    /// Take in the inverse of `role`, and finish.
    fn take_in_inverse(&mut self, role: Role, place: Place) -> Place {
        if self.has_inverse_of_its_own(role) {
            let inverse = self.build(role.inverse());
            // Mirrored twice over, which is as it is.
            self.take_in(place, inverse);
        } else {
            self.take_in_stated_inverses(role, place);
        }
        self.finish_once(role, place)
    }

    fn build(&mut self, role: Role) -> Place {
        if let Some(&complete) = self.complete.get(role) {
            return complete;
        }
        self.depth += 1;
        let place = match self.goes_on() {
            true => self.build_new(role),
            false => {
                self.left = 0;
                self.make(Automaton::of(role))
            }
        };
        self.depth -= 1;
        place
    }

    fn build_new(&mut self, role: Role) -> Place {
        let own = self.own.get(role).copied();
        if let (Some(&of_inverse), None) = (self.complete.get(role.inverse()), own) {
            let mirrored = self.mirrored(of_inverse);
            self.complete.put(role, mirrored);
            return mirrored;
        }
        if self.below.has_none_above(role) && self.below.has_none_above(role.inverse()) {
            return self.build_lowest(role, own);
        }
        let place = match own {
            None => {
                let place = self.make(Automaton::of(role));
                for smaller in self.below.above(role) {
                    let of_smaller = self.build(smaller);
                    self.take_in(place, of_smaller);
                    let automaton = &mut self.made[place];
                    automaton.step(automaton.first, Some(smaller), automaton.last);
                }
                self.take_in_inverse(role, place)
            }
            Some(place) => {
                for smaller in self.below.above(role) {
                    let steps: Vec<Step> =
                        self.made[place].steps.iter().filter(|(_, by, _)| *by == Some(smaller)).copied().collect();
                    let of_smaller = self.build(smaller);
                    if steps.is_empty() {
                        self.take_in(place, of_smaller);
                    } else if self.made[of_smaller].steps.len() != 1 {
                        let of_smaller = self.made[of_smaller].clone();
                        for (from, _, to) in steps {
                            self.take_in_between(place, &of_smaller, from, to);
                        }
                    }
                }
                place
            }
        };
        self.take_in_inverse(role, place)
    }

    /// [`Self::build_new`] for a role nothing is below.
    fn build_lowest(&mut self, role: Role, own: Option<Place>) -> Place {
        if let Some(place) = own {
            if self.has_inverse_of_its_own(role) {
                return self.take_in_inverse(role, place);
            }
            self.take_in_stated_inverses(role, place);
            self.finish(role, place);
            return place;
        }
        if let Some(inverses) = self.inverses.get(role) {
            let of_its_own = inverses.roles().into_iter().find(|&inverse| self.own.has(inverse) && inverse != role);
            if let Some(inverse) = of_its_own {
                let of_inverse = self.build(inverse);
                let place = self.mirrored(of_inverse);
                self.complete.put(role, place);
                return place;
            }
        } else if self.own.has(role.inverse()) {
            let of_inverse = self.build(role.inverse());
            let place = self.mirrored(of_inverse);
            return match self.complete.get(role) {
                Some(&complete) => complete,
                None => {
                    self.complete.put(role, place);
                    place
                }
            };
        }
        let place = self.make(Automaton::of(role));
        self.finish(role, place);
        place
    }

    /// Make every automaton. `above` holds which roles are below which.
    fn build_all(&mut self, above: &Graph) {
        let mut closed = above.copy();
        closed.close();
        let mut highest = Set::new(self.own.hashes);
        for role in closed.roles.roles() {
            if closed.has_none_above(role) {
                highest.put(role, ());
            }
        }
        for role in highest.roles() {
            self.build(role);
        }
        for role in self.own.roles() {
            if self.complete.has(role) {
                continue;
            }
            let place = self.own.values[&role];
            let inverse = role.inverse();
            let of_inverse = self.complete.get(inverse).copied();
            if of_inverse.is_some() && self.below.roles.has(inverse) || self.own.has(inverse) {
                let of_inverse = of_inverse.unwrap_or_else(|| self.own.values[&inverse]);
                self.take_in_mirrored(place, of_inverse);
            }
            self.complete.put(role, place);
        }
        let mut more = Table::new(self.own.hashes);
        for _ in 0..2 {
            for role in self.complete.roles() {
                if !self.complete.has(role.inverse()) {
                    let mirrored = self.mirrored(self.complete.values[&role]);
                    more.put(role.inverse(), mirrored);
                }
            }
            self.complete_with(&mut more);
        }
        for role in self.complete.roles() {
            let Some(inverses) = self.inverses.get(role).map(Table::roles) else { continue };
            let place = self.complete.values[&role];
            for inverse in inverses {
                match self.complete.get(inverse) {
                    Some(&of_inverse) => {
                        self.take_in_mirrored(place, of_inverse);
                        more.put(role, place);
                    }
                    None => {
                        let mirrored = self.mirrored(place);
                        more.put(inverse, mirrored);
                    }
                }
            }
        }
        self.complete_with(&mut more);
    }

    fn complete_with(&mut self, more: &mut Table<Place>) {
        for role in more.roles() {
            self.complete.put(role, more.values[&role]);
        }
        more.clear();
    }
}

/// The roles each is equivalent to, for each that is equivalent to one.
fn equivalents<'a>(roles: &RoleBox, hashes: &'a [i32]) -> Table<'a, Set<'a>> {
    let mut graph = Graph::new(hashes);
    for &(sub, sup) in roles.below.iter().filter(|(sub, sup)| sub != sup && *sub != sup.inverse()) {
        graph.add(sub, sup);
    }
    graph.close();
    let is_below = |role: Role, of: Role| graph.is_above(of, role) || graph.is_above(of.inverse(), role);
    let mut equivalents = Table::new(hashes);
    for role in graph.roles.roles().into_iter().filter(|&role| is_below(role, role)) {
        let mut equivalent = Set::new(hashes);
        for other in graph.above(role).into_iter().filter(|&other| other != role && is_below(other, role)) {
            equivalent.put(other, ());
        }
        equivalents.put(role, equivalent);
    }
    equivalents
}

/// The roles each is the inverse of, by an axiom that says so or by two that come to one.
fn inverses<'a>(roles: &RoleBox, hashes: &'a [i32]) -> Table<'a, Set<'a>> {
    let mut inverses: Table<Set> = Table::new(hashes);
    let mut state = |one: Role, other: Role| {
        for (role, inverse) in [(one, other), (other, one)] {
            if !inverses.has(role) {
                inverses.put(role, Table::new(hashes));
            }
            inverses.values.get_mut(&role).expect("the set put in above").put(inverse, ());
        }
    };
    roles.inverses.iter().for_each(|&(one, other)| state(one, other));
    let of_two_kinds: Vec<(Role, Role)> =
        roles.below.iter().filter(|(sub, sup)| sub.is_inverse() != sup.is_inverse()).copied().collect();
    let stated: HashSet<(Role, Role)> = of_two_kinds.iter().copied().collect();
    for (sub, sup) in of_two_kinds {
        if sup.is_inverse() && stated.contains(&(sup.inverse(), sub.inverse())) {
            state(sub, sup.inverse());
        } else if sub.is_inverse() && stated.contains(&(sub.inverse(), sup.inverse())) {
            state(sup, sub.inverse());
        }
    }
    inverses
}

/// The automaton of each role that has chains, or that has one with chains below it or
/// beside it. The box is one HermiT takes: no property is made of itself in a circle. There
/// are none where HermiT comes to no end ([`MOST_STEPS`]).
fn automata(roles: &RoleBox) -> Option<HashMap<Role, Automaton>> {
    let hashes = &role_hashes(&roles.names);
    let equivalents = equivalents(roles, hashes);
    let is_equivalent = |role: Role, to: Role| equivalents.get(role).is_some_and(|equivalent| equivalent.has(to));
    let symmetric: HashSet<Role> =
        roles.below.iter().filter(|(sub, sup)| *sub == sup.inverse()).flat_map(|&(sub, sup)| [sub, sup]).collect();
    let inverses = inverses(roles, hashes);

    let mut above = Graph::new(hashes);
    for &(sub, sup) in &roles.below {
        if sub != sup && sub != sup.inverse() && !is_equivalent(sub, sup) {
            above.add(sub, sup);
        }
    }
    for (chain, sup) in &roles.chains {
        for &sub in chain.iter().filter(|sub| *sub != sup) {
            above.add(sub, *sup);
        }
    }

    let mut construction = Construction {
        made: Vec::new(),
        own: Table::new(hashes),
        complete: Table::new(hashes),
        inverses,
        below: Graph::new(hashes),
        symmetric,
        transitive: HashSet::new(),
        depth: 0,
        left: MOST_STEPS,
    };
    let mut with_chains = above.copy();
    for (chain, sup) in &roles.chains {
        let place = match construction.own.get(*sup) {
            Some(&place) => place,
            None => {
                let place = construction.make(Automaton::of(*sup));
                construction.own.put(*sup, place);
                place
            }
        };
        let automaton = &mut construction.made[place];
        let (first, last) = (automaton.first, automaton.last);
        let (chain, from, to) = match chain.as_slice() {
            [one, other] if one == sup && other == sup => {
                automaton.step(last, None, first);
                construction.transitive.insert(*sup);
                continue;
            }
            [one, rest @ ..] if one == sup => (rest, last, last),
            [rest @ .., one] if one == sup => (rest, first, first),
            all => (all, first, last),
        };
        let mut at = from;
        for (n, &role) in chain.iter().enumerate() {
            let next = if n + 1 == chain.len() { to } else { automaton.state() };
            automaton.step(at, Some(if is_equivalent(*sup, role) { *sup } else { role }), next);
            at = next;
        }
    }
    for (chain, sup) in &roles.chains {
        let transitive = matches!(chain.as_slice(), [one, other] if one == sup && other == sup);
        if transitive && !with_chains.roles.has(*sup) && !construction.own.has(sup.inverse()) {
            with_chains.add(*sup, *sup);
            let mirrored = construction.mirrored(construction.own.values[sup]);
            construction.own.put(sup.inverse(), mirrored);
        }
    }
    let top = roles.top();
    if !construction.own.has(top) {
        let mut automaton = Automaton::of(top);
        automaton.step(1, None, 0);
        let place = construction.make(automaton);
        construction.own.put(top, place);
    }

    let simple = simple(&with_chains, &construction.own);
    above.remove(&simple);
    with_chains.remove(&simple);
    let mut complex: HashSet<Role> = with_chains.roles.values.keys().copied().collect();
    for (sub, sup) in roles.below.iter().filter(|(sub, _)| complex.contains(sub)) {
        if let Some(&place) = construction.own.get(*sup) {
            let automaton = &mut construction.made[place];
            automaton.step(automaton.first, Some(*sub), automaton.last);
        }
    }
    complex.extend(complex.clone().into_iter().map(Role::inverse));
    construction.below = above.inverted();
    construction.build_all(&above);

    let mut beside = Table::new(hashes);
    for role in construction.complete.roles() {
        for equivalent in equivalents.get(role).map(Table::roles).unwrap_or_default() {
            let place = construction.complete.values[&role];
            if equivalent != role && !construction.complete.has(equivalent) {
                let copy = construction.made[place].clone();
                let copy = construction.make(copy);
                beside.put(equivalent, copy);
            }
            if equivalent.inverse() != role && !construction.complete.has(equivalent.inverse()) {
                let mirrored = construction.mirrored(place);
                beside.put(equivalent.inverse(), mirrored);
            }
        }
    }
    construction.complete_with(&mut beside);
    let made = |(&role, &place): (&Role, &Place)| (role, construction.made[place].clone());
    construction.goes_on().then(|| construction.complete.values.iter().map(made).collect())
}

/// The roles that neither have chains nor have one with chains below them.
fn simple(above: &Graph, own: &Table<Place>) -> HashSet<Role> {
    let mut both_ways = above.copy();
    for sub in above.roles.roles() {
        for sup in above.above(sub) {
            both_ways.add(sub.inverse(), sup.inverse());
        }
    }
    let mut below = both_ways.inverted();
    below.close();
    let has_chains = |role: Role| own.has(role) || own.has(role.inverse());
    let is_simple = |role: &Role| !has_chains(*role) && !below.above(*role).into_iter().any(has_chains);
    below.roles.roles().into_iter().filter(is_simple).collect()
}

pub(super) const TOP: &str = "http://www.w3.org/2002/07/owl#topObjectProperty";

/// The words of each role HermiT leaves with any ([`automata`]).
pub(super) fn words(roles: &RoleBox) -> Option<HashMap<Role, Words>> {
    Some(automata(roles)?.iter().map(|(role, automaton)| (*role, Words::of(automaton))).collect())
}

/// The words of an automaton, in the fewest states that tell them apart. A word begins in
/// the first state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Words {
    /// Whether a word may end in each state.
    pub(super) ends: Vec<bool>,
    pub(super) steps: Vec<Step>,
}

/// The most states [`Words::of`] tells apart. A role box has a handful, and one that needs
/// more keeps the states it was made with.
const MOST_STATES: usize = 4096;

/// An automaton of any number of first states and last ones.
struct Loose {
    first: BTreeSet<State>,
    last: BTreeSet<State>,
    /// The steps from each state.
    from: HashMap<State, Vec<(Option<Role>, State)>>,
}

impl Loose {
    fn new(first: BTreeSet<State>, last: BTreeSet<State>, steps: impl Iterator<Item = Step>) -> Loose {
        let mut from: HashMap<State, Vec<(Option<Role>, State)>> = HashMap::new();
        steps.for_each(|(start, by, end)| from.entry(start).or_default().push((by, end)));
        Loose { first, last, from }
    }

    /// `states`, and those that steps by nothing lead to from them.
    fn with_silent(&self, states: BTreeSet<State>) -> BTreeSet<State> {
        let mut left: Vec<State> = states.iter().copied().collect();
        let mut all = states;
        while let Some(state) = left.pop() {
            for (by, end) in self.from.get(&state).into_iter().flatten() {
                if by.is_none() && all.insert(*end) {
                    left.push(*end);
                }
            }
        }
        all
    }

    /// The automaton with one step at most from each state by each role: its states are
    /// the sets of states this one may be in.
    fn determined(&self) -> Option<Words> {
        let first = self.with_silent(self.first.clone());
        let mut places = HashMap::from([(first.clone(), 0)]);
        let mut sets = vec![first];
        let mut steps = Vec::new();
        let mut at = 0;
        while at < sets.len() {
            let mut next: BTreeMap<Role, BTreeSet<State>> = BTreeMap::new();
            for (by, end) in sets[at].iter().filter_map(|state| self.from.get(state)).flatten() {
                if let Some(by) = by {
                    next.entry(*by).or_default().insert(*end);
                }
            }
            for (by, states) in next {
                let states = self.with_silent(states);
                let place = *places.entry(states).or_insert_with_key(|states| {
                    sets.push(states.clone());
                    sets.len() - 1
                });
                steps.push((at as State, Some(by), place as State));
            }
            if sets.len() > MOST_STATES {
                return None;
            }
            at += 1;
        }
        let ends = sets.iter().map(|states| !states.is_disjoint(&self.last)).collect();
        Some(Words { ends, steps })
    }
}

impl Words {
    fn of(automaton: &Automaton) -> Words {
        // Read backwards and determined twice over, an automaton has the fewest states.
        let backwards = automaton.steps.iter().map(|&(from, by, to)| (to, by, from));
        let backwards = Loose::new([automaton.last].into(), [automaton.first].into(), backwards);
        let fewest = backwards.determined().and_then(|backwards| {
            let last = backwards.ends.iter().enumerate().filter(|(_, ends)| **ends).map(|(at, _)| at as State).collect();
            let steps = backwards.steps.iter().map(|&(from, by, to)| (to, by, from));
            Loose::new(last, [0].into(), steps).determined()
        });
        fewest.unwrap_or_else(|| {
            // The first state changes places with the one numbered first.
            let place = |state: State| match state {
                0 => automaton.first,
                state if state == automaton.first => 0,
                state => state,
            };
            let ends = (0..automaton.states).map(|state| place(state) == automaton.last).collect();
            let steps = automaton.steps.iter().map(|&(from, by, to)| (place(from), by, place(to))).collect();
            Words { ends, steps }
        })
    }

    /// Whether `role` is the one word.
    pub(super) fn is_only(&self, role: Role) -> bool {
        self.ends == [false, true] && self.steps == [(0, Some(role), 1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The role box a line of `boxes.txt` states: `S p q` says that `p` is below `q`,
    /// `C r p q` that the chain of `p` and `q` is below `r`, and `I p q` that the two are
    /// inverses, where `-p` is the inverse of `p`.
    fn role_box(line: &str) -> RoleBox {
        let words = line.split([' ', ';']).filter(|word| word.contains(':')).map(|word| word.trim_start_matches('-'));
        let names: HashSet<String> = words.chain([TOP]).map(String::from).collect();
        let mut roles = RoleBox::of(names);
        for axiom in line.split(';') {
            let words: Vec<&str> = axiom.split(' ').collect();
            let of: Vec<Role> = words[1..].iter().map(|word| role(&roles, word)).collect();
            match words[0] {
                "S" => roles.below.push((of[0], of[1])),
                "C" => roles.chains.push((of[1..].to_vec(), of[0])),
                "I" => roles.inverses.push((of[0], of[1])),
                other => panic!("{other}"),
            }
        }
        roles
    }

    fn role(roles: &RoleBox, word: &str) -> Role {
        roles.role(word.trim_start_matches('-'), word.starts_with('-')).unwrap()
    }

    /// The words of each role's automaton are those HermiT makes of the same axioms, in the
    /// same order (`scripts/gen_role_automata.sh`).
    #[test]
    fn a_role_has_the_words_hermit_leaves_it_with() {
        let read = |name: &str| std::fs::read_to_string(format!("tests/fixtures/role-automata/{name}")).unwrap();
        let (boxes, recorded) = (read("boxes.txt"), read("automata.txt"));
        let mut lines = recorded.lines();
        let mut compared = 0;
        let mut differing = Vec::new();
        for line in boxes.lines() {
            let count = lines.next().unwrap();
            if count == "refused" {
                continue;
            }
            let roles = role_box(line);
            let made = words(&roles);
            compared += 1;
            if count == "endless" {
                if made.is_some() {
                    differing.push(line);
                }
                continue;
            }
            let mut expected = HashMap::new();
            for _ in 0..count.parse().unwrap() {
                let mut fields = lines.next().unwrap().split('|');
                let of = role(&roles, fields.next().unwrap());
                let states: Vec<State> = fields.next().unwrap().split(' ').map(|n| n.parse().unwrap()).collect();
                let mut automaton =
                    Automaton { states: states[0], first: states[1], last: states[2], ..Automaton::default() };
                for step in fields {
                    let step: Vec<&str> = step.split(' ').collect();
                    let by = Some(step[1]).filter(|by| !by.is_empty()).map(|by| role(&roles, by));
                    automaton.step(step[0].parse().unwrap(), by, step[2].parse().unwrap());
                }
                expected.insert(of, Words::of(&automaton));
            }
            if made != Some(expected) {
                differing.push(line);
            }
        }
        assert!(differing.is_empty(), "{} of {compared} differ, such as {}", differing.len(), differing[0]);
        assert!(compared > 0);
    }
}
