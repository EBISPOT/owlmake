//! `om report`: quality-control checks, run as SPARQL over the ontology.
//!
//! The checks are SPARQL queries bundled under `src/report_queries/` and embedded
//! at compile time, together with any custom `file:` rules the profile names, each
//! reported at the severity the profile gives it.
//!
//! The PROFILE IS THE RULE SET. The bundled default profile applies only when
//! `--profile` is absent; otherwise the profile's own lines are the whole rule
//! set. A rule is classified by whether it starts with `file:`: a bare name
//! selects one of the bundled queries, a `file:` entry names a SPARQL file to run
//! as an extra rule. Both kinds are real rules — OBA's `profile.txt` adds three at
//! ERROR, MONDO's twenty-seven — and a name that is neither aborts the run.
//!
//! Each query SELECTs `?entity ?property ?value`. A row is a *violation* when
//! `?entity` is bound and is not RDFS/OWL built-in vocabulary. A query that cannot
//! be parsed or evaluated is an error rather than a skip, and so is a `file:` rule
//! whose `?entity` is unbound, whether in the projection or in one row: a rule
//! dropped quietly contributes nothing to a report that still exits 0. A bundled
//! query is the one exception — every one of them binds `?entity`, so an unbound
//! one there skips the rule (or the row) as defence, degrading the report instead
//! of aborting a build.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};

use crate::emulation::{Behaviour, Emulation};
use crate::model::Model;
use crate::sparql::Queryable;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Severity {
    Error,
    Warn,
    Info,
}

impl Severity {
    pub fn label(&self) -> &'static str {
        match self {
            Severity::Error => "ERROR",
            Severity::Warn => "WARN",
            Severity::Info => "INFO",
        }
    }
    pub fn parse(s: &str) -> Option<Severity> {
        match s.to_ascii_uppercase().as_str() {
            "ERROR" => Some(Severity::Error),
            "WARN" => Some(Severity::Warn),
            "INFO" => Some(Severity::Info),
            _ => None,
        }
    }
}

/// The bundled report queries, embedded at compile time. Each name is both the
/// name a profile selects the rule by and the name its violations report under.
const QUERIES: &[(&str, &str)] = &[
    ("annotation_whitespace", include_str!("report_queries/annotation_whitespace.rq")),
    ("deprecated_boolean_datatype", include_str!("report_queries/deprecated_boolean_datatype.rq")),
    ("deprecated_class_reference", include_str!("report_queries/deprecated_class_reference.rq")),
    ("deprecated_property_reference", include_str!("report_queries/deprecated_property_reference.rq")),
    ("duplicate_definition", include_str!("report_queries/duplicate_definition.rq")),
    ("duplicate_exact_synonym", include_str!("report_queries/duplicate_exact_synonym.rq")),
    ("duplicate_label", include_str!("report_queries/duplicate_label.rq")),
    ("duplicate_label_synonym", include_str!("report_queries/duplicate_label_synonym.rq")),
    ("duplicate_scoped_synonym", include_str!("report_queries/duplicate_scoped_synonym.rq")),
    ("equivalent_class_axiom_no_genus", include_str!("report_queries/equivalent_class_axiom_no_genus.rq")),
    ("equivalent_pair", include_str!("report_queries/equivalent_pair.rq")),
    ("illegal_use_of_built_in_vocabulary", include_str!("report_queries/illegal_use_of_built_in_vocabulary.rq")),
    ("invalid_entity_uri", include_str!("report_queries/invalid_entity_uri.rq")),
    ("invalid_xref", include_str!("report_queries/invalid_xref.rq")),
    ("label_formatting", include_str!("report_queries/label_formatting.rq")),
    ("label_whitespace", include_str!("report_queries/label_whitespace.rq")),
    ("lowercase_definition", include_str!("report_queries/lowercase_definition.rq")),
    ("missing_definition", include_str!("report_queries/missing_definition.rq")),
    ("missing_label", include_str!("report_queries/missing_label.rq")),
    ("missing_obsolete_label", include_str!("report_queries/missing_obsolete_label.rq")),
    ("missing_ontology_description", include_str!("report_queries/missing_ontology_description.rq")),
    ("missing_ontology_license", include_str!("report_queries/missing_ontology_license.rq")),
    ("missing_ontology_title", include_str!("report_queries/missing_ontology_title.rq")),
    ("missing_subset_declaration", include_str!("report_queries/missing_subset_declaration.rq")),
    ("missing_superclass", include_str!("report_queries/missing_superclass.rq")),
    ("missing_synonymtype_declaration", include_str!("report_queries/missing_synonymtype_declaration.rq")),
    ("misused_obsolete_label", include_str!("report_queries/misused_obsolete_label.rq")),
    ("misused_replaced_by", include_str!("report_queries/misused_replaced_by.rq")),
    ("multiple_asserted_superclasses", include_str!("report_queries/multiple_asserted_superclasses.rq")),
    ("multiple_definitions", include_str!("report_queries/multiple_definitions.rq")),
    ("multiple_equivalent_class_definitions", include_str!("report_queries/multiple_equivalent_class_definitions.rq")),
    ("multiple_equivalent_classes", include_str!("report_queries/multiple_equivalent_classes.rq")),
    ("multiple_labels", include_str!("report_queries/multiple_labels.rq")),
];

/// The rules an older release has another query for, by the behaviour that is.
const OLDER_QUERIES: &[(Behaviour, &str, &str)] = &[
    (
        Behaviour::ReportRulesOf1_5,
        "duplicate_exact_synonym",
        include_str!("report_queries/duplicate_exact_synonym-1.9.5.rq"),
    ),
    (Behaviour::ReportRulesOf1_5, "invalid_xref", include_str!("report_queries/invalid_xref-1.9.5.rq")),
    (
        Behaviour::ReportNamesDeprecatedLowercase,
        "lowercase_definition",
        include_str!("report_queries/lowercase_definition-1.9.7.rq"),
    ),
    (
        Behaviour::ReportLosesASynonym,
        "duplicate_exact_synonym",
        include_str!("report_queries/duplicate_exact_synonym-1.9.6.rq"),
    ),
];

/// The default `report_profile.txt`, embedded at compile time.
pub(crate) const PROFILE: &str = include_str!("report_queries/report_profile.txt");

/// The built-in prefix map, `obo_context.jsonld`, in each of its versions: the
/// one of the 1.9.5 release, the one 1.9.6 and 1.9.7 carry, which adds `AfPO`,
/// `GALLONT`, `OCCO` and `SLSO`, the one of 1.9.8, which adds `BMONT`, the one
/// 1.9.9 and 1.9.10 carry, and the one of 1.9.11
/// onward, which moves `CHEMINF`, `FMA`, `MAMO` and `SWO` off the OBO PURL space
/// and adds `EMRO`, `PAIN`, `PBPKO` and `PREFER`. Report CURIEs are shortened with
/// this map, not with the input document's — so an entity reports under the same
/// CURIE whatever prefixes the file it came from happens to declare. Re-vendor a
/// version by copying the file out of that release unchanged.
const OBO_CONTEXTS: [&str; 5] = [
    include_str!("report_queries/obo_context-1.9.5.jsonld"),
    include_str!("report_queries/obo_context-1.9.6.jsonld"),
    include_str!("report_queries/obo_context-1.9.8.jsonld"),
    include_str!("report_queries/obo_context-1.9.9.jsonld"),
    include_str!("report_queries/obo_context-1.9.11.jsonld"),
];

/// The index into [`OBO_CONTEXTS`] of the map of the release `emulated` writes as: the
/// newest for a run that emulates none.
fn obo_context_index(emulated: Emulation) -> usize {
    match () {
        () if emulated.reproduces(Behaviour::OboContextOf1_5) => 0,
        () if emulated.reproduces(Behaviour::OboContextOf1_5_1) => 1,
        () if emulated.reproduces(Behaviour::OboContextOf1_6) => 2,
        () if emulated.reproduces(Behaviour::OboContextOf1_6_1) => 3,
        () => 4,
    }
}

/// The base of each bundled rule's published documentation page. A bundled rule's
/// URL is this plus the rule name; a `file:` rule has none.
const RULE_DOC_BASE: &str = "http://robot.obolibrary.org/report_queries/";

/// Where a rule's SPARQL comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleSource {
    /// One of the bundled queries, embedded at compile time.
    Builtin(&'static str),
    /// A `file:` entry in the profile, resolved to a path on disk.
    File(PathBuf),
}

/// One rule of the effective profile: what to run, under what name, at what
/// level.
#[derive(Clone, Debug)]
pub struct ReportRule {
    pub name: String,
    pub severity: Severity,
    pub source: RuleSource,
}

impl ReportRule {
    /// The documentation URL for this rule, or `None` for a `file:` rule, which
    /// is a repo's own query and has no documentation page. Used as the rule
    /// cell's `href` in HTML output.
    pub fn rule_url(&self) -> Option<String> {
        match self.source {
            RuleSource::Builtin(_) => Some(format!("{RULE_DOC_BASE}{}", self.name)),
            RuleSource::File(_) => None,
        }
    }
}

/// The SPARQL of a bundled rule, by name.
pub fn builtin_query(name: &str) -> Option<&'static str> {
    let older = OLDER_QUERIES.iter().find(|(of, rule, _)| *rule == name && of.is_reproduced());
    older.map(|(_, _, query)| *query).or_else(|| QUERIES.iter().find(|(n, _)| *n == name).map(|(_, q)| *q))
}

/// Parse a profile (lines of `LEVEL<TAB>rule`) into the ordered rule set it
/// describes.
///
/// Each trimmed line splits on TAB — not on any whitespace, because a `file:`
/// rule's path may contain spaces — the level is uppercased, and anything other
/// than INFO, WARN or ERROR fails with `REPORT LEVEL ERROR`. There is no
/// `none`/`PASS` level: a rule is disabled by leaving it out.
///
/// A rule that is neither a `file:` path nor one of the bundled query names is
/// an error (`UNKNOWN REPORT QUERY`); every miss is collected and they are
/// reported together, so a typo in a profile cannot silently disable a check.
pub fn parse_profile(text: &str) -> Result<Vec<ReportRule>> {
    let mut rules: Vec<ReportRule> = Vec::new();
    // A profile is keyed on the RAW rule string, so a repeated rule collapses to
    // one entry at the level of its last line.
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut unknown: Vec<String> = Vec::new();

    for line in text.lines() {
        let line = line.trim();
        // A blank line is never a statement about a rule, so skip it instead of
        // failing on its missing level.
        if line.is_empty() {
            continue;
        }
        let Some((level, rule)) = line.split_once('\t') else {
            bail!("report: profile line '{line}' is not '<LEVEL><TAB><rule>'");
        };
        let rule = rule.trim();
        let Some(severity) = Severity::parse(level.trim()) else {
            bail!("report: REPORT LEVEL ERROR '{level}' is not a valid reporting level.");
        };
        let source = if rule.starts_with("file:") {
            RuleSource::File(resolve_file_rule(rule)?)
        } else {
            match builtin_query(rule) {
                Some(q) => RuleSource::Builtin(q),
                None => {
                    unknown.push(rule.to_string());
                    continue;
                }
            }
        };
        let entry = ReportRule { name: rule_name(rule), severity, source };
        match at.get(rule) {
            Some(&i) => rules[i] = entry,
            None => {
                at.insert(rule.to_string(), rules.len());
                rules.push(entry);
            }
        }
    }

    if !unknown.is_empty() {
        bail!(
            "report: UNKNOWN REPORT QUERY one or more rule names ('{}') are not valid default rules",
            unknown.join(", ")
        );
    }
    Ok(rules)
}

/// Resolve a `file:` profile entry to a path on disk: `file:///…` is an absolute
/// URL (percent-decoded), anything else is `file:` + a path taken RELATIVE TO THE
/// PROCESS CWD. The report runs from `src/ontology`, which is what makes MONDO's
/// `file:../sparql/qc/general/qc-reflexive.sparql` resolve.
///
/// A missing file is an error, not a filter: dropping the rule quietly would
/// leave the report claiming a check it never ran.
fn resolve_file_rule(rule: &str) -> Result<PathBuf> {
    let path = if rule.starts_with("file:///") {
        // Keep the leading `/` of the absolute path.
        PathBuf::from(crate::build::percent_decode(&rule["file://".len()..]))
    } else {
        PathBuf::from(crate::build::percent_decode(&rule["file:".len()..]))
    };
    if !path.exists() {
        bail!("report: MISSING QUERY ERROR query at '{}' does not exist.", path.display());
    }
    Ok(path)
}

/// The name a rule reports under. A `file:` rule takes its name from its path —
/// the basename with its final extension dropped — so
/// `file:../sparql/qc/general/qc-reflexive.sparql` reports as `qc-reflexive`.
/// A bundled rule has neither `/` nor `.`, so this returns it unchanged.
fn rule_name(rule: &str) -> String {
    let start = rule.rfind('/').map(|i| i + 1).unwrap_or(0);
    let base = &rule[start..];
    match base.rfind('.') {
        Some(i) if i > 0 => base[..i].to_string(),
        _ => base.to_string(),
    }
}

/// The rule set from the bundled profile — what runs when `--profile` is absent.
/// The profile is a compile-time constant and every name in it is covered by
/// `QUERIES` (asserted by `default_profile_parses`), so parsing it cannot fail at
/// runtime.
pub fn default_profile() -> Vec<ReportRule> {
    parse_profile(PROFILE).expect("vendored report_profile.txt names an unknown rule")
}

/// The prefix map report CURIEs are rendered with: the built-in
/// `obo_context.jsonld` of the selected release, in its own order. Both JSON-LD
/// term forms count — the plain `"prefix": "namespace"` entries and the
/// `"prefix": {"@id": "…", "@prefix": true}` ones — while the empty key and the
/// `@`-keywords are skipped.
pub fn obo_context_prefixes() -> &'static [(String, String)] {
    static PARSED: [std::sync::OnceLock<Vec<(String, String)>>; OBO_CONTEXTS.len()] =
        [const { std::sync::OnceLock::new() }; OBO_CONTEXTS.len()];
    let i = obo_context_index(Emulation::current());
    PARSED[i].get_or_init(|| parse_context(OBO_CONTEXTS[i]))
}

/// The namespace each prefix of [`obo_context_prefixes`] binds, by prefix.
pub fn obo_context_map() -> &'static BTreeMap<String, String> {
    static MAPS: [std::sync::OnceLock<BTreeMap<String, String>>; OBO_CONTEXTS.len()] =
        [const { std::sync::OnceLock::new() }; OBO_CONTEXTS.len()];
    let i = obo_context_index(Emulation::current());
    MAPS[i].get_or_init(|| obo_context_prefixes().iter().cloned().collect())
}

/// The prefix bindings of a JSON-LD context document, in document order.
fn parse_context(text: &str) -> Vec<(String, String)> {
    let json: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let ctx = json.get("@context").unwrap_or(&json);
    let Some(map) = ctx.as_object() else { return Vec::new() };
    let mut out = Vec::with_capacity(map.len());
    for (k, v) in map {
        if k.is_empty() || k.starts_with('@') {
            continue;
        }
        let ns = v.as_str().or_else(|| v.get("@id").and_then(|x| x.as_str()));
        if let Some(ns) = ns {
            out.push((k.clone(), ns.to_string()));
        }
    }
    out
}

/// A violation as its rule's query found it.
pub struct ReportRow {
    pub level: Severity,
    pub rule: String,
    /// Documentation URL for the rule, or `None` for a `file:` rule.
    pub rule_url: Option<String>,
    pub subject: String,
    /// The property of the statement the violation lists, or `None` when its row
    /// bound no `?property`. Such a violation counts like any other and has no
    /// statement to list: the TSV, CSV and HTML tables and the printed rows leave
    /// it out, and YAML and JSON give its subject alone.
    pub property: Option<String>,
    pub value: String,
    /// Whether `value` is the text of a literal.
    pub literal: bool,
}

pub struct ReportResult {
    pub rows: Vec<ReportRow>,
    /// The levels the profile has a rule at, whatever the rules found.
    pub levels: Vec<Severity>,
}

/// What a report calls a thing: its text, and the IRI of the entity the text
/// names, where it names one.
pub struct Named {
    pub text: String,
    pub iri: Option<String>,
}

impl Named {
    fn text(text: impl Into<String>) -> Named {
        Named { text: text.into(), iri: None }
    }

    /// The text as a table of `html` or of plain text holds it: an entity in HTML
    /// is a link to its IRI, and any other text stands as it is.
    fn cell(&self, html: bool) -> Cow<'_, str> {
        match &self.iri {
            Some(iri) if html => {
                let text = self.text.replace('&', "&amp;").replace('<', "&lt;");
                Cow::Owned(format!("<a href=\"{}\">{text}</a>", on_one_line(iri)))
            }
            _ => Cow::Borrowed(&self.text),
        }
    }
}

/// An entity's name as a report writes it: on one line, a run of spaces as one.
fn on_one_line(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars().filter(|c| *c != '\n') {
        if c != ' ' || !out.ends_with(' ') {
            out.push(c);
        }
    }
    out
}

/// The names a report gives what its rules found.
///
/// A term a query binds — an IRI, a literal, a blank node — is an entity when its
/// text names an IRI in the command's context ([`crate::context::Context::iri`]), whatever kind of
/// term it is: the literals `"GO:0008150"` and `"https://example.org/x"` are, and
/// so is `"MF"` where that is a prefix. An entity is called by its CURIE, over the
/// same context and not the document's own prefixes: the report says `dc:title`
/// where the document's map would give `terms:title`. With `--labels` a label
/// takes the CURIE's place, in every column, and the CURIE is for an entity that
/// has none.
pub struct Names {
    context: crate::context::Context,
    /// The context's prefixes, the longest namespace first, so that the first
    /// match is the most specific one.
    prefixes: Vec<(String, String)>,
    labels: HashMap<String, String>,
    ontology_iri: Option<String>,
}

/// What `--labels` calls each entity that has a label: the text of one, or an IRI
/// that is one, by its prefix.
fn names_by_label(model: &Model) -> HashMap<String, String> {
    let short_forms = crate::io::manchester_write::ShortForms::new(&model.context.entries());
    let name = |label| match label {
        crate::model::DocLabel::Literal(text) => text,
        crate::model::DocLabel::Iri(iri) => short_forms.prefixed_or_quoted(&iri),
    };
    crate::cmd::closure_doc_labels(model).into_iter().map(|(entity, label)| (entity, name(label))).collect()
}

impl Names {
    pub fn new(model: &Model, labels: bool) -> Names {
        let mut prefixes = model.context.entries();
        prefixes.retain(|(prefix, _)| !prefix.is_empty());
        prefixes.sort_by_key(|(_, namespace)| std::cmp::Reverse(namespace.len()));
        Names {
            context: model.context.clone(),
            prefixes,
            labels: if labels { names_by_label(model) } else { HashMap::new() },
            ontology_iri: crate::build::model_ontology_id(model).0,
        }
    }

    fn entity(&self, iri: String) -> Named {
        let curie = || {
            let found = self.prefixes.iter().find(|(_, namespace)| iri.starts_with(namespace.as_str()));
            // A substitution, not a prefix strip: every occurrence of the
            // namespace in the IRI becomes `prefix:`.
            found.map_or_else(|| iri.clone(), |(prefix, namespace)| iri.replace(namespace.as_str(), &format!("{prefix}:")))
        };
        let name = self.labels.get(&iri).cloned().unwrap_or_else(curie);
        Named { text: on_one_line(&name), iri: Some(iri) }
    }

    /// What the text of a term names, or `None` where it names no entity.
    fn term(&self, text: &str) -> Option<Named> {
        self.context.iri(text).map(|iri| self.entity(iri))
    }
}

/// One violation of a [`Report`].
pub struct Violation {
    pub level: Severity,
    pub rule: String,
    pub rule_url: Option<String>,
    /// The entity the violation is about. A subject that names none — a blank
    /// node, a literal — is called "blank node".
    pub subject: Named,
    /// Whether the subject is the ontology, which a table calls by its whole IRI.
    pub of_the_ontology: bool,
    pub property: Option<Named>,
    /// The value: an entity, or the text of a literal, in which a quote stands
    /// behind a backslash.
    pub value: Named,
}

/// A report, everything in it named.
pub struct Report {
    pub violations: Vec<Violation>,
    levels: Vec<Severity>,
}

impl ReportResult {
    /// The report of what the rules found, each thing called as `names` calls it.
    pub fn named(self, names: &Names) -> Report {
        let violations = self.rows.into_iter().map(|row| {
            let value = match row.literal && row.value.contains('"') {
                true => row.value.replace('"', "\\\""),
                false => row.value,
            };
            Violation {
                of_the_ontology: names.ontology_iri.as_ref() == Some(&row.subject),
                subject: names.term(&row.subject).unwrap_or_else(|| Named::text("blank node")),
                property: row.property.map(|p| names.term(&p).unwrap_or_else(|| Named::text(p))),
                value: names.term(&value).unwrap_or_else(|| Named::text(value)),
                level: row.level,
                rule: row.rule,
                rule_url: row.rule_url,
            }
        });
        Report { violations: violations.collect(), levels: self.levels }
    }
}

/// The page style of an HTML report.
const BOOTSTRAP_CSS: &str = "https://stackpath.bootstrapcdn.com/bootstrap/4.5.2/css/bootstrap.min.css";

const HEADINGS: [&str; 5] = ["Level", "Rule Name", "Subject", "Property", "Value"];

impl Report {
    pub fn count_at_least(&self, sev: Severity) -> usize {
        self.violations.iter().filter(|v| v.level <= sev).count()
    }

    /// Violations at exactly this level — the summary block prints one line per
    /// level.
    pub fn count_at(&self, sev: Severity) -> usize {
        self.violations.iter().filter(|v| v.level == sev).count()
    }

    /// The violations that list a statement, each with its cells: Level / Rule
    /// Name / Subject / Property / Value. An entity of an HTML table is a link.
    fn table(&self, html: bool) -> impl Iterator<Item = (&Violation, [Cow<'_, str>; 5])> {
        self.violations.iter().filter_map(move |v| {
            let subject = match (&v.subject.iri, v.of_the_ontology) {
                (Some(iri), true) => Cow::Borrowed(iri.as_str()),
                _ => v.subject.cell(html),
            };
            let property = v.property.as_ref()?.cell(html);
            Some((v, [v.level.label().into(), v.rule.as_str().into(), subject, property, v.value.cell(html)]))
        })
    }

    /// The table's rows, as the console prints them for a report in HTML or in
    /// any other format.
    pub fn table_rows(&self, html: bool) -> Vec<[Cow<'_, str>; 5]> {
        self.table(html).map(|(_, cells)| cells).collect()
    }

    fn delimited(&self, delimiter: char) -> String {
        let mut out = crate::table::record(&HEADINGS, delimiter);
        for (_, cells) in self.table(false) {
            out.push_str(&crate::table::record(&cells, delimiter));
        }
        out
    }

    /// The report as TSV.
    pub fn to_tsv(&self) -> String {
        self.delimited('\t')
    }

    /// The same table as CSV, with RFC-4180 quoting.
    pub fn to_csv(&self) -> String {
        self.delimited(',')
    }

    /// The report as HTML: a Bootstrap-styled table, one `tr` class per violation
    /// level, the rule name linked to its published documentation page (a `file:`
    /// rule has no page, so no link), and each entity linked to its IRI.
    /// `standalone` adds the `head`/`body` wrapper.
    pub fn to_html(&self, standalone: bool) -> String {
        let mut out = String::new();
        if standalone {
            out.push_str("<head>\n  <link rel=\"stylesheet\" href=\"");
            out.push_str(BOOTSTRAP_CSS);
            out.push_str("\">\n</head>\n<body>\n");
        }
        out.push_str("<table class=\"table table-bordered table-striped\">\n");
        out.push_str("<thead class=\"bg-dark text-white header-row\">\n<tr>\n");
        for heading in HEADINGS {
            out.push_str(&format!("  <th>{heading}</th>\n"));
        }
        out.push_str("</tr>\n</thead>\n");
        for (violation, mut cells) in self.table(true) {
            let class = match violation.level {
                Severity::Error => "table-danger",
                Severity::Warn => "table-warning",
                Severity::Info => "table-info",
            };
            if let Some(page) = &violation.rule_url {
                cells[1] = format!("<a href=\"{page}\">{}</a>", violation.rule).into();
            }
            out.push_str(&format!("\t<tr class=\"{class}\">\n"));
            for cell in cells {
                out.push_str(&format!("\t\t<td>{cell}</td>\n"));
            }
            out.push_str("\t</tr>\n");
        }
        out.push_str("</table>\n");
        if standalone {
            out.push_str("</body>\n");
        }
        out
    }

    /// The levels the profile has a rule at, each with its violations rule by
    /// rule.
    fn by_rule(&self) -> impl Iterator<Item = (Severity, Vec<&[Violation]>)> {
        [Severity::Error, Severity::Warn, Severity::Info].into_iter().filter(|level| self.levels.contains(level)).map(
            |level| {
                let same = |a: &Violation, b: &Violation| a.level == b.level && a.rule == b.rule;
                (level, self.violations.chunk_by(same).filter(|rule| rule[0].level == level).collect())
            },
        )
    }

    /// The report as YAML: one block for each level the profile has a rule at,
    /// listing the rules that found a violation and their violations. A statement
    /// is given when its value is an entity; a violation over a literal value, or
    /// over none, gives its subject alone.
    pub fn to_yaml(&self) -> String {
        let quoted = |named: &Named| format!("\"{}\"", named.text.replace('\\', "\\\\").replace('"', "\\\""));
        let mut out = String::new();
        for (level, rules) in self.by_rule() {
            out.push_str(&format!("- level: '{}'\n  violations:\n", level.label()));
            for violations in rules {
                out.push_str(&format!("  - {}:\n", violations[0].rule));
                for v in violations {
                    out.push_str(&format!("    - subject: {}\n", quoted(&v.subject)));
                    if let Some((property, value)) = v.statement() {
                        out.push_str(&format!("      property: {}\n", quoted(property)));
                        out.push_str(&format!("      values:\n        - {}\n", quoted(value)));
                    }
                }
            }
        }
        out
    }

    /// The report as JSON: the structure of the YAML, a level that found nothing
    /// with no `violations` at all.
    pub fn to_json(&self) -> String {
        use serde_json::{json, Map, Value};
        let violation = |v: &Violation| match v.statement() {
            Some((property, value)) => {
                json!({ "subject": v.subject.text, "property": property.text, "values": [value.text] })
            }
            None => json!({ "subject": v.subject.text }),
        };
        let levels: Vec<Value> = self
            .by_rule()
            .map(|(level, rules)| {
                let mut out = Map::new();
                out.insert("level".into(), level.label().into());
                if !rules.is_empty() {
                    let rules = rules.into_iter().map(|violations| {
                        let listed: Vec<Value> = violations.iter().map(violation).collect();
                        Value::Object(Map::from_iter([(violations[0].rule.clone(), listed.into())]))
                    });
                    out.insert("violations".into(), rules.collect::<Vec<_>>().into());
                }
                Value::Object(out)
            })
            .collect();
        // The characters HTML gives a meaning are written as escapes. None of
        // them is part of JSON's own syntax, so each stands in a string.
        let mut out = String::new();
        for c in serde_json::to_string_pretty(&levels).unwrap_or_else(|_| "[]".to_string()).chars() {
            match c {
                '<' | '>' | '&' | '=' | '\'' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out
    }
}

impl Violation {
    /// The statement YAML and JSON give of the violation.
    fn statement(&self) -> Option<(&Named, &Named)> {
        let property = self.property.as_ref()?;
        self.value.iri.is_some().then_some((property, &self.value))
    }
}

/// Whether a violation is skipped because its subject is built-in vocabulary.
///
/// Exactly two namespaces count, and they match by SUBSTRING: `/rdf-schema#` and
/// `/owl#`. The RDF namespace is deliberately not among them —
/// `illegal_use_of_built_in_vocabulary` binds `VALUES ?entity { rdf:type }`, so
/// excluding `22-rdf-syntax-ns#` would leave that ERROR-level rule unable to fire
/// at all.
fn is_builtin(entity: &str) -> bool {
    entity.contains("/rdf-schema#") || entity.contains("/owl#")
}

/// Whether a query variable was left UNBOUND in this row. The SPARQL-TSV cell is
/// empty only for an unbound variable — a literal renders as `""` — so it, and
/// not the plain cell, decides.
fn unbound(plain: &str, tsv: Option<&str>) -> bool {
    match tsv {
        Some(t) => t.is_empty(),
        None => plain.is_empty(),
    }
}

/// Render a solution binding as a report cell: a literal is its lexical form,
/// then `@lang` for a language-tagged literal, or `^^<datatype>` for a typed one
/// that is not `xsd:string`. An IRI or blank node renders as itself.
///
/// `plain` is the term as a table writes it, `tsv` the same term in SPARQL-TSV form
/// (`"lex"@en`, `"lex"^^<dt>`, `<iri>`), which is where the tag and datatype
/// survive.
fn term_display(plain: &str, tsv: Option<&str>) -> String {
    let Some(tsv) = tsv.filter(|tsv| is_literal(tsv)) else { return plain.to_string() };
    match crate::cmd::query::literal_parts(tsv) {
        (_, Some(language), _) => format!("{plain}@{language}"),
        (_, None, datatype) if datatype == "http://www.w3.org/2001/XMLSchema#string" => plain.to_string(),
        // The datatype IRI is written bare, without angle brackets.
        (_, None, datatype) => format!("{plain}^^{datatype}"),
    }
}

/// Whether a term in SPARQL-TSV form is a literal. A number or a boolean stands
/// there without quotes.
fn is_literal(tsv: &str) -> bool {
    !tsv.is_empty() && !tsv.starts_with('<') && !tsv.starts_with("_:")
}

/// Run the report over a model, using the default rule set.
pub fn run_report(model: &Model) -> Result<ReportResult> {
    run_report_with_profile(model, &default_profile())
}

/// Run an explicit rule set over a model. Every rule in the set runs — the set
/// IS the profile — and its violations are collected in the order its query
/// returned them.
pub fn run_report_with_profile(model: &Model, rules: &[ReportRule]) -> Result<ReportResult> {
    let q = Queryable::from_model(model)?;
    // One bucket per rule, each holding that rule's violations in query order.
    let mut buckets: Vec<(&ReportRule, Vec<ReportRow>)> = Vec::new();

    for rule in rules {
        let query = match &rule.source {
            RuleSource::Builtin(text) => (*text).to_string(),
            RuleSource::File(path) => std::fs::read_to_string(path)
                .with_context(|| format!("report: reading rule '{}' from {}", rule.name, path.display()))?,
        };

        // A query that cannot be run stops the report. Skipping the rule with a
        // warning would be invisible in both the report and the exit code, which
        // is the whole failure mode for a repo's custom rules.
        let table = crate::cmd::query::ordered_table(&q, &query)
            .with_context(|| format!("report: rule '{}' could not be run", rule.name))?;

        if !table.select {
            bail!("report: MISSING ENTITY BINDING query '{}' must include an '?entity'", rule.name);
        }
        let entity_idx = table.columns.iter().position(|c| c == "entity");
        let prop_idx = table.columns.iter().position(|c| c == "property");
        let value_idx = table.columns.iter().position(|c| c == "value");

        // A rule's query is expected to project `?entity`, `?property` and
        // `?value`, and one that does not is told so on the console, a line per
        // variable, whether or not it matched anything. A projected variable left
        // unbound in a row is not a defect: every "missing X" rule binds `?value`
        // only inside `FILTER NOT EXISTS` or an `OPTIONAL … FILTER(!bound(?value))`,
        // so its rows carry an empty Value.
        for (var, idx) in [("entity", entity_idx), ("property", prop_idx), ("value", value_idx)] {
            if idx.is_none() {
                crate::build::console_line(&format!(
                    "WARN: '{}' query is missing ?{var} variable",
                    rule.name
                ));
            }
        }

        let mut rows = Vec::new();
        for (i, row) in table.rows.iter().enumerate() {
            let tsv = table.tsv_rows.get(i);
            let cell = |idx: usize| -> (&str, Option<&str>) {
                (
                    row.get(idx).map(String::as_str).unwrap_or(""),
                    tsv.and_then(|t| t.get(idx)).map(String::as_str),
                )
            };

            // A row with no `?entity` names nothing to report, and stops the
            // report. A query that matches nothing has no such row, whatever it
            // projects.
            let (entity, entity_tsv) = entity_idx.map_or(("", None), cell);
            if unbound(entity, entity_tsv) {
                bail!("report: MISSING ENTITY BINDING query '{}' must include an '?entity'", rule.name);
            }
            let subject = term_display(entity, entity_tsv);
            if is_builtin(&subject) {
                continue;
            }

            let binding = |idx: Option<usize>| {
                let (v, v_tsv) = cell(idx?);
                (!unbound(v, v_tsv)).then(|| term_display(v, v_tsv))
            };
            let property = binding(prop_idx);
            let value = binding(value_idx).unwrap_or_default();
            let literal = value_idx.and_then(|idx| cell(idx).1).is_some_and(is_literal);

            rows.push(ReportRow {
                level: rule.severity,
                rule: rule.name.clone(),
                rule_url: rule.rule_url(),
                subject,
                property,
                value,
                literal,
            });
        }
        buckets.push((rule, rows));
    }

    // The ERROR rules come first, then WARN, then INFO, with only the RULE NAMES
    // sorted alphabetically within each level; the violations inside a rule keep
    // the order their query returned them in. Six of the bundled queries do not
    // `ORDER BY ?entity` — three order by `DESC(UCASE(str(?value)))` — so
    // re-sorting every row by subject would rewrite blocks like CL's
    // `duplicate_exact_synonym` into an order its released report does not have.
    buckets.sort_by(|a, b| a.0.severity.cmp(&b.0.severity).then_with(|| a.0.name.cmp(&b.0.name)));
    let rows: Vec<ReportRow> = buckets.into_iter().flat_map(|(_, rows)| rows).collect();
    Ok(ReportResult { rows, levels: rules.iter().map(|rule| rule.severity).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `file:` URL's escapes are bytes of UTF-8: `caf%C3%A9.sparql` names
    /// `café.sparql`.
    #[test]
    fn a_file_url_decodes_to_the_file_it_names() {
        let dir = crate::scratch::dir().join("report-url");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("café.sparql");
        std::fs::write(&file, "SELECT * WHERE { ?s ?p ?o }").unwrap();
        let url = format!("file://{}/caf%C3%A9.sparql", dir.display());
        assert_eq!(resolve_file_rule(&url).unwrap(), file);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn default_profile_parses() {
        let p = default_profile();
        let level = |name: &str| p.iter().find(|r| r.name == name).map(|r| r.severity);
        // A representative sample of the default profile's entries.
        assert_eq!(level("missing_label"), Some(Severity::Error));
        assert_eq!(level("missing_definition"), Some(Severity::Warn));
        assert_eq!(level("lowercase_definition"), Some(Severity::Info));
        // The default profile covers most, but not all, of the bundled queries
        // (e.g. `multiple_asserted_superclasses` is absent and thus disabled by
        // default). Every entry resolves to a bundled query — an unknown name
        // would have aborted `parse_profile`.
        assert!(p.iter().all(|r| matches!(r.source, RuleSource::Builtin(_))));
        assert_eq!(level("multiple_asserted_superclasses"), None);
    }

    #[test]
    fn profile_splits_on_tab_only() {
        // A `file:` path may contain spaces, so a line splits on TAB alone;
        // splitting on any whitespace would truncate the path and lose the rule.
        let dir = crate::scratch::dir().join("profile_tab");
        std::fs::create_dir_all(&dir).unwrap();
        let query = dir.join("my rule.sparql");
        std::fs::write(&query, "SELECT ?entity WHERE {}").unwrap();
        let text = format!("ERROR\tfile:{}\n", query.display());
        let rules = parse_profile(&text).unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].name, "my rule");
        assert_eq!(rules[0].source, RuleSource::File(query));
        // …and no doc URL, since a repo's own query has no documentation page.
        assert_eq!(rules[0].rule_url(), None);
    }

    #[test]
    fn profile_rejects_bad_entries() {
        // Unknown rule name: UNKNOWN REPORT QUERY, listing every miss.
        let e = parse_profile("ERROR\tmissing_label\nERROR\tno_such_rule\nWARN\talso_bogus\n")
            .unwrap_err()
            .to_string();
        assert!(e.contains("UNKNOWN REPORT QUERY"), "{e}");
        assert!(e.contains("no_such_rule") && e.contains("also_bogus"), "{e}");
        // Invalid level: REPORT LEVEL ERROR, not a silent skip.
        let e = parse_profile("BOGUS\tmissing_label\n").unwrap_err().to_string();
        assert!(e.contains("REPORT LEVEL ERROR"), "{e}");
        // `none` is not a reporting level — a rule is disabled by omitting it.
        assert!(parse_profile("none\tmissing_label\n").is_err());
        // A missing `file:` rule is an error, never a silent drop.
        let e = parse_profile("ERROR\tfile:./does-not-exist.sparql\n").unwrap_err().to_string();
        assert!(e.contains("MISSING QUERY ERROR"), "{e}");
    }

    #[test]
    fn file_rule_name_is_the_basename() {
        assert_eq!(rule_name("file:../sparql/qc/general/qc-reflexive.sparql"), "qc-reflexive");
        assert_eq!(rule_name("file:///tmp/a.b/qc-two.pattern.sparql"), "qc-two.pattern");
        assert_eq!(rule_name("missing_label"), "missing_label");
    }

    #[test]
    fn builtin_detection() {
        // RDFS and OWL are skipped — by substring — and NOTHING else.
        assert!(is_builtin("http://www.w3.org/2002/07/owl#Class"));
        assert!(is_builtin("http://www.w3.org/2000/01/rdf-schema#label"));
        // rdf: and xsd: are NOT skipped: `illegal_use_of_built_in_vocabulary`
        // reports on `rdf:type` and can only ever have it as its subject.
        assert!(!is_builtin("http://www.w3.org/1999/02/22-rdf-syntax-ns#type"));
        assert!(!is_builtin("http://www.w3.org/2001/XMLSchema#string"));
        assert!(!is_builtin("http://purl.obolibrary.org/obo/GO_0008150"));
    }

    #[test]
    fn literals_keep_their_tag_and_datatype() {
        assert_eq!(term_display("same", Some("\"same\"@en")), "same@en");
        assert_eq!(term_display("same", Some("\"same\"")), "same");
        assert_eq!(
            term_display("true", Some("\"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>")),
            "true^^http://www.w3.org/2001/XMLSchema#boolean"
        );
        // An IRI or blank node is its own rendering.
        let iri = "http://purl.obolibrary.org/obo/GO_0008150";
        assert_eq!(term_display(iri, Some(&format!("<{iri}>"))), iri);
        // A quote inside the lexical form does not confuse the suffix scan.
        assert_eq!(term_display("a\"b", Some("\"a\\\"b\"@en")), "a\"b@en");
    }

    #[test]
    fn unbound_is_an_empty_tsv_cell() {
        assert!(unbound("", Some("")));
        // An empty LITERAL is bound; its TSV form is a pair of quotes.
        assert!(!unbound("", Some("\"\"")));
        assert!(unbound("", None));
    }

    #[test]
    fn obo_context_has_the_prefixes_robot_reports_with() {
        let p = obo_context_prefixes();
        let ns = |prefix: &str| {
            p.iter().find(|(k, _)| k == prefix).map(|(_, v)| v.as_str())
        };
        // Both JSON-LD forms: a plain string value and a {"@id", "@prefix"} object.
        assert_eq!(ns("obo"), Some("http://purl.obolibrary.org/obo/"));
        assert_eq!(ns("OBA"), Some("http://purl.obolibrary.org/obo/OBA_"));
        // A report prints `dc:title`, not `terms:title`, because the context
        // binds `dc` to the DCMI TERMS namespace.
        assert_eq!(ns("dc"), Some("http://purl.org/dc/terms/"));
    }

    /// Each emulated release reads the map that release carries: `AfPO` arrives with
    /// 1.9.6, `BMONT` with 1.9.8 and `EXMO`
    /// with 1.9.9, and 1.9.11 moves `FMA` off the OBO PURL space and adds `PAIN`.
    /// A run no plan governs reads the newest.
    #[test]
    fn the_prefix_map_is_the_emulated_releases() {
        let map = |robot| parse_context(OBO_CONTEXTS[obo_context_index(Emulation::of(None, robot))]);
        let ns = |robot, prefix: &str| {
            map(robot).into_iter().find(|(k, _)| k == prefix).map(|(_, v)| v)
        };
        for (prefix, before, from) in [
            ("AfPO", (1, 9, 5), (1, 9, 6)),
            ("BMONT", (1, 9, 7), (1, 9, 8)),
            ("EXMO", (1, 9, 8), (1, 9, 9)),
        ] {
            assert_eq!(ns(Some(before), prefix), None);
            assert!(ns(Some(from), prefix).is_some(), "{prefix} from {from:?}");
        }
        assert_eq!(ns(Some((1, 9, 9)), "EXMO").as_deref(), Some("http://purl.obolibrary.org/obo/EXMO_"));
        assert_eq!(ns(Some((1, 9, 10)), "FMA").as_deref(), Some("http://purl.obolibrary.org/obo/FMA_"));
        assert_eq!(ns(Some((1, 9, 10)), "PAIN"), None);
        assert_eq!(ns(Some((1, 9, 11)), "FMA").as_deref(), Some("http://purl.org/sig/ont/fma/"));
        assert_eq!(ns(Some((1, 9, 11)), "PAIN").as_deref(), Some("http://purl.obolibrary.org/obo/PAIN_"));
        assert_eq!(ns(None, "FMA"), ns(Some((1, 9, 11)), "FMA"));
    }
}
