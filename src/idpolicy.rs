//! OBO **ID-policy** files (`<ont>-idranges.owl`) — read and check.
//!
//! An OBO repository declares its numeric ID space in one of these files: the IRI
//! stem and digit width new IDs are minted with, and which block of numbers is
//! allocated to whom. The repository's QC checks that file, because a policy with
//! overlapping ranges lets two curators mint the same ID and nothing downstream
//! notices. `om validate-id-ranges` (`src/cmd/validate_id_ranges.rs`) is a thin
//! wrapper over this module, and `om mint` reads the same ranges to find the one
//! it mints from.
//!
//! The file is an ontology, in Manchester syntax in every repository that has
//! one, and it is read as any other is. Its annotations say `idsfor`, `idprefix`
//! and `iddigits`, and each range is a datatype — `Datatype: idrange:N` — with an
//! `allocatedto:` annotation and a definition that restricts `xsd:integer` to the
//! range's numbers. Those four annotation properties are known by their IRIs, so
//! a file may name them with any prefix.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use horned_owl::model::{
    Annotation, AnnotationSubject, AnnotationValue, Component, DataRange, Literal, RcStr,
};
use horned_owl::vocab::Facet;

use crate::io;
use crate::io::entities::{self, Kind};
use crate::model::Model;

const IDDIGITS: &str = "http://purl.obolibrary.org/obo/IAO_0000596";
const ALLOCATEDTO: &str = "http://purl.obolibrary.org/obo/IAO_0000597";
const IDSFOR: &str = "http://purl.obolibrary.org/obo/IAO_0000598";
const IDPREFIX: &str = "http://purl.obolibrary.org/obo/IAO_0000599";
const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";

/// The digits of an ID in a policy that states no `iddigits`.
const DEFAULT_DIGITS: u32 = 7;

/// One allocated ID range: a datatype with an owner and a restriction of
/// `xsd:integer`. The bounds are INCLUSIVE — `< 2000` ends at 1999.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdRange {
    /// The local part of the datatype's name (`idrange:7` → `7`).
    pub id: String,
    /// The `allocatedto:` text — the range's owner, and the name `om mint`
    /// selects a range by.
    pub owner: String,
    pub low: i64,
    pub high: i64,
    /// 1-based line of the `Datatype:` frame, for diagnostics; 0 in a file that
    /// is not in Manchester syntax.
    pub line: usize,
}

/// Something to say about a policy, and the line it is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    /// 1-based source line; 0 when the finding concerns the file as a whole.
    pub line: usize,
    pub message: String,
}

impl Finding {
    /// `path:line: message` — the `file:line:` prefix editors and CI logs parse.
    pub fn render(&self, path: &Path) -> String {
        if self.line == 0 {
            format!("{}: {}", path.display(), self.message)
        } else {
            format!("{}:{}: {}", path.display(), self.line, self.message)
        }
    }
}

/// A policy file as read and checked.
///
/// The file is a policy when:
///
/// 1. every entity it uses is declared in it, where it is in Manchester syntax:
///    a name's kind is read from its declaration there;
/// 2. its ontology IRI ends in `/<name>-idranges.owl`;
/// 3. the ontology carries `idsfor` and `idprefix`, and an `iddigits` it states is
///    a number from 1 to 9;
/// 4. every datatype with an owner is named by a number, after the last `/` of
///    its IRI, and no number names two ranges;
/// 5. every range ends after it begins and fits the ID space's digits, and no two
///    ranges overlap.
///
/// A datatype that has an owner and no range, or the reverse, allocates nothing.
/// That is not an error, and [`IdPolicy::notes`] names it.
#[derive(Debug)]
pub struct IdPolicy {
    /// `idsfor` — what the policy allocates for (e.g. `OBA`).
    pub idsfor: Option<String>,
    /// `idprefix` — the IRI stem new IDs are minted under.
    pub idprefix: Option<String>,
    /// The width of the numeric ID space, so the largest local ID is
    /// `10^iddigits - 1`.
    pub iddigits: u32,
    /// The ranges, in file order.
    pub ranges: Vec<IdRange>,
    /// Why the file is no policy, in source order; empty for one that is.
    pub violations: Vec<Finding>,
    /// The datatypes that look like ranges and allocate nothing.
    pub notes: Vec<Finding>,
}

/// Read and check the policy file at `path`, as Manchester syntax or as what the
/// file is.
pub fn read(path: &Path, manchester: bool) -> Result<IdPolicy> {
    let bytes = std::fs::read(path).with_context(|| format!("reading ID-ranges file {}", path.display()))?;
    let format = match manchester {
        true => io::Format::Manchester,
        false => io::document_format(path, &bytes)?,
    };
    let mut model = io::load_from(&bytes[..], format).with_context(|| format!("parsing {}", path.display()))?;
    crate::cmd::read_imports(&mut model, Some(path), None, &Default::default())?;
    let text = (format == io::Format::Manchester).then(|| String::from_utf8_lossy(&bytes));
    Ok(policy(&model, text.as_deref()))
}

/// Every entity `model` uses in a position only its kind can have and does not
/// declare as that kind, one sentence for each. A named individual needs no
/// declaration, and neither does an entity of the OWL, RDF, RDFS and XSD
/// vocabularies.
fn undeclared_entities(model: &Model) -> Vec<String> {
    let declared = entities::declared(model);
    let undeclared = entities::signature(model).into_iter().filter(|e| !declared.contains(e));
    undeclared
        .filter(|(_, iri)| !crate::profile::is_reserved(iri))
        .filter_map(|(kind, iri)| {
            let kind = match kind {
                Kind::Class => "class",
                Kind::ObjectProperty => "object property",
                Kind::DataProperty => "data property",
                Kind::AnnotationProperty => "annotation property",
                Kind::Datatype => "datatype",
                Kind::NamedIndividual => return None,
            };
            Some(format!("Use of undeclared {kind}: {iri}"))
        })
        .collect()
}

/// The policy `model` states. `text` is the document, where it is Manchester
/// syntax.
fn policy(model: &Model, text: Option<&str>) -> IdPolicy {
    let mut found = Vec::new();
    let mut whole = |message: String| found.push(Finding { line: 0, message });

    if text.is_some() {
        undeclared_entities(model).into_iter().for_each(&mut whole);
    }
    let name = model.ont.iter().find_map(|ac| match &ac.component {
        Component::OntologyID(id) => id.iri.as_ref().map(|i| i.to_string()),
        _ => None,
    });
    match &name {
        None => whole("the ontology has no IRI".into()),
        Some(iri) if !iri.rsplit_once('/').is_some_and(|(_, file)| file.ends_with("-idranges.owl")) => {
            whole(format!("the ontology is <{iri}>, and a policy's IRI ends in `/<name>-idranges.owl`"));
        }
        Some(_) => {}
    }

    let header = |property: &str| {
        let values = model.ont.iter().filter_map(|ac| match &ac.component {
            Component::OntologyAnnotation(a) if &*a.0.ap.0 == property => text_of(&a.0),
            _ => None,
        });
        values.max()
    };
    let (idsfor, idprefix) = (header(IDSFOR), header(IDPREFIX));
    for (name, value) in [("idsfor", &idsfor), ("idprefix", &idprefix)] {
        if value.is_none() {
            whole(format!("the ontology has no `{name}` annotation with a text value"));
        }
    }
    let iddigits = match header(IDDIGITS).map(|digits| (digits.parse::<i32>(), digits)) {
        None => DEFAULT_DIGITS,
        Some((Ok(n @ 1..=9), _)) => n as u32,
        Some((_, digits)) => {
            whole(format!("`iddigits` is `{digits}`, and an ID has 1 to 9 digits"));
            DEFAULT_DIGITS
        }
    };

    let (ranges, notes) = ranges(model, text, iddigits, &mut found);
    found.sort();
    IdPolicy { idsfor, idprefix, iddigits, ranges, violations: found, notes }
}

/// The ranges `model` allocates, in file order, and the datatypes that look like
/// ranges and allocate nothing. What is wrong with a range goes to `found`.
fn ranges(
    model: &Model,
    text: Option<&str>,
    iddigits: u32,
    found: &mut Vec<Finding>,
) -> (Vec<IdRange>, Vec<Finding>) {
    let lines = text.map_or_else(HashMap::new, |text| io::manchester::datatype_lines(text, &model.prefixes));
    let line = |iri: &str| lines.get(iri).copied().unwrap_or(0);
    let mut owners: BTreeMap<String, String> = BTreeMap::new();
    let mut definitions: BTreeMap<String, BTreeSet<&DataRange<RcStr>>> = BTreeMap::new();
    let datatypes: BTreeSet<&str> = model.ont.iter().filter_map(|ac| match &ac.component {
        Component::DeclareDatatype(d) => Some(&*d.0 .0),
        _ => None,
    }).collect();
    for ac in model.ont.iter() {
        match &ac.component {
            Component::AnnotationAssertion(a) if &*a.ann.ap.0 == ALLOCATEDTO => {
                let AnnotationSubject::IRI(iri) = &a.subject else { continue };
                if let Some(owner) = text_of(&a.ann).filter(|_| datatypes.contains(&**iri)) {
                    let held = owners.entry(iri.to_string()).or_default();
                    *held = owner.max(std::mem::take(held));
                }
            }
            Component::DatatypeDefinition(d) => {
                definitions.entry(d.kind.0.to_string()).or_default().insert(&d.range);
            }
            _ => {}
        }
    }

    let mut notes = Vec::new();
    for (iri, held) in &definitions {
        if number(iri).is_some() && !owners.contains_key(iri) && held.iter().any(|r| bounds(r).is_ok_and(|b| b.is_some())) {
            let message = format!("<{iri}> has no `allocatedto` annotation, so it allocates nothing");
            notes.push(Finding { line: line(iri), message });
        }
    }

    let mut ranges: Vec<IdRange> = Vec::new();
    for (iri, owner) in owners {
        let line = line(&iri);
        let mut wrong = |message: String| found.push(Finding { line, message });
        let Some(n) = number(&iri) else {
            wrong(format!("<{iri}> has an owner, and a range is named by a number after its IRI's last `/`"));
            continue;
        };
        let mut allocates = false;
        for definition in definitions.remove(&iri).unwrap_or_default() {
            let (low, high) = match bounds(definition) {
                Ok(Some(bounds)) => bounds,
                Ok(None) => continue,
                Err(text) => {
                    allocates = true;
                    wrong(format!("range {n} ({owner}) has the bound `{text}`, which is no whole number an ID can have"));
                    continue;
                }
            };
            allocates = true;
            let max = 10i64.pow(iddigits) - 1;
            match high {
                None => wrong(format!("range {n} ({owner}) begins at {low} and has no end")),
                Some(high) if high < low => {
                    wrong(format!("range {n} ({owner}) begins at {low} and ends at {high}"));
                }
                Some(high) if high > max => wrong(format!(
                    "range {n} ({owner}) ends at {high}, outside the {iddigits}-digit ID space (max {max})"
                )),
                Some(high) => {
                    let id = iri.rsplit('/').next().unwrap_or_default().to_string();
                    ranges.push(IdRange { id, owner: owner.clone(), low, high, line });
                }
            }
        }
        if !allocates {
            let message =
                format!("range {n} ({owner}) has no restriction of xsd:integer from 0 or more, so it allocates nothing");
            notes.push(Finding { line, message });
        }
    }
    ranges.sort_by_key(|r| (r.line, r.low, r.high));

    for (i, b) in ranges.iter().enumerate() {
        for a in &ranges[..i] {
            let at = if a.line == 0 { String::new() } else { format!(" at line {}", a.line) };
            if a.id.parse::<i32>() == b.id.parse::<i32>() {
                let message = match a.line == b.line {
                    true => format!("range {} ({}) has two definitions", b.id, b.owner),
                    false => format!("range {} ({}) has the number of range {} ({}){at}", b.id, b.owner, a.id, a.owner),
                };
                found.push(Finding { line: b.line, message });
            } else if a.low <= b.high && b.low <= a.high {
                let message = format!(
                    "range {} ({}) [{}..{}] overlaps range {} ({}) [{}..{}]{at}",
                    b.id, b.owner, b.low, b.high, a.id, a.owner, a.low, a.high
                );
                found.push(Finding { line: b.line, message });
            }
        }
    }
    notes.sort();
    (ranges, notes)
}

/// What [`overlap`] reads of one definition of a datatype: the least and the greatest
/// number its restriction names, each 0 where it names none.
struct Interval {
    iri: String,
    min: i32,
    max: i32,
}

impl std::fmt::Display for Interval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Facet{{<{}>}}[min:{} max:{}]", self.iri, self.min, self.max)
    }
}

/// The one question a repository's `validate_id_ranges.sc` asks of the policy file at
/// `path`: whether the restrictions of two of its datatypes have a number in common.
/// Each definition is told to `tested` before it is held against the ones before it, and
/// the first that overlaps one of those is the error. Nothing else about the file is
/// looked at: neither who a range is allocated to, nor whether it has an end. A
/// Manchester document that uses a name it does not declare is not read, as for [`read`].
pub fn overlap(path: &Path, tested: &mut dyn FnMut(&str)) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("reading ID-ranges file {}", path.display()))?;
    let format = io::document_format(path, &bytes)?;
    let mut model = io::load_from(&bytes[..], format).with_context(|| format!("parsing {}", path.display()))?;
    let mut intervals: Vec<Interval> = Vec::new();
    let mut defined = Vec::new();
    for ac in model.ont.iter() {
        if let Component::DatatypeDefinition(d) = &ac.component {
            defined.push((d.kind.0.to_string(), d.range.clone()));
        }
    }
    // In the order of their numbers, `…/2` before `…/10`.
    defined.sort_by(|(a, _), (b, _)| (a.len(), a).cmp(&(b.len(), b)));
    // An import that cannot be read fails the check, and its datatypes are not the file's.
    crate::cmd::read_imports(&mut model, Some(path), None, &Default::default())?;
    if format == io::Format::Manchester {
        if let Some(undeclared) = undeclared_entities(&model).first() {
            anyhow::bail!("{}: {undeclared}", path.display());
        }
    }
    for (iri, range) in defined {
        let mut interval = Interval { iri, min: 0, max: 0 };
        let facets = match &range {
            DataRange::DatatypeRestriction(_, facets) => &facets[..],
            _ => &[],
        };
        for facet in facets {
            let literal = facet.l.literal();
            let bound: i32 = literal.parse().map_err(|_| anyhow::anyhow!("`{literal}` is no whole number"))?;
            match facet.f {
                Facet::MinInclusive => interval.min = bound,
                Facet::MinExclusive => interval.min = bound.wrapping_add(1),
                Facet::MaxInclusive => interval.max = bound,
                Facet::MaxExclusive => interval.max = bound.wrapping_sub(1),
                _ => tested(&format!("Unknown range restriction: {:?} {literal}", facet.f)),
            }
        }
        tested(&format!("Testing range: {interval}"));
        if let Some(before) = intervals.iter().find(|i| interval.min <= i.max && i.min <= interval.max) {
            anyhow::bail!("{interval} overlaps with {before}!");
        }
        intervals.push(interval);
    }
    Ok(())
}

/// The number that names a range: what follows the last `/` of its IRI.
fn number(iri: &str) -> Option<i32> {
    iri.rsplit_once('/')?.1.parse().ok()
}

/// The text of an annotation's value, where it is a literal.
fn text_of(ann: &Annotation<RcStr>) -> Option<String> {
    match &ann.av {
        AnnotationValue::Literal(l) => Some(l.literal().clone()),
        _ => None,
    }
}

/// The inclusive first and last number of a restriction of `xsd:integer`, the
/// later of two facets on one end being the one that counts; `None` where the
/// data range is another, or begins at no number from 0 up. A bound that is no
/// whole number, or one of more than 32 bits, is the error.
fn bounds(range: &DataRange<RcStr>) -> Result<Option<(i64, Option<i64>)>, String> {
    let DataRange::DatatypeRestriction(of, facets) = range else { return Ok(None) };
    if &*of.0 != XSD_INTEGER {
        return Ok(None);
    }
    let (mut low, mut high) = (None, None);
    for facet in facets {
        let (end, step) = match facet.f {
            Facet::MinInclusive => (&mut low, 0),
            Facet::MinExclusive => (&mut low, 1),
            Facet::MaxInclusive => (&mut high, 0),
            Facet::MaxExclusive => (&mut high, -1),
            _ => continue,
        };
        let Literal::Datatype { literal, datatype_iri } = &facet.l else { continue };
        match datatype_iri.strip_prefix("http://www.w3.org/2001/XMLSchema#") {
            Some("integer" | "decimal" | "float") => {
                let bound: i32 = literal.parse().map_err(|_| literal.clone())?;
                *end = Some(i64::from(bound) + step);
            }
            _ => continue,
        }
    }
    Ok(low.filter(|&low| low >= 0).map(|low| (low, high)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/id-ranges")
    }

    /// Every file under `tests/fixtures/id-ranges` passes or fails as
    /// `dicer-cli policy` has it, and one that passes allocates the ranges it
    /// lists (`verdicts`, which `scripts/gen_id_ranges_fixture.sh` records).
    #[test]
    fn a_policy_passes_with_the_ranges_dicer_lists() {
        let verdicts = std::fs::read_to_string(fixtures().join("verdicts")).unwrap();
        let mut wrong = Vec::new();
        for line in verdicts.lines() {
            let [file, verdict, listed] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("{line}") };
            let policy = read(&fixtures().join(file), true);
            let got = match &policy {
                Ok(p) if p.violations.is_empty() => {
                    let mut ranges: Vec<&IdRange> = p.ranges.iter().collect();
                    ranges.sort_by_key(|r| r.low);
                    let listed: Vec<String> =
                        ranges.iter().map(|r| format!("{} [{}..{})", r.owner, r.low, r.high + 1)).collect();
                    ("pass", listed.join("; "))
                }
                _ => ("fail", listed.to_string()),
            };
            if got != (verdict, listed.to_string()) {
                wrong.push(format!("{file}: {verdict} {listed}\n  here: {got:?} {policy:?}"));
            }
        }
        assert!(verdicts.lines().count() > 50, "{verdicts}");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Two datatypes whose restrictions have a number in common overlap, and nothing
    /// else about a policy fails: a range owned by nobody, one with no end, or one with
    /// no slash in its name.
    #[test]
    fn two_ranges_with_a_number_in_common_overlap() {
        let of = |file: &str| {
            let mut tested = Vec::new();
            let said = overlap(&fixtures().join(file), &mut |line| tested.push(line.to_string()));
            (said.map_err(|e| format!("{e:#}")), tested)
        };
        for file in ["two-ranges.owl", "ro-idranges.owl", "no-owner.owl", "facet-low-only.owl", "exclusive.owl"] {
            let (said, tested) = of(file);
            assert_eq!(said, Ok(()), "{file}: {tested:?}");
            assert!(!tested.is_empty(), "{file}: no range was tested");
        }
        let (said, tested) = of("overlap.owl");
        let range = |n: u32, min: u32, max: u32| {
            format!("Facet{{<http://purl.obolibrary.org/obo/ro/idrange/{n}>}}[min:{min} max:{max}]")
        };
        let (first, second) = (range(1, 1, 1000), range(2, 900, 2000));
        assert_eq!(said, Err(format!("{second} overlaps with {first}!")));
        assert_eq!(tested, [format!("Testing range: {first}"), format!("Testing range: {second}")]);
    }

    /// Over the same files [`overlap`] fails for what no reader takes (`Cannot read
    /// policy file` in `verdicts`) and passes every policy that passes there, but for
    /// two: it holds a range below 0, and one of a datatype that is not
    /// `xsd:integer`, against the others, and a policy allocates neither.
    #[test]
    fn the_overlap_check_agrees_with_the_policy_check_on_what_both_ask() {
        let verdicts = std::fs::read_to_string(fixtures().join("verdicts")).unwrap();
        let (mut unread, mut passed, mut wrong) = (0, 0, Vec::new());
        for line in verdicts.lines() {
            let [file, verdict, said] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("{line}") };
            let ok = overlap(&fixtures().join(file), &mut |_| {}).is_ok();
            let expected = match (verdict, said) {
                ("fail", "Cannot read policy file") => false,
                ("pass", _) => !matches!(file, "negative-overlap.owl" | "other-datatype.owl"),
                _ => continue,
            };
            (unread, passed) = (unread + usize::from(!expected), passed + usize::from(expected));
            if ok != expected {
                wrong.push(format!("{file}: {verdict} {said}"));
            }
        }
        assert!(unread > 6 && passed > 20, "{unread} and {passed} files were held to a verdict");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    fn said(file: &str) -> (Vec<String>, Vec<String>) {
        let policy = read(&fixtures().join(file), true).unwrap();
        let render = |f: &[Finding]| f.iter().map(|f| f.render(Path::new(file))).collect();
        (render(&policy.violations), render(&policy.notes))
    }

    /// What is wrong with a range is said with the line its frame opens on.
    #[test]
    fn a_violation_names_the_range_and_its_line() {
        for (file, message) in [
            ("overlap.owl", "overlap.owl:26: range 2 (Bob) [900..2000] overlaps range 1 (Alice) [1..1000] at line 20"),
            ("inverted.owl", "inverted.owl:20: range 1 (Alice) begins at 1000 and ends at 1"),
            ("facet-low-only.owl", "facet-low-only.owl:26: range 2 (Bob) begins at 1001 and has no end"),
            ("same-id.owl", "same-id.owl:20: range 1 (Bob) has two definitions"),
            (
                "beyond-digits.owl",
                "beyond-digits.owl:26: range 2 (Bob) ends at 20000000, outside the 7-digit ID space (max 9999999)",
            ),
            (
                "same-number-two-spellings.owl",
                "same-number-two-spellings.owl:32: range 01 (Carol) has the number of range 1 (Alice) at line 20",
            ),
            ("no-idsfor.owl", "no-idsfor.owl: the ontology has no `idsfor` annotation with a text value"),
        ] {
            assert_eq!(said(file), (vec![message.to_string()], vec![]), "{file}");
        }
    }

    /// A range that allocates nothing passes, and is named.
    #[test]
    fn a_range_that_allocates_nothing_is_noted() {
        let obo = "http://purl.obolibrary.org/obo/ro/idrange";
        for (file, message) in [
            ("no-owner.owl", format!("no-owner.owl:20: <{obo}/1> has no `allocatedto` annotation, so it allocates nothing")),
            (
                "no-range.owl",
                "no-range.owl:20: range 1 (Alice) has no restriction of xsd:integer from 0 or more, \
                 so it allocates nothing"
                    .to_string(),
            ),
        ] {
            assert_eq!(said(file), (vec![], vec![message]), "{file}");
        }
    }
}
