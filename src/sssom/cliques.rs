//! The cliques of a mapping set: the terms its mappings say are one, or put in a circle.
//!
//! A mapping leads from one term to another where its predicate says that the first is as
//! narrow as the second, and both ways where it says that they are the same. The terms that
//! lead to one another are a clique, and each mapping belongs to the clique of its subject.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{bail, Result};

use super::table::number_cell;
use super::Mapping;

fn cell<'a>(mapping: &'a Mapping, slot: &str) -> Option<&'a str> {
    mapping.get(slot).map(String::as_str).filter(|text| !text.is_empty())
}

/// The mappings of each clique, by their places among `mappings`: the clique of the most terms
/// first, and of as many the one that is closed first where the terms are gone through as the
/// mappings have them. A clique whose terms are the subject of no mapping has none.
pub fn cliques(mappings: &[Mapping]) -> Result<Vec<Vec<usize>>> {
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut leads: Vec<Vec<usize>> = Vec::new();
    for mapping in mappings {
        let (Some(subject), Some(object)) = (cell(mapping, "subject_id"), cell(mapping, "object_id")) else { continue };
        let ways = match cell(mapping, "predicate_id") {
            Some("owl:equivalentClass" | "skos:exactMatch" | "skos:closeMatch") => vec![(subject, object), (object, subject)],
            Some("rdfs:subClassOf" | "skos:broadMatch") => vec![(object, subject)],
            Some("skos:narrowMatch" | "sssom:superClassOf") => vec![(subject, object)],
            _ => continue,
        };
        for (from, to) in ways {
            let [from, to] = [from, to].map(|term| {
                *places.entry(term).or_insert_with(|| {
                    leads.push(Vec::new());
                    leads.len() - 1
                })
            });
            if !leads[from].contains(&to) {
                leads[from].push(to);
            }
        }
    }
    let mut components = components(&leads);
    components.sort_by_key(|terms| std::cmp::Reverse(terms.len()));
    let of_term: HashMap<usize, usize> =
        components.iter().enumerate().flat_map(|(clique, terms)| terms.iter().map(move |term| (*term, clique))).collect();
    let mut cliques = vec![Vec::new(); components.len()];
    for (i, mapping) in mappings.iter().enumerate() {
        let subject = cell(mapping, "subject_id").unwrap_or("");
        let Some(term) = places.get(subject) else {
            bail!("{subject} is in no clique: none of its mappings says that it is as broad, as narrow or the same as another term");
        };
        cliques[of_term[term]].push(i);
    }
    Ok(cliques)
}

/// The strongly connected components of a graph, each as it is closed.
fn components(leads: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut low: Vec<Option<usize>> = vec![None; leads.len()];
    let mut closed = vec![false; leads.len()];
    let (mut path, mut waiting) = (Vec::new(), Vec::new());
    let mut found = Vec::new();
    let mut count = 0;
    for source in 0..leads.len() {
        if low[source].is_some() {
            continue;
        }
        // Each node of the path with how many of its leads are followed, and what it was
        // numbered.
        count += 1;
        low[source] = Some(count);
        path.push((source, 0, count));
        while let Some((node, followed, number)) = path.last_mut() {
            let node = *node;
            if let Some(&next) = leads[node].get(*followed) {
                *followed += 1;
                match low[next] {
                    None => {
                        count += 1;
                        low[next] = Some(count);
                        path.push((next, 0, count));
                    }
                    Some(_) if !closed[next] => low[node] = low[node].min(low[next]),
                    Some(_) => {}
                }
                continue;
            }
            let is_first = low[node] == Some(*number);
            path.pop();
            if is_first {
                let mut terms = vec![node];
                while let Some(term) = waiting.pop_if(|term: &mut usize| low[*term] >= low[node]) {
                    terms.push(term);
                }
                terms.iter().for_each(|term| closed[*term] = true);
                found.push(terms);
            } else {
                waiting.push(node);
                if let Some((parent, ..)) = path.last() {
                    low[*parent] = low[*parent].min(low[node]);
                }
            }
        }
    }
    found
}

/// A value of a summary.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Text(String),
    Whole(usize),
    Number(f64),
    Is(bool),
}

/// What there is to say of each clique, in a table: its size, the confidence of its mappings,
/// and how many terms it has of each source.
pub struct Summary {
    columns: Vec<String>,
    rows: Vec<HashMap<String, Value>>,
}

/// The mean of some numbers, `None` where there are none.
fn mean(numbers: &[f64]) -> Option<f64> {
    (!numbers.is_empty()).then(|| numbers.iter().sum::<f64>() / numbers.len() as f64)
}

impl Summary {
    pub fn of(mappings: &[Mapping]) -> Result<Summary> {
        let mut summary = Summary { columns: Vec::new(), rows: Vec::new() };
        for clique in cliques(mappings)?.iter().filter(|clique| !clique.is_empty()) {
            summary.add(&clique.iter().map(|&i| &mappings[i]).collect::<Vec<_>>());
        }
        Ok(summary)
    }

    fn add(&mut self, mappings: &[&Mapping]) {
        let (mut members, mut labels, mut confidences) = (Vec::new(), Vec::new(), Vec::new());
        // The sources, with the terms of each, as they come.
        let mut source_of: Vec<(String, String)> = Vec::new();
        for mapping in mappings {
            for side in ["subject", "object"] {
                let term = cell(mapping, &format!("{side}_id")).unwrap_or("").to_string();
                let source = cell(mapping, &format!("{side}_source")).or(term.split(':').next()).unwrap_or("").to_string();
                match source_of.iter_mut().find(|(known, _)| *known == term) {
                    Some((_, of)) => *of = source,
                    None => source_of.push((term.clone(), source)),
                }
                let label = cell(mapping, &format!("{side}_label")).unwrap_or("None").to_string();
                for (all, one) in [(&mut members, term), (&mut labels, label)] {
                    if !all.contains(&one) {
                        all.push(one);
                    }
                }
            }
            confidences.extend(cell(mapping, "confidence").and_then(|text| text.parse::<f64>().ok()));
        }
        let mut sources: Vec<(String, Vec<String>)> = Vec::new();
        for (term, source) in source_of {
            match sources.iter_mut().find(|(known, _)| *known == source) {
                Some((_, terms)) => terms.push(term),
                None => sources.push((source, vec![term])),
            }
        }
        let members = members.join("|");
        let counts: Vec<usize> = sources.iter().map(|(_, terms)| terms.len()).collect();
        let (least, most) = (counts.iter().min().copied().unwrap_or(0), counts.iter().max().copied().unwrap_or(0));
        let conflated = counts.iter().filter(|count| **count > 1).count();
        let harmonic = counts.len() as f64 / counts.iter().map(|count| 1.0 / *count as f64).sum::<f64>();
        let mean_count = counts.iter().sum::<usize>() as f64 / counts.len() as f64;

        let number = |n: Option<f64>| n.map(Value::Number);
        let mut row: Vec<(String, Option<Value>)> = vec![
            ("id".into(), Some(Value::Text(format!("{:x}", <md5::Md5 as md5::Digest>::digest(members.as_bytes()))))),
            ("num_mappings".into(), Some(Value::Whole(mappings.len()))),
            ("num_members".into(), Some(Value::Whole(members.split('|').count()))),
            ("members".into(), Some(Value::Text(members))),
            ("members_labels".into(), Some(Value::Text(labels.join("|")))),
            ("max_confidence".into(), number(confidences.iter().copied().reduce(f64::max))),
            ("min_confidence".into(), number(confidences.iter().copied().reduce(f64::min))),
            ("avg_confidence".into(), number(mean(&confidences))),
            ("sources".into(), Some(Value::Text(sources.iter().map(|(source, _)| source.as_str()).collect::<Vec<_>>().join("|")))),
            ("num_sources".into(), Some(Value::Whole(sources.len()))),
        ];
        row.extend(sources.iter().map(|(source, terms)| (source.clone(), Some(Value::Text(terms.join("|"))))));
        for (source, terms) in &sources {
            row.push((format!("{source}_count"), Some(Value::Whole(terms.len()))));
            row.push((format!("{source}_conflated"), Some(Value::Is(terms.len() > 1))));
        }
        row.extend([
            ("is_conflated".to_string(), Some(Value::Is(conflated > 0))),
            ("is_all_conflated".into(), Some(Value::Is(conflated == sources.len()))),
            ("total_conflated".into(), Some(Value::Whole(conflated))),
            ("proportion_conflated".into(), Some(Value::Number(conflated as f64 / sources.len() as f64))),
            ("conflation_score".into(), Some(Value::Number((least - 1) as f64 * sources.len() as f64 + (harmonic - 1.0)))),
            ("members_count".into(), Some(Value::Whole(counts.iter().sum()))),
            ("min_count_by_source".into(), Some(Value::Whole(least))),
            ("max_count_by_source".into(), Some(Value::Whole(most))),
            (
                "avg_count_by_source".into(),
                Some(if mean_count.fract() == 0.0 { Value::Whole(mean_count as usize) } else { Value::Number(mean_count) }),
            ),
            ("harmonic_mean_count_by_source".into(), Some(Value::Number(harmonic))),
        ]);
        for (column, _) in &row {
            if !self.columns.contains(column) {
                self.columns.push(column.clone());
            }
        }
        self.rows.push(row.into_iter().filter_map(|(column, value)| Some((column, value?))).collect());
    }

    /// Whether the numbers of a column are written with a point: one of them has a fraction, or
    /// some clique has none.
    fn has_point(&self, column: &str) -> bool {
        self.rows.iter().any(|row| matches!(row.get(column), None | Some(Value::Number(_))))
    }

    /// The table, with the number of each row ahead of it.
    pub fn text(&self) -> String {
        let mut out = format!("\t{}\n", self.columns.join("\t"));
        for (i, row) in self.rows.iter().enumerate() {
            let cells = self.columns.iter().map(|column| match row.get(column) {
                None => String::new(),
                Some(Value::Text(text)) => text.clone(),
                Some(Value::Whole(n)) if self.has_point(column) => number_cell(*n as f64),
                Some(Value::Whole(n)) => n.to_string(),
                Some(Value::Number(n)) => number_cell(*n),
                Some(Value::Is(is)) => if *is { "True" } else { "False" }.to_string(),
            });
            out.push_str(&format!("{i}\t{}\n", cells.collect::<Vec<_>>().join("\t")));
        }
        out
    }

    /// Each column of numbers with how many it has, their mean, standard deviation, extremes and
    /// quartiles.
    pub fn statistics(&self) -> String {
        let mut out = "\tcount\tmean\tstd\tmin\t25%\t50%\t75%\tmax\n".to_string();
        for column in &self.columns {
            let mut numbers: Vec<f64> = self
                .rows
                .iter()
                .filter_map(|row| match row.get(column)? {
                    Value::Whole(n) => Some(*n as f64),
                    Value::Number(n) => Some(*n),
                    _ => None,
                })
                .collect();
            let Some(mean) = mean(&numbers) else { continue };
            numbers.sort_by(f64::total_cmp);
            let last = numbers.len() - 1;
            let squares = numbers.iter().map(|n| (n - mean).powi(2)).sum::<f64>();
            let deviation = if last == 0 { String::new() } else { number_cell((squares / last as f64).sqrt()) };
            let at = |part: f64| {
                let place = part * last as f64;
                let (below, above) = (numbers[place.floor() as usize], numbers[place.ceil() as usize]);
                number_cell(below + (above - below) * place.fract())
            };
            let quartiles = [0.0, 0.25, 0.5, 0.75, 1.0].map(at).join("\t");
            out.push_str(&format!("{column}\t{}\t{}\t{deviation}\t{quartiles}\n", number_cell(numbers.len() as f64), number_cell(mean)));
        }
        out
    }
}

/// How likely each mapping makes it that its subject is narrower than its object, broader, the
/// same or another thing: the highest confidence of the mappings between two terms under one
/// predicate for what that says, and `inverse` of what is left for its opposite.
pub fn probabilities(mappings: &[Mapping], inverse: f64, default: Option<f64>) -> Result<String> {
    let mut confidences: BTreeMap<[&str; 3], Option<f64>> = BTreeMap::new();
    for mapping in mappings {
        let stated = cell(mapping, "confidence").and_then(|text| text.parse::<f64>().ok()).or(default);
        let [subject, predicate, object] = ["subject_id", "predicate_id", "object_id"].map(|slot| cell(mapping, slot).unwrap_or(""));
        let highest = confidences.entry([subject, predicate, object]).or_default();
        *highest = [*highest, stated].into_iter().flatten().reduce(f64::max);
    }
    if confidences.values().all(Option::is_none) && !confidences.is_empty() {
        bail!("no mapping has a confidence; --default-confidence gives one to each that has none");
    }
    let mut out = String::new();
    for ([subject, predicate, object], confidence) in confidences {
        let says = confidence.unwrap_or(f64::NAN);
        let opposite = (1.0 - says) * inverse;
        let rest = (1.0 - (says + opposite)) / 2.0;
        let parts = match predicate {
            "rdfs:subClassOf" | "skos:broadMatch" => [says, opposite, rest, rest],
            "skos:narrowMatch" => [opposite, says, rest, rest],
            "owl:equivalentClass" | "skos:exactMatch" | "skos:closeMatch" | "oboInOwl:hasDbXref" | "skos:relatedMatch" => {
                [rest, rest, says, opposite]
            }
            "owl:differentFrom" => [rest, rest, opposite, says],
            _ => bail!("Unhandled predicate: {predicate}"),
        };
        let parts = parts.map(|part| if part.is_nan() { "nan".to_string() } else { number_cell(part) });
        out.push_str(&format!("{subject}\t{object}\t{}\n", parts.join("\t")));
    }
    Ok(out)
}

/// How many mappings have each value of one slot with each of another.
pub struct Counts {
    pub rows: Vec<String>,
    pub columns: Vec<String>,
    counts: BTreeMap<(String, String), usize>,
}

impl Counts {
    pub fn of(mappings: &[Mapping], by_row: &str, by_column: &str) -> Result<Counts> {
        for slot in [by_row, by_column] {
            if !mappings.iter().any(|mapping| mapping.contains_key(slot)) {
                bail!("no mapping has a {slot}");
            }
        }
        let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
        for mapping in mappings.iter().filter(|mapping| cell(mapping, "predicate_id") != Some("noMatch")) {
            if let (Some(row), Some(column)) = (mapping.get(by_row), mapping.get(by_column)) {
                *counts.entry((row.clone(), column.clone())).or_default() += 1;
            }
        }
        let values = |of: fn(&(String, String)) -> &String| counts.keys().map(of).cloned().collect::<BTreeSet<_>>().into_iter().collect();
        Ok(Counts { rows: values(|(row, _)| row), columns: values(|(_, column)| column), counts })
    }

    pub fn count(&self, row: &str, column: &str) -> usize {
        self.counts.get(&(row.to_string(), column.to_string())).copied().unwrap_or(0)
    }

    /// How many there would be if the one slot said nothing of the other.
    pub fn expected(&self, row: &str, column: &str) -> f64 {
        let of_row: usize = self.columns.iter().map(|column| self.count(row, column)).sum();
        let of_column: usize = self.rows.iter().map(|row| self.count(row, column)).sum();
        of_row as f64 * of_column as f64 / self.counts.values().sum::<usize>() as f64
    }

    /// The table of what `of` gives for each pair, named by the slot of its rows.
    pub fn table(&self, name: &str, of: impl Fn(&str, &str) -> String) -> String {
        let mut out = format!("{name}\t{}\n", self.columns.join("\t"));
        for row in &self.rows {
            let cells: Vec<String> = self.columns.iter().map(|column| of(row, column)).collect();
            out.push_str(&format!("{row}\t{}\n", cells.join("\t")));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_that_lead_to_one_another_are_a_clique() {
        let mapping = |subject: &str, predicate: &str, object: &str| {
            [("subject_id", subject), ("predicate_id", predicate), ("object_id", object)]
                .into_iter()
                .map(|(slot, value)| (slot.to_string(), value.to_string()))
                .collect::<Mapping>()
        };
        // A circle of three through `broader`, a pair, and a term nothing leads back to.
        let mappings = [
            mapping("X:1", "skos:exactMatch", "Y:1"),
            mapping("X:2", "skos:broadMatch", "Y:2"),
            mapping("Y:2", "rdfs:subClassOf", "Z:2"),
            mapping("Z:2", "skos:broadMatch", "X:2"),
            mapping("X:3", "skos:narrowMatch", "Y:1"),
        ];
        let all = cliques(&mappings).unwrap();
        assert_eq!(all, [vec![1, 2, 3], vec![0], vec![4]]);
        let other = [mapping("X:1", "rdfs:seeAlso", "Y:1")];
        assert!(cliques(&other).unwrap_err().to_string().contains("X:1 is in no clique"));
    }
}
