//! The order a query that groups gives its rows in.
//!
//! The groups are put in a hash table keyed by the values the solutions of a group
//! share, in the order they are first reached in, and are read back out of it
//! ([`crate::hash_table`]). The table holds every group, those a `HAVING` leaves out
//! among them. A `VALUES` after the query looks its rows up among them, one after
//! another. The query's `DISTINCT`, `OFFSET` and `LIMIT` are of the rows in that order.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, Result};
use oxigraph::model::{Term, Variable};
use spargebra::algebra::{AggregateExpression, GraphPattern};

use super::order::{grouped, mentioned, number_rows, Asked, Grouped, Ordered};
use super::{
    every_row, jena_order as jo, literal_value_hash, modifiers_of, own_group, term_to_tsv, Answer, OwnGroup,
    QueryTable, Queryable, SolutionModifiers,
};

/// The answer to a `SELECT` that groups. `None` for a query of another kind.
pub(crate) fn groups(q: &Queryable, sparql: &str) -> Result<Option<QueryTable>> {
    let Some(asked) = Asked::of(q, sparql)? else { return Ok(None) };
    let modifiers = modifiers_of(&asked.pattern);
    if !modifiers.groups {
        return Ok(None);
    }
    let (rows, _) = answer(&asked, &modifiers)?;
    Ok(Some(rows.table()))
}

/// The answer to `asked`, which groups, and whether its rows are in order. They are not
/// where a value that is grouped on has no reproducible hash.
pub(super) fn answer(asked: &Asked, modifiers: &SolutionModifiers) -> Result<(Ordered, bool)> {
    // What a group puts together follows the order of its solutions, and so does
    // which of them there are.
    let ordered = modifiers.accumulates || modifiers.cut_inside;
    let in_order = if ordered { grouped(asked).ok().flatten() } else { None };
    if !modifiers.sorts {
        if let Some(rows) = by_slot(asked, modifiers, in_order.as_ref())? {
            return Ok((rows, true));
        }
    }
    let rows = answered(asked, in_order.map_or_else(|| asked.pattern.clone(), |g| g.whole()))?;
    let in_order = modifiers.sorts || rows.rows.len() < 2;
    Ok((rows, in_order))
}

/// The solutions of `pattern` where the query has its own.
pub(super) fn answered(asked: &Asked, pattern: GraphPattern) -> Result<Ordered> {
    match asked.q.answer(asked.sparql, |_| pattern)? {
        Answer::Solutions(rows) => Ok(rows),
        _ => bail!("SELECT query expected"),
    }
}

/// The groups of a query: its rows, and what each of them is a group of.
struct Groups {
    /// How many columns are the query's own. Those after them are the variables it groups
    /// on and does not show.
    own: usize,
    columns: Vec<String>,
    rows: Vec<Vec<Option<Term>>>,
    /// The column of each variable it groups on, and the name the table of groups has for
    /// it.
    cols: Vec<usize>,
    names: Vec<String>,
    /// The values each group shares, those of the groups left out among them, where the
    /// query leaves any out.
    all: Option<Vec<Vec<Option<Term>>>>,
}

/// The groups of `pattern`, the query's own or one over solutions in order.
fn groups_of(asked: &Asked, modifiers: &SolutionModifiers, pattern: GraphPattern) -> Result<Option<Groups>> {
    let mut every = every_row(pattern);
    let GraphPattern::Project { inner, variables } = &mut every else { return Ok(None) };
    let own = variables.len();
    let Some(group) = own_group(inner) else { return Ok(None) };
    let names = key_names(asked, inner, &group);
    let keys = group.keys.to_vec();
    let count = modifiers.filters_groups.then(|| GraphPattern::Project {
        inner: Box::new(GraphPattern::Group {
            inner: Box::new(group.solutions.clone()),
            variables: keys.clone(),
            aggregates: Vec::new(),
        }),
        variables: keys.clone(),
    });
    variables.extend(keys.iter().filter(|k| !variables.contains(k)).cloned().collect::<Vec<_>>());
    if number_values(inner) {
        variables.push(Variable::new_unchecked(VALUES_ROW));
    }
    if modifiers.reduced && variables.len() > own {
        return Ok(None);
    }
    let Ordered { columns, rows } = answered(asked, every)?;
    let cols: Vec<usize> = keys.iter().filter_map(|k| columns.iter().position(|c| c == k.as_str())).collect();
    if cols.len() < keys.len() {
        return Ok(None);
    }
    let all = count.map(|every_group| answered(asked, every_group)).transpose()?.map(|found| found.rows);
    Ok(Some(Groups { own, columns, rows, cols, names, all }))
}

/// The rows of the query, whose solutions in order are those of `in_order`, as the table of
/// groups hands them back.
fn by_slot(asked: &Asked, modifiers: &SolutionModifiers, in_order: Option<&Grouped>) -> Result<Option<Ordered>> {
    let lots = in_order.map_or_else(|| vec![None], |g| g.lots().into_iter().map(|lot| Some((g, lot))).collect());
    let mut found: Option<Groups> = None;
    for lot in lots {
        let pattern = lot.map_or_else(|| asked.pattern.clone(), |(g, places)| g.over(&places));
        let Some(more) = groups_of(asked, modifiers, pattern)? else { return Ok(None) };
        match &mut found {
            None => found = Some(more),
            Some(found) => {
                found.rows.extend(more.rows);
                found.all.iter_mut().zip(more.all).for_each(|(all, more)| all.extend(more));
            }
        }
    }
    let Some(Groups { own, mut columns, rows, cols, names, all }) = found else { return Ok(None) };

    // The values each group shares, in the order of `keys`: of every group, and of the
    // group of each row.
    let own_keys: Vec<Vec<Option<Term>>> =
        rows.iter().map(|row| cols.iter().map(|&c| row[c].clone()).collect()).collect();
    let mut groups = match all {
        Some(all) => all,
        None => {
            let mut seen = HashSet::new();
            own_keys.iter().filter(|key| seen.insert(*key)).cloned().collect()
        }
    };
    let hash = |key: &Vec<Option<Term>>| -> Option<i32> {
        // An unbound value is not in the key at all.
        let bound = names.iter().zip(key).filter_map(|(name, term)| Some((name.as_str(), term.as_ref()?)));
        let entries: Option<Vec<(&str, i32)>> = bound.map(|(name, term)| Some((name, term_hash(term)?))).collect();
        Some(jo::binding_hash(&entries?))
    };
    let Some(mut hashes) = groups.iter().map(hash).collect::<Option<Vec<i32>>>() else { return Ok(None) };

    // The order the groups are first reached in is only worth its cost when a slot
    // is shared.
    let slots = crate::owlapi_hash::java_hashset_capacity(groups.len());
    let mut seen = HashSet::new();
    if hashes.iter().any(|h| !seen.insert(jo::group_slot(*h, slots))) {
        let scanned = if in_order.is_none() { grouped(asked).ok().flatten() } else { None };
        if let Some(reached) = in_order.or(scanned.as_ref()).map(|g| &g.first_reached) {
            groups.sort_by_cached_key(|key| {
                let key: Vec<String> = key.iter().map(|t| t.as_ref().map(term_to_tsv).unwrap_or_default()).collect();
                reached.get(&key).copied().unwrap_or(usize::MAX)
            });
            hashes = groups.iter().filter_map(hash).collect();
        }
    }
    let place: HashMap<&Vec<Option<Term>>, usize> =
        jo::map_order(&hashes).into_iter().enumerate().map(|(place, group)| (&groups[group], place)).collect();
    let values = columns.iter().position(|c| c == VALUES_ROW);
    let values_row = |row: &[Option<Term>]| -> Option<usize> {
        match row[values?].as_ref()? {
            Term::Literal(number) => number.value().parse().ok(),
            _ => None,
        }
    };
    let mut placed: Vec<(Option<usize>, Vec<Option<Term>>)> =
        own_keys.iter().map(|key| place.get(key).copied()).zip(rows).collect();
    placed.sort_by_cached_key(|(place, row)| (values_row(row), *place));

    // Back to the query's own columns, and to the rows it keeps.
    columns.truncate(own);
    let mut seen = HashSet::new();
    let rows = placed
        .into_iter()
        .map(|(_, mut row)| {
            row.truncate(own);
            row
        })
        .filter(|row| !modifiers.distinct || seen.insert(row.clone()))
        .skip(modifiers.offset)
        .take(modifiers.limit.unwrap_or(usize::MAX))
        .collect();
    Ok(Some(Ordered { columns, rows }))
}

/// The variable that numbers the rows of a `VALUES` after the query.
const VALUES_ROW: &str = "_values_row";

/// Number the rows of the `VALUES` after a query, in the pattern its projection
/// reads. False where it has none.
fn number_values(read: &mut GraphPattern) -> bool {
    match read {
        GraphPattern::Extend { inner, .. } | GraphPattern::Filter { inner, .. } => number_values(inner),
        GraphPattern::Join { right, .. } => match &mut **right {
            GraphPattern::Values { variables, bindings } => {
                number_rows(variables, bindings, VALUES_ROW);
                true
            }
            _ => false,
        },
        _ => false,
    }
}

/// The names the table of groups has for the variables of a `GROUP BY`, which
/// `read` gives to the projection. A key without a name of its own is numbered
/// after the aggregates the `SELECT` works out: `.2`.
fn key_names(asked: &Asked, mut read: &GraphPattern, group: &OwnGroup) -> Vec<String> {
    let mut shown = HashSet::new();
    while let GraphPattern::Extend { inner, expression, .. } = read {
        shown.extend(mentioned(expression));
        read = inner;
    }
    let is_shown = |(v, _): &&(Variable, AggregateExpression)| shown.contains(v.as_str());
    let mut next = group.aggregates.iter().filter(is_shown).count();
    let own_name = |v: &Variable| {
        if asked.writes(v) {
            return v.as_str().to_string();
        }
        next += 1;
        format!(".{}", next - 1)
    };
    group.keys.iter().map(own_name).map(|name| asked.scoped(name)).collect()
}

/// The hash of a node, or of a literal by its value ([`literal_value_hash`]).
fn term_hash(term: &Term) -> Option<i32> {
    match term {
        Term::NamedNode(n) => Some(jo::node_hash(n.as_str().strip_prefix("_:").unwrap_or(n.as_str()))),
        Term::BlankNode(b) => Some(jo::node_hash(b.as_str())),
        Term::Literal(l) => literal_value_hash(l.value(), l.datatype().as_str(), l.language().is_some()),
        #[allow(unreachable_patterns)]
        _ => None,
    }
}
