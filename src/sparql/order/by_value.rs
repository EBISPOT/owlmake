//! A query asked of a graph that finds a number by its value.
//!
//! Such a graph answers a pattern that asks for `2.5` with `2.50` too. So a variable that
//! two parts of a query share joins them by value where the second part is asked for each
//! solution of the first, and as it is written where each is answered on its own. The
//! solution has the number as the first of them gives it. Which part is asked for which,
//! and the order the patterns of a block are asked in, are those of [`super`].
//!
//! [`asked`] says all of it in the pattern the engine is given: a part asked for each
//! solution is the second side of a [`GraphPattern::Lateral`], and one that is answered on
//! its own is a [`GraphPattern::Slice`] of everything, which the engine does not ask so.

use oxigraph::model::vocab::xsd;

use super::*;

/// Whether the answer to `pattern` depends on how its parts are joined: whether a variable
/// that two of them share may have a value that they, or the graph, write in two ways.
pub(in crate::sparql) fn matters(q: &Queryable, pattern: &GraphPattern) -> bool {
    if q.on_disk() || q.tables.is_some() || !Behaviour::QueriesFindNumbersByValue.is_reproduced() {
        return false;
    }
    // Of each variable that may have a number: how many parts give it one, and whether the
    // query itself does.
    let given: RefCell<HashMap<String, (usize, bool)>> = RefCell::default();
    let give = |v: &str, own: bool| {
        let mut given = given.borrow_mut();
        let (times, by_the_query) = given.entry(v.to_string()).or_default();
        *times += 1;
        *by_the_query |= own;
    };
    given_in(pattern, &give);
    let shared: Vec<bool> = given.into_inner().into_values().filter(|(times, _)| *times > 1).map(|(_, own)| own).collect();
    !shared.is_empty() && (shared.contains(&true) || q.store.has_two_of_a_value())
}

/// Hand `give` each variable that a part of `pattern` may give a number, and whether that
/// number is one the query writes or works out.
fn given_in(pattern: &GraphPattern, give: &dyn Fn(&str, bool)) {
    let term = |term: &TermPattern| match term {
        TermPattern::Variable(v) => give(v.as_str(), false),
        TermPattern::BlankNode(b) => give(b.as_str(), false),
        _ => {}
    };
    let within = |e: &Expression| {
        let _ = scope::with_patterns(e.clone(), &|pattern| {
            given_in(&pattern, give);
            pattern
        });
    };
    any_part(pattern, &|part| {
        match part {
            GraphPattern::Bgp { patterns } => patterns.iter().for_each(|t| term(&t.object)),
            GraphPattern::Path { subject, object, .. } => [subject, object].into_iter().for_each(term),
            GraphPattern::Values { variables, bindings } => {
                let number = |cell: &Option<GroundTerm>| matches!(cell, Some(GroundTerm::Literal(l)) if l.datatype() != xsd::STRING);
                for (at, v) in variables.iter().enumerate() {
                    give(v.as_str(), bindings.iter().any(|row| number(&row[at])));
                }
            }
            GraphPattern::Extend { variable, expression, .. } => {
                give(variable.as_str(), true);
                within(expression);
            }
            GraphPattern::Group { aggregates, .. } => aggregates.iter().for_each(|(v, _)| give(v.as_str(), true)),
            GraphPattern::Filter { expr, .. } | GraphPattern::LeftJoin { expression: Some(expr), .. } => within(expr),
            _ => {}
        }
        false
    });
}

/// `pattern`, that of the query `sparql` or a part of it, as the graph `q` is asked it.
pub(in crate::sparql) fn pattern(q: &Queryable, sparql: &str, pattern: GraphPattern) -> GraphPattern {
    if !matters(q, &pattern) {
        return pattern;
    }
    let asked = Asked { q, sparql, pattern: GraphPattern::default(), shown: Vec::new(), whole: false };
    each_block(&asked, pattern, &Vars::new())
}

/// `pattern` with each part of it that can be read as an [`Op`] as the graph is asked it, for
/// one solution that has the variables `given`.
fn each_block(asked: &Asked, pattern: GraphPattern, given: &Vars) -> GraphPattern {
    use GraphPattern as P;
    let part = |inner: Box<P>| Box::new(each_block(asked, *inner, given));
    if !is_subquery(&pattern) {
        if let Some(read) = block(asked, &pattern, given) {
            return read;
        }
    }
    match pattern {
        P::Project { inner, variables } => P::Project { inner: part(inner), variables },
        P::Distinct { inner } => P::Distinct { inner: part(inner) },
        P::Reduced { inner } => P::Reduced { inner: part(inner) },
        P::Slice { inner, start, length } => P::Slice { inner: part(inner), start, length },
        P::OrderBy { inner, expression } => P::OrderBy { inner: part(inner), expression },
        P::Group { inner, variables, aggregates } => P::Group { inner: part(inner), variables, aggregates },
        P::Extend { inner, variable, expression } => P::Extend { inner: part(inner), variable, expression },
        P::Filter { expr, inner } => P::Filter { expr, inner: part(inner) },
        other => other,
    }
}

/// [`each_block`] of a pattern that is one [`Op`].
fn block(asked: &Asked, pattern: &GraphPattern, given: &Vars) -> Option<GraphPattern> {
    let mut reader = Reader {
        asked,
        variables: Vec::new(),
        marks: 0,
        in_graph: false,
        outermost: false,
        shown: Vec::new(),
        subqueries: 0,
        distinct: Vec::new(),
        reduced: None,
        reduced_apart: true,
        told: HashMap::new(),
        in_order: false,
    };
    let (_, op) = reader.read(pattern.clone())?;
    let told = Rc::new(reader.told);
    let before = if given.is_empty() { Before::Parts(Vec::new()) } else { Before::One };
    let bound = Bindings { fixed: given.clone(), maybe: Vars::new(), told, asked, before };
    let mut variables = Vec::new();
    pattern.on_in_scope_variable(|v| {
        if !variables.contains(v) {
            variables.push(v.clone());
        }
    });
    Some(GraphPattern::Project { inner: Box::new(joined(op, &bound)), variables })
}

/// `op` with every solution of each `DISTINCT` subquery, for one that tells the repeats itself.
pub(super) fn with_repeats(op: Op) -> Op {
    match map(op, &mut with_repeats) {
        Op::Shown(vars, inner, Repeats::Dropped) => Op::Shown(vars, inner, Repeats::Kept),
        op => op,
    }
}

/// The pattern the graph is asked for `op`, as it was read, where `bound` is bound.
pub(super) fn joined(op: Op, bound: &Bindings) -> GraphPattern {
    let placed = place_filters(join_strategy(op), bound.asked.q.on_disk());
    asked(&merge_blocks(place_equalities(placed)), GraphPattern::default(), &mut bound.clone())
}

fn is_unit(pattern: &GraphPattern) -> bool {
    matches!(pattern, GraphPattern::Bgp { patterns } if patterns.is_empty())
}

/// `second` asked for each solution of `first`. One with a `MINUS` is answered on its own, since
/// what a `MINUS` leaves is decided by the variables its own two sides have.
fn for_each(first: GraphPattern, second: GraphPattern) -> GraphPattern {
    if is_unit(&first) {
        return second;
    }
    if any_part(&second, &|p| matches!(p, GraphPattern::Minus { .. })) {
        let left = Box::new(first);
        return match second {
            GraphPattern::LeftJoin { left: own, right, expression } if is_unit(&own) => {
                GraphPattern::LeftJoin { left, right: on_its_own(*right), expression }
            }
            second => GraphPattern::Join { left, right: on_its_own(second) },
        };
    }
    GraphPattern::Lateral { left: Box::new(first), right: Box::new(second) }
}

/// `pattern`, which is answered whole before it is joined.
fn on_its_own(pattern: GraphPattern) -> Box<GraphPattern> {
    Box::new(GraphPattern::Slice { inner: Box::new(pattern), start: 0, length: Some(usize::MAX) })
}

/// The path from `subject` to `object`, each way of `a|b` asked on its own: each finds every
/// spelling of a number, and gives a solution for it.
fn each_way(subject: TermPattern, path: PropertyPathExpression, object: TermPattern) -> GraphPattern {
    match path {
        PropertyPathExpression::Alternative(a, b) => GraphPattern::Union {
            left: Box::new(each_way(subject.clone(), *a, object.clone())),
            right: Box::new(each_way(subject, *b, object)),
        },
        path => GraphPattern::Path { subject, path, object },
    }
}

/// The pattern the graph is asked for `op`, for each solution of `input`, and with what
/// `input` has. Takes what `op` binds into `bound`.
pub(super) fn asked(op: &Op, input: GraphPattern, bound: &mut Bindings) -> GraphPattern {
    asked_with(op, input, bound, &Marks { told: bound.told.clone(), made: RefCell::default() })
}

/// The marks of [`Reader::told`], and those of them the pattern has. It has each once, since a
/// join would compare two.
struct Marks {
    told: Rc<HashMap<String, String>>,
    made: RefCell<FxHashSet<String>>,
}

impl Marks {
    /// `pattern` with the marks that `make` gives it, of those still to be made.
    fn make(
        &self,
        pattern: GraphPattern,
        make: impl FnOnce(Box<GraphPattern>, &HashMap<String, String>) -> Box<GraphPattern>,
    ) -> GraphPattern {
        let mut made = self.made.borrow_mut();
        let left = self.told.iter().filter(|(_, mark)| !made.contains(*mark));
        let left: HashMap<String, String> = left.map(|(v, mark)| (v.clone(), mark.clone())).collect();
        let marked = *make(Box::new(pattern), &left);
        marked.on_in_scope_variable(|v| {
            if v.as_str().starts_with(MARK) {
                made.insert(v.as_str().to_string());
            }
        });
        marked
    }
}

fn asked_with(op: &Op, input: GraphPattern, bound: &mut Bindings, marks: &Marks) -> GraphPattern {
    let nothing = GraphPattern::default;
    let says = |tests: &[Test], bound: &Bindings| {
        let each = tests.iter().map(|t| expression(t.expression.clone(), bound));
        each.reduce(|a, b| Expression::And(Box::new(a), Box::new(b)))
    };
    match op {
        Op::Unit => input,
        Op::Block(patterns) => {
            let order = order(patterns, bound);
            bound.fixed.extend(vars_of(patterns));
            let each = order.into_iter().map(|at| GraphPattern::Bgp { patterns: vec![patterns[at].pattern.clone()] });
            each.fold(input, for_each)
        }
        Op::Path(s, path, o, ends) => {
            bound.fixed.extend([s, o].into_iter().filter_map(var));
            let [subject, object] = (**ends).clone();
            for_each(input, each_way(subject, path.clone(), object))
        }
        Op::Table(vars, _, rows) | Op::Subquery(Subquery { vars, rows, .. }) => {
            bound.fixed.extend(vars.iter().cloned());
            match is_unit(&input) {
                true => (**rows).clone(),
                false => GraphPattern::Join { left: Box::new(input), right: on_its_own((**rows).clone()) },
            }
        }
        Op::Sequence(parts) => {
            let before = bound.before.clone();
            let mut so_far = input;
            for (at, part) in parts.iter().enumerate() {
                if at > 0 {
                    let read = Op::Sequence(parts[..at].to_vec());
                    so_far = marks.make(so_far, |so_far, told| marked_for(marked(so_far, &read, told), &read, part, told));
                }
                bound.stand_after(&before, &parts[..at]);
                so_far = asked_with(part, so_far, bound, marks);
            }
            bound.before = before;
            so_far
        }
        Op::Join(a, b) => {
            let left = asked_with(a, input, bound, marks);
            let left = marks.make(left, |left, told| marked_for(marked(left, a, told), a, b, told));
            let mut own = bound.none();
            let right = asked_with(b, nothing(), &mut own, marks);
            let right = marks.make(right, |right, told| marked_as(right, b, told, |v| of_the_second(v, b)));
            bound.maybe.extend(own.maybe);
            bound.fixed.extend(own.fixed);
            GraphPattern::Join { left: Box::new(left), right: on_its_own(right) }
        }
        Op::Conditional(a, b) => {
            let left = asked_with(a, input, bound, marks);
            let left = marks.make(left, |left, told| marked_for(marked(left, a, told), a, b, told));
            let mut own = bound.for_each();
            if !matches!(**a, Op::Unit) {
                own.before = Before::One;
            }
            let right = asked_with(b, nothing(), &mut own, marks);
            bound.maybe.extend(own.fixed.into_iter().chain(own.maybe));
            for_each(left, GraphPattern::LeftJoin { left: Box::default(), right: Box::new(right), expression: None })
        }
        Op::LeftJoin(a, b, tests) => {
            let left = asked_with(a, input, bound, marks);
            let left = marks.make(left, |left, told| marked_for(marked(left, a, told), a, b, told));
            let mut own = bound.none();
            let right = asked_with(b, nothing(), &mut own, marks);
            let right = marks.make(right, |right, told| marked_as(right, b, told, |v| of_the_second(v, b)));
            bound.maybe.extend(own.fixed.into_iter().chain(own.maybe));
            let expression = says(tests, bound);
            GraphPattern::LeftJoin { left: Box::new(left), right: on_its_own(right), expression }
        }
        Op::Union(a, b, mark) => {
            let mut sides = [bound.for_each(), bound.for_each()];
            let [left, right] = [(a, 0), (b, 1)].map(|(op, number)| {
                Box::new(GraphPattern::Extend {
                    inner: Box::new(asked_with(op, nothing(), &mut sides[number], marks)),
                    variable: Variable::new_unchecked(mark),
                    expression: Expression::Literal(Literal::from(number as i64)),
                })
            });
            bound.bind_after(&sides);
            for_each(input, GraphPattern::Union { left, right })
        }
        Op::Filter(tests, inner) => {
            let inner = Box::new(asked_with(inner, input, bound, marks));
            match says(tests, bound) {
                Some(expr) => GraphPattern::Filter { expr, inner },
                None => *inner,
            }
        }
        Op::Assign(v, inner, said) => {
            let inner = Box::new(asked_with(inner, input, bound, marks));
            bound.fixed.insert(v.clone());
            match said {
                Some(said) => GraphPattern::Filter { expr: (**said).clone(), inner },
                None => *inner,
            }
        }
        Op::Extend(inner, v, _, given) => {
            let inner = Box::new(asked_with(inner, input, bound, marks));
            let expression = expression((**given).clone(), bound);
            bound.fixed.insert(v.clone());
            GraphPattern::Extend { inner, variable: Variable::new_unchecked(v), expression }
        }
        Op::Shown(vars, inner, Repeats::Dropped) => {
            let mut own = bound.for_each();
            let inner = Box::new(asked_with(inner, nothing(), &mut own, marks));
            bound.fixed.extend(own.fixed.intersection(vars).cloned());
            bound.maybe.extend(own.maybe.intersection(vars).cloned());
            let variables = vars.iter().map(Variable::new_unchecked).collect();
            // It drops a repeat of all that is known by then, and not of what it shows alone.
            let known = for_each(input, GraphPattern::Project { inner, variables });
            GraphPattern::Distinct { inner: Box::new(known) }
        }
        Op::Shown(_, inner, _) => asked_with(inner, input, bound, marks),
        Op::Minus(a, b, _) => {
            let left = Box::new(asked_with(a, input, bound, marks));
            GraphPattern::Minus { left, right: Box::new(asked_with(b, nothing(), &mut bound.none(), marks)) }
        }
        Op::Graph(name, inner) => {
            let name = match name {
                Name::Var(v) => {
                    bound.fixed.insert(v.clone());
                    NamedNodePattern::Variable(Variable::new_unchecked(v))
                }
                Name::Iri(iri) => NamedNodePattern::NamedNode(NamedNode::new_unchecked(iri)),
            };
            let mut own = bound.for_each();
            let inner = Box::new(asked_with(inner, nothing(), &mut own, marks));
            bound.fixed.extend(own.fixed);
            bound.maybe.extend(own.maybe);
            for_each(input, GraphPattern::Graph { name, inner })
        }
        Op::OneOf(..) => unreachable!("a filter for one of several nodes is asked as the filter it is"),
    }
}

/// The order the patterns of a block are asked in. Where it is another for each solution
/// before them, it is that of one without the variables that only some of them bind, which is
/// the one whose numbers the patterns give.
fn order(patterns: &[Triple], bound: &Bindings) -> Vec<usize> {
    let told = bound.told(&Op::Block(patterns.to_vec()), vars_of(patterns));
    let orders = told.and_then(|(_, choices)| orders_asked(patterns, &choices, bound));
    orders
        .map(|mut orders| orders.swap_remove(0))
        .or_else(|| in_order_asked(patterns, &Bindings { maybe: Vars::new(), ..bound.clone() }))
        .unwrap_or_else(|| (0..patterns.len()).collect())
}

/// `expression` with each pattern in it as it is asked for a solution that has what `bound` has.
fn expression(expression: Expression, bound: &Bindings) -> Expression {
    let given: Vars = bound.fixed.union(&bound.maybe).cloned().collect();
    scope::with_patterns(expression, &|pattern| each_block(bound.asked, pattern, &given))
}
