//! The order a `SELECT`'s own `ORDER BY` gives its rows.
//!
//! Two solutions are compared by the query's conditions, one after another, and
//! where those leave them equal by every variable of the solution in the order of
//! the variables' names, whether the query shows the variable or not. So the rows
//! come out the same whatever order they were found in.
//!
//! [`Sorting::read`] takes the conditions and what follows them (the projection,
//! `DISTINCT`, `OFFSET` and `LIMIT`) off the query, leaving a pattern that shows
//! every variable of every solution. [`Sorting::apply`] sorts what that pattern
//! gives and then does what was taken off.

use std::cmp::Ordering;
use std::collections::HashMap;

use oxigraph::model::{Term, Variable};
use spareval::{cmp_as_written, cmp_terms, cmp_text, stable_sort_by, ExpressionTerm, SortedTerm};
use spargebra::algebra::{Expression, GraphPattern, OrderExpression};
use spargebra::term::{NamedNodePattern, TermPattern, TriplePattern};

use super::order::{in_order_written, mentioned, Ordered};

/// What a query says of the rows that are equal in every column.
#[derive(Clone, Copy, PartialEq)]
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
    offset: usize,
    limit: Option<usize>,
}

impl Sorting {
    /// The sorting of a query that has an `ORDER BY` of its own, and the pattern
    /// that gives the solutions it sorts; or the pattern as it was. `sparql` is the
    /// query's text, whose variables are told by it from the ones the parser makes.
    pub(super) fn read(pattern: GraphPattern, sparql: &str) -> Result<(Sorting, GraphPattern), GraphPattern> {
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
        // Rows that are to differ are told apart before they are sorted, where the
        // conditions need no more than the query shows. Nothing else is left to
        // settle a tie then.
        let of_columns = |e: &Expression| mentioned(e).iter().all(|v| variables.iter().any(|c| c.as_str() == v));
        let conditions = || {
            expression.iter().map(|key| match key {
                OrderExpression::Asc(e) => (e, false),
                OrderExpression::Desc(e) => (e, true),
            })
        };
        if repeats != Repeats::Kept && conditions().all(|(e, _)| of_columns(e)) {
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
            offset,
            limit,
        };
        Ok((sorting, GraphPattern::Project { inner: Box::new(inner), variables: read }))
    }

    /// The query's rows, from the solutions the pattern of [`Sorting::read`] gives.
    pub(super) fn apply(self, solutions: Ordered) -> Ordered {
        let Ordered { columns, mut rows } = solutions;
        let at = |name: &String| columns.iter().position(|c| c == name);
        let keys: Vec<(Option<usize>, bool)> = self.keys.iter().map(|k| (at(&k.variable), k.descending)).collect();
        let ties: Vec<usize> = self.ties.iter().filter_map(at).collect();
        let values: Vec<Vec<Option<SortedTerm>>> = rows
            .iter()
            .map(|row| keys.iter().map(|(c, _)| c.and_then(|c| row[c].clone()).map(SortedTerm::from)).collect())
            .collect();
        let tie = |a: &usize, b: &usize| -> Ordering {
            ties.iter()
                .map(|&c| as_written(rows[*a][c].as_ref(), rows[*b][c].as_ref()))
                .find(|o| *o != Ordering::Equal)
                .unwrap_or(Ordering::Equal)
        };
        let by_keys = |a: &usize, b: &usize| -> Ordering {
            keys.iter()
                .enumerate()
                .map(|(k, (_, descending))| {
                    let order = cmp_terms(values[*a][k].as_ref(), values[*b][k].as_ref());
                    if *descending { order.reverse() } else { order }
                })
                .find(|o| *o != Ordering::Equal)
                .unwrap_or(Ordering::Equal)
        };
        let mut order: Vec<usize> = (0..rows.len()).collect();
        // Values of several kinds can compare in a circle. The order they are sorted
        // from shows in the one they end in then, so it is one of the rows' own and
        // not the one they were found in.
        if (0..keys.len()).any(|k| !of_one_kind(values.iter().filter_map(|v| v[k].as_ref()))) {
            order.sort_by(tie);
        }
        let order = stable_sort_by(order, &|a, b| by_keys(a, b).then_with(|| tie(a, b)));

        let width = self.columns.len();
        let mut kept: Vec<Vec<Option<Term>>> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for i in order {
            let mut row = std::mem::take(&mut rows[i]);
            row.truncate(width);
            let repeated = match self.repeats {
                Repeats::Kept => false,
                Repeats::Dropped => !seen.insert(row.clone()),
                Repeats::Reduced => kept.last() == Some(&row),
            };
            if !repeated {
                kept.push(row);
            }
            if self.limit.is_some_and(|limit| kept.len() >= self.offset.saturating_add(limit)) {
                kept.truncate(self.offset.saturating_add(self.limit.unwrap_or(0)));
                break;
            }
        }
        kept.drain(..self.offset.min(kept.len()));
        Ordered { columns: self.columns, rows: kept }
    }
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

/// Whether each two of the values compare in one way, so that no three of them
/// compare in a circle.
fn of_one_kind<'a>(values: impl Iterator<Item = &'a SortedTerm>) -> bool {
    let kind = |value: &SortedTerm| match value.value {
        ExpressionTerm::NamedNode(_) | ExpressionTerm::BlankNode(_) => None,
        ExpressionTerm::StringLiteral(_) => Some(0),
        ExpressionTerm::LangStringLiteral { .. } => Some(1),
        ExpressionTerm::IntegerLiteral(_)
        | ExpressionTerm::DecimalLiteral(_)
        | ExpressionTerm::FloatLiteral(_)
        | ExpressionTerm::DoubleLiteral(_) => Some(2),
        // Two times compare by value only where their zones let them.
        _ => Some(3),
    };
    let mut kinds = values.filter_map(kind);
    let first = kinds.next();
    first != Some(3) && kinds.all(|k| Some(k) == first)
}

/// Two terms, of a solution each, by what they are and how they are written.
fn as_written(a: Option<&Term>, b: Option<&Term>) -> Ordering {
    let kind = |t: &Term| match t {
        Term::BlankNode(_) => 0,
        Term::NamedNode(_) => 1,
        _ => 2,
    };
    match (a, b) {
        (Some(Term::Literal(a)), Some(Term::Literal(b))) => cmp_as_written(a, b),
        (Some(Term::BlankNode(a)), Some(Term::BlankNode(b))) => cmp_text(a.as_str(), b.as_str()),
        (Some(Term::NamedNode(a)), Some(Term::NamedNode(b))) => cmp_text(a.as_str(), b.as_str()),
        (a, b) => a.map(kind).cmp(&b.map(kind)),
    }
}
