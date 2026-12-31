//! The order a `SELECT`'s own `ORDER BY` gives its rows.
//!
//! Two solutions are compared by the query's conditions, one after another, and
//! where those leave them equal by every variable of the solution in the order of
//! the variables' names, whether the query shows the variable or not. So the rows
//! come out the same whatever order they were found in, unless values of several kinds
//! compare in a circle ([`Sorting::needs_order`]).
//!
//! [`Sorting::read`] takes the conditions and what follows them (the projection,
//! `DISTINCT`, `OFFSET` and `LIMIT`) off the query, leaving a pattern that shows
//! every variable of every solution. [`Sorting::apply`] sorts what that pattern
//! gives and then does what was taken off.

use std::cmp::Ordering;
use std::collections::HashMap;

use oxigraph::model::{vocab::xsd, Term, Variable};
use spareval::{cmp_as_written, cmp_terms, cmp_text, stable_sort_by, Dialect, SortedTerm};
use spargebra::algebra::{Expression, GraphPattern, OrderExpression};
use spargebra::term::{NamedNodePattern, TermPattern, TriplePattern};

use super::order::{in_order_written, mentioned};
use super::solutions::{Seen, Solutions};
use crate::tree_sort::run_merge_sort;

/// What a query says of the rows that are equal in every column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Repeats {
    Kept,
    /// `DISTINCT`: the first of them stays.
    Dropped,
    /// `REDUCED`: the first of those next to each other stays.
    Reduced,
}

/// One condition of an `ORDER BY`: the variable it sorts on, and which way.
struct Key {
    variable: String,
    descending: bool,
}

/// An `ORDER BY` and what a query does with the rows it sorts.
pub(super) struct Sorting {
    columns: Vec<String>,
    keys: Vec<Key>,
    /// The variables that settle a tie, in the order they are compared in.
    ties: Vec<String>,
    repeats: Repeats,
    /// Whether what `repeats` says is done before the rows are sorted: the conditions need
    /// no more than the query shows.
    apart: bool,
    offset: usize,
    limit: Option<usize>,
    /// How literals of several kinds are told apart.
    literals: Dialect,
}

/// The most rows a `LIMIT` picks out as they are found ([`least`]). More are cut off the
/// sorted ones.
const PICKED: usize = 1000;

impl Sorting {
    /// The sorting of a query that has an `ORDER BY` of its own, and the pattern
    /// that gives the solutions it sorts; or the pattern as it was. `sparql` is the
    /// query's text, whose variables are told by it from the ones the parser makes.
    pub(super) fn read(
        pattern: GraphPattern,
        sparql: &str,
        literals: Dialect,
    ) -> Result<(Sorting, GraphPattern), GraphPattern> {
        let mut own = &pattern;
        if let GraphPattern::Slice { inner, .. } = own {
            own = inner;
        }
        if let GraphPattern::Distinct { inner } | GraphPattern::Reduced { inner } = own {
            own = inner;
        }
        if !matches!(own, GraphPattern::Project { inner, .. } if matches!(**inner, GraphPattern::OrderBy { .. })) {
            return Err(pattern);
        }

        let (mut offset, mut limit, mut repeats) = (0, None, Repeats::Kept);
        let mut pattern = pattern;
        if let GraphPattern::Slice { inner, start, length } = pattern {
            (offset, limit, pattern) = (start, length, *inner);
        }
        if let GraphPattern::Distinct { inner } = pattern {
            (repeats, pattern) = (Repeats::Dropped, *inner);
        } else if let GraphPattern::Reduced { inner } = pattern {
            (repeats, pattern) = (Repeats::Reduced, *inner);
        }
        let GraphPattern::Project { inner, variables } = pattern else { unreachable!("told above") };
        let GraphPattern::OrderBy { inner, expression } = *inner else { unreachable!("told above") };

        let mut inner = *inner;
        let mut shown = Shown { sparql, ..Shown::default() };
        shown.pattern(&mut inner);
        let mut ties = shown.variables;
        // Nothing but what the query shows is left to settle a tie between rows that are
        // told apart before they are sorted.
        let of_columns = |e: &Expression| mentioned(e).iter().all(|v| variables.iter().any(|c| c.as_str() == v));
        let conditions = || {
            expression.iter().map(|key| match key {
                OrderExpression::Asc(e) => (e, false),
                OrderExpression::Desc(e) => (e, true),
            })
        };
        let apart = repeats != Repeats::Kept && conditions().all(|(e, _)| of_columns(e));
        if apart {
            ties.retain(|(_, v)| variables.contains(v));
        }
        ties.sort_by(|a, b| cmp_text(&a.0, &b.0));

        let mut read = variables.clone();
        for (_, v) in &ties {
            if !read.contains(v) {
                read.push(v.clone());
            }
        }
        let mut keys = Vec::new();
        for (at, (condition, descending)) in conditions().enumerate() {
            let variable = match condition {
                Expression::Variable(v) => v.clone(),
                condition => {
                    let variable = Variable::new_unchecked(format!("_key{at}"));
                    inner = GraphPattern::Extend {
                        inner: Box::new(inner),
                        variable: variable.clone(),
                        expression: condition.clone(),
                    };
                    variable
                }
            };
            keys.push(Key { variable: variable.as_str().to_string(), descending });
            if !read.contains(&variable) {
                read.push(variable);
            }
        }
        let sorting = Sorting {
            columns: variables.iter().map(|v| v.as_str().to_string()).collect(),
            keys,
            ties: ties.into_iter().map(|(_, v)| v.as_str().to_string()).collect(),
            repeats,
            apart,
            offset,
            limit,
            literals,
        };
        Ok((sorting, GraphPattern::Project { inner: Box::new(inner), variables: read }))
    }

    /// Whether the order the solutions are found in shows in the one they are sorted into:
    /// some values of a condition compare in a circle, or a `REDUCED` drops rows ahead of
    /// the sorting.
    pub(super) fn needs_order(&self, solutions: &Solutions) -> bool {
        self.apart && self.repeats == Repeats::Reduced || self.keys.iter().any(|key| {
            let at = solutions.columns.iter().position(|c| *c == key.variable);
            at.is_some_and(|at| !of_one_kind(shown(solutions, &[at]).iter().filter_map(|&n| solutions.terms.get(n))))
        })
    }

    /// The query's rows, from the solutions the pattern of [`Sorting::read`] gives.
    pub(super) fn apply(self, solutions: Solutions) -> Solutions {
        let at = |name: &String| solutions.columns.iter().position(|c| c == name);
        let keys: Vec<(Option<usize>, bool)> = self.keys.iter().map(|k| (at(&k.variable), k.descending)).collect();
        let ties: Vec<usize> = self.ties.iter().filter_map(at).collect();
        // The values the rows are sorted by, by the number of the term each is.
        let mut values: Vec<Option<SortedTerm>> = Vec::new();
        values.resize_with(solutions.terms.len(), || None);
        for number in shown(&solutions, &keys.iter().filter_map(|(column, _)| *column).collect::<Vec<_>>()) {
            values[number as usize] = solutions.terms.get(number).cloned().map(SortedTerm::from);
        }
        let value = |at: usize, column: Option<usize>| {
            column.and_then(|column| values.get(solutions.row(at)[column] as usize)).and_then(Option::as_ref)
        };
        let tie = |a: usize, b: usize| -> Ordering {
            let (a, b) = (solutions.row(a), solutions.row(b));
            ties.iter()
                .filter(|&&c| a[c] != b[c])
                .map(|&c| as_written(solutions.terms.get(a[c]), solutions.terms.get(b[c]), self.literals))
                .find(|o| *o != Ordering::Equal)
                .unwrap_or(Ordering::Equal)
        };
        let by_keys = |a: usize, b: usize| -> Ordering {
            keys.iter()
                .map(|&(column, descending)| {
                    let order = cmp_terms(value(a, column), value(b, column), self.literals);
                    if descending { order.reverse() } else { order }
                })
                .find(|o| *o != Ordering::Equal)
                .unwrap_or(Ordering::Equal)
        };
        let compare = |a: &usize, b: &usize| by_keys(*a, *b).then_with(|| tie(*a, *b));
        let mut order: Vec<usize> = (0..solutions.len()).collect();
        let width = self.columns.len();
        let row = |at: usize| &solutions.row(at)[..width];
        if self.apart {
            let mut seen = Seen::default();
            match self.repeats {
                Repeats::Kept => {}
                Repeats::Dropped => order.retain(|&at| seen.is_new(row(at))),
                Repeats::Reduced => order.dedup_by(|a, b| row(*a) == row(*b)),
            }
        }
        let rows_wanted = self.limit.map(|limit| self.offset.saturating_add(limit));
        if let Some(wanted) = rows_wanted.filter(|wanted| *wanted <= PICKED) {
            if self.apart || self.repeats == Repeats::Kept {
                order = least(order, wanted, &compare);
            }
        }
        let found = order.clone();
        if run_merge_sort(&mut order, |a, b| compare(&a, &b)).is_err() {
            order = stable_sort_by(found, &compare);
        }
        if !self.apart {
            let mut seen = Seen::default();
            match self.repeats {
                Repeats::Kept => {}
                Repeats::Dropped => order.retain(|&at| seen.is_new(row(at))),
                Repeats::Reduced => order.dedup_by(|a, b| row(*a) == row(*b)),
            }
        }
        let kept = order.into_iter().skip(self.offset).take(self.limit.unwrap_or(usize::MAX));
        solutions.picked(self.columns, kept)
    }
}

/// The numbers of the terms that the solutions have for these columns, each of them once.
fn shown(solutions: &Solutions, columns: &[usize]) -> Vec<u32> {
    let mut met = vec![false; solutions.terms.len()];
    for row in solutions.rows() {
        for &column in columns {
            if let Some(met) = met.get_mut(row[column] as usize) {
                *met = true;
            }
        }
    }
    met.iter().zip(0..).filter(|(met, _)| **met).map(|(_, number)| number).collect()
}

/// The `wanted` first of `found` by `compare`, in the order of the heap that holds the last
/// of them on top while the others are found.
fn least(found: Vec<usize>, wanted: usize, compare: &impl Fn(&usize, &usize) -> Ordering) -> Vec<usize> {
    let after = |a: usize, b: usize| compare(&a, &b) == Ordering::Greater;
    let mut heap: Vec<usize> = Vec::new();
    for new in found {
        if heap.len() == wanted {
            if heap.first().is_none_or(|last| !after(*last, new)) {
                continue;
            }
            // The last leaves, and the one at the heap's end sinks from the top.
            let end = heap.pop().unwrap_or(new);
            if !heap.is_empty() {
                let mut at = 0;
                while at < heap.len() / 2 {
                    let (left, right) = (2 * at + 1, 2 * at + 2);
                    let child = if right < heap.len() && after(heap[right], heap[left]) { right } else { left };
                    if !after(heap[child], end) {
                        break;
                    }
                    heap[at] = heap[child];
                    at = child;
                }
                heap[at] = end;
            }
        }
        let mut at = heap.len();
        heap.push(new);
        while at > 0 {
            let parent = (at - 1) / 2;
            if !after(new, heap[parent]) {
                break;
            }
            heap[at] = heap[parent];
            at = parent;
        }
        heap[at] = new;
    }
    heap
}

/// The variables a solution of a pattern binds, each with the name it is compared
/// under. A blank node of the pattern is one of them.
#[derive(Default)]
struct Shown<'a> {
    sparql: &'a str,
    variables: Vec<(String, Variable)>,
    blanks: usize,
    made: usize,
}

impl Shown<'_> {
    fn named(&mut self, v: &Variable) {
        self.show(v.as_str().to_string(), v);
    }

    fn show(&mut self, name: String, v: &Variable) {
        if !self.variables.iter().any(|(_, w)| w == v) {
            self.variables.push((name, v.clone()));
        }
    }

    /// A variable the query does not name: what an aggregate comes to, or a key a
    /// `GROUP BY` works out.
    fn made(&mut self, v: &Variable) {
        self.show(format!(".{}", self.made), v);
        self.made += 1;
    }

    /// Note what `pattern` binds, and put a variable where it has a blank node.
    fn pattern(&mut self, pattern: &mut GraphPattern) {
        match pattern {
            GraphPattern::Bgp { patterns } => {
                let mut named = HashMap::new();
                for t in in_order_written(patterns.clone()) {
                    self.triple(&t, &mut named);
                }
                for t in patterns {
                    replace_blank(&mut t.subject, &named);
                    replace_blank(&mut t.object, &named);
                }
            }
            GraphPattern::Path { subject, object, .. } => {
                let mut named = HashMap::new();
                for t in [subject, object] {
                    self.term(t, &mut named);
                    replace_blank(t, &named);
                }
            }
            GraphPattern::Join { left, right }
            | GraphPattern::LeftJoin { left, right, .. }
            | GraphPattern::Lateral { left, right }
            | GraphPattern::Union { left, right } => {
                self.pattern(left);
                self.pattern(right);
            }
            // What the right side binds is not in a solution.
            GraphPattern::Minus { left, .. } => self.pattern(left),
            GraphPattern::Filter { inner, .. }
            | GraphPattern::OrderBy { inner, .. }
            | GraphPattern::Distinct { inner }
            | GraphPattern::Reduced { inner }
            | GraphPattern::Slice { inner, .. } => self.pattern(inner),
            GraphPattern::Graph { name, inner } | GraphPattern::Service { name, inner, .. } => {
                if let NamedNodePattern::Variable(v) = name {
                    self.named(v);
                }
                self.pattern(inner);
            }
            GraphPattern::Extend { inner, variable, .. } => {
                self.pattern(inner);
                self.named(variable);
            }
            GraphPattern::Values { variables, .. } | GraphPattern::Project { variables, .. } => {
                variables.iter().for_each(|v| self.named(v));
            }
            GraphPattern::Group { variables, aggregates, .. } => {
                aggregates.iter().for_each(|(v, _)| self.made(v));
                for v in variables {
                    let written = ['?', '$'].iter().any(|mark| self.sparql.contains(&format!("{mark}{}", v.as_str())));
                    if written { self.named(v) } else { self.made(v) }
                }
            }
        }
    }

    fn triple(&mut self, t: &TriplePattern, named: &mut HashMap<String, Variable>) {
        self.term(&t.subject, named);
        if let NamedNodePattern::Variable(v) = &t.predicate {
            self.named(v);
        }
        self.term(&t.object, named);
    }

    fn term(&mut self, term: &TermPattern, named: &mut HashMap<String, Variable>) {
        match term {
            TermPattern::Variable(v) => self.named(v),
            TermPattern::BlankNode(b) if !named.contains_key(b.as_str()) => {
                let v = Variable::new_unchecked(format!("_blank{}", b.as_str()));
                self.show(format!("?{}", self.blanks), &v);
                self.blanks += 1;
                named.insert(b.as_str().to_string(), v);
            }
            _ => {}
        }
    }
}

fn replace_blank(term: &mut TermPattern, named: &HashMap<String, Variable>) {
    if let TermPattern::BlankNode(b) = term {
        if let Some(v) = named.get(b.as_str()) {
            *term = TermPattern::Variable(v.clone());
        }
    }
}

/// Whether no three of the values compare in a circle: they are numbers, or they are
/// texts, and where some of those have no language the others have one between them.
fn of_one_kind<'a>(values: impl Iterator<Item = &'a Term>) -> bool {
    let (mut plain, mut numbers, mut languages) = (false, false, Vec::new());
    for literal in values.filter_map(|value| if let Term::Literal(literal) = value { Some(literal) } else { None }) {
        match literal.language() {
            Some(language) if !languages.contains(&language) => languages.push(language),
            Some(_) => {}
            None if literal.datatype() == xsd::STRING => plain = true,
            None if super::is_number(literal.datatype().as_str()) => numbers = true,
            // Two times compare by value only where their zones let them.
            None => return false,
        }
    }
    if numbers { !plain && languages.is_empty() } else { !plain || languages.len() < 2 }
}

/// Two terms, of a solution each, by what they are and how they are written.
fn as_written(a: Option<&Term>, b: Option<&Term>, literals: Dialect) -> Ordering {
    let kind = |t: &Term| match t {
        Term::BlankNode(_) => 0,
        Term::NamedNode(_) => 1,
        _ => 2,
    };
    match (a, b) {
        (Some(Term::Literal(a)), Some(Term::Literal(b))) => cmp_as_written(a, b, literals),
        (Some(Term::BlankNode(a)), Some(Term::BlankNode(b))) => cmp_text(a.as_str(), b.as_str()),
        (Some(Term::NamedNode(a)), Some(Term::NamedNode(b))) => cmp_text(a.as_str(), b.as_str()),
        (a, b) => a.map(kind).cmp(&b.map(kind)),
    }
}
