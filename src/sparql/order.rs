//! The order a `SELECT` gives its rows in when nothing in it sorts them.
//!
//! The graph answers a query by nested loops. A block's patterns are taken one at
//! a time, the most bound first; each is answered from the bunch of statements
//! that shares its bound node, in the order the graph reads that bunch back
//! ([`super::StatementOrder::bunch`]), and the next pattern is asked once for each
//! solution so far. So the place of a solution is the list of places its
//! statements have in the bunches they were found in, and sorting by that list
//! puts the solutions in order.
//!
//! [`rows`] works the list out in three steps. The query's pattern is read into an
//! [`Op`], in which the parts that decide the order are rearranged as they are
//! before they run: neighbouring blocks are one, a filter goes to the earliest
//! place that binds its variables and cuts the block there, and a filter for one
//! node is that node in the patterns below it. The [`Op`] is then planned for the
//! variables each part finds bound ([`Plan`]). Last, the query is evaluated with
//! every variable shown, and the plan places each solution.
//!
//! A subquery is asked for each solution of what stands before it, and is read as a
//! part of the pattern, the variables it does not show under names of their own
//! ([`scope`]). One that groups or sorts, or that has an `OFFSET` or a `LIMIT`, is
//! answered on its own first, and stands in the pattern as a table of its rows, in its
//! own order.

use std::cell::RefCell;
use std::collections::{hash_map::Entry, BTreeSet, HashMap};
use std::rc::Rc;

use anyhow::{anyhow, Result};
use oxigraph::model::{Literal, NamedNode, Term, Variable};
use oxigraph::sparql::QueryResults;
use rustc_hash::{FxHashMap, FxHashSet};
use spargebra::algebra::{
    AggregateExpression, Expression, Function, GraphPattern, OrderExpression, PropertyPathExpression,
};
use spargebra::term::{GroundTerm, NamedNodePattern, TermPattern, TriplePattern};

use super::jena_order as jo;
use crate::emulation::Behaviour;
use super::solutions::{Seen, Solutions, Terms, UNBOUND};
use super::{
    any_part, groups, modifiers_of, own_group, scope, selects_all, sorted::Repeats, subqueries_select_all, tables,
    term_to_tsv, Bound, OrderObject, PreparedQuery, QueryTable, Queryable, SolutionModifiers, BLANK,
};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

type Vars = BTreeSet<String>;

pub(super) mod by_value;

/// A `SELECT` whose rows are asked for: a query, or a subquery of one.
pub(super) struct Asked<'a> {
    pub q: &'a Queryable,
    /// The text of the whole query, which names its dataset.
    pub sparql: &'a str,
    pub pattern: GraphPattern,
    /// The variables a subquery shows, then those each subquery around it does,
    /// outwards. Empty for the query itself.
    shown: Vec<Vars>,
    /// Whether it is a `SELECT *`.
    whole: bool,
}

impl<'a> Asked<'a> {
    /// The query `sparql`. `None` for one that is no `SELECT`.
    pub fn of(q: &'a Queryable, sparql: &'a str) -> Result<Option<Asked<'a>>> {
        let pattern = PreparedQuery::select_pattern(q, sparql)?;
        Ok(pattern.map(|pattern| Asked { q, sparql, pattern, shown: Vec::new(), whole: selects_all(sparql) }))
    }

    /// Whether the query's text has the variable, and it is not one the parser made.
    pub fn writes(&self, v: &Variable) -> bool {
        let name = scope::as_written(v.as_str());
        ['?', '$'].iter().any(|mark| self.sparql.contains(&format!("{mark}{name}")))
    }

    /// The name a variable goes by in the whole query: one that a subquery does not
    /// show is another than one of its name outside, and has a `/` ahead of it for
    /// each subquery it is hidden in.
    pub fn scoped(&self, name: String) -> String {
        let visible = self.shown.iter().take_while(|shown| shown.contains(&name)).count();
        "/".repeat(self.shown.len() - visible) + scope::as_written(&name)
    }
}

/// The rows of a `SELECT` in the order the graph gives them, `OFFSET` and `LIMIT`
/// counted in that order. `None` for a query whose order is decided otherwise —
/// by an `ORDER BY` or a `GROUP BY` of its own.
pub(crate) fn rows(q: &Queryable, sparql: &str) -> Result<Option<QueryTable>> {
    Ok(solutions(q, sparql)?.map(|solutions| solutions.table()))
}

/// [`rows`], as terms.
pub(crate) fn solutions(q: &Queryable, sparql: &str) -> Result<Option<Solutions>> {
    Asked::of(q, sparql)?.map_or(Ok(None), |asked| in_order(&asked, asked.pattern.clone()))
}

/// The solutions of `pattern`, that of a query read as `sparql`, in the order the graph
/// finds them in. `None` where that is not known.
pub(super) fn found(q: &Queryable, sparql: &str, pattern: GraphPattern) -> Option<Solutions> {
    let asked = Asked { q, sparql, pattern, shown: Vec::new(), whole: false };
    in_order(&asked, asked.pattern.clone()).ok().flatten()
}

/// A solution as it is found: the numbers of its terms, by the variables of the query.
struct Found<'a> {
    columns: &'a FxHashMap<String, usize>,
    row: &'a [u32],
    terms: &'a Terms,
}

impl Found<'_> {
    /// The number of the term it has for a variable.
    fn number(&self, variable: &str) -> Option<u32> {
        self.columns.get(variable).map(|&at| self.row[at]).filter(|&number| number != UNBOUND)
    }

    fn get(&self, variable: &str) -> Option<&Term> {
        self.terms.get(self.number(variable)?)
    }
}

/// Hand `take` each solution of `query`, in the order the engine finds them.
fn each_found(q: &Queryable, query: PreparedQuery, mut take: impl FnMut(&Found)) -> Result<Terms> {
    let mut terms = Terms::default();
    let store = q.store_for(&query)?;
    query.evaluate(store, |results| {
        let QueryResults::Solutions(solutions) = results else { return Ok(()) };
        let names = solutions.variables().iter().enumerate();
        let columns: FxHashMap<String, usize> = names.map(|(at, v)| (v.as_str().to_string(), at)).collect();
        let mut row = Vec::with_capacity(columns.len());
        for solution in solutions {
            let solution = solution.map_err(|e| anyhow!("solution error: {e}"))?;
            row.clear();
            row.extend(solution.values().iter().map(|term| term.as_ref().map_or(UNBOUND, |term| terms.number(term))));
            take(&Found { columns: &columns, row: &row, terms: &terms });
        }
        Ok(())
    })?;
    Ok(terms)
}

/// A query that groups, with the solutions it groups in order.
pub(super) struct Grouped {
    /// The query's pattern, whose solutions are to be a table of values
    /// ([`Grouped::over`]). What a group puts together — a `GROUP_CONCAT`, a `SAMPLE` —
    /// follows the table's order.
    pattern: GraphPattern,
    /// The solutions: the variables the query groups them on, and those it puts together.
    solutions: Solutions,
    /// How many of the variables it groups them on.
    keys: usize,
    /// The place each group is first reached in, by the values of its keys in
    /// their solution-table form.
    pub first_reached: HashMap<Vec<String>, usize>,
}

/// How many values a table of solutions that is evaluated at once has, or one group more.
const VALUES_AT_ONCE: usize = 200_000;

impl Grouped {
    /// The query over all of its solutions.
    pub fn whole(&self) -> GraphPattern {
        self.over(&(0..self.solutions.len()).collect::<Vec<_>>())
    }

    /// The query over the solutions at `places`.
    pub fn over(&self, places: &[usize]) -> GraphPattern {
        let value = |term: &Term| match term {
            Term::NamedNode(n) => Some(GroundTerm::NamedNode(n.clone())),
            Term::BlankNode(b) => Some(GroundTerm::NamedNode(NamedNode::new_unchecked(format!("_:{}", b.as_str())))),
            Term::Literal(l) => Some(GroundTerm::Literal(l.clone())),
            #[allow(unreachable_patterns)]
            _ => None,
        };
        let row = |&at: &usize| {
            let row = self.solutions.row(at).iter();
            row.map(|&number| self.solutions.terms.get(number).and_then(value)).collect()
        };
        let bindings = places.iter().map(row).collect();
        let variables = self.solutions.columns.iter().map(Variable::new_unchecked).collect();
        let mut pattern = self.pattern.clone();
        if let Some((solutions, ..)) = group_of(&mut pattern) {
            *solutions = GraphPattern::Values { variables, bindings };
        }
        pattern
    }

    /// The solutions in lots of whole groups, each lot in order and of some
    /// [`VALUES_AT_ONCE`] values: what a query makes of a group is made of its solutions
    /// alone.
    pub fn lots(&self) -> Vec<Vec<usize>> {
        self.lots_of(VALUES_AT_ONCE / self.solutions.columns.len().max(1))
    }

    fn lots_of(&self, rows: usize) -> Vec<Vec<usize>> {
        let mut groups: FxHashMap<&[u32], usize> = FxHashMap::default();
        let mut places: Vec<Vec<usize>> = Vec::new();
        for (at, row) in self.solutions.rows().enumerate() {
            let group = *groups.entry(&row[..self.keys]).or_insert(places.len());
            match places.get_mut(group) {
                Some(places) => places.push(at),
                None => places.push(vec![at]),
            }
        }
        let mut lots: Vec<Vec<usize>> = Vec::new();
        for group in places {
            match lots.last_mut().filter(|lot| lot.len() < rows) {
                Some(lot) => lot.extend(group),
                None => lots.push(group),
            }
        }
        lots.iter_mut().for_each(|lot| lot.sort_unstable());
        lots
    }
}

/// The query's own `GROUP BY` over solutions in order; `None` where [`rows`] has
/// no order for them.
pub(super) fn grouped(asked: &Asked) -> Result<Option<Grouped>> {
    let mut pattern = asked.pattern.clone();
    let Some((solutions, keys, aggregates)) = group_of(&mut pattern) else { return Ok(None) };
    let mut variables = keys.clone();
    for aggregate in aggregates.iter() {
        let from = match &aggregate.1 {
            AggregateExpression::CountSolutions { distinct: false } => Vars::new(),
            // Every variable of a solution tells it from another.
            AggregateExpression::CountSolutions { distinct: true } => return Ok(None),
            AggregateExpression::FunctionCall { expr, .. } => mentioned(expr),
        };
        for v in from.into_iter().map(Variable::new_unchecked) {
            if !variables.contains(&v) {
                variables.push(v);
            }
        }
    }
    let keys = keys.len();
    let solutions = GraphPattern::Project { inner: Box::new(solutions.clone()), variables };
    let Some(solutions) = in_order(asked, solutions)? else { return Ok(None) };
    // Without a `GROUP BY` a query has a group where nothing is found too, and a table of
    // no rows gives none.
    if solutions.is_empty() {
        return Ok(None);
    }
    let mut first_reached = HashMap::new();
    let mut groups = Seen::default();
    for (at, row) in solutions.rows().enumerate().filter(|(_, row)| groups.is_new(&row[..keys])) {
        let key = row[..keys].iter().map(|&n| solutions.terms.get(n).map(term_to_tsv).unwrap_or_default()).collect();
        first_reached.entry(key).or_insert(at);
    }
    // A table holds no blank nodes: one is an IRI of its name, which an
    // expression must not find a text in.
    let is_blank: Vec<bool> = solutions.terms.iter().map(|term| matches!(term, Term::BlankNode(_))).collect();
    let has_blank = |column: usize| solutions.rows().any(|row| is_blank.get(row[column] as usize) == Some(&true));
    let columns = solutions.columns.iter().enumerate();
    let blank: Vars = columns.filter(|(at, _)| has_blank(*at)).map(|(_, c)| c.clone()).collect();
    if !blank.is_empty() && !keep_blank_nodes_blank(&mut pattern, &blank) {
        return Ok(None);
    }
    Ok(Some(Grouped { pattern, solutions, keys, first_reached }))
}

/// The solutions the query's own `GROUP BY` groups, its keys and its aggregates.
fn group_of(
    pattern: &mut GraphPattern,
) -> Option<(&mut GraphPattern, &mut Vec<Variable>, &mut Vec<(Variable, AggregateExpression)>)> {
    match pattern {
        GraphPattern::Slice { inner, .. }
        | GraphPattern::Distinct { inner }
        | GraphPattern::Reduced { inner }
        | GraphPattern::Project { inner, .. }
        | GraphPattern::OrderBy { inner, .. }
        | GraphPattern::Extend { inner, .. }
        | GraphPattern::Filter { inner, .. } => group_of(inner),
        GraphPattern::Join { left, right } if matches!(**right, GraphPattern::Values { .. }) => group_of(left),
        GraphPattern::Group { inner, variables, aggregates } => Some((inner, variables, aggregates)),
        _ => None,
    }
}

/// Make every expression a query works out from its groups fail on a blank node
/// that the variables `blank` hold as an IRI, where it would fail on the node.
/// False where an expression tells one kind of node from another.
fn keep_blank_nodes_blank(pattern: &mut GraphPattern, blank: &Vars) -> bool {
    match pattern {
        GraphPattern::Slice { inner, .. }
        | GraphPattern::Distinct { inner }
        | GraphPattern::Reduced { inner }
        | GraphPattern::Project { inner, .. }
        | GraphPattern::Join { left: inner, .. } => keep_blank_nodes_blank(inner, blank),
        GraphPattern::OrderBy { inner, expression } => {
            expression.iter_mut().all(|key| match key {
                OrderExpression::Asc(e) | OrderExpression::Desc(e) => no_text(e, blank, true),
            }) && keep_blank_nodes_blank(inner, blank)
        }
        GraphPattern::Extend { inner, expression, .. } | GraphPattern::Filter { expr: expression, inner } => {
            no_text(expression, blank, true) && keep_blank_nodes_blank(inner, blank)
        }
        GraphPattern::Group { aggregates, .. } => aggregates.iter_mut().all(|(_, aggregate)| match aggregate {
            AggregateExpression::CountSolutions { .. } => true,
            AggregateExpression::FunctionCall { name, expr, .. } => {
                use spargebra::algebra::AggregateFunction as F;
                let takes_any_node = matches!(name, F::Count | F::Sample | F::Min | F::Max);
                no_text(expr, blank, takes_any_node)
            }
        }),
        _ => true,
    }
}

/// Make `e` fail where it reads the text of a blank node. `whole` is whether `e`
/// is wanted as a node, which a variable alone then still gives.
fn no_text(e: &mut Expression, blank: &Vars, whole: bool) -> bool {
    match e {
        Expression::Variable(v) => {
            if !whole && blank.contains(v.as_str()) {
                let text = |e| Expression::FunctionCall(Function::Str, vec![e]);
                let is_blank = Expression::FunctionCall(
                    Function::StrStarts,
                    vec![text(Expression::Variable(v.clone())), Expression::Literal(Literal::from("_:"))],
                );
                let fails = Expression::Variable(Variable::new_unchecked("_blank"));
                let v = Expression::Variable(v.clone());
                *e = Expression::If(Box::new(is_blank), Box::new(fails), Box::new(v));
            }
            true
        }
        Expression::NamedNode(_) | Expression::Literal(_) | Expression::Bound(_) => true,
        Expression::Exists(_) => false,
        Expression::FunctionCall(Function::IsBlank | Function::IsIri, _) => false,
        Expression::Or(a, b)
        | Expression::And(a, b)
        | Expression::Equal(a, b)
        | Expression::SameTerm(a, b)
        | Expression::Greater(a, b)
        | Expression::GreaterOrEqual(a, b)
        | Expression::Less(a, b)
        | Expression::LessOrEqual(a, b)
        | Expression::Add(a, b)
        | Expression::Subtract(a, b)
        | Expression::Multiply(a, b)
        | Expression::Divide(a, b) => no_text(a, blank, false) && no_text(b, blank, false),
        Expression::UnaryPlus(a) | Expression::UnaryMinus(a) | Expression::Not(a) => no_text(a, blank, false),
        Expression::In(a, list) => no_text(a, blank, false) && list.iter_mut().all(|e| no_text(e, blank, false)),
        Expression::If(a, b, c) => {
            no_text(a, blank, false) && no_text(b, blank, whole) && no_text(c, blank, whole)
        }
        Expression::Coalesce(list) => list.iter_mut().all(|e| no_text(e, blank, whole)),
        Expression::FunctionCall(_, list) => list.iter_mut().all(|e| no_text(e, blank, false)),
    }
}

/// The solutions of `pattern`, a part of the query `asked`, in order.
fn in_order(asked: &Asked, pattern: GraphPattern) -> Result<Option<Solutions>> {
    let Some((select, every_variable)) = Select::read(asked, pattern) else { return Ok(None) };
    let q = asked.q;
    let query = PreparedQuery::parse_as(q, asked.sparql, |_| every_variable)?;
    let mut places = Places::new(q, None);
    let columns: Vec<String> = select.columns.iter().chain(&select.others).cloned().collect();
    let mut found = Solutions::of(columns);
    // The place of each solution, one after another, and where each ends.
    let (mut placed, mut ends): (Vec<u32>, Vec<usize>) = Default::default();
    // Of the solutions a `DISTINCT` shows alike the first one stays, and it alone is held,
    // with its place and how many came before it.
    let by_columns = matches!(select.reduced, Some(LeftOut::ByColumns(_)));
    let distinct = select.repeats == Repeats::Dropped && select.told_by.is_empty() && !by_columns;
    let mut first: FxHashMap<Box<[u32]>, (Box<[u32]>, usize)> = FxHashMap::default();
    // The terms the solutions show, by the numbers of those they are found with.
    let mut shown: Vec<u32> = Vec::new();
    let mut place = Vec::new();
    let mut row = Vec::new();
    let mut at = 0;
    each_found(q, query, |solution| {
        at += 1;
        places.next(&select.plan, solution, &mut place);
        if select.reduced.as_ref().is_some_and(|left_out| left_out.is_at(&place, places.start)) {
            return;
        }
        shown.extend(solution.terms.since(shown.len()).map(|term| found.terms.number(&q.as_held(term))));
        row.clear();
        row.extend(found.columns.iter().map(|c| solution.number(c).map_or(UNBOUND, |number| shown[number as usize])));
        if !distinct {
            found.push(&row);
            placed.extend_from_slice(&place);
            ends.push(placed.len());
            return;
        }
        match first.get_mut(row.as_slice()) {
            None => {
                first.insert(row.as_slice().into(), (place.as_slice().into(), at));
            }
            Some(held) if *place < *held.0 => *held = (place.as_slice().into(), at),
            Some(_) => {}
        }
    })?;
    let mut order: Vec<usize>;
    if distinct {
        let mut kept: Vec<_> = first.into_iter().collect();
        kept.sort_unstable_by(|(_, a), (_, b)| a.cmp(b));
        kept.iter().for_each(|(row, _)| found.push(row));
        order = (0..found.len()).collect();
    } else {
        let place = |at: usize| &placed[at.checked_sub(1).map_or(0, |before| ends[before])..ends[at]];
        order = (0..found.len()).collect();
        order.sort_by(|&a, &b| place(a).cmp(place(b)));
    }
    drop((placed, ends));
    // A `DISTINCT` subquery gives one solution for all that differ in what it hides
    // alone.
    let repeat = select.by_value || select.beside.iter().any(|path| places.several.contains(path));
    if repeat && !select.told_by.is_empty() {
        // A pattern that finds `2.5` and `2.50` gives a solution twice, and so does a path
        // that leads to a node in two ways. One in the subquery reads as one beside it. The
        // engine drops the first alone.
        let mut seen = Seen::default();
        if !found.rows().all(|row| seen.is_new(row)) {
            return Ok(None);
        }
    }
    for told_by in &select.told_by {
        let mut seen = Seen::default();
        order.retain(|&at| seen.is_new(&told_by.iter().map(|&column| found.row(at)[column]).collect::<Vec<_>>()));
    }
    if let Some(LeftOut::ByColumns(told_by)) = &select.reduced {
        order.dedup_by(|at, before| told_by.iter().all(|&c| found.row(*at)[c] == found.row(*before)[c]));
    }
    let own = select.columns.len();
    match select.repeats {
        Repeats::Kept => {}
        Repeats::Dropped if distinct => {}
        Repeats::Dropped => {
            let mut seen = Seen::default();
            order.retain(|&at| seen.is_new(&found.row(at)[..own]));
        }
        Repeats::Reduced => order.dedup_by(|at, before| found.row(*at)[..own] == found.row(*before)[..own]),
    }
    let kept = order.into_iter().skip(select.offset).take(select.limit.unwrap_or(usize::MAX));
    Ok(Some(found.picked(select.columns, kept)))
}

/// A query [`rows`] can order.
struct Select {
    columns: Vec<String>,
    /// The other variables a solution is told from another by, and the columns, these
    /// after the query's own, that tell it for each `DISTINCT` subquery.
    others: Vec<String>,
    told_by: Vec<Vec<usize>>,
    /// The solutions a `REDUCED` subquery leaves out.
    reduced: Option<LeftOut>,
    repeats: Repeats,
    offset: usize,
    limit: Option<usize>,
    plan: Plan,
    /// Whether [`by_value::matters`] for it.
    by_value: bool,
    /// The paths that stand in no `DISTINCT` subquery, and whose repeats none drops.
    beside: Vec<PropertyPathExpression>,
}

/// The solutions that a `REDUCED` subquery leaves out: each that is as the one before it.
enum LeftOut {
    /// Nothing is asked after the subquery, and these columns tell a solution from the one
    /// before it.
    ByColumns(Vec<usize>),
    /// The place of a solution has one of these from [`Plan::Start`] on.
    ByPlace(FxHashSet<Vec<u32>>),
}

impl LeftOut {
    /// Whether it leaves out the solution at `place`, whose own place starts at `start`.
    fn is_at(&self, place: &[u32], start: Option<usize>) -> bool {
        let (LeftOut::ByPlace(places), Some(start)) = (self, start) else { return false };
        let place = &place[start..];
        (1..=place.len()).any(|to| places.contains(&place[..to]))
    }
}

impl Select {
    /// The query of a pattern, and the pattern that shows every variable of every
    /// solution, one row for each.
    fn read(asked: &Asked, pattern: GraphPattern) -> Option<(Select, GraphPattern)> {
        let reduced = any_part(&pattern, &|p| matches!(p, GraphPattern::Reduced { .. }));
        let again = reduced.then(|| pattern.clone());
        Select::read_as(asked, pattern, false).or_else(|| Select::read_as(asked, again?, true))
    }

    fn read_as(asked: &Asked, pattern: GraphPattern, reduced_apart: bool) -> Option<(Select, GraphPattern)> {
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
        let GraphPattern::Project { inner, variables } = pattern else { return None };
        let columns: Vec<String> = variables.iter().map(|v| v.as_str().to_string()).collect();
        let subquery = is_subquery(&inner);
        let mut reader = Reader {
            asked,
            variables,
            marks: 0,
            in_graph: false,
            outermost: asked.whole && subquery,
            shown: asked.shown.clone(),
            subqueries: 0,
            distinct: Vec::new(),
            reduced: None,
            reduced_apart,
            told: HashMap::new(),
            in_order: true,
        };
        let matching = by_value::matters(asked.q, &inner);
        let (inner, op) = reader.read(*inner)?;
        let read = matching.then(|| op.clone());
        let placed = place_filters(join_strategy(split_disjunctions(op)?), asked.q.on_disk());
        let op = merge_blocks(place_equalities(placed));
        let told = Rc::new(reader.told);
        let nothing = Before::Parts(Vec::new());
        let mut bound =
            Bindings { fixed: Vars::new(), maybe: Vars::new(), told: told.clone(), asked, before: nothing };
        let plan = plan(&op, &mut bound)?;
        let every: Vec<String> = reader.variables.iter().map(|v| v.as_str().to_string()).collect();
        let mut aheads: Vec<Ahead> = Vec::new();
        if Behaviour::QueryDistinctDropsWhatStandsBefore.is_reproduced() {
            Ahead::default().of_distincts(&op, &told, &mut aheads);
        }
        if aheads.len() != reader.distinct.len() {
            aheads = vec![Ahead::default(); reader.distinct.len()];
        }
        let tells = |(hides, ahead): (&Vars, &Ahead)| {
            (0..every.len()).filter(|&at| !hides.contains(&every[at]) && !ahead.hidden.contains(&every[at])).collect()
        };
        let told_by = reader.distinct.iter().zip(&aheads).map(tells).collect();
        let reduced = match &reader.reduced {
            Some(hides) => Some(match up_to_reduced(&op)? {
                UpToReduced { last: true, .. } => {
                    LeftOut::ByColumns((0..every.len()).filter(|&at| tells_repeats(&every[at], hides)).collect())
                }
                UpToReduced { parts, .. } => LeftOut::ByPlace(repeated(parts, hides, &bound)?),
            }),
            None => None,
        };
        let by_columns = !reader.distinct.is_empty() || matches!(reduced, Some(LeftOut::ByColumns(_)));
        let others = if by_columns { every[columns.len()..].to_vec() } else { Vec::new() };
        let inner = match read {
            Some(op) => by_value::joined(by_value::with_repeats(op), &bound.none()),
            None => inner,
        };
        let every_variable = GraphPattern::Project { inner: Box::new(inner), variables: reader.variables };
        let mut beside = beside_a_distinct(&op);
        beside.retain(|path| !aheads.iter().all(|ahead| ahead.paths.contains(path)));
        Some((
            Select { columns, others, told_by, reduced, repeats, offset, limit, plan, by_value: matching, beside },
            every_variable,
        ))
    }
}

/// A node of a pattern: a variable, or the node or literal it names. A node the
/// graph does not hold is `None`.
#[derive(Clone, Debug, PartialEq)]
enum Node {
    Var(String),
    Named(Option<OrderObject>),
    /// `rdf:type` in the place of a predicate.
    Type(Option<OrderObject>),
}

/// A pattern of a block: its nodes, and what the query has.
#[derive(Clone, Debug)]
struct Triple {
    nodes: [Node; 3],
    pattern: TriplePattern,
}

/// The parts of a query's pattern that decide the order of its solutions.
#[derive(Clone, Debug)]
enum Op {
    /// One solution that binds nothing.
    Unit,
    Block(Vec<Triple>),
    Path(Node, PropertyPathExpression, Node, Box<[TermPattern; 2]>),
    /// The rows of a `VALUES`, the row numbered by a variable, and the table itself.
    Table(Vars, String, Rc<GraphPattern>),
    /// The rows of a subquery that is answered on its own, in its order.
    Subquery(Subquery),
    /// A subquery that is asked for each solution before it, by the variables it
    /// shows, and what it does with solutions that differ in others alone.
    Shown(Vars, Box<Op>, Repeats),
    /// Each part asked once for every solution of those before it.
    Sequence(Vec<Op>),
    /// Both sides asked on their own and joined.
    Join(Box<Op>, Box<Op>),
    /// An `OPTIONAL` whose condition is its own, asked for every solution of the
    /// first side.
    Conditional(Box<Op>, Box<Op>),
    /// An `OPTIONAL` whose second side is asked on its own.
    LeftJoin(Box<Op>, Box<Op>, Vec<Test>),
    /// Both sides, the one a solution is from numbered by a variable.
    Union(Box<Op>, Box<Op>, String),
    /// A filter for one of several nodes: the pattern asked once with each.
    OneOf(String, Vec<(OrderObject, Op)>),
    Filter(Vec<Test>, Box<Op>),
    /// A variable given a value, the variables that decide it, and the expression that gives it.
    Extend(Box<Op>, String, Vars, Box<Expression>),
    /// The solutions of the first side that the second has no match for, and the pattern the
    /// second is.
    Minus(Box<Op>, Box<Op>, Rc<GraphPattern>),
    /// A pattern that has one node where it had the variable, and the filter that says so.
    Assign(String, Box<Op>, Option<Box<Expression>>),
    /// A `GRAPH`: each graph with the name asked in turn, in the order the dataset
    /// holds them.
    Graph(Name, Box<Op>),
}

/// A subquery, a table of its rows in its place.
#[derive(Clone, Debug)]
struct Subquery {
    /// The variables it shows, which each of its rows binds.
    vars: Vars,
    /// The variable that numbers its rows.
    mark: String,
    /// The variables it groups on, where it groups.
    keys: Option<Vars>,
    /// Whether it is asked on its own wherever it stands: its rows come out of its
    /// `SELECT` expressions, its table of groups, its `ORDER BY`, its `OFFSET` or its
    /// `LIMIT`.
    alone: bool,
    /// Whether the rows that agree with one solution are in the order they have among
    /// all of them: they are where it sorts and keeps every row.
    sorted: bool,
    /// Whether it has a `MINUS`.
    minus: bool,
    /// The table.
    rows: Rc<GraphPattern>,
}

/// What names the graph of a `GRAPH`.
#[derive(Clone, Debug)]
enum Name {
    Var(String),
    Iri(String),
}

/// One condition of a filter: the variables it mentions, and what it says where
/// that decides the order.
#[derive(Clone, Debug, PartialEq)]
struct Test {
    vars: Vars,
    says: Says,
    expression: Expression,
}

#[derive(Clone, Debug, PartialEq)]
enum Says {
    /// `?v = <node>`.
    Equals(String, OrderObject),
    /// `?v` is one of several terms: `?v IN (…)`, or `?v = … || ?v = …`. A term
    /// compared by its value is `None`.
    OneOf(String, Vec<Option<OrderObject>>),
    /// `?v = ?w`.
    SameAs,
    /// Several conditions, any one of which will do.
    AnyOf,
    Other,
}

/// Number the rows of a `VALUES` by the variable `mark`.
pub(super) fn number_rows(variables: &mut Vec<Variable>, bindings: &mut [Vec<Option<GroundTerm>>], mark: &str) {
    variables.push(Variable::new_unchecked(mark));
    for (number, row) in bindings.iter_mut().enumerate() {
        row.push(Some(GroundTerm::Literal(Literal::from(number as i64))));
    }
}

/// Whether the last thing a subquery makes of its solutions is a value or a group.
fn made_last(pattern: &GraphPattern) -> bool {
    match pattern {
        GraphPattern::Extend { .. } | GraphPattern::Group { .. } | GraphPattern::Slice { .. } => true,
        GraphPattern::Project { inner, .. } | GraphPattern::Distinct { inner } => made_last(inner),
        _ => false,
    }
}

/// A term as a table of values holds it, which has no blank nodes.
fn ground(term: &Term) -> Option<GroundTerm> {
    match term {
        Term::NamedNode(n) if !n.as_str().starts_with("_:") => Some(GroundTerm::NamedNode(n.clone())),
        Term::Literal(l) => Some(GroundTerm::Literal(l.clone())),
        _ => None,
    }
}

/// What the name of a variable that a [`Reader`] adds to a pattern begins with.
const MARK: &str = "_mark";
/// What the name of a variable begins with that stands for a blank node of a pattern.
const OF_A_NODE: &str = "_blank";

/// Reads a pattern into an [`Op`], and rewrites it to show what the order needs:
/// a blank node as a variable, and the side of a union or the row of a table a
/// solution is from.
struct Reader<'a> {
    asked: &'a Asked<'a>,
    /// The query's own variables, then the others its pattern has.
    variables: Vec<Variable>,
    marks: usize,
    /// Whether the pattern is in a `GRAPH`.
    in_graph: bool,
    /// Whether the pattern is a subquery that a `SELECT *` has nothing beside. The
    /// projection is then the subquery's own, which hides no variable.
    outermost: bool,
    /// The variables shown by each subquery around the pattern, the innermost first.
    shown: Vec<Vars>,
    /// How many subqueries have been read as parts of the pattern.
    subqueries: usize,
    /// The variables each `DISTINCT` one of them hides, the inner ones first.
    distinct: Vec<Vars>,
    /// The variables a `REDUCED` one of them hides.
    reduced: Option<Vars>,
    /// Whether a `REDUCED` one is answered on its own.
    reduced_apart: bool,
    /// For a variable that a part binds in some of its solutions, the mark that says of
    /// each whether it does, where a part after it reads the variable too. A variable has a mark
    /// for each part that reads it ([`at_the_join`]), one for the `OPTIONAL` that binds it
    /// ([`of_a_match`]), and one for the second side of a join that binds it in some
    /// ([`of_the_second`]). Under its own name it has the first of them.
    told: HashMap<String, String>,
    /// Whether the order of the solutions is asked for. A pattern without a known one is
    /// not read then.
    in_order: bool,
}

/// Whether a part of a pattern is a subquery.
fn is_subquery(pattern: &GraphPattern) -> bool {
    use GraphPattern as P;
    matches!(pattern, P::Project { .. } | P::Distinct { .. } | P::Reduced { .. } | P::Slice { .. })
}

impl Reader<'_> {
    fn show(&mut self, name: &str) {
        let variable = Variable::new_unchecked(name);
        if !self.variables.contains(&variable) {
            self.variables.push(variable);
        }
    }

    fn mark(&mut self) -> String {
        let name = format!("{MARK}{}", self.marks);
        self.marks += 1;
        self.show(&name);
        name
    }

    /// `left`, read as `l`, with a mark for each variable it binds in some solutions only
    /// and `r`, which comes after it, reads.
    fn telling(&mut self, mut left: GraphPattern, l: &Op, r: &Op) -> GraphPattern {
        let (some, read) = (Usage::of(l).optional, Usage::of(r).visible());
        for v in some.intersection(&read) {
            // An `OPTIONAL` that binds it is told by it to have a match, where nothing else may
            // bind it.
            let times = |op: &Op| times_bound(std::slice::from_ref(op), v);
            let by = matched_by(l, v).filter(|second| times(second) == times(l));
            let names = [at_the_join(v, r), by.map(|second| of_a_match(v, second))];
            let new: Vec<String> = names.into_iter().flatten().filter(|name| !self.told.contains_key(name)).collect();
            if new.is_empty() {
                continue;
            }
            let mark = self.mark();
            self.told.entry(v.clone()).or_insert_with(|| mark.clone());
            self.told.extend(new.into_iter().map(|name| (name, mark.clone())));
            left = tells_bound(Box::new(left), mark, v);
        }
        left
    }

    /// `right`, read as `r`, with a mark for each variable it binds in some solutions only and
    /// `l`, which it is joined with, binds.
    fn telling_of_the_second(&mut self, right: GraphPattern, l: &Op, r: &Op) -> GraphPattern {
        let given = Usage::of(l).visible();
        Usage::of(r).optional.intersection(&given).fold(right, |right, v| {
            let mark = self.mark();
            self.told.insert(of_the_second(v, r), mark.clone());
            tells_bound(Box::new(right), mark, v)
        })
    }

    fn read(&mut self, pattern: GraphPattern) -> Option<(GraphPattern, Op)> {
        Some(match pattern {
            GraphPattern::Bgp { patterns } if patterns.is_empty() => (GraphPattern::Bgp { patterns }, Op::Unit),
            GraphPattern::Bgp { patterns } => {
                let patterns: Vec<TriplePattern> = in_order_written(patterns)
                    .into_iter()
                    .map(|t| TriplePattern {
                        subject: self.term(t.subject),
                        predicate: self.predicate(t.predicate),
                        object: self.term(t.object),
                    })
                    .collect();
                let block = patterns
                    .iter()
                    .map(|t| {
                        let predicate = match &t.predicate {
                            NamedNodePattern::NamedNode(n) => {
                                let id = self.asked.q.order.id(n.as_str()).map(OrderObject::Node);
                                if n.as_str() == RDF_TYPE { Node::Type(id) } else { Node::Named(id) }
                            }
                            NamedNodePattern::Variable(v) => Node::Var(v.as_str().to_string()),
                        };
                        let nodes = [self.node(&t.subject)?, predicate, self.node(&t.object)?];
                        Some(Triple { nodes, pattern: t.clone() })
                    })
                    .collect::<Option<Vec<_>>>()?;
                (GraphPattern::Bgp { patterns }, Op::Block(block))
            }
            GraphPattern::Path { subject, path, object } => {
                let (subject, object) = (self.term(subject), self.term(object));
                let ends = Box::new([subject.clone(), object.clone()]);
                let op = Op::Path(self.node(&subject)?, path.clone(), self.node(&object)?, ends);
                (GraphPattern::Path { subject, path, object }, op)
            }
            GraphPattern::Join { left, right } => {
                let ((left, l), (right, r)) = (self.read(*left)?, self.read(*right)?);
                let (left, right) = (self.telling(left, &l, &r), self.telling_of_the_second(right, &l, &r));
                let op = match (l, r) {
                    (Op::Block(mut l), Op::Block(r)) => {
                        l.extend(r);
                        Op::Block(l)
                    }
                    (l, r) => Op::Join(Box::new(l), Box::new(r)),
                };
                (GraphPattern::Join { left: Box::new(left), right: Box::new(right) }, op)
            }
            GraphPattern::LeftJoin { left, right, expression } => {
                let ((left, l), (right, r)) = (self.read(*left)?, self.read(*right)?);
                let tests = expression.as_ref().map(|e| self.tests(e)).unwrap_or_default();
                // An `OPTIONAL` whose condition ties two variables together is
                // rearranged by which side binds them.
                if self.in_order && tests.iter().any(|t| t.says == Says::SameAs) {
                    return None;
                }
                let (left, right) = (self.telling(left, &l, &r), self.telling_of_the_second(right, &l, &r));
                let op = Op::LeftJoin(Box::new(l), Box::new(r), tests);
                (GraphPattern::LeftJoin { left: Box::new(left), right: Box::new(right), expression }, op)
            }
            GraphPattern::Minus { left, right } => {
                let mut own = Reader {
                    variables: Vec::new(),
                    marks: 0,
                    shown: self.shown.clone(),
                    distinct: Vec::new(),
                    reduced: None,
                    reduced_apart: true,
                    told: HashMap::new(),
                    ..*self
                };
                let ((left, l), (_, r)) = (self.read(*left)?, own.read((*right).clone())?);
                let op = Op::Minus(Box::new(l), Box::new(r), Rc::new((*right).clone()));
                (GraphPattern::Minus { left: Box::new(left), right }, op)
            }
            GraphPattern::Union { left, right } => {
                let mark = self.mark();
                let side = |reader: &mut Self, pattern: GraphPattern, number: i64| {
                    let (inner, op) = reader.read(pattern)?;
                    let marked = GraphPattern::Extend {
                        inner: Box::new(inner),
                        variable: Variable::new_unchecked(&mark),
                        expression: Expression::Literal(Literal::from(number)),
                    };
                    Some((Box::new(marked), Box::new(op)))
                };
                let ((left, l), (right, r)) = (side(self, *left, 0)?, side(self, *right, 1)?);
                (GraphPattern::Union { left, right }, Op::Union(l, r, mark))
            }
            GraphPattern::Values { mut variables, mut bindings } => {
                let names = variables.iter().map(|v| v.as_str().to_string()).collect::<Vars>();
                names.iter().for_each(|v| self.show(v));
                let mark = self.mark();
                number_rows(&mut variables, &mut bindings, &mark);
                let table = GraphPattern::Values { variables, bindings };
                (table.clone(), Op::Table(names, mark, Rc::new(table)))
            }
            GraphPattern::Graph { name, inner } => {
                let outside = std::mem::replace(&mut self.in_graph, true);
                let (inner, op) = self.read(*inner)?;
                self.in_graph = outside;
                let node = match &name {
                    NamedNodePattern::Variable(v) => {
                        self.show(v.as_str());
                        Name::Var(v.as_str().to_string())
                    }
                    NamedNodePattern::NamedNode(n) => Name::Iri(n.as_str().to_string()),
                };
                (GraphPattern::Graph { name, inner: Box::new(inner) }, Op::Graph(node, Box::new(op)))
            }
            GraphPattern::Extend { inner, variable, expression } => {
                let (inner, op) = self.read(*inner)?;
                self.show(variable.as_str());
                let from = mentioned(&expression);
                let op = Op::Extend(Box::new(op), variable.as_str().to_string(), from, Box::new(expression.clone()));
                (GraphPattern::Extend { inner: Box::new(inner), variable, expression }, op)
            }
            GraphPattern::Filter { expr, inner } => {
                let (inner, op) = self.read(*inner)?;
                let tests = self.tests(&expr);
                if self.in_order && tests.iter().any(|t| t.says == Says::SameAs) {
                    return None;
                }
                (GraphPattern::Filter { expr, inner: Box::new(inner) }, Op::Filter(tests, Box::new(op)))
            }
            GraphPattern::Reduced { inner }
                if !self.reduced_apart && matches!(*inner, GraphPattern::Project { .. }) =>
            {
                let GraphPattern::Project { inner, variables } = *inner else { return None };
                self.shown(*inner, variables, Repeats::Reduced)?
            }
            subquery if is_subquery(&subquery) => self.subquery(subquery)?,
            _ => return None,
        })
    }

    /// A subquery, as a part of the pattern where it is asked for each solution of
    /// what stands before it, and answered on its own otherwise.
    fn subquery(&mut self, pattern: GraphPattern) -> Option<(GraphPattern, Op)> {
        let modifiers = modifiers_of(&pattern);
        let sliced = modifiers.offset > 0 || modifiers.limit.is_some();
        let mut read = pattern;
        if !modifiers.groups && !modifiers.sorts && !modifiers.reduced && !sliced {
            let mut repeats = Repeats::Kept;
            if let GraphPattern::Distinct { inner } = read {
                (repeats, read) = (Repeats::Dropped, *inner);
            }
            let GraphPattern::Project { inner, variables } = read else { return None };
            return self.shown(*inner, variables, repeats);
        }
        self.answered(read, &modifiers)
    }

    /// The subquery that shows `variables` of `inner`, read as a part of the pattern.
    fn shown(&mut self, inner: GraphPattern, variables: Vec<Variable>, repeats: Repeats) -> Option<(GraphPattern, Op)> {
        let vars: Vars = variables.iter().map(|v| v.as_str().to_string()).collect();
        let first = self.variables.len();
        let mut hides_none = true;
        inner.on_in_scope_variable(|v| hides_none &= vars.contains(v.as_str()));
        // A `SELECT *` is no more than its pattern. The parser writes one as a `SELECT`
        // of every variable, as which it cannot be told from one that names them all in
        // a query that has both.
        let whole = hides_none && subqueries_select_all(self.asked.sparql)?;
        let read = if std::mem::take(&mut self.outermost) || whole {
            self.read(inner)
        } else {
            self.shown.insert(0, vars.clone());
            self.subqueries += 1;
            let (depth, number) = (self.shown.len(), self.subqueries);
            let read = self.read(scope::renamed(inner, &|name| {
                if vars.contains(name) { name.to_string() } else { scope::hidden(name, depth, number) }
            }));
            self.shown.remove(0);
            read
        };
        let (inner, op) = read?;
        vars.iter().for_each(|v| self.show(v));
        let own = self.variables[first..].iter().map(|v| v.as_str().to_string());
        let hides = own.filter(|v| !vars.contains(v)).collect();
        match repeats {
            Repeats::Kept if whole => return Some((inner, op)),
            Repeats::Kept => {}
            Repeats::Dropped => self.distinct.push(hides),
            // The places of the solutions tell the repeats of one alone.
            Repeats::Reduced if self.reduced.is_some() => return None,
            Repeats::Reduced => self.reduced = Some(hides),
        }
        Some((inner, Op::Shown(vars, Box::new(op), repeats)))
    }

    /// A subquery answered on its own. `None` where it has no order, where one of
    /// its rows holds a blank node or leaves a variable unbound, neither of which a
    /// table joins as the subquery does, and in a `GRAPH`, whose graph it is asked of.
    fn answered(&mut self, pattern: GraphPattern, modifiers: &SolutionModifiers) -> Option<(GraphPattern, Op)> {
        if self.in_graph {
            return None;
        }
        let minus = any_part(&pattern, &|p| matches!(p, GraphPattern::Minus { .. }));
        let mut read = &pattern;
        while let GraphPattern::Slice { inner, .. }
        | GraphPattern::Distinct { inner }
        | GraphPattern::Reduced { inner } = read
        {
            read = inner;
        }
        let GraphPattern::Project { inner, variables } = read else { return None };
        let mut inner = &**inner;
        if let GraphPattern::OrderBy { inner: sorted, .. } = inner {
            inner = sorted;
        }
        let vars: Vars = variables.iter().map(|v| v.as_str().to_string()).collect();
        let sliced = modifiers.offset > 0 || modifiers.limit.is_some();
        let keys = own_group(inner).map(|group| group.keys.iter().map(|v| v.as_str().to_string()).collect());
        let sorted = modifiers.sorts && !modifiers.groups && !sliced;
        let alone = sliced || modifiers.sorts || !modifiers.filters_groups && made_last(inner);

        let mut shown = Vec::new();
        if !std::mem::take(&mut self.outermost) {
            shown.push(vars.clone());
            shown.extend(self.shown.iter().cloned());
        }
        let asked = Asked { q: self.asked.q, sparql: self.asked.sparql, pattern, shown, whole: false };
        let found = if modifiers.groups {
            let (rows, in_order) = groups::answer(&asked, modifiers).ok()?;
            in_order.then_some(rows)?
        } else if modifiers.sorts {
            groups::answered(&asked, asked.pattern.clone()).ok()?
        } else {
            in_order(&asked, asked.pattern.clone()).ok()??
        };
        let rows_given = found.len();
        let bindings = found
            .rows()
            .enumerate()
            .map(|(number, row)| {
                let number = Some(GroundTerm::Literal(Literal::from(number as i64)));
                row.iter().map(|&cell| ground(found.terms.get(cell)?).map(Some)).chain([Some(number)]).collect()
            })
            .collect::<Option<Vec<Vec<_>>>>()?;
        vars.iter().for_each(|v| self.show(v));
        let mark = self.mark();
        let variables: Vec<Variable> = found.columns.iter().chain([&mark]).map(Variable::new_unchecked).collect();
        // What it is joined with is compared with its rows, and is not looked up by them, as
        // it would be for a table the query itself gives. A cut table is compared.
        let mut table = GraphPattern::Values { variables: variables.clone(), bindings };
        if !modifiers.reduced {
            let length = Some(rows_given);
            table = GraphPattern::Project { inner: Box::new(table), variables };
            table = GraphPattern::Slice { inner: Box::new(table), start: 0, length };
        }
        let rows = Rc::new(table.clone());
        Some((table, Op::Subquery(Subquery { vars, mark, keys, alone, sorted, minus, rows })))
    }

    /// A blank node of a pattern stands for any node, as a variable does.
    fn term(&mut self, term: TermPattern) -> TermPattern {
        let variable = match term {
            TermPattern::BlankNode(b) => Variable::new_unchecked(format!("{OF_A_NODE}{}", b.as_str())),
            TermPattern::Variable(v) => v,
            other => return other,
        };
        self.show(variable.as_str());
        TermPattern::Variable(variable)
    }

    fn predicate(&mut self, predicate: NamedNodePattern) -> NamedNodePattern {
        if let NamedNodePattern::Variable(v) = &predicate {
            self.show(v.as_str());
        }
        predicate
    }

    fn node(&self, term: &TermPattern) -> Option<Node> {
        Some(match term {
            TermPattern::Variable(v) => Node::Var(v.as_str().to_string()),
            TermPattern::NamedNode(n) => Node::Named(self.asked.q.order.id(n.as_str()).map(OrderObject::Node)),
            TermPattern::Literal(l) => Node::Named(Some(OrderObject::literal(l))),
            _ => return None,
        })
    }

    /// The conditions of a filter, those joined by `&&` apart.
    fn tests(&self, expression: &Expression) -> Vec<Test> {
        if let Expression::And(a, b) = expression {
            let mut tests = self.tests(a);
            tests.extend(self.tests(b));
            return tests;
        }
        vec![Test { vars: mentioned(expression), says: self.says(expression), expression: expression.clone() }]
    }

    fn says(&self, expression: &Expression) -> Says {
        match expression {
            Expression::Equal(a, b) | Expression::SameTerm(a, b) => match (&**a, &**b) {
                (Expression::Variable(a), Expression::Variable(b)) if a != b => Says::SameAs,
                (Expression::Variable(_), Expression::Variable(_)) => Says::Other,
                (Expression::Variable(v), term) | (term, Expression::Variable(v)) => match self.constant(term) {
                    Some(node) => Says::Equals(v.as_str().to_string(), node),
                    None => Says::Other,
                },
                _ => Says::Other,
            },
            Expression::In(v, terms) => match &**v {
                Expression::Variable(v) => {
                    Says::OneOf(v.as_str().to_string(), terms.iter().map(|t| self.constant(t)).collect())
                }
                _ => Says::Other,
            },
            Expression::Or(a, b) => {
                let one_of = |says: Says| match says {
                    Says::Equals(v, node) => Some((v, vec![Some(node)])),
                    Says::OneOf(v, nodes) => Some((v, nodes)),
                    _ => None,
                };
                match (one_of(self.says(a)), one_of(self.says(b))) {
                    (Some((v, mut nodes)), Some((w, others))) if v == w => {
                        nodes.extend(others);
                        Says::OneOf(v, nodes)
                    }
                    (None, None) => Says::Other,
                    _ => Says::AnyOf,
                }
            }
            _ => Says::Other,
        }
    }

    /// The node a term names, where `=` compares it by what it is and not by its
    /// value: an IRI or a plain string.
    fn constant(&self, term: &Expression) -> Option<OrderObject> {
        match term {
            Expression::NamedNode(n) => {
                // A node the graph does not hold is one no statement has.
                Some(OrderObject::Node(self.asked.q.order.id(n.as_str()).unwrap_or(BLANK - 1)))
            }
            Expression::Literal(l)
                if l.language().is_none() && l.datatype().as_str() == "http://www.w3.org/2001/XMLSchema#string" =>
            {
                Some(OrderObject::literal(l))
            }
            _ => None,
        }
    }
}

/// The patterns of a block in the order the query writes them. The parser puts the
/// patterns inside `[ … ]` ahead of the one that has it as its object, where they
/// follow it; and a path of two steps to a node is asked last step first.
pub(super) fn in_order_written(patterns: Vec<TriplePattern>) -> Vec<TriplePattern> {
    let blank = |t: &TermPattern| match t {
        TermPattern::BlankNode(b) => Some(b.as_str().to_string()),
        _ => None,
    };
    let mut first_as_object: HashMap<String, usize> = HashMap::new();
    let mut as_subject: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, t) in patterns.iter().enumerate() {
        if let Some(b) = blank(&t.object) {
            first_as_object.entry(b).or_insert(i);
        }
        if let Some(b) = blank(&t.subject) {
            as_subject.entry(b).or_default().push(i);
        }
    }
    // The pattern each nested one follows.
    let mut nested: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut follows = vec![false; patterns.len()];
    for (b, inside) in &as_subject {
        let Some(&outer) = first_as_object.get(b) else { continue };
        for &i in inside.iter().filter(|&&i| i < outer) {
            nested.entry(outer).or_default().push(i);
            follows[i] = true;
        }
        if let [i] = inside[..] {
            let to_a_node = !matches!(patterns[i].object, TermPattern::Variable(_) | TermPattern::BlankNode(_));
            let from_a_variable =
                matches!(patterns[outer].subject, TermPattern::Variable(_) | TermPattern::BlankNode(_));
            if i == outer + 1 && to_a_node && from_a_variable {
                // `?s a/b <o>`: the step into <o> comes first.
                nested.entry(i).or_default().push(outer);
                follows[outer] = true;
            }
        }
    }
    fn emit(at: usize, nested: &HashMap<usize, Vec<usize>>, order: &mut Vec<usize>) {
        order.push(at);
        for &i in nested.get(&at).map_or(&[][..], |v| v) {
            emit(i, nested, order);
        }
    }
    let mut order = Vec::new();
    for at in (0..patterns.len()).filter(|&i| !follows[i]) {
        emit(at, &nested, &mut order);
    }
    // Patterns that follow one another in a ring keep the order they are in.
    if order.len() != patterns.len() {
        return patterns;
    }
    let mut patterns: Vec<Option<TriplePattern>> = patterns.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| patterns[i].take()).collect()
}

/// The variables an expression mentions, those a pattern in it would show among
/// them.
pub(super) fn mentioned(expression: &Expression) -> Vars {
    fn walk(e: &Expression, out: &mut Vars) {
        match e {
            Expression::NamedNode(_) | Expression::Literal(_) => {}
            Expression::Variable(v) | Expression::Bound(v) => {
                out.insert(v.as_str().to_string());
            }
            Expression::Or(a, b)
            | Expression::And(a, b)
            | Expression::Equal(a, b)
            | Expression::SameTerm(a, b)
            | Expression::Greater(a, b)
            | Expression::GreaterOrEqual(a, b)
            | Expression::Less(a, b)
            | Expression::LessOrEqual(a, b)
            | Expression::Add(a, b)
            | Expression::Subtract(a, b)
            | Expression::Multiply(a, b)
            | Expression::Divide(a, b) => {
                walk(a, out);
                walk(b, out);
            }
            Expression::In(a, list) => {
                walk(a, out);
                list.iter().for_each(|e| walk(e, out));
            }
            Expression::UnaryPlus(a) | Expression::UnaryMinus(a) | Expression::Not(a) => walk(a, out),
            Expression::Exists(p) => {
                p.on_in_scope_variable(|v| {
                    out.insert(v.as_str().to_string());
                });
            }
            Expression::If(a, b, c) => [a, b, c].into_iter().for_each(|e| walk(e, out)),
            Expression::Coalesce(list) => list.iter().for_each(|e| walk(e, out)),
            Expression::FunctionCall(function, list) => {
                // A value that is another each time is not one to decide early.
                if matches!(function, Function::Rand | Function::Uuid | Function::StrUuid | Function::BNode) {
                    out.insert(String::new());
                }
                list.iter().for_each(|e| walk(e, out));
            }
        }
    }
    let mut out = Vars::new();
    walk(expression, &mut out);
    out
}

/// The variables of an [`Op`], by what gives them their value.
#[derive(Default)]
struct Usage {
    /// Bound in every solution.
    fixed: Vars,
    /// Bound in some.
    optional: Vars,
    /// Mentioned by a filter.
    filter: Vars,
    /// Mentioned by a filter over a part that does not bind them.
    filter_only: Vars,
    /// Mentioned by the value of another.
    assign: Vars,
}

impl Usage {
    fn add(&mut self, other: Usage) {
        self.fixed.extend(other.fixed);
        self.optional.extend(other.optional);
        self.filter.extend(other.filter);
        self.filter_only.extend(other.filter_only);
        self.assign.extend(other.assign);
    }

    fn tests(&mut self, tests: &[Test], also: &Vars) {
        for v in tests.iter().flat_map(|t| &t.vars) {
            self.filter.insert(v.clone());
            if !self.fixed.contains(v) && !also.contains(v) {
                self.filter_only.insert(v.clone());
            }
        }
    }

    /// These with the names variables go by where parts of a pattern are compared.
    fn in_scope(self) -> Usage {
        let named = |vars: Vars| vars.iter().map(|v| scope::in_scope(v)).collect();
        Usage {
            fixed: named(self.fixed),
            optional: named(self.optional),
            filter: named(self.filter),
            filter_only: named(self.filter_only),
            assign: named(self.assign),
        }
    }

    fn visible(&self) -> Vars {
        self.fixed.union(&self.optional).cloned().collect()
    }

    fn of(op: &Op) -> Usage {
        let mut u = Usage::default();
        match op {
            Op::Unit => {}
            Op::Block(patterns) => u.fixed.extend(vars_of(patterns)),
            Op::Path(s, _, o, _) => u.fixed.extend([s, o].into_iter().filter_map(var)),
            Op::Table(vars, ..) | Op::Subquery(Subquery { vars, .. }) => u.fixed.extend(vars.iter().cloned()),
            Op::Sequence(parts) => parts.iter().for_each(|p| u.add(Usage::of(p))),
            Op::Join(a, b) => {
                u.add(Usage::of(a));
                u.add(Usage::of(b));
            }
            Op::Conditional(a, b) | Op::LeftJoin(a, b, _) => {
                u = Usage::of(a);
                let right = Usage::of(b);
                u.optional.extend(right.fixed.iter().chain(&right.optional).cloned());
                u.filter.extend(right.filter);
                u.filter_only.extend(right.filter_only);
                u.assign.extend(right.assign);
                u.optional = u.optional.difference(&u.fixed).cloned().collect();
                if let Op::LeftJoin(_, _, tests) = op {
                    u.tests(tests, &right.fixed);
                }
            }
            Op::Union(a, b, _) => {
                let (a, b) = (Usage::of(a), Usage::of(b));
                u.fixed = a.fixed.intersection(&b.fixed).cloned().collect();
                u.optional = a.fixed.symmetric_difference(&b.fixed).cloned().collect();
                for side in [a, b] {
                    u.optional.extend(side.optional);
                    u.filter.extend(side.filter);
                    u.filter_only.extend(side.filter_only);
                    u.assign.extend(side.assign);
                }
            }
            Op::OneOf(_, parts) => parts.iter().for_each(|(_, p)| u.add(Usage::of(p))),
            Op::Assign(v, inner, _) | Op::Graph(Name::Var(v), inner) => {
                u = Usage::of(inner);
                u.fixed.insert(v.clone());
            }
            Op::Graph(Name::Iri(_), inner) => u = Usage::of(inner),
            Op::Filter(tests, inner) => {
                u = Usage::of(inner);
                u.tests(tests, &Vars::new());
            }
            Op::Extend(inner, v, from, _) => {
                u = Usage::of(inner);
                u.fixed.insert(v.clone());
                u.assign.extend(from.iter().cloned());
            }
            Op::Shown(vars, inner, _) => {
                u = Usage::of(inner);
                for set in [&mut u.fixed, &mut u.optional, &mut u.filter, &mut u.filter_only, &mut u.assign] {
                    set.retain(|v| vars.contains(v));
                }
            }
            Op::Minus(a, b, _) => {
                u = Usage::of(a);
                let right = Usage::of(b);
                for v in right.filter_only {
                    if !u.fixed.contains(&v) {
                        u.filter_only.insert(v);
                    }
                }
                u.filter.extend(right.fixed);
                u.filter.extend(right.optional);
                u.filter.extend(right.filter);
                u.filter.extend(right.assign);
            }
        }
        u
    }
}

fn var(node: &Node) -> Option<String> {
    match node {
        Node::Var(v) => Some(v.clone()),
        _ => None,
    }
}

/// `op` with `f` applied to each part directly under it.
fn map(op: Op, f: &mut impl FnMut(Op) -> Op) -> Op {
    let mut each = |op: Box<Op>| Box::new(f(*op));
    match op {
        Op::Sequence(parts) => Op::Sequence(parts.into_iter().map(|p| *each(Box::new(p))).collect()),
        Op::Join(a, b) => Op::Join(each(a), each(b)),
        Op::Conditional(a, b) => Op::Conditional(each(a), each(b)),
        Op::LeftJoin(a, b, tests) => Op::LeftJoin(each(a), each(b), tests),
        Op::Union(a, b, mark) => Op::Union(each(a), each(b), mark),
        Op::OneOf(v, parts) => {
            Op::OneOf(v, parts.into_iter().map(|(node, p)| (node, *each(Box::new(p)))).collect())
        }
        Op::Filter(tests, inner) => Op::Filter(tests, each(inner)),
        Op::Extend(inner, v, from, expression) => Op::Extend(each(inner), v, from, expression),
        Op::Minus(a, b, pattern) => Op::Minus(each(a), each(b), pattern),
        Op::Assign(v, inner, said) => Op::Assign(v, each(inner), said),
        Op::Graph(name, inner) => Op::Graph(name, each(inner)),
        Op::Shown(vars, inner, repeats) => Op::Shown(vars, each(inner), repeats),
        leaf @ (Op::Unit | Op::Block(_) | Op::Path(..) | Op::Table(..) | Op::Subquery(_)) => leaf,
    }
}

/// `op` asked with `node` where it has the variable `v`.
fn assign(op: Op, v: &str, node: OrderObject, said: Option<Expression>) -> Op {
    fn hold(op: Op, v: &str, node: OrderObject) -> Op {
        let put = |n: Node| if n == Node::Var(v.to_string()) { Node::Named(Some(node)) } else { n };
        let without = |tests: Vec<Test>| {
            tests
                .into_iter()
                .map(|mut t| {
                    t.vars.remove(v);
                    t
                })
                .collect()
        };
        match map(op, &mut |part| hold(part, v, node)) {
            Op::Block(patterns) => {
                let put = |p: Triple| Triple { nodes: p.nodes.map(put), pattern: p.pattern };
                Op::Block(patterns.into_iter().map(put).collect())
            }
            Op::Path(s, path, o, ends) => Op::Path(put(s), path, put(o), ends),
            Op::Filter(tests, inner) => Op::Filter(without(tests), inner),
            Op::LeftJoin(a, b, tests) => Op::LeftJoin(a, b, without(tests)),
            op => op,
        }
    }
    Op::Assign(v.to_string(), Box::new(hold(op, v, node)), said.map(Box::new))
}

/// Whether a variable of every solution of `op` can stand for one node in it.
fn takes_a_node(op: &Op, v: &str) -> bool {
    fn safe(op: &Op, v: &str) -> bool {
        match op {
            Op::Unit | Op::Block(_) | Op::Path(..) => true,
            Op::Table(..) | Op::Subquery(_) | Op::Extend(..) | Op::Minus(..) => false,
            Op::Sequence(parts) => parts.iter().all(|p| safe(p, v)),
            Op::Join(a, b) | Op::Union(a, b, _) => safe(a, v) && safe(b, v),
            Op::Conditional(a, b) | Op::LeftJoin(a, b, _) => {
                safe(a, v) && safe(b, v) && Usage::of(a).visible().contains(v)
            }
            Op::Filter(_, inner) => safe(inner, v),
            Op::Shown(vars, inner, _) => !vars.contains(v) && safe(inner, v),
            Op::OneOf(..) | Op::Assign(..) | Op::Graph(..) => false,
        }
    }
    Usage::of(op).visible().contains(v) && safe(op, v)
}

/// A filter for one of several nodes asks its pattern once with each of them.
/// `None` where only some of what the filter allows is a node.
fn split_disjunctions(op: Op) -> Option<Op> {
    let mut whole = true;
    fn split(op: Op, whole: &mut bool) -> Op {
        let op = map(op, &mut |part| split(part, whole));
        let Op::Filter(tests, mut inner) = op else { return op };
        let mut others = Vec::new();
        for test in tests {
            match &test.says {
                Says::OneOf(v, nodes) if takes_a_node(&inner, v) => {
                    if nodes.iter().all(|n| n.is_some()) && !nodes.is_empty() {
                        let parts = nodes.iter().flatten().map(|&node| (node, assign((*inner).clone(), v, node, None)));
                        inner = Box::new(Op::OneOf(v.clone(), parts.collect()));
                        continue;
                    }
                    *whole &= nodes.iter().all(|n| n.is_none());
                }
                Says::AnyOf => *whole = false,
                _ => {}
            }
            others.push(test);
        }
        if others.is_empty() { *inner } else { Op::Filter(others, inner) }
    }
    let op = split(op, &mut whole);
    whole.then_some(op)
}

/// `a` and then `b`, one sequence where `a` is one.
fn then(a: Op, b: Op) -> Op {
    match a {
        Op::Sequence(mut parts) => {
            parts.push(b);
            Op::Sequence(parts)
        }
        a => Op::Sequence(vec![a, b]),
    }
}

/// The parts directly under `op`.
fn parts_of(op: &Op) -> Vec<&Op> {
    match op {
        Op::Unit | Op::Block(_) | Op::Path(..) | Op::Table(..) | Op::Subquery(_) => Vec::new(),
        Op::Sequence(parts) => parts.iter().collect(),
        Op::Join(a, b) | Op::Conditional(a, b) | Op::LeftJoin(a, b, _) | Op::Union(a, b, _) | Op::Minus(a, b, _) => {
            vec![&**a, &**b]
        }
        Op::OneOf(_, parts) => parts.iter().map(|(_, part)| part).collect(),
        Op::Filter(_, inner)
        | Op::Extend(inner, ..)
        | Op::Assign(_, inner, _)
        | Op::Graph(_, inner)
        | Op::Shown(_, inner, _) => vec![&**inner],
    }
}

/// Whether `is` says so of `op` or of a part of it.
fn some_part(op: &Op, is: &impl Fn(&Op) -> bool) -> bool {
    is(op) || parts_of(op).into_iter().any(|part| some_part(part, is))
}

/// The paths of `op` that stand in no `DISTINCT` subquery, which drops what it finds again.
fn beside_a_distinct(op: &Op) -> Vec<PropertyPathExpression> {
    match op {
        Op::Path(_, path, ..) => vec![path.clone()],
        Op::Shown(_, _, Repeats::Dropped) => Vec::new(),
        op => parts_of(op).into_iter().flat_map(beside_a_distinct).collect(),
    }
}

/// What stands before a `DISTINCT` subquery that is asked for all of the solutions so far, in
/// a build that has it drop the repeats of those as well
/// ([`Behaviour::QueryDistinctDropsWhatStandsBefore`]).
#[derive(Clone, Default)]
struct Ahead {
    /// The variables in it that no solution shows: the marks of its unions and tables, those
    /// that say what it had bound for its own parts and for the subquery ([`Reader::told`]),
    /// and what its subqueries hide.
    hidden: Vars,
    paths: Vec<PropertyPathExpression>,
}

impl Ahead {
    /// Add to `found` what stands before each `DISTINCT` subquery of `op`, which this stands
    /// before.
    fn of_distincts(&self, op: &Op, told: &HashMap<String, String>, found: &mut Vec<Ahead>) {
        let nothing = Ahead::default();
        match op {
            Op::Shown(_, inner, repeats) => {
                self.of_distincts(inner, told, found);
                if *repeats == Repeats::Dropped {
                    let mut before = self.clone();
                    before.add_told(op, told);
                    found.push(before);
                }
            }
            Op::Sequence(parts) => {
                let mut before = self.clone();
                for part in parts {
                    before.of_distincts(part, told, found);
                    before.add(part, told);
                }
            }
            // The second side is asked on its own, or anew for each solution of the first.
            Op::Join(a, b) | Op::LeftJoin(a, b, _) | Op::Conditional(a, b) => {
                self.of_distincts(a, told, found);
                nothing.of_distincts(b, told, found);
            }
            Op::Filter(_, inner) | Op::Extend(inner, ..) | Op::Assign(_, inner, _) | Op::Minus(inner, ..) => {
                self.of_distincts(inner, told, found);
            }
            op => parts_of(op).into_iter().for_each(|part| nothing.of_distincts(part, told, found)),
        }
    }

    fn add(&mut self, op: &Op, told: &HashMap<String, String>) {
        let mut names: Vec<String> = Vec::new();
        match op {
            Op::Block(patterns) => names.extend(vars_of(patterns)),
            Op::Path(s, path, o, _) => {
                names.extend([s, o].into_iter().filter_map(var));
                self.paths.push(path.clone());
            }
            Op::Table(_, mark, _) | Op::Subquery(Subquery { mark, .. }) | Op::Union(_, _, mark) => {
                names.push(mark.clone());
            }
            _ => {}
        }
        let nothing = Vars::new();
        self.hidden.extend(names.into_iter().filter(|v| v.starts_with(OF_A_NODE) || !tells_repeats(v, &nothing)));
        self.add_told(op, told);
        parts_of(op).into_iter().for_each(|part| self.add(part, told));
    }

    /// Add the marks that say of each variable of `op` whether what stands before it binds it.
    fn add_told(&mut self, op: &Op, told: &HashMap<String, String>) {
        for v in Usage::of(op).visible() {
            let marks = [at_the_join(&v, op), Some(of_the_second(&v, op))].into_iter().flatten();
            self.hidden.extend(marks.filter_map(|name| told.get(&name)).cloned());
        }
    }
}

/// A join and an `OPTIONAL` ask their second side for each solution of the first,
/// where the first's variables cannot change what the second means.
fn join_strategy(op: Op) -> Op {
    fn has_minus(op: &Op) -> bool {
        some_part(op, &|op| matches!(op, Op::Minus(..) | Op::Subquery(Subquery { minus: true, .. })))
    }
    /// The pattern of a subquery, which is what is asked for each solution.
    fn within(op: &Op) -> &Op {
        match op {
            Op::Shown(_, inner, _) | Op::Graph(_, inner) => within(inner),
            op => op,
        }
    }
    fn linear(a: &Op, b: &Op) -> bool {
        let (a, b) = (within(a), within(b));
        if has_minus(a) || has_minus(b) || matches!(b, Op::Extend(..) | Op::Subquery(Subquery { alone: true, .. })) {
            return false;
        }
        let (a, b) = (Usage::of(a).in_scope(), Usage::of(b).in_scope());
        let own = |vars: &Vars| vars.difference(&b.fixed).cloned().collect::<Vars>();
        let given = a.visible();
        b.filter_only.is_disjoint(&given)
            && own(&b.optional).is_disjoint(&given)
            && own(&b.filter).is_disjoint(&a.fixed)
            && own(&b.assign).is_disjoint(&a.fixed)
    }
    match map(op, &mut join_strategy) {
        Op::Join(a, b) if linear(&a, &b) => {
            if matches!(*b, Op::Table(..)) && linear(&b, &a) {
                then(*b, *a)
            } else {
                then(*a, *b)
            }
        }
        Op::LeftJoin(a, b, tests) => {
            let (left, right) = (Usage::of(&a).visible(), Usage::of(&b));
            let own = right.assign.difference(&right.fixed).next().is_none();
            // A subquery is always asked on its own there.
            if !matches!(*b, Op::Subquery(_) | Op::Shown(..))
                && right.filter_only.is_empty()
                && right.optional.is_disjoint(&left)
                && right.filter.is_disjoint(&left)
                && own
            {
                let b = if tests.is_empty() { b } else { Box::new(Op::Filter(tests, b)) };
                Op::Conditional(a, b)
            } else {
                Op::LeftJoin(a, b, tests)
            }
        }
        op => op,
    }
}

/// Every filter at the earliest place that binds the variables it mentions. A dataset on
/// disk keeps a block of patterns `whole`, and puts it in order before the filters on it.
fn place_filters(op: Op, whole: bool) -> Op {
    match map(op, &mut |op| place_filters(op, whole)) {
        Op::Filter(tests, inner) => {
            let (op, left) = place(tests, *inner, whole);
            filtered(left, op)
        }
        op => op,
    }
}

fn filtered(tests: Vec<Test>, op: Op) -> Op {
    if tests.is_empty() { op } else { Op::Filter(tests, Box::new(op)) }
}

/// The tests whose variables are all in `scope` around `op`, the others left in
/// `tests`.
fn wrap(tests: &mut Vec<Test>, scope: &Vars, op: Option<Op>) -> Option<Op> {
    let (now, later): (Vec<Test>, Vec<Test>) = tests.drain(..).partition(|t| t.vars.is_subset(scope));
    *tests = later;
    if now.is_empty() {
        return op;
    }
    Some(filtered(now, op.unwrap_or(Op::Unit)))
}

/// `op` with each of the tests that can go inside it in its place, and the tests
/// that cannot.
fn place(mut tests: Vec<Test>, op: Op, whole: bool) -> (Op, Vec<Test>) {
    match op {
        Op::Block(patterns) if whole => {
            let scope = vars_of(&patterns).collect();
            let op = wrap(&mut tests, &scope, Some(Op::Block(patterns))).unwrap_or(Op::Unit);
            (op, tests)
        }
        Op::Block(patterns) => {
            let mut scope = Vars::new();
            let mut placed = wrap(&mut tests, &scope, None);
            for pattern in patterns {
                scope.extend(pattern.nodes.iter().filter_map(var));
                let open = match &mut placed {
                    Some(Op::Block(block)) => Some(block),
                    Some(Op::Sequence(parts)) => match parts.last_mut() {
                        Some(Op::Block(block)) => Some(block),
                        _ => None,
                    },
                    _ => None,
                };
                match open {
                    Some(block) => block.push(pattern),
                    None => {
                        let block = Op::Block(vec![pattern]);
                        placed = Some(match placed.take() {
                            Some(op) => then(op, block),
                            None => block,
                        });
                    }
                }
                placed = wrap(&mut tests, &scope, placed);
            }
            (placed.unwrap_or(Op::Unit), tests)
        }
        Op::Sequence(parts) => {
            let mut scope = Vars::new();
            let mut placed: Option<Op> = None;
            for part in parts {
                placed = wrap(&mut tests, &scope, placed);
                let (part, left) = place(std::mem::take(&mut tests), part, whole);
                tests = left;
                scope.extend(Usage::of(&part).fixed);
                placed = Some(match placed {
                    Some(op) => then(op, part),
                    None => part,
                });
            }
            (placed.unwrap_or(Op::Unit), tests)
        }
        Op::Join(a, b) => {
            let (left, right) = (Usage::of(&a).fixed, Usage::of(&b).fixed);
            let inside = |side: &Vars| tests.iter().filter(|t| t.vars.is_subset(side)).cloned().collect::<Vec<_>>();
            let push = |own: Vec<Test>, op: Op| {
                let (op, left) = place(own, op, whole);
                filtered(left, op)
            };
            let (a, b) = (push(inside(&left), *a), push(inside(&right), *b));
            tests.retain(|t| !t.vars.is_subset(&left) && !t.vars.is_subset(&right));
            (Op::Join(Box::new(a), Box::new(b)), tests)
        }
        Op::Conditional(a, b) => {
            let (a, left) = place(tests, *a, whole);
            (Op::Conditional(Box::new(a), b), left)
        }
        Op::LeftJoin(a, b, condition) => {
            let (a, left) = place(tests, *a, whole);
            (Op::LeftJoin(Box::new(a), b, condition), left)
        }
        Op::Filter(own, inner) => {
            let (inner, left) = place(tests, *inner, whole);
            (filtered(own, inner), left)
        }
        Op::Union(a, b, mark) => {
            let ((a, left_a), (b, left_b)) = (place(tests.clone(), *a, whole), place(tests.clone(), *b, whole));
            tests.retain(|t| left_a.contains(t) || left_b.contains(t));
            (Op::Union(Box::new(a), Box::new(b), mark), tests)
        }
        Op::OneOf(v, parts) => {
            let placed: Vec<_> = parts.into_iter().map(|(node, p)| (node, place(tests.clone(), p, whole))).collect();
            tests.retain(|t| placed.iter().all(|(_, (_, left))| left.contains(t)));
            let parts = placed.into_iter().map(|(node, (op, mut left))| {
                left.retain(|t| !tests.contains(t));
                (node, filtered(left, op))
            });
            (Op::OneOf(v, parts.collect()), tests)
        }
        Op::Assign(v, inner, said) => {
            let (inner, mut left) = place(tests, *inner, whole);
            let mut scope = Usage::of(&inner).fixed;
            scope.insert(v.clone());
            let op = wrap(&mut left, &scope, Some(Op::Assign(v, Box::new(inner), said))).unwrap_or(Op::Unit);
            (op, left)
        }
        Op::Extend(inner, v, from, expression) => {
            let (inner, mut left) = place(tests, *inner, whole);
            let mut scope = Usage::of(&inner).fixed;
            scope.insert(v.clone());
            let op = Op::Extend(Box::new(inner), v, from, expression);
            let op = wrap(&mut left, &scope, Some(op)).unwrap_or(Op::Unit);
            (op, left)
        }
        Op::Table(vars, mark, rows) => {
            let op = wrap(&mut tests, &vars.clone(), Some(Op::Table(vars, mark, rows))).unwrap_or(Op::Unit);
            (op, tests)
        }
        Op::Shown(vars, inner, repeats) => {
            let (inside, outside) = tests.into_iter().partition(|t| t.vars.is_subset(&vars));
            let (inner, left) = place(inside, *inner, whole);
            (Op::Shown(vars, Box::new(filtered(left, inner)), repeats), outside)
        }
        Op::Subquery(subquery) => {
            let vars = subquery.vars.clone();
            let op = wrap(&mut tests, &vars, Some(Op::Subquery(subquery))).unwrap_or(Op::Unit);
            (op, tests)
        }
        op @ (Op::Unit | Op::Path(..) | Op::Minus(..) | Op::Graph(..)) => (op, tests),
    }
}

/// A filter for one node is that node in the pattern below it.
fn place_equalities(op: Op) -> Op {
    match map(op, &mut place_equalities) {
        Op::Filter(tests, inner) => {
            let equal: Vec<(String, OrderObject, Expression)> = tests
                .iter()
                .filter_map(|t| match &t.says {
                    Says::Equals(v, node) => Some((v.clone(), *node, t.expression.clone())),
                    _ => None,
                })
                .collect();
            let vars: Vars = equal.iter().map(|(v, ..)| v.clone()).collect();
            if vars.len() < equal.len() || !vars.iter().all(|v| takes_a_node(&inner, v)) {
                return Op::Filter(tests, inner);
            }
            let others = tests.into_iter().filter(|t| !matches!(t.says, Says::Equals(..))).collect();
            filtered(others, equal.into_iter().fold(*inner, |op, (v, node, said)| assign(op, &v, node, Some(said))))
        }
        op => op,
    }
}

/// Blocks that follow one another are one.
fn merge_blocks(op: Op) -> Op {
    match map(op, &mut merge_blocks) {
        Op::Sequence(parts) => {
            let mut merged: Vec<Op> = Vec::new();
            for part in parts {
                match (merged.last_mut(), part) {
                    (Some(Op::Block(block)), Op::Block(patterns)) => block.extend(patterns),
                    (_, part) => merged.push(part),
                }
            }
            match <[Op; 1]>::try_from(merged) {
                Ok([op]) => op,
                Err(parts) => Op::Sequence(parts),
            }
        }
        Op::Join(a, b) => match (*a, *b) {
            (Op::Block(mut a), Op::Block(b)) => {
                a.extend(b);
                Op::Block(a)
            }
            (a, b) => Op::Join(Box::new(a), Box::new(b)),
        },
        op => op,
    }
}

/// How to find the place of a solution.
#[derive(Debug)]
enum Plan {
    /// The place in its bunch of the statement each pattern is, in the order the
    /// patterns are asked: the pattern, and the node its bunch shares, or `None`
    /// where the pattern reads the whole graph.
    Statements(Vec<([Node; 3], Option<Bound>)>),
    /// The place of the end of a path among those it reaches.
    Path(PathPlan),
    /// The number a variable holds.
    Number(String),
    Each(Vec<Plan>),
    /// The side a variable numbers, then the place that side gives.
    Side(String, Vec<Plan>),
    /// The place one of the plans gives, by which variables the marks say are bound: the plan
    /// for a solution that binds the first of them alone is the second, for one that binds the
    /// second alone the third, and so on, each mark a bit of the plan's number.
    Told(Vec<String>, Vec<Plan>),
    /// The first of these nodes the variable has, then the place its part gives.
    OneOf(String, Vec<(OrderObject, Plan)>),
    /// The place of the graph, then the place in it.
    Graph(Name, Box<Plan>),
    /// The place among the solutions of one side of a join of the ones the other side's is
    /// matched with.
    Matched(Key),
    /// The same for a solution of the first side of an `OPTIONAL` that is asked on its own,
    /// among the solutions of the second: a solution that has no value is matched with all.
    Open(Key),
    /// No place: the places after it are those of the parts up to a `REDUCED` subquery.
    Start,
}

/// The variable that the solutions of the two sides of a join are matched by. One of the
/// second side is matched with those of the first that have its value, then with those that
/// have none.
#[derive(Debug, Default)]
struct Key {
    variable: String,
    /// The mark that says whether a solution of the first side has a value, where some have
    /// none, and the same for the second.
    told: Option<String>,
    told_of_the_second: Option<String>,
    /// The places of the values, for a solution of the second side that has none.
    order: FxHashMap<Term, u32>,
    /// In a graph of tables, the marks of each variable the sides share. A solution of the
    /// second side is matched by all it has of them: with those of the first side that have
    /// them too, then with those that have none, then with those that have some, and of each
    /// kind in the order of [`Key::order`].
    each: Option<Vec<(Option<String>, Option<String>)>>,
}

#[derive(Debug)]
struct PathPlan {
    path: PropertyPathExpression,
    /// The ends, and whether each is bound when the path is asked.
    from: (Node, bool),
    to: (Node, bool),
}

/// The variables bound before a part is asked: in every solution, and in some.
#[derive(Clone)]
struct Bindings<'a> {
    fixed: Vars,
    maybe: Vars,
    /// [`Reader::told`].
    told: Rc<HashMap<String, String>>,
    asked: &'a Asked<'a>,
    before: Before,
}

/// What a part is asked for the solutions of.
#[derive(Clone)]
enum Before {
    /// Parts that stand one after another, with nothing before them.
    Parts(Vec<Op>),
    /// One solution: the part is asked anew for each.
    One,
    /// Those of parts that are asked anew for each solution of what stands before them.
    Several,
}

impl<'a> Bindings<'a> {
    /// Where nothing stands before a part.
    fn none(&self) -> Bindings<'a> {
        Bindings {
            fixed: Vars::new(),
            maybe: Vars::new(),
            told: self.told.clone(),
            asked: self.asked,
            before: Before::Parts(Vec::new()),
        }
    }

    /// The same for a part that is asked anew for each solution so far.
    fn for_each(&self) -> Bindings<'a> {
        let nothing = matches!(&self.before, Before::Parts(parts) if parts.is_empty());
        Bindings { before: if nothing { Before::Parts(Vec::new()) } else { Before::One }, ..self.clone() }
    }

    /// Stand after `parts`, which stand after `before`.
    fn stand_after(&mut self, before: &Before, parts: &[Op]) {
        self.before = match before {
            Before::Parts(others) => Before::Parts(others.iter().chain(parts).cloned().collect()),
            Before::One if parts.is_empty() => Before::One,
            _ => Before::Several,
        };
    }

    /// Whether a node is bound. `None` for a variable only some solutions bind,
    /// since the first of them would decide the order of the patterns.
    fn hold(&self, node: &Node) -> Option<bool> {
        match node {
            Node::Var(v) if self.fixed.contains(v) => Some(true),
            Node::Var(v) if self.maybe.contains(v) => None,
            Node::Var(_) => Some(false),
            Node::Named(_) | Node::Type(_) => Some(true),
        }
    }

    /// Take what is bound after `sides`, parts that were each asked on their own.
    fn bind_after(&mut self, sides: &[Bindings]) {
        let every: Vars = sides.iter().flat_map(|b| b.fixed.iter().chain(&b.maybe)).cloned().collect();
        (self.fixed, self.maybe) = every.into_iter().partition(|v| sides.iter().all(|b| b.fixed.contains(v)));
    }

    /// Each choice of which of the variables `of` that only some solutions bind are bound, by
    /// the marks that tell it ([`Plan::Told`]): what is bound under each. `None` where nothing
    /// tells it.
    fn told(&self, op: &Op, of: impl Iterator<Item = String>) -> Option<(Vec<String>, Vec<Bindings<'a>>)> {
        let some: Vars = of.filter(|v| self.maybe.contains(v) && !self.fixed.contains(v)).collect();
        let mark = |v: &String| at_the_join(v, op).and_then(|name| self.told.get(&name)).or_else(|| self.told.get(v));
        let marks = some.iter().map(|v| mark(v).cloned()).collect::<Option<Vec<_>>>()?;
        if marks.len() > MOST_TOLD {
            return None;
        }
        let choices = (0..1usize << marks.len()).map(|choice| {
            let mut bound = self.clone();
            for (at, v) in some.iter().enumerate() {
                bound.maybe.remove(v);
                if choice & 1 << at != 0 {
                    bound.fixed.insert(v.clone());
                }
            }
            bound
        });
        Some((marks, choices.collect()))
    }
}

/// The most variables of a part that only some of the solutions before it may bind.
const MOST_TOLD: usize = 8;

/// The variables of a block.
fn vars_of(patterns: &[Triple]) -> impl Iterator<Item = String> + '_ {
    patterns.iter().flat_map(|p| &p.nodes).filter_map(var)
}

/// The places of the patterns of a block in the order they are asked for a solution that has
/// the variables `bound`: the most selective next, and the first of equals.
fn in_order_asked(patterns: &[Triple], bound: &Bindings) -> Option<Vec<usize>> {
    let mut bound = bound.clone();
    let mut left: Vec<usize> = (0..patterns.len()).collect();
    let mut order = Vec::with_capacity(patterns.len());
    while !left.is_empty() {
        let mut best = (f64::MAX, 0);
        for (at, pattern) in left.iter().enumerate() {
            let [s, p, o] = &patterns[*pattern].nodes;
            let weight = match (bound.hold(s)?, p, bound.hold(p)?, bound.hold(o)?) {
                (true, _, true, true) => 1.0,
                (_, Node::Type(_), _, true) => 5.0,
                (_, Node::Type(_), _, false) => 50.0,
                (true, _, true, false) => 2.0,
                (false, _, true, true) => 3.0,
                (false, _, true, false) => 30.0,
                (true, _, false, true) => 2.0,
                (true, _, false, false) => 10.0,
                (false, _, false, true) => 20.0,
                (false, _, false, false) => 100.0,
            };
            if weight < best.0 {
                best = (weight, at);
            }
        }
        let next = left.remove(best.1);
        bound.fixed.extend(patterns[next].nodes.iter().filter_map(var));
        order.push(next);
    }
    Some(order)
}

/// The order the patterns of a block are asked in under each of `choices`, the ones of which
/// variables `bound` has ([`Bindings::told`]).
fn orders_asked(patterns: &[Triple], choices: &[Bindings], bound: &Bindings) -> Option<Vec<Vec<usize>>> {
    let mut orders = choices.iter().map(|bound| in_order_asked(patterns, bound)).collect::<Option<Vec<_>>>()?;
    if orders.iter().any(|order| *order != orders[0]) {
        let some: Vec<&String> = choices[choices.len() - 1].fixed.difference(&choices[0].fixed).collect();
        match bound.before.clone() {
            // Asked for one solution at a time, each is the first.
            Before::One => {}
            Before::Several => return None,
            Before::Parts(before) => {
                let (binds, _) = first_solution(before, bound)?;
                let bound = some.iter().enumerate().filter(|(_, v)| binds.contains(**v));
                let first = bound.map(|(at, _)| 1 << at).sum::<usize>();
                let order = orders[first].clone();
                orders.fill(order);
            }
        }
    }
    Some(orders)
}

/// How the patterns of a block are looked up in the order `order` for a solution that has
/// the variables `bound`.
fn lookups(patterns: &[Triple], order: &[usize], bound: &Bindings) -> Option<Plan> {
    let mut bound = bound.clone();
    let mut lookups = Vec::with_capacity(order.len());
    for at in order {
        let nodes = &patterns[*at].nodes;
        let [s, p, o] = nodes;
        let by = if bound.hold(s)? {
            Some(Bound::Subject)
        } else if bound.hold(o)? {
            Some(Bound::Object)
        } else if bound.hold(p)? {
            Some(Bound::Predicate)
        } else {
            None
        };
        lookups.push((nodes.clone(), by));
        bound.fixed.extend(nodes.iter().filter_map(var));
    }
    Some(Plan::Statements(lookups))
}

/// The pattern `op` was read from, its filters where they are placed, with a mark for each
/// variable of `told` that some of its solutions bind. `None` for one with a part that is
/// not kept in full.
fn pattern_of(op: &Op, told: &HashMap<String, String>) -> Option<GraphPattern> {
    let all = |tests: &[Test]| {
        let mut each = tests.iter().map(|t| t.expression.clone());
        let first = each.next()?;
        Some(each.fold(first, |a, b| Expression::And(Box::new(a), Box::new(b))))
    };
    let filtered = |expr: Option<Expression>, inner: GraphPattern| match expr {
        Some(expr) => GraphPattern::Filter { expr, inner: Box::new(inner) },
        None => inner,
    };
    let optional = |a: &Op, b: &Op, expression: Option<Expression>| {
        let (left, right) = (Box::new(pattern_of(a, told)?), Box::new(pattern_of(b, told)?));
        let right = marked_as(right, b, told, |v| of_the_second(v, b));
        Some(GraphPattern::LeftJoin { left: marked_for(marked(left, a, told), a, b, told), right, expression })
    };
    Some(match op {
        Op::Unit => GraphPattern::Bgp { patterns: Vec::new() },
        Op::Block(patterns) => GraphPattern::Bgp { patterns: patterns.iter().map(|p| p.pattern.clone()).collect() },
        Op::Path(_, path, _, ends) => {
            let [subject, object] = (**ends).clone();
            GraphPattern::Path { subject, path: path.clone(), object }
        }
        Op::Sequence(parts) => {
            let mut left: Option<(GraphPattern, Vec<Op>)> = None;
            for part in parts {
                let right = pattern_of(part, told)?;
                left = Some(match left {
                    None => (right, vec![part.clone()]),
                    Some((before, mut read)) => {
                        let so_far = Op::Sequence(read.clone());
                        let before = marked_for(marked(Box::new(before), &so_far, told), &so_far, part, told);
                        read.push(part.clone());
                        (GraphPattern::Join { left: before, right: Box::new(right) }, read)
                    }
                });
            }
            left?.0
        }
        Op::Conditional(a, b) => match &**b {
            Op::Filter(tests, inner) => optional(a, inner, all(tests))?,
            b => optional(a, b, None)?,
        },
        Op::LeftJoin(a, b, tests) => optional(a, b, all(tests))?,
        Op::Filter(tests, inner) => filtered(all(tests), pattern_of(inner, told)?),
        Op::Extend(inner, v, _, expression) => GraphPattern::Extend {
            inner: Box::new(pattern_of(inner, told)?),
            variable: Variable::new_unchecked(v),
            expression: (**expression).clone(),
        },
        Op::Assign(_, inner, said) => filtered(Some((**said.as_ref()?).clone()), pattern_of(inner, told)?),
        Op::Union(a, b, mark) => {
            let side = |op: &Op, number: i64| {
                Some(Box::new(GraphPattern::Extend {
                    inner: Box::new(pattern_of(op, told)?),
                    variable: Variable::new_unchecked(mark),
                    expression: Expression::Literal(Literal::from(number)),
                }))
            };
            GraphPattern::Union { left: side(a, 0)?, right: side(b, 1)? }
        }
        Op::Table(_, _, rows) | Op::Subquery(Subquery { rows, .. }) => (**rows).clone(),
        // The solutions its table leaves out are there, each after the one it keeps.
        Op::Shown(_, inner, _) => pattern_of(inner, told)?,
        Op::Join(a, b) => {
            let (left, right) = (Box::new(pattern_of(a, told)?), Box::new(pattern_of(b, told)?));
            let right = marked_as(right, b, told, |v| of_the_second(v, b));
            GraphPattern::Join { left: marked_for(marked(left, a, told), a, b, told), right }
        }
        Op::Minus(a, _, right) => {
            GraphPattern::Minus { left: Box::new(pattern_of(a, told)?), right: Box::new((**right).clone()) }
        }
        Op::OneOf(..) | Op::Graph(..) => return None,
    })
}

/// `pattern`, which is what `op` was read from, with a mark for each variable of `told` that
/// only some of its solutions bind and that it has no mark for.
fn marked(pattern: Box<GraphPattern>, op: &Op, told: &HashMap<String, String>) -> Box<GraphPattern> {
    marked_as(pattern, op, told, str::to_string)
}

/// `pattern` with `mark` saying of each solution whether it binds `v`.
fn tells_bound(pattern: Box<GraphPattern>, mark: impl Into<String>, v: &str) -> GraphPattern {
    GraphPattern::Extend {
        inner: pattern,
        variable: Variable::new_unchecked(mark),
        expression: Expression::Bound(Variable::new_unchecked(v)),
    }
}

/// `pattern`, which is what `op` was read from, with a mark for each variable that `told` has
/// one of for its join with `second`.
fn marked_for(
    pattern: Box<GraphPattern>,
    op: &Op,
    second: &Op,
    told: &HashMap<String, String>,
) -> Box<GraphPattern> {
    marked_as(pattern, op, told, |v| at_the_join(v, second).unwrap_or_default())
}

/// The same as [`marked`], each variable under the name `told` has it by.
fn marked_as(
    pattern: Box<GraphPattern>,
    op: &Op,
    told: &HashMap<String, String>,
    name: impl Fn(&str) -> String,
) -> Box<GraphPattern> {
    let mut has: Vars = Vars::new();
    pattern.on_in_scope_variable(|v| {
        has.insert(v.as_str().to_string());
    });
    let some = Usage::of(op).optional;
    let marks = some.iter().filter_map(|v| Some((v, told.get(&name(v))?)));
    marks
        .filter(|(_, mark)| !has.contains(*mark))
        .fold(pattern, |inner, (v, mark)| Box::new(tells_bound(inner, mark, v)))
}

/// Hand `take` each solution of `parts`, which stand one after another with nothing before
/// them, with its place. Returns their variables, and the terms by the numbers the solutions
/// had them under, or `None` where their order is not known.
fn each_solution(
    parts: Vec<Op>,
    bound: &Bindings,
    mut take: impl FnMut(&[u32], &Found, &Plan),
) -> Option<(Vars, Terms)> {
    let op = Op::Sequence(parts);
    let plan = plan(&op, &mut bound.none())?;
    let mut pattern = pattern_of(&op, &bound.told)?;
    if by_value::matters(bound.asked.q, &pattern) {
        pattern = by_value::asked(&op, GraphPattern::default(), &mut bound.none());
    }
    let pattern = *marked(Box::new(pattern), &op, &bound.told);
    let mut variables: Vec<Variable> = Vec::new();
    pattern.on_in_scope_variable(|v| {
        if !variables.contains(v) {
            variables.push(v.clone());
        }
    });
    let every: Vars = variables.iter().map(|v| v.as_str().to_string()).collect();
    let pattern = GraphPattern::Project { inner: Box::new(pattern), variables };
    let q = bound.asked.q;
    let query = PreparedQuery::parse_as(q, bound.asked.sparql, |_| pattern).ok()?;
    let mut places = Places::new(q, None);
    let mut place = Vec::new();
    let terms = each_found(q, query, |solution| {
        places.next(&plan, solution, &mut place);
        take(&place, solution, &plan);
    });
    Some((every, terms.ok()?))
}

/// How many of `parts`, which stand one after another, may give `v` a value where it has none.
fn times_bound(parts: &[Op], v: &str) -> usize {
    fn of(op: &Op, v: &str, bound: &mut bool) -> usize {
        match op {
            Op::Unit => 0,
            Op::Block(_) | Op::Path(..) | Op::Table(..) | Op::Subquery(_) => {
                let binds = !*bound && Usage::of(op).fixed.contains(v);
                *bound |= binds;
                binds as usize
            }
            Op::Sequence(parts) => parts.iter().map(|part| of(part, v, bound)).sum(),
            Op::Join(a, b) => of(a, v, bound) + of(b, v, bound),
            Op::Conditional(a, b) | Op::LeftJoin(a, b, _) => {
                let first = of(a, v, bound);
                first + of(b, v, &mut bound.clone())
            }
            Op::Union(a, b, _) => {
                let (mut one, mut other) = (*bound, *bound);
                let times = of(a, v, &mut one).max(of(b, v, &mut other));
                *bound = one && other;
                times
            }
            Op::OneOf(_, parts) => {
                let mut every = true;
                let times = parts.iter().map(|(_, part)| {
                    let mut own = *bound;
                    let times = of(part, v, &mut own);
                    every &= own;
                    times
                });
                let times = times.max().unwrap_or(0);
                *bound = every;
                times
            }
            Op::Extend(inner, bind, ..) | Op::Assign(bind, inner, _) => {
                let times = of(inner, v, bound);
                let binds = !*bound && bind == v;
                *bound |= binds;
                times + binds as usize
            }
            Op::Minus(inner, ..) | Op::Filter(_, inner) | Op::Graph(_, inner) | Op::Shown(_, inner, _) => {
                of(inner, v, bound)
            }
        }
    }
    let mut bound = false;
    parts.iter().map(|part| of(part, v, &mut bound)).sum()
}

/// The parts of a pattern up to the `REDUCED` subquery in it.
struct UpToReduced {
    parts: Vec<Op>,
    /// Whether they are asked on their own, and not for each solution of what stands before
    /// them.
    alone: bool,
    /// Whether nothing is asked after them.
    last: bool,
}

/// The parts of `op` up to the `REDUCED` subquery in it. `None` where it is asked anew for each
/// solution of some other part.
fn up_to_reduced(op: &Op) -> Option<UpToReduced> {
    let reduces = |op: &Op| some_part(op, &|op| matches!(op, Op::Shown(_, _, Repeats::Reduced)));
    let within = |op: &Op| Some(UpToReduced { last: false, ..up_to_reduced(op)? });
    match op {
        Op::Shown(_, _, Repeats::Reduced) => {
            Some(UpToReduced { parts: vec![op.clone()], alone: false, last: true })
        }
        Op::Sequence(parts) => {
            let at = parts.iter().position(reduces)?;
            let mut up_to = up_to_reduced(&parts[at])?;
            if !up_to.alone {
                up_to.parts.splice(0..0, parts[..at].iter().cloned());
            }
            up_to.last &= at + 1 == parts.len();
            Some(up_to)
        }
        Op::Join(_, b) | Op::LeftJoin(_, b, _) if reduces(b) => Some(UpToReduced { alone: true, ..within(b)? }),
        Op::Join(a, _) | Op::LeftJoin(a, ..) | Op::Conditional(a, _) if reduces(a) => within(a),
        Op::Filter(_, inner) | Op::Extend(inner, ..) | Op::Assign(_, inner, _) | Op::Minus(inner, ..) => within(inner),
        _ => None,
    }
}

/// Whether the variable `v` is one that tells a solution of a `REDUCED` subquery from the one
/// before it: one that no subquery hides, this one's `hides` among them.
fn tells_repeats(v: &str, hides: &Vars) -> bool {
    !hides.contains(v) && !v.starts_with(MARK) && scope::as_written(v) == v
}

/// The places of the solutions of `parts` that are as the one before them but for what a
/// subquery `hides`.
fn repeated(parts: Vec<Op>, hides: &Vars, bound: &Bindings) -> Option<FxHashSet<Vec<u32>>> {
    // One that a `DISTINCT` leaves out is before no other.
    if parts.iter().any(|part| some_part(part, &|op| matches!(op, Op::Shown(_, _, Repeats::Dropped)))) {
        return None;
    }
    let mut found: Vec<(Vec<u32>, Vec<u32>)> = Vec::new();
    let mut shown: Option<Vec<usize>> = None;
    each_solution(parts, bound, |place, solution, _| {
        let shows = |(v, &at): (&String, &usize)| tells_repeats(v, hides).then_some(at);
        let shown = shown.get_or_insert_with(|| solution.columns.iter().filter_map(shows).collect());
        found.push((place.to_vec(), shown.iter().map(|&at| solution.row[at]).collect()));
    })?;
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let again = found.windows(2).filter(|pair| pair[0].1 == pair[1].1);
    Some(again.map(|pair| pair[1].0.clone()).collect())
}

/// The variables the first solution of `parts` binds ([`each_solution`]), in the order they
/// are bound where that is known. They are all of its variables where it has no solution,
/// since nothing is then asked of what follows.
fn first_solution(parts: Vec<Op>, bound: &Bindings) -> Option<(Vars, Option<Vec<String>>)> {
    let mut first: Option<(Vec<u32>, Vars, Option<Vec<String>>)> = None;
    let (every, _) = each_solution(parts, bound, |place, solution, plan| {
        if first.as_ref().is_none_or(|(least, ..)| place < least) {
            let mut order = Vec::new();
            let known = bind_in_order(plan, solution, &mut order);
            order.retain(|v| solution.number(v).is_some());
            let binds = solution.columns.keys().filter(|v| solution.number(v).is_some()).cloned().collect();
            first = Some((place.to_vec(), binds, known.then_some(order)));
        }
    })?;
    Some(first.map_or((every, None), |(_, binds, order)| (binds, order)))
}

/// Add to `order` the variables that finding `solution` by `plan` binds, as each pattern
/// binds its own. Whether they are all known.
fn bind_in_order(plan: &Plan, solution: &Found, order: &mut Vec<String>) -> bool {
    /// The size of the map a pattern puts what it binds in.
    const SLOTS: usize = 16;
    let mut bind = |nodes: &[&Node]| {
        let mut new: Vec<String> = Vec::new();
        for v in nodes.iter().filter_map(|node| var(node)) {
            if !order.contains(&v) && !new.contains(&v) {
                new.push(v);
            }
        }
        new.sort_by_key(|v| jo::group_slot(jo::node_hash(scope::as_written(v)), SLOTS));
        order.extend(new);
    };
    match plan {
        Plan::Statements(lookups) => lookups.iter().for_each(|(nodes, _)| bind(&nodes.each_ref())),
        // A path is walked from each node there is, and binds its end after its start.
        Plan::Path(path) => [&path.from.0, &path.to.0].into_iter().for_each(|end| bind(&[end])),
        Plan::Each(plans) => return plans.iter().all(|plan| bind_in_order(plan, solution, order)),
        Plan::Told(marks, plans) => return bind_in_order(&plans[told_choice(solution, marks)], solution, order),
        Plan::Side(mark, sides) => {
            let side = number(solution, mark).and_then(|side| sides.get(side as usize));
            return side.is_some_and(|side| bind_in_order(side, solution, order));
        }
        Plan::Start => {}
        Plan::Number(_) | Plan::OneOf(..) | Plan::Graph(..) | Plan::Matched(_) | Plan::Open(_) => return false,
    }
    true
}

/// How the solutions of `a`, which follow those of `before`, are found for each solution of
/// `b`, which is asked on its own: by the first variable the first of them binds that the
/// first of `b` binds too. `None` where there is none, and where that is not known.
fn join_key(a: &Op, b: &Op, bound: &Bindings, before: &Before) -> Option<Key> {
    let Before::Parts(before) = before else { return None };
    let left: Vec<Op> = before.iter().chain([a]).cloned().collect();
    let (binds, _) = first_solution(vec![b.clone()], bound)?;
    let firm = Usage::of(b).fixed;
    let shared = |v: &String| binds.contains(v) && !bound.told.values().any(|mark| mark == v);
    let tables = bound.asked.q.tables.is_some();
    let first = first_solution(left.clone(), bound)?;
    let each = tables.then(|| {
        let first: Vars = bound.fixed.union(&bound.maybe).cloned().collect();
        let sides = Usage::of(b).visible();
        let of_the_first = |v: &String| {
            let mark = || at_the_join(v, b).and_then(|name| bound.told.get(&name)).or_else(|| bound.told.get(v));
            if bound.fixed.contains(v) { None } else { mark().cloned() }
        };
        let marks = |v: &String| (of_the_first(v), bound.told.get(&of_the_second(v, b)).cloned());
        sides.intersection(&first).map(marks).collect::<Vec<_>>()
    });
    if tables {
        // The first solutions of the two sides tell what the first side is put in order by.
        let by: Vec<&String> = first.0.iter().filter(|v| shared(v)).collect();
        match by.len() {
            0 => return Some(Key { each, ..Key::default() }),
            1 => {}
            _ => return None,
        }
    }
    let v = match first {
        (_, Some(order)) => order.into_iter().find(shared)?,
        (first, None) => {
            let mut shared = first.into_iter().filter(shared);
            shared.next().filter(|_| shared.next().is_none())?
        }
    };
    let certain = bound.fixed.contains(&v);
    let own = at_the_join(&v, b).and_then(|name| bound.told.get(&name));
    // The mark of the variable says whether the first part that may bind it does.
    if !certain && own.is_none() && times_bound(&left, &v) > 1 {
        return None;
    }
    let of_the_first = if certain { None } else { own.or_else(|| bound.told.get(&v)).cloned() };
    let either = (of_the_first, bound.told.get(&of_the_second(&v, b)).cloned());
    let mut order = FxHashMap::default();
    if !firm.contains(&v) || each.as_ref().is_some_and(|each| each.len() > 1) {
        if !firm.contains(&v) {
            either.1.as_ref()?;
        }
        // One that has no such value is matched with every solution of `a`: by the slots of
        // the values, then as they came.
        order = values_by_slot(left, &v, bound)?;
    }
    Some(Key { variable: v, told: either.0, told_of_the_second: either.1, order, each })
}

/// How the solutions of `b`, the second side of an `OPTIONAL` that is asked on its own, are
/// found for each solution of `a`, which follow those of `before`: by the first variable the
/// first of them binds that the first of `a` binds too. `None` where every solution of both
/// has it, or that is not known.
fn open_key(a: &Op, b: &Op, bound: &Bindings, before: &Before) -> Option<Key> {
    let Before::Parts(before) = before else { return None };
    let usage = Usage::of(b);
    let (sides, firm) = (usage.visible(), usage.fixed);
    // The solutions are asked for only where some may lack a variable the two share.
    let may_lack = |v: &String| bound.maybe.contains(v) || bound.fixed.contains(v) && !firm.contains(v);
    if bound.asked.q.tables.is_some() || !sides.iter().any(may_lack) {
        return None;
    }
    let left: Vec<Op> = before.iter().chain([a]).cloned().collect();
    let (second, order) = first_solution(vec![b.clone()], bound)?;
    let (binds, _) = first_solution(left.clone(), bound)?;
    let shared = |v: &String| binds.contains(v) && !bound.told.values().any(|mark| mark == v);
    let v = match order {
        Some(order) => order.into_iter().find(shared)?,
        None => {
            let mut shared = second.into_iter().filter(shared);
            shared.next().filter(|_| shared.next().is_none())?
        }
    };
    let (certain, firm) = (bound.fixed.contains(&v), firm.contains(&v));
    if certain && firm {
        return None;
    }
    let own = at_the_join(&v, b).and_then(|name| bound.told.get(&name));
    if !certain && own.is_none() && times_bound(&left, &v) > 1 {
        return None;
    }
    let told = if certain { None } else { Some(own.or_else(|| bound.told.get(&v))?.clone()) };
    let told_of_the_second = if firm { None } else { Some(bound.told.get(&of_the_second(&v, b))?.clone()) };
    let order = if certain { FxHashMap::default() } else { values_by_slot(vec![b.clone()], &v, bound)? };
    Some(Key { variable: v, told, told_of_the_second, order, ..Key::default() })
}

/// The places of the values that the solutions of `parts` have for a variable, in the table a
/// join holds the solutions in by them.
fn values_by_slot(parts: Vec<Op>, v: &str, bound: &Bindings) -> Option<FxHashMap<Term, u32>> {
    let tables = bound.asked.q.tables.is_some();
    let mut held: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
    let (_, terms) = each_solution(parts, bound, |place, solution, _| {
        let Some(value) = solution.number(v) else { return };
        match held.entry(value) {
            Entry::Vacant(new) => {
                new.insert(place.to_vec());
            }
            Entry::Occupied(mut held) if place < held.get().as_slice() => {
                held.insert(place.to_vec());
            }
            Entry::Occupied(_) => {}
        }
    })?;
    let mut values: Vec<(Vec<u32>, u32)> = held.into_iter().map(|(value, place)| (place, value)).collect();
    values.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let values: Vec<&Term> = values.into_iter().filter_map(|(_, value)| terms.get(value)).collect();
    let slots = crate::owlapi_hash::java_hashset_capacity(values.len()).max(if tables { 16 } else { 32 });
    let of_the_name = bound.asked.q.hash_of_name(scope::as_written(v));
    let mut slotted: Vec<(usize, Term)> = Vec::with_capacity(values.len());
    for value in values {
        let hash = 31 ^ 17 ^ of_the_name ^ bound.asked.q.hash_of(value)?;
        slotted.push((jo::group_slot(if hash < 0 { !hash } else { hash }, slots), value.clone()));
    }
    slotted.sort_by_key(|(slot, _)| *slot);
    Some(slotted.into_iter().zip(0..).map(|((_, value), at)| (value, at)).collect())
}

/// The name [`Reader::told`] has a variable of `second`, the second side of a join, under.
fn of_the_second(v: &str, second: &Op) -> String {
    format!("{v} of {}", first_of(second))
}

/// The name [`Reader::told`] has a variable under that `second`, the second side of an
/// `OPTIONAL`, binds: it says whether there was a match.
fn of_a_match(v: &str, second: &Op) -> String {
    format!("{v} by {}", first_of(second))
}

/// The second side of the `OPTIONAL` in `op` that binds `v` where it has a match.
fn matched_by<'a>(op: &'a Op, v: &str) -> Option<&'a Op> {
    let binds = |op: &Op| Usage::of(op).visible().contains(v);
    match op {
        Op::Conditional(a, b) | Op::LeftJoin(a, b, _) if !binds(a) => {
            if Usage::of(b).fixed.contains(v) { Some(b) } else { matched_by(b, v) }
        }
        Op::Conditional(a, _) | Op::LeftJoin(a, ..) => matched_by(a, v),
        Op::Join(a, b) => matched_by(if binds(a) { a } else { b }, v),
        Op::Sequence(parts) => matched_by(parts.iter().find(|part| binds(part))?, v),
        Op::Filter(_, inner) | Op::Extend(inner, ..) | Op::Assign(_, inner, _) | Op::Minus(inner, ..) => {
            matched_by(inner, v)
        }
        _ => None,
    }
}

/// The first thing in `op`, by which it is told from the others of its kind.
fn first_of(op: &Op) -> String {
    match op {
        Op::Unit => String::new(),
        Op::Block(patterns) => patterns.first().map(|p| p.pattern.to_string()).unwrap_or_default(),
        Op::Path(_, path, _, ends) => format!("{} {path} {}", ends[0], ends[1]),
        Op::Table(_, mark, _) | Op::Subquery(Subquery { mark, .. }) | Op::Union(_, _, mark) => mark.clone(),
        Op::Sequence(parts) => parts.first().map(first_of).unwrap_or_default(),
        Op::OneOf(_, parts) => parts.first().map(|(_, part)| first_of(part)).unwrap_or_default(),
        Op::Join(op, _)
        | Op::Conditional(op, _)
        | Op::LeftJoin(op, ..)
        | Op::Minus(op, ..)
        | Op::Shown(_, op, _)
        | Op::Filter(_, op)
        | Op::Extend(op, ..)
        | Op::Assign(_, op, _)
        | Op::Graph(_, op) => first_of(op),
    }
}

/// The name [`Reader::told`] has a variable under as it stands before `second`, where more
/// than one part may bind it.
fn at_the_join(v: &str, second: &Op) -> Option<String> {
    match second {
        // Blocks that follow one another are one, which is told by its first pattern of `v`.
        Op::Block(patterns) => {
            let of_it = |p: &&Triple| p.nodes.iter().any(|node| matches!(node, Node::Var(own) if own == v));
            Some(format!("{v} {}", patterns.iter().find(of_it)?.pattern))
        }
        Op::Filter(_, inner) => at_the_join(v, inner),
        _ => Some(format!("{v} {}", first_of(second))),
    }
}

/// The object `term` is in the graph.
fn object_of(q: &Queryable, term: &Term) -> Option<OrderObject> {
    match term {
        Term::NamedNode(n) => q.order.id(n.as_str()).map(OrderObject::Node),
        Term::BlankNode(b) => q.order.id(&format!("_:{}", b.as_str())).map(OrderObject::Node),
        Term::Literal(l) => Some(OrderObject::literal(l)),
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

/// Plan `op` for the variables `bound` before it, adding those it binds.
fn plan(op: &Op, bound: &mut Bindings) -> Option<Plan> {
    Some(placed(op, bound)?.whole())
}

/// The plans of `op`, by which side of what stands before it each one's place goes.
fn placed(op: &Op, bound: &mut Bindings) -> Option<Placed> {
    let plan_of_one = match op {
        Op::Unit => return Some(Placed::default()),
        Op::Block(patterns) => {
            // A pattern is looked up by a variable where a solution so far binds it, and
            // without it where it does not. The first of those solutions decides the order of
            // the patterns for all of them.
            let (marks, choices) = bound.told(op, vars_of(patterns))?;
            let orders = orders_asked(patterns, &choices, bound)?;
            let plans = choices.iter().zip(&orders).map(|(bound, order)| lookups(patterns, order, bound));
            let mut plans = plans.collect::<Option<Vec<_>>>()?;
            bound.fixed.extend(vars_of(patterns));
            if marks.is_empty() { plans.remove(0) } else { Plan::Told(marks, plans) }
        }
        Op::Path(s, path, o, _) => {
            let (marks, choices) = bound.told(op, [s, o].into_iter().filter_map(var))?;
            let plans = choices.iter().map(|bound| {
                let (from, to) = (bound.hold(s)?, bound.hold(o)?);
                Some(Plan::Path(PathPlan { path: path.clone(), from: (s.clone(), from), to: (o.clone(), to) }))
            });
            let mut plans = plans.collect::<Option<Vec<_>>>()?;
            bound.fixed.extend([s, o].into_iter().filter_map(var));
            if marks.is_empty() { plans.remove(0) } else { Plan::Told(marks, plans) }
        }
        Op::Table(vars, mark, _) => {
            let number = Plan::Number(mark.clone());
            let some = vars.iter().any(|v| bound.maybe.contains(v));
            let key = if some { Some(join_key(&Op::Unit, op, bound, &bound.before.clone())?) } else { None };
            bound.fixed.extend(vars.iter().cloned());
            // The solutions so far are looked up for each row of a table.
            let ahead = [number].into_iter().chain(key.map(Plan::Matched)).collect();
            return Some(Placed { ahead, after: Vec::new() });
        }
        Op::Subquery(Subquery { vars, mark, keys, sorted, .. }) => {
            // Asked for each solution so far, it gives the rows that agree with one.
            // Those are in the order it gives them all in where it sorts them and where
            // that solution binds none of its variables, and where it binds each it
            // groups on there is one.
            let one = |keys: &Vars| keys.is_subset(vars) && keys.is_subset(&bound.fixed);
            let in_order = *sorted || vars.is_disjoint(&bound.fixed) || keys.as_ref().is_some_and(one);
            if !vars.is_disjoint(&bound.maybe) || !in_order {
                return None;
            }
            bound.fixed.extend(vars.iter().cloned());
            Plan::Number(mark.clone())
        }
        Op::Sequence(parts) => {
            let mut all = Placed::default();
            let before = bound.before.clone();
            for (at, part) in parts.iter().enumerate() {
                bound.stand_after(&before, &parts[..at]);
                let part = placed(part, bound)?;
                all.ahead.splice(0..0, part.ahead);
                all.after.extend(part.after);
            }
            bound.before = before;
            return Some(all);
        }
        Op::Join(a, b) => {
            // The first side, and what stands before it, is looked up for each solution of the
            // second.
            let before = bound.before.clone();
            let some = Usage::of(a).optional;
            let mut own = bound.none();
            let (first, second) = (placed(a, bound)?, plan(b, &mut own)?);
            let usage = Usage::of(b);
            let by_key = usage.visible().intersection(&some).next().is_some()
                || usage.optional.intersection(&Usage::of(a).fixed).next().is_some();
            let key = if by_key { join_key(a, b, bound, &before) } else { None };
            bound.maybe.extend(own.maybe);
            bound.fixed.extend(own.fixed);
            let ahead = [second].into_iter().chain(key.map(Plan::Matched)).chain(first.ahead).collect();
            return Some(Placed { ahead, after: first.after });
        }
        Op::Conditional(a, second) | Op::LeftJoin(a, second, _) => {
            let before = bound.before.clone();
            let mut all = placed(a, bound)?;
            let mut own = if matches!(op, Op::Conditional(..)) { bound.for_each() } else { bound.none() };
            let first = all.ahead.is_empty() && all.after.is_empty();
            if !first && matches!(op, Op::Conditional(..)) {
                own.before = Before::One;
            }
            let b = plan(second, &mut own)?;
            if first {
                // A query that opens with an `OPTIONAL`: what follows is asked for each of
                // its solutions, and one has all it binds.
                bound.fixed.extend(own.fixed);
                own.fixed = Vars::new();
            }
            // A solution that it has no match for may be given a value of its by a later part.
            let matched = own.fixed.difference(&bound.fixed).filter(|v| !bound.maybe.contains(*v));
            let mark = matched.filter_map(|v| bound.told.get(&of_a_match(v, second))).next().cloned();
            // Its solutions are looked up for each of the first side.
            let b = match (op, open_key(a, second, bound, &before)) {
                (Op::LeftJoin(..), Some(key)) => Plan::Each(vec![Plan::Open(key), b]),
                _ => b,
            };
            let b = match mark {
                Some(mark) => Plan::Told(vec![mark], vec![Plan::Each(Vec::new()), b]),
                None => b,
            };
            bound.maybe.extend(own.fixed.into_iter().chain(own.maybe).filter(|v| !bound.fixed.contains(v)));
            all.after.push(b);
            return Some(all);
        }
        Op::Union(a, b, mark) => {
            let (mut left, mut right) = (bound.for_each(), bound.for_each());
            let sides = vec![plan(a, &mut left)?, plan(b, &mut right)?];
            bound.bind_after(&[left, right]);
            Plan::Side(mark.clone(), sides)
        }
        Op::OneOf(v, parts) => {
            let mut after = Vec::new();
            let mut plans = Vec::new();
            for (node, part) in parts {
                let mut own = bound.for_each();
                plans.push((*node, plan(part, &mut own)?));
                after.push(own);
            }
            bound.bind_after(&after);
            Plan::OneOf(v.clone(), plans)
        }
        Op::Filter(_, inner) => return placed(inner, bound),
        Op::Extend(inner, v, ..) | Op::Assign(v, inner, _) => {
            let inner = placed(inner, bound)?;
            bound.fixed.insert(v.clone());
            return Some(inner);
        }
        // What is asked for a solution comes after it, a table's rows too.
        Op::Shown(_, inner, repeats) => {
            let each = bound.for_each().before;
            let before = std::mem::replace(&mut bound.before, each);
            let inner = plan(inner, bound)?;
            bound.before = before;
            let ahead = if *repeats == Repeats::Reduced { vec![Plan::Start] } else { Vec::new() };
            return Some(Placed { ahead, after: vec![inner] });
        }
        Op::Minus(a, ..) => return placed(a, bound),
        Op::Graph(name, inner) => {
            if let Name::Var(v) = name {
                if bound.maybe.contains(v) {
                    return None;
                }
                bound.fixed.insert(v.clone());
            }
            let each = bound.for_each().before;
            let before = std::mem::replace(&mut bound.before, each);
            let inner = plan(inner, bound)?;
            bound.before = before;
            Plan::Graph(name.clone(), Box::new(inner))
        }
    };
    Some(Placed { ahead: Vec::new(), after: vec![plan_of_one] })
}

/// The plans of a part of a pattern.
#[derive(Default)]
struct Placed {
    /// Those whose places go ahead of the places of the parts before it: the rows of a table
    /// and the second side of a join, which those parts are looked up for.
    ahead: Vec<Plan>,
    /// Those whose places go after them.
    after: Vec<Plan>,
}

impl Placed {
    fn whole(self) -> Plan {
        let mut plans = self.ahead;
        plans.extend(self.after);
        if plans.len() == 1 { plans.remove(0) } else { Plan::Each(plans) }
    }
}

/// Whether the mark says that a solution binds the variable it is of ([`Reader::told`]).
fn tells(solution: &Found, mark: &str) -> bool {
    matches!(solution.get(mark), Some(Term::Literal(l)) if l.value() == "true")
}

/// Which of the plans of a [`Plan::Told`] is that of a solution.
fn told_choice(solution: &Found, marks: &[String]) -> usize {
    marks.iter().enumerate().filter(|(_, mark)| tells(solution, mark)).map(|(at, _)| 1 << at).sum()
}

/// The place of something whose own place in the graph's order is not known.
const NO_PLACE: u32 = u32::MAX;

/// The places statements and nodes have in the orders the graph reads them in,
/// each order worked out when it is first asked for.
struct Places<'a> {
    q: &'a Queryable,
    /// The graph that is read, where it is one of several, by its place.
    graph: Option<usize>,
    /// The places in each graph a `GRAPH` reads.
    graphs: FxHashMap<usize, Places<'a>>,
    bunches: FxHashMap<Option<(u8, OrderObject)>, Bunch>,
    /// What each path reaches from a node, by the path, the node and whether the
    /// path is walked forwards.
    paths: FxHashMap<(*const PropertyPathExpression, OrderObject, bool), Reached>,
    /// The nodes each path with neither end bound is walked from, by the path.
    starts: FxHashMap<*const PropertyPathExpression, FxHashMap<OrderObject, u32>>,
    nodes: Option<FxHashMap<OrderObject, u32>>,
    /// What each term of the solutions is in the graph, by its number.
    objects: Vec<Option<OrderObject>>,
    /// Where [`Plan::Start`] stands in the place found last.
    start: Option<usize>,
    /// Where the place found last has that of a node a path reaches in several ways, and
    /// the places of them all.
    ways: Vec<(usize, Rc<[u32]>)>,
    /// The paths that reached one in several.
    several: FxHashSet<PropertyPathExpression>,
    /// How many times each solution with such a node was met. The path gives the solution
    /// once for each way.
    met: FxHashMap<(Vec<u32>, Vec<u32>), usize>,
}

/// What a path reaches from a node: the place each node is first reached in, and for one
/// that is reached in several ways the place of each.
#[derive(Default)]
struct Reached {
    first: FxHashMap<OrderObject, u32>,
    ways: FxHashMap<OrderObject, Rc<[u32]>>,
}

impl Reached {
    fn new(nodes: Vec<OrderObject>) -> Reached {
        let mut first: FxHashMap<OrderObject, u32> = FxHashMap::default();
        let mut ways: FxHashMap<OrderObject, Vec<u32>> = FxHashMap::default();
        for (at, node) in nodes.into_iter().enumerate() {
            match first.entry(node) {
                Entry::Vacant(new) => {
                    new.insert(at as u32);
                }
                Entry::Occupied(held) => {
                    ways.entry(node).or_insert_with(|| vec![*held.get()]).push(at as u32);
                }
            }
        }
        Reached { first, ways: ways.into_iter().map(|(node, places)| (node, places.into())).collect() }
    }
}

/// The statements of a bunch in order, with their places where there are many.
struct Bunch(Vec<Statement>, FxHashMap<Statement, u32>);

/// A statement by its nodes.
pub(super) type Statement = (u32, u32, OrderObject);

impl Bunch {
    fn new(statements: Vec<Statement>) -> Bunch {
        let mut places = FxHashMap::default();
        if statements.len() > 16 {
            places.extend(statements.iter().enumerate().map(|(at, s)| (*s, at as u32)));
            for (at, (s, p, o)) in statements.iter().enumerate() {
                places.entry((*s, *p, o.by_value())).or_insert(at as u32);
            }
        }
        Bunch(statements, places)
    }

    /// The place of `statement`, or of the first that states another number of its value:
    /// a solution has the number of the statement it was looked up by.
    fn place(&self, statement: Statement) -> u32 {
        let of = |statement: Statement| self.1.get(&statement).copied();
        let (s, p, o) = statement;
        let by_value = (s, p, o.by_value());
        let found = if self.1.is_empty() {
            let place = |found: Option<usize>| found.map(|at| at as u32);
            place(self.0.iter().position(|held| *held == statement)).or_else(|| {
                place(self.0.iter().position(|(s, p, o)| (*s, *p, o.by_value()) == by_value))
            })
        } else {
            of(statement).or_else(|| of(by_value))
        };
        found.unwrap_or(NO_PLACE)
    }
}

impl<'a> Places<'a> {
    fn new(q: &'a Queryable, graph: Option<usize>) -> Places<'a> {
        Places {
            q,
            graph,
            graphs: Default::default(),
            bunches: Default::default(),
            paths: Default::default(),
            starts: Default::default(),
            nodes: None,
            objects: Vec::new(),
            start: None,
            ways: Vec::new(),
            several: Default::default(),
            met: Default::default(),
        }
    }

    /// Put the place of the solution that is found next in `place`. One that a path gives
    /// several times, as `a|b` does where both properties have the value, has another place
    /// each time.
    fn next(&mut self, plan: &Plan, solution: &Found, place: &mut Vec<u32>) {
        place.clear();
        self.start = None;
        self.ways.clear();
        self.of(plan, solution, place);
        if !self.ways.is_empty() {
            let met = self.met.entry((place.clone(), solution.row.to_vec())).or_default();
            let mut time = *met;
            *met += 1;
            for (at, ways) in self.ways.iter().rev() {
                place[*at] = ways[time % ways.len()];
                time /= ways.len();
            }
        }
    }

    /// Add the place of `solution` to `place`. What a part binds that this
    /// solution leaves unbound — an `OPTIONAL` with no match — adds nothing.
    fn of(&mut self, plan: &Plan, solution: &Found, place: &mut Vec<u32>) {
        match plan {
            Plan::Statements(lookups) => {
                for (nodes, by) in lookups {
                    // Where a statement stands in a table is told by its nodes.
                    if let (Some(tables), None) = (&self.q.tables, self.graph) {
                        let place_of = |node: &Node| match node {
                            Node::Var(v) => solution.get(v).map(|node| tables.place(node)),
                            Node::Named(_) | Node::Type(_) => Some(0),
                        };
                        if let [Some(s), Some(p), Some(o)] = nodes.each_ref().map(place_of) {
                            place.extend(tables::statement_place(*by, [s, p, o]));
                        }
                        continue;
                    }
                    let [Some(s), Some(p), Some(o)] = nodes.each_ref().map(|node| self.value(node, solution)) else {
                        continue;
                    };
                    let (OrderObject::Node(s_id), OrderObject::Node(p_id)) = (s, p) else { continue };
                    let bunch = by.map(|by| match by {
                        Bound::Subject => (0, s),
                        Bound::Predicate => (1, p),
                        Bound::Object => (2, o),
                    });
                    let (q, graph) = (self.q, self.graph);
                    let held = self.bunches.entry(bunch).or_insert_with(|| {
                        Bunch::new(match (by, bunch) {
                            (Some(by), Some((_, node))) => q.bunch(graph, *by, node),
                            _ => q.every_statement(graph),
                        })
                    });
                    place.push(held.place((s_id, p_id, o)));
                }
            }
            Plan::Path(path) => self.path(path, solution, place),
            Plan::Number(mark) => place.extend(number(solution, mark)),
            Plan::Start => self.start = Some(place.len()),
            Plan::Each(plans) => plans.iter().for_each(|p| self.of(p, solution, place)),
            Plan::Side(mark, sides) => {
                if let Some(side) = number(solution, mark) {
                    place.push(side);
                    self.of(&sides[side as usize], solution, place);
                }
            }
            Plan::Told(marks, plans) => {
                self.of(&plans[told_choice(solution, marks)], solution, place);
            }
            Plan::Open(key) => {
                let has = |mark: &Option<String>| mark.as_ref().is_none_or(|mark| tells(solution, mark));
                place.push(match (has(&key.told), has(&key.told_of_the_second)) {
                    (true, true) => 0,
                    (true, false) => 1,
                    (false, true) => {
                        let value = solution.get(key.variable.as_str());
                        value.and_then(|value| key.order.get(value).copied()).unwrap_or(NO_PLACE)
                    }
                    (false, false) => NO_PLACE,
                });
            }
            Plan::Matched(key) => {
                let has = |mark: &Option<String>| mark.as_ref().is_none_or(|mark| tells(solution, mark));
                if let Some(each) = &key.each {
                    let by = each.iter().filter(|(_, second)| has(second));
                    let by: Vec<bool> = by.map(|(first, _)| has(first)).collect();
                    let (with, without) = (by.contains(&true), by.contains(&false));
                    let value = solution.get(key.variable.as_str()).filter(|_| has(&key.told));
                    place.push(if !without { 0 } else if !with { 1 } else { 2 });
                    place.push(value.and_then(|value| key.order.get(value).copied()).unwrap_or(NO_PLACE));
                    return;
                }
                place.push(match (has(&key.told), has(&key.told_of_the_second)) {
                    (false, _) => NO_PLACE,
                    (true, true) => 0,
                    (true, false) => {
                        let value = solution.get(key.variable.as_str());
                        value.and_then(|value| key.order.get(value).copied()).unwrap_or(NO_PLACE)
                    }
                });
            }
            Plan::OneOf(v, parts) => {
                let node = self.value(&Node::Var(v.clone()), solution);
                if let Some(at) = parts.iter().position(|(n, _)| Some(*n) == node) {
                    place.push(at as u32);
                    self.of(&parts[at].1, solution, place);
                }
            }
            Plan::Graph(name, inner) => {
                let q = self.q;
                let at = match name {
                    Name::Iri(iri) => q.graph_names().position(|graph| graph == iri),
                    Name::Var(v) => match solution.get(v) {
                        Some(Term::NamedNode(n)) => q.graph_names().position(|graph| graph == n.as_str()),
                        _ => None,
                    },
                };
                let Some(at) = at else { return };
                place.push(at as u32);
                let graph = self.graphs.entry(at).or_insert_with(|| Places::new(q, Some(at)));
                graph.of(inner, solution, place);
                self.ways.append(&mut graph.ways);
                self.several.extend(graph.several.drain());
            }
        }
    }

    fn value(&mut self, node: &Node, solution: &Found) -> Option<OrderObject> {
        match node {
            Node::Named(node) | Node::Type(node) => *node,
            Node::Var(v) => {
                let number = solution.number(v)? as usize;
                let new = solution.terms.since(self.objects.len());
                self.objects.extend(new.map(|term| object_of(self.q, term)));
                self.objects.get(number).copied().flatten()
            }
        }
    }

    fn path(&mut self, plan: &PathPlan, solution: &Found, place: &mut Vec<u32>) {
        let (Some(from), Some(to)) = (self.value(&plan.from.0, solution), self.value(&plan.to.0, solution)) else {
            return;
        };
        match (plan.from.1, plan.to.1) {
            (true, true) => self.way(&plan.path, from, to, place),
            (true, false) => self.end(&plan.path, from, to, true, place),
            (false, true) => self.end(&plan.path, to, from, false, place),
            (false, false) => {
                place.push(self.start(&plan.path, from));
                if plan.from.0 != plan.to.0 {
                    self.end(&plan.path, from, to, true, place);
                } else {
                    self.way(&plan.path, from, to, place);
                }
            }
        }
    }

    /// Add which of the ways `path` leads from `from` to `to` it is, where the place tells
    /// both of them already.
    fn way(&mut self, path: &PropertyPathExpression, from: OrderObject, to: OrderObject, place: &mut Vec<u32>) {
        if !repeats(path) {
            return;
        }
        let ways = self.reached(path, from, true).ways.get(&to).map_or(1, |ways| ways.len());
        if ways > 1 {
            self.in_several(path, place.len(), (0..ways as u32).collect());
        }
        place.push(0);
    }

    /// Note that `path` reaches the node whose place stands at `at` in several `ways`.
    fn in_several(&mut self, path: &PropertyPathExpression, at: usize, ways: Rc<[u32]>) {
        self.ways.push((at, ways));
        if !self.several.contains(path) {
            self.several.insert(path.clone());
        }
    }

    /// Add the place of `end` among the nodes `path` reaches from `start`.
    fn end(
        &mut self,
        path: &PropertyPathExpression,
        start: OrderObject,
        end: OrderObject,
        forward: bool,
        place: &mut Vec<u32>,
    ) {
        let reached = self.reached(path, start, forward);
        let (first, ways) = (reached.first.get(&end).copied(), reached.ways.get(&end).cloned());
        if let Some(ways) = ways {
            self.in_several(path, place.len(), ways);
        }
        place.push(first.unwrap_or(NO_PLACE));
    }

    /// The nodes `path` reaches from `start`.
    fn reached(&mut self, path: &PropertyPathExpression, start: OrderObject, forward: bool) -> &Reached {
        let (q, graph) = (self.q, self.graph);
        self.paths
            .entry((path, start, forward))
            .or_insert_with(|| Reached::new(walk(q, graph, path, start, forward)))
    }

    /// The place of `node` among those a path with neither end bound is walked
    /// from: the nodes that have its first step where the path is one property
    /// taken once or more, and every node of the graph otherwise.
    fn start(&mut self, path: &PropertyPathExpression, node: OrderObject) -> u32 {
        use PropertyPathExpression as P;
        let step = match path {
            P::OneOrMore(step) => match &**step {
                P::NamedNode(p) => Some((p, false)),
                P::Reverse(step) => match &**step {
                    P::NamedNode(p) => Some((p, true)),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        let (q, graph) = (self.q, self.graph);
        if q.tables.is_some() {
            let starts = self.starts.entry(path).or_insert_with(|| {
                let starts = starting_set(q, path, true).unwrap_or_else(|| {
                    q.every_statement(None).into_iter().flat_map(|(s, _, o)| [OrderObject::Node(s), o]).collect()
                });
                let mut places = FxHashMap::default();
                for node in starts {
                    let next = places.len() as u32;
                    places.entry(node).or_insert(next);
                }
                places
            });
            return starts.get(&node).copied().unwrap_or(NO_PLACE);
        }
        if let Some((p, backwards)) = step {
            let starts = self.starts.entry(path).or_insert_with(|| {
                let mut places = FxHashMap::default();
                let bunch = q.order.id(p.as_str()).map(|p| q.bunch(graph, Bound::Predicate, OrderObject::Node(p)));
                for (s, _, o) in bunch.unwrap_or_default() {
                    let next = places.len() as u32;
                    places.entry(if backwards { o } else { OrderObject::Node(s) }).or_insert(next);
                }
                places
            });
            return starts.get(&node).copied().unwrap_or(NO_PLACE);
        }
        let nodes = self.nodes.get_or_insert_with(|| {
            let mut all: Vec<OrderObject> = Vec::new();
            let mut seen: rustc_hash::FxHashSet<OrderObject> = Default::default();
            // Those no place is known for count too: the set is as large as they
            // make it.
            for (s, _, o) in q.every_statement(graph).into_iter().chain(q.order.statements.iter().copied()) {
                all.extend([OrderObject::Node(s), o].into_iter().filter(|n| seen.insert(*n)));
            }
            by_hash(q, all, 1024)
        });
        nodes.get(&node).copied().unwrap_or(NO_PLACE)
    }
}

/// Whether a path may lead from one node to another in several ways.
fn repeats(path: &PropertyPathExpression) -> bool {
    use PropertyPathExpression as P;
    match path {
        P::Alternative(..) | P::Sequence(..) | P::NegatedPropertySet(_) => true,
        P::Reverse(path) => repeats(path),
        P::NamedNode(_) | P::ZeroOrMore(_) | P::OneOrMore(_) | P::ZeroOrOne(_) => false,
    }
}

/// The nodes that a path with neither end bound is walked from in a graph of tables: those
/// its first step has at its beginning, `forwards` or not. `None` for every node, which one
/// that may have no step is walked from.
fn starting_set(q: &Queryable, path: &PropertyPathExpression, forwards: bool) -> Option<Vec<OrderObject>> {
    use PropertyPathExpression as P;
    match path {
        P::NamedNode(p) => {
            let p = q.order.id(p.as_str()).map(OrderObject::Node);
            let bunch = p.map(|p| q.bunch(None, Bound::Predicate, p)).unwrap_or_default();
            Some(bunch.into_iter().map(|(s, _, o)| if forwards { OrderObject::Node(s) } else { o }).collect())
        }
        P::Reverse(path) => starting_set(q, path, !forwards),
        P::Sequence(first, _) => starting_set(q, first, forwards),
        P::Alternative(one, other) => {
            Some([starting_set(q, one, forwards)?, starting_set(q, other, forwards)?].concat())
        }
        P::OneOrMore(step) => match &**step {
            P::NamedNode(_) => starting_set(q, step, forwards),
            P::Reverse(step) => starting_set(q, step, !forwards),
            _ => None,
        },
        P::ZeroOrMore(_) | P::ZeroOrOne(_) | P::NegatedPropertySet(_) => None,
    }
}

/// The places of nodes in a hash set they are added to in this order, which has
/// room for `room` slots to begin with. A node with no hash of its own from run
/// to run has none.
fn by_hash(q: &Queryable, nodes: Vec<OrderObject>, room: usize) -> FxHashMap<OrderObject, u32> {
    let slots = crate::owlapi_hash::java_hashset_capacity(nodes.len()).max(room);
    let mut placed: Vec<(usize, OrderObject)> = nodes
        .into_iter()
        .filter_map(|n| Some((jo::group_slot(q.order.object_hash(n)?, slots), n)))
        .collect();
    placed.sort_by_key(|(slot, _)| *slot);
    placed.into_iter().enumerate().map(|(at, (_, n))| (n, at as u32)).collect()
}

/// The nodes a path reaches from `start`, in the order it reaches them.
fn walk(
    q: &Queryable,
    graph: Option<usize>,
    path: &PropertyPathExpression,
    start: OrderObject,
    forward: bool,
) -> Vec<OrderObject> {
    use PropertyPathExpression as P;
    // The statements that leave a node, each by its predicate and other end.
    let leaving = |node: OrderObject| -> Vec<(u32, OrderObject)> {
        let bunch = q.bunch(graph, if forward { Bound::Subject } else { Bound::Object }, node);
        bunch.into_iter().map(|(s, p, o)| (p, if forward { o } else { OrderObject::Node(s) })).collect()
    };
    let closure = |step: &P, from: Vec<OrderObject>| {
        let mut out = Vec::new();
        let mut seen: rustc_hash::FxHashSet<OrderObject> = Default::default();
        let mut stack: Vec<OrderObject> = from.into_iter().rev().collect();
        while let Some(node) = stack.pop() {
            if seen.insert(node) {
                out.push(node);
                stack.extend(walk(q, graph, step, node, forward).into_iter().rev());
            }
        }
        out
    };
    match path {
        P::NamedNode(p) => {
            let p = q.order.id(p.as_str());
            leaving(start).into_iter().filter(|(q, _)| Some(*q) == p).map(|(_, end)| end).collect()
        }
        P::Reverse(path) => walk(q, graph, path, start, !forward),
        P::Sequence(a, b) => {
            let (first, second) = if forward { (a, b) } else { (b, a) };
            walk(q, graph, first, start, forward).into_iter().flat_map(|n| walk(q, graph, second, n, forward)).collect()
        }
        P::Alternative(a, b) => {
            let mut out = walk(q, graph, a, start, forward);
            out.extend(walk(q, graph, b, start, forward));
            out
        }
        P::ZeroOrMore(step) => closure(step, vec![start]),
        P::OneOrMore(step) => closure(step, walk(q, graph, step, start, forward)),
        P::ZeroOrOne(step) => {
            let mut nodes = walk(q, graph, step, start, forward);
            nodes.push(start);
            let mut seen: rustc_hash::FxHashSet<OrderObject> = Default::default();
            nodes.retain(|n| seen.insert(*n));
            let mut placed: Vec<(u32, OrderObject)> =
                by_hash(q, nodes, 16).into_iter().map(|(n, at)| (at, n)).collect();
            placed.sort_by_key(|(at, _)| *at);
            placed.into_iter().map(|(_, n)| n).collect()
        }
        P::NegatedPropertySet(but) => {
            let but: Vec<Option<u32>> = but.iter().map(|p| q.order.id(p.as_str())).collect();
            leaving(start).into_iter().filter(|(p, _)| !but.contains(&Some(*p))).map(|(_, end)| end).collect()
        }
    }
}

/// The number `mark` holds in a solution.
fn number(solution: &Found, mark: &str) -> Option<u32> {
    match solution.get(mark)? {
        Term::Literal(l) => l.value().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each lot is of whole groups, in the order the solutions are in, and no solution is in
    /// two of them. A variable that a solution leaves unbound is part of its group's key.
    #[test]
    fn a_lot_of_solutions_is_of_whole_groups() {
        let term = |text: &str| (!text.is_empty()).then(|| Term::from(Literal::from(text)));
        let keys = ["a", "b", "a", "", "b", "a", "c", ""];
        let mut solutions = Solutions::of(vec!["key".to_string(), "value".to_string()]);
        for (at, key) in keys.iter().enumerate() {
            solutions.push_terms([term(key).as_ref(), term(&at.to_string()).as_ref()]);
        }
        let grouped = Grouped {
            pattern: GraphPattern::default(),
            solutions,
            keys: 1,
            first_reached: HashMap::new(),
        };
        assert_eq!(grouped.lots_of(1), [vec![0, 2, 5], vec![1, 4], vec![3, 7], vec![6]]);
        assert_eq!(grouped.lots_of(4), [vec![0, 1, 2, 4, 5], vec![3, 6, 7]]);
        assert_eq!(grouped.lots(), [(0..8).collect::<Vec<_>>()]);
    }
}
