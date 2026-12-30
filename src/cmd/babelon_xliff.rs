//! `babelon parse` — the translations of an XLIFF file, as a translation service hands
//! them back, in the two tables a translated ontology is built from: a Babelon table of the
//! labels and the definitions, and beside it a ROBOT template of the synonyms.
//!
//! A unit is named by its term and what of the term it translates
//! (`HP_0000001_label`, `HP_0000001_definition`, `HP_0000001_synonyms`). Its state says what
//! became of it: `translated`, `final` and `needs-translation` are the statuses of Babelon,
//! and any other is written as it is. The synonyms of a term are one unit, each behind a `#`.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use quick_xml::events::{BytesStart, Event};

use crate::cmd::babelon_tsv::quote_field;

/// The columns of the table of translations. The value has the name `translational_value`
/// here, and `translation_value` in every other Babelon table.
const COLUMNS: [&str; 7] = [
    "source_language", "translation_language", "subject_id", "predicate_id", "source_value", "translational_value",
    "translation_status",
];

/// A source or a target of a unit: its language, its state and its text.
#[derive(Default)]
struct Side {
    language: Option<String>,
    state: Option<String>,
    text: String,
}

/// A `trans-unit`.
#[derive(Default)]
struct Unit {
    id: String,
    source: Option<Side>,
    target: Option<Side>,
}

/// The two tables of an XLIFF file, as they are written.
pub struct Parsed {
    pub translations: String,
    pub synonyms: String,
}

/// Write the tables of `input`: the translations to `output`, or to standard output, and the
/// synonyms to the file beside it ([`synonyms_beside`]).
pub fn parse_file(input: &Path, output: Option<&Path>) -> Result<()> {
    if input.extension().is_none_or(|extension| extension != "xliff") {
        bail!("babelon parse: `{}` is no `.xliff` file, the one kind it reads", input.display());
    }
    let text = std::fs::read_to_string(input).with_context(|| format!("reading {}", input.display()))?;
    let parsed = parse(&text).with_context(|| format!("babelon parse {}", input.display()))?;
    match output {
        Some(output) => std::fs::write(output, &parsed.translations).with_context(|| format!("writing {}", output.display()))?,
        None => print!("{}", parsed.translations),
    }
    let beside = synonyms_beside(output);
    std::fs::write(&beside, &parsed.synonyms).with_context(|| format!("writing {}", beside.display()))
}

/// The file the synonyms go to: `hp-nl.synonyms.tsv` beside `hp-nl.babelon.tsv`, and beside a
/// table of another name, `nl.tsv`, `nl.synonyms.tsv`. Of a table that goes to standard
/// output it is `<stdout>`.
fn synonyms_beside(output: Option<&Path>) -> PathBuf {
    let Some(output) = output else { return PathBuf::from("<stdout>") };
    let name = output.file_name().unwrap_or_default().to_string_lossy();
    let name = match (name.contains(".babelon."), name.rsplit_once('.')) {
        (true, _) => name.replace(".babelon.", ".synonyms."),
        (false, Some((stem, extension))) => format!("{stem}.synonyms.{extension}"),
        (false, None) => format!("{name}.synonyms"),
    };
    output.with_file_name(name)
}

/// The tables of the XLIFF document `text`.
pub fn parse(text: &str) -> Result<Parsed> {
    let units = units(&text.replace("\r\n", "\n").replace('\r', "\n"))?;
    let Some(first) = units.first() else { bail!("it has no `trans-unit`") };
    let language = |side: &Option<Side>| side.as_ref().and_then(|side| side.language.clone());
    let mut synonyms = vec![["subject_id".to_string(), "translation_value".into(), "comment".into()]];
    // The row of a template that says what each column is.
    let of_all = language(&first.target).unwrap_or_default();
    synonyms.push(["ID".into(), format!("AL oboInOwl:hasExactSynonym@{of_all}"), String::new()]);
    let mut translations: Vec<[String; 7]> = Vec::new();
    for unit in &units {
        let side = |side: &Option<Side>, name: &str| -> Result<(String, String)> {
            let missing = |what: &str| format!("the unit `{}` has no {what}", unit.id);
            let side = side.as_ref().with_context(|| missing(&format!("`{name}`")))?;
            let language = side.language.clone().with_context(|| missing(&format!("`xml:lang` on its `{name}`")))?;
            let text = side.text.trim();
            if text.is_empty() {
                bail!(missing(&format!("text in its `{name}`")));
            }
            Ok((clean(&language), text.to_string()))
        };
        let (source_language, source) = side(&unit.source, "source")?;
        let (translation_language, translation) = side(&unit.target, "target")?;
        let state = unit.target.as_ref().and_then(|target| target.state.as_deref());
        let status = match state.with_context(|| format!("the unit `{}` has no `state` on its `target`", unit.id))? {
            "needs-translation" => "NOT_TRANSLATED".to_string(),
            "final" => "OFFICIAL".to_string(),
            "translated" => "CANDIDATE".to_string(),
            other => clean(other),
        };
        let mut words = unit.id.splitn(3, '_');
        let (prefix, local) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
        let subject = clean(&format!("{prefix}:{local}"));
        let predicate = match words.next().unwrap_or_default() {
            "synonyms" => {
                let each = translation.split('#').filter(|synonym| !synonym.is_empty());
                synonyms.extend(each.map(|synonym| [subject.clone(), clean(synonym), status.clone()]));
                continue;
            }
            "label" => "rdfs:label".to_string(),
            "definition" => "IAO:0000115".to_string(),
            other => clean(other),
        };
        translations.push([
            source_language, translation_language, subject, predicate, clean(&source), clean(&translation), status,
        ]);
    }
    // A table with no row has no column either.
    let columns = if translations.is_empty() { String::new() } else { COLUMNS.join("\t") };
    Ok(Parsed { translations: columns + "\n" + &lines(&translations), synonyms: lines(&synonyms) })
}

/// `rows` as the lines of a table.
fn lines<const N: usize>(rows: &[[String; N]]) -> String {
    rows.iter().map(|row| row.each_ref().map(|cell| quote_field(cell)).join("\t") + "\n").collect()
}

/// `value` on one line: a line end and a tab are spaces, two spaces one, twice over, and
/// there are none at its ends.
fn clean(value: &str) -> String {
    let on_one_line = value.replace(['\n', '\t'], " ").replace('\r', "");
    on_one_line.replace("  ", " ").replace("  ", " ").trim().to_string()
}

/// The units of the document `text`, wherever they stand in it. What a unit has of its own is
/// in its `source` and its `target`: those of an `alt-trans` in it are other proposals.
fn units(text: &str) -> Result<Vec<Unit>> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut units = Vec::new();
    // The elements that are open, by name.
    let mut open: Vec<Vec<u8>> = Vec::new();
    loop {
        // The side of a unit the text here is in: the element right below it.
        let of_a_unit = open.iter().rposition(|name| name == b"trans-unit").map(|at| at + 1);
        let event = reader.read_event()?;
        match &event {
            Event::Eof => break,
            Event::Start(element) | Event::Empty(element) => {
                let name = element.name().as_ref().to_vec();
                if name == b"trans-unit" {
                    let id = attribute(element, "id")?.context("a `trans-unit` has no `id`")?;
                    units.push(Unit { id, ..Unit::default() });
                } else if of_a_unit == Some(open.len()) {
                    let side = || -> Result<Option<Side>> {
                        let (language, state) = (attribute(element, "xml:lang")?, attribute(element, "state")?);
                        Ok(Some(Side { language, state, text: String::new() }))
                    };
                    let unit: &mut Unit = units.last_mut().expect("a unit is open");
                    match name.as_slice() {
                        b"source" => unit.source = side()?,
                        b"target" => unit.target = side()?,
                        _ => {}
                    }
                }
                if matches!(event, Event::Start(_)) {
                    open.push(name);
                }
            }
            Event::End(_) => {
                open.pop();
            }
            Event::Text(_) | Event::CData(_) => {
                let Some(name) = of_a_unit.and_then(|at| open.get(at)) else { continue };
                let unit: &mut Unit = units.last_mut().expect("a unit is open");
                let side = match name.as_slice() {
                    b"source" => &mut unit.source,
                    b"target" => &mut unit.target,
                    _ => continue,
                };
                let Some(side) = side else { continue };
                match &event {
                    Event::Text(text) => side.text.push_str(&text.unescape()?),
                    Event::CData(text) => side.text.push_str(std::str::from_utf8(text)?),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if let Some(name) = open.last() {
        bail!("its `{}` does not end", String::from_utf8_lossy(name));
    }
    Ok(units)
}

/// The value of the attribute `name` of `element`.
fn attribute(element: &BytesStart, name: &str) -> Result<Option<String>> {
    let found = element.try_get_attribute(name)?;
    Ok(found.map(|found| found.unescape_value().map(|value| value.into_owned())).transpose()?)
}
