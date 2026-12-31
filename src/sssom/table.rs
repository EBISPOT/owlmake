//! The mappings of a set as a table: columns in an order of their own, and rows that
//! each have a cell for some of them.
//!
//! The set commands put tables together, and there a cell that is blank is not the same
//! as one that is not there. A row of a table with an `object_label` column and nothing
//! in it says that the label is blank; a row of a table without the column says nothing
//! of a label. Two rows that differ in that are two rows, though both are written with
//! nothing in the column.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::{invert_column_name, is_multivalued, is_negated, Mapping, MappingSet, NUMERIC_SLOTS, SLOT_ORDER};
use crate::emulation::Behaviour;

/// The predicates a pair of terms may be related by, the one that says the most first.
const PREDICATES_BY_STRENGTH: &[&str] = &[
    "owl:equivalentClass",
    "owl:equivalentProperty",
    "rdfs:subClassOf",
    "sssom:superClassOf",
    "rdfs:subPropertyOf",
    "owl:sameAs",
    "skos:exactMatch",
    "skos:closeMatch",
    "skos:broadMatch",
    "skos:narrowMatch",
    "oboInOwl:hasDbXref",
    "skos:relatedMatch",
    "rdfs:seeAlso",
];

/// Whether a column holds numbers, so that an empty cell of it is no cell.
fn is_numeric(column: &str) -> bool {
    NUMERIC_SLOTS.contains(&column)
}

/// The columns in the order the SSSOM schema declares their slots, and after them, as
/// they came, the ones it does not know.
fn in_schema_order(columns: &[String]) -> Vec<String> {
    let known = SLOT_ORDER.iter().filter(|slot| columns.iter().any(|c| c == *slot)).map(|slot| slot.to_string());
    let extensions = columns.iter().filter(|c| !SLOT_ORDER.contains(&c.as_str())).cloned();
    known.chain(extensions).collect()
}

/// Two cells of a column in the order rows are sorted by: a number as a number, and a
/// cell that is not there after every one that is.
fn by_cell(column: &str, a: &Mapping, b: &Mapping, descending: bool) -> Ordering {
    match (a.get(column), b.get(column)) {
        (Some(x), Some(y)) => {
            let numbers = is_numeric(column).then(|| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?))).flatten();
            let order = numbers.and_then(|(x, y)| x.partial_cmp(&y)).unwrap_or_else(|| x.cmp(y));
            if descending { order.reverse() } else { order }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn cell<'a>(row: &'a Mapping, column: &str) -> &'a str {
    row.get(column).map(String::as_str).unwrap_or("")
}

/// See the module's documentation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Mapping>,
}

impl Table {
    /// The table a set's mappings make: the columns some mapping has a value in, in the
    /// schema's order, and the rows sorted on each of them from the left.
    pub fn read(set: &MappingSet) -> Table {
        let given: BTreeSet<&String> =
            set.mappings.iter().flat_map(|m| m.iter().filter(|(_, v)| !v.is_empty()).map(|(k, _)| k)).collect();
        // Where the set does not list a column that a mapping has, it follows the ones it lists.
        let mut columns: Vec<String> = set.columns.iter().filter(|c| given.contains(c)).cloned().collect();
        columns.extend(given.iter().filter(|c| !set.columns.contains(c)).map(|c| c.to_string()));
        let mappings: Vec<Mapping> = set
            .mappings
            .iter()
            .map(|m| m.iter().map(|(column, value)| (column.clone(), as_kept(column, value))).collect())
            .collect();
        let mut table = Table::of(&in_schema_order(&columns), &mappings);
        table.sort_rows();
        table
    }

    /// The table of a set whose columns are in order: every row has a cell in each text
    /// column, blank where the mapping gives it no value, and in a column of numbers where
    /// it gives it one.
    pub fn of(columns: &[String], mappings: &[Mapping]) -> Table {
        let rows = mappings
            .iter()
            .map(|m| {
                let cell = |c: &String| match m.get(c).filter(|v| !v.is_empty()) {
                    Some(value) => Some((c.clone(), value.clone())),
                    None => (!is_numeric(c)).then(|| (c.clone(), String::new())),
                };
                columns.iter().filter_map(cell).collect()
            })
            .collect();
        Table { columns: columns.to_vec(), rows }
    }

    /// The same table with only the rows `keep` answers for.
    fn rows_where(&self, keep: impl Fn(&Mapping) -> bool) -> Table {
        Table { columns: self.columns.clone(), rows: self.rows.iter().filter(|row| keep(row)).cloned().collect() }
    }

    /// The rows of every table, one table after the other, under the columns of the first
    /// and then the ones each later table adds.
    pub fn together(tables: Vec<Table>) -> Table {
        let mut all = Table::default();
        for table in tables {
            for column in table.columns {
                if !all.columns.contains(&column) {
                    all.columns.push(column);
                }
            }
            all.rows.extend(table.rows);
        }
        all
    }

    /// Keep the first of the rows that have the same cells, leaving `but` out of the
    /// comparison.
    pub fn drop_duplicates(mut self, but: Option<&str>) -> Table {
        let mut seen = BTreeSet::new();
        self.rows.retain(|row| {
            let mut key = row.clone();
            if let Some(column) = but {
                key.remove(column);
            }
            seen.insert(key)
        });
        self
    }

    /// Put `value` in every row under `column`, a new last column.
    pub fn add_column(&mut self, column: &str, value: Option<&str>) {
        self.columns.push(column.to_string());
        if let Some(value) = value {
            for row in &mut self.rows {
                row.insert(column.to_string(), value.to_string());
            }
        }
    }

    /// Put `value` under `column` in every row that has nothing there.
    pub fn fill(&mut self, column: &str, value: Option<&str>) {
        let Some(value) = value.filter(|_| !self.rows.is_empty()) else { return };
        if !self.columns.iter().any(|c| c == column) {
            self.columns.push(column.to_string());
        }
        for row in self.rows.iter_mut().filter(|row| cell(row, column).is_empty()) {
            row.insert(column.to_string(), value.to_string());
        }
    }

    /// Sort the rows on every column, the leftmost first.
    pub fn sort_rows(&mut self) {
        let columns = std::mem::take(&mut self.columns);
        self.sort_by_columns(&columns, false);
        self.columns = columns;
    }

    /// Sort the rows on `columns`, the leftmost first.
    pub fn sort_by_columns<S: AsRef<str>>(&mut self, columns: &[S], descending: bool) {
        self.rows.sort_by(|a, b| {
            columns.iter().map(|c| by_cell(c.as_ref(), a, b, descending)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
        });
    }

    /// The table with the mappings turned round, as `sssom invert` turns them: the mapping
    /// from the object to the subject, with the predicate `inverse` gives for the predicate.
    /// A mapping with a predicate modifier has no inverse, nor has one whose predicate is
    /// not in `inverse`.
    ///
    /// With a `prefix`, the mappings turned are the ones whose object alone has it, so that
    /// every subject does. `with_the_rest` puts the result after the table's own rows;
    /// without it, the result is all there is.
    pub fn inverted(
        &self,
        prefix: Option<&str>,
        inverse: &BTreeMap<String, String>,
        restate_justification: bool,
        with_the_rest: bool,
    ) -> Table {
        let modified = |row: &Mapping| !cell(row, "predicate_modifier").is_empty();
        let has_inverse = |row: &Mapping| inverse.contains_key(cell(row, "predicate_id"));
        let has_prefix = |row: &Mapping, side: &str| {
            prefix.is_some_and(|p| cell(row, side).strip_prefix(p).is_some_and(|rest| rest.starts_with(':')))
        };
        let (subject, object) = (|r: &Mapping| has_prefix(r, "subject_id"), |r: &Mapping| has_prefix(r, "object_id"));
        let (as_they_are, to_turn, not_turned) = match prefix {
            Some(_) => (
                self.rows_where(|r| !modified(r) && subject(r) && !object(r)),
                self.rows_where(|r| !modified(r) && !subject(r) && object(r) && has_inverse(r)),
                self.rows_where(|_| false),
            ),
            None => (
                self.rows_where(|_| false),
                self.rows_where(|r| !modified(r) && has_inverse(r)),
                self.rows_where(|r| !modified(r) && !has_inverse(r)),
            ),
        };
        let turned_name = |c: &String| invert_column_name(c).map_or_else(|| c.clone(), str::to_string);
        let mut turned = Table {
            columns: in_schema_order(&to_turn.columns.iter().map(turned_name).collect::<Vec<_>>()),
            rows: to_turn.rows.iter().map(|row| row.iter().map(|(k, v)| (turned_name(k), v.clone())).collect()).collect(),
        };
        for row in &mut turned.rows {
            if let Some(predicate) = row.get_mut("predicate_id") {
                *predicate = inverse[predicate.as_str()].clone();
            }
            if restate_justification {
                row.insert("mapping_justification".to_string(), "semapv:MappingInversion".to_string());
            }
        }
        let result = if as_they_are.rows.is_empty() {
            Table::together(vec![turned, self.rows_where(modified), not_turned])
        } else {
            Table::together(vec![as_they_are, turned])
        };
        let result = result.drop_duplicates(None);
        if with_the_rest {
            Table::together(vec![self.clone(), result]).drop_duplicates(None)
        } else {
            result
        }
    }

    /// The table without its redundant mappings, as `sssom dedupe` leaves it. Of the
    /// mappings between two terms under one predicate, the ones with the highest confidence
    /// stay; of the ones with one confidence under several predicates, those under the
    /// predicate that says the most ([`PREDICATES_BY_STRENGTH`]). A mapping without a
    /// confidence stays, unless the table has no confidence at all: there every mapping
    /// counts as having the same. A mapping that denies a relation is another than the one
    /// that states it, and a stronger predicate says nothing of one that is denied: of those
    /// under one predicate, the ones with the highest confidence stay.
    pub fn without_redundant_rows(&self) -> Table {
        let has_confidence = self.columns.iter().any(|c| c == "confidence");
        let confidence = |row: &Mapping| -> Option<f64> {
            if has_confidence { row.get("confidence").and_then(|c| c.parse().ok()) } else { Some(0.0) }
        };
        let mut sorted = self.clone();
        let mut columns = self.columns.clone();
        columns.sort();
        sorted.sort_by_columns(&columns, true);

        let terms = |row: &Mapping| (cell(row, "subject_id").to_string(), cell(row, "object_id").to_string());
        let is_denial = |row: &Mapping| is_negated(row) && !Behaviour::NegationIsNoDifference.is_reproduced();
        let mapped = |row: &Mapping| (terms(row), cell(row, "predicate_id").to_string(), is_denial(row));
        let mut highest: BTreeMap<_, f64> = BTreeMap::new();
        for row in &sorted.rows {
            if let Some(c) = confidence(row) {
                let best = highest.entry(mapped(row)).or_insert(c);
                *best = best.max(c);
            }
        }
        let is_highest = |row: &Mapping| confidence(row).is_some_and(|c| c >= highest[&mapped(row)]);
        let left = Table::together(vec![sorted.rows_where(is_highest), sorted.rows_where(|r| confidence(r).is_none())])
            .drop_duplicates(None);

        // The mappings between two terms with one confidence, in the order of the terms and
        // then the confidence. A negated mapping does not make a second one.
        let group = |row: &Mapping| {
            confidence(row).filter(|_| !is_denial(row)).map(|c| {
                let (subject, object) = terms(row);
                (subject, object, OrderedNumber(c))
            })
        };
        let mut groups: BTreeMap<_, (usize, Vec<&Mapping>)> = BTreeMap::new();
        for row in &left.rows {
            if let Some(key) = group(row) {
                let (size, rows) = groups.entry(key).or_default();
                *size += usize::from(!is_negated(row));
                rows.push(row);
            }
        }
        groups.retain(|_, (size, _)| *size > 1);
        let single = left.rows_where(|row| !group(row).is_some_and(|key| groups.contains_key(&key)));
        // The last group's mappings come first.
        let mut parts: Vec<Table> = groups
            .values()
            .rev()
            .map(|(_, rows)| {
                let strongest =
                    PREDICATES_BY_STRENGTH.iter().find(|p| rows.iter().any(|row| cell(row, "predicate_id") == **p));
                let kept = rows.iter().filter(|row| strongest.is_none_or(|p| cell(row, "predicate_id") == *p));
                Table { columns: Vec::new(), rows: kept.map(|row| (*row).clone()).collect() }
            })
            .collect();
        parts.push(single);
        let mut result = Table::together(parts).drop_duplicates(None);
        result.columns = self.columns.clone();
        result
    }

    /// Give `set` this table's columns and rows.
    pub fn into_set(self, set: &mut MappingSet) {
        set.columns = self.columns;
        set.mappings = self.rows;
    }
}

/// A confidence as a key: numbers in their order.
#[derive(Clone, Copy, Debug)]
struct OrderedNumber(f64);
impl PartialEq for OrderedNumber {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for OrderedNumber {}
impl PartialOrd for OrderedNumber {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for OrderedNumber {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// A number as a table cell states it: the shortest decimal that reads back as the same
/// number, always with a point or an exponent (`1.0`, `0.9`, `1e-07`).
pub fn number_cell(number: f64) -> String {
    if !number.is_finite() {
        return number.to_string();
    }
    let scientific = format!("{number:e}");
    let (digits, power) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    if !(-4..16).contains(&power.parse::<i32>().unwrap_or(0)) {
        let (sign, power) = power.strip_prefix('-').map_or(('+', power), |p| ('-', p));
        return format!("{digits}e{sign}{power:0>2}");
    }
    let text = number.to_string();
    if text.contains('.') { text } else { text + ".0" }
}

/// A cell of `column` as it is kept once read: a number as [`number_cell`] states it, and
/// the values of a list without the blanks round them.
fn as_kept(column: &str, value: &str) -> String {
    if is_numeric(column) {
        if let Some(number) = value.trim().parse::<f64>().ok().filter(|n| n.is_finite()) {
            return number_cell(number);
        }
    } else if is_multivalued(column) && !value.contains('\\') {
        return value.split('|').map(str::trim).collect::<Vec<_>>().join("|");
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_stated_by_its_shortest_decimal() {
        for (number, cell) in [
            (1.0, "1.0"),
            (0.9, "0.9"),
            (0.0, "0.0"),
            (12.5, "12.5"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1.5e-7, "1.5e-07"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (-2.0, "-2.0"),
        ] {
            assert_eq!(number_cell(number), cell);
        }
    }

    #[test]
    fn a_blank_cell_and_no_cell_make_two_rows() {
        let table = |columns: &[&str], cells: &[(&str, &str)]| {
            Table::of(
                &columns.iter().map(|c| c.to_string()).collect::<Vec<_>>(),
                &[cells.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()],
            )
        };
        let with_label = table(&["subject_id", "subject_label"], &[("subject_id", "X:1")]);
        let without = table(&["subject_id"], &[("subject_id", "X:1")]);
        let both = Table::together(vec![without.clone(), with_label.clone(), without]).drop_duplicates(None);
        assert_eq!(both.columns, ["subject_id", "subject_label"]);
        assert_eq!(both.rows.len(), 2);
    }
}
