//! `runoak diff` — the KGCL change report between two OBO documents.
//!
//! `runoak -i simpleobo:OLD diff -X simpleobo:NEW` compares the two documents
//! stanza by stanza and writes the transition from OLD to NEW as KGCL change
//! objects: nodes created, deleted, renamed and obsoleted, and the definitions,
//! synonyms, mappings, subset memberships and edges they gained and lost. The
//! shapes of the output:
//!
//! - `--output-type yaml`: one YAML document per change, `---`-separated, each
//!   with a content-derived `uuid:` id — the same two documents always produce
//!   the same bytes.
//! - `--output-type kgcl`: one line of the KGCL language per change. A mapping
//!   gained or lost has no sentence there and is counted on standard error.
//! - `--output-type csv` (`tsv` is the same): one tab-separated row per change.
//! - `--output-type md`: one collapsible section per kind of change, with a table
//!   of the terms it affects. A row stands in its table once.
//!
//! `--statistics` counts instead, in `csv` a row and in `yaml` a mapping for each
//! value of `--group-by-property`: `__RESIDUAL__` holds the changes to terms
//! without one, and `All_Obsoletion` and `All_Synonym` add up the kinds that belong
//! together.
//!
//! Ordering is deterministic everywhere: changes sort by kind, then by what they
//! say.

use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

const IS_A: &str = "rdfs:subClassOf";
const HAS_DBXREF: &str = "oio:hasDbXref";
const RESIDUAL: &str = "__RESIDUAL__";

/// One `[Term]` or `[Typedef]`: its lines as they stand, each a tag and what
/// follows it.
#[derive(Default)]
struct Stanza {
    typedef: bool,
    id: String,
    tags: Vec<(String, String)>,
}

impl Stanza {
    fn values<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a str> {
        self.tags.iter().filter(move |(t, _)| t == tag).map(|(_, v)| v.as_str())
    }

    /// What a tag that names one thing holds — an `xref:`, a `subset:`, an `is_a:`
    /// — which is the text up to the first blank.
    fn names<'a>(&'a self, tag: &'a str) -> Vec<&'a str> {
        self.values(tag).map(first_word).collect()
    }

    fn name(&self) -> Option<&str> {
        self.values("name").next()
    }

    /// The text of the first `def:`, as it is escaped there.
    fn definition(&self) -> Result<Option<String>> {
        let Some(value) = self.values("def").next() else { return Ok(None) };
        if !value.contains('[') {
            return Ok(Some(value.to_string()));
        }
        let text = regex(r#"^"(.*)"\s+\["#)
            .captures(value)
            .with_context(|| format!("{}: no quoted text in `def: {value}`", self.id))?;
        Ok(Some(text[1].to_string()))
    }

    /// The (text, scope) of each `synonym:`.
    fn synonyms(&self) -> Result<Vec<(String, String)>> {
        self.values("synonym")
            .map(|value| {
                let parts = regex(r#"^"(.*)"\s+(\w+)\s+(\S)+\s\[(.*)\](?:\s+\{(.*)\})?$"#)
                    .captures(value)
                    .or_else(|| regex(r#"^"(.*)"\s+(\w+)\s+\[(.*)\](?:\s+\{(.*)\})?$"#).captures(value))
                    .with_context(|| format!("{}: cannot read `synonym: {value}`", self.id))?;
                Ok((parts[1].to_string(), parts[2].to_string()))
            })
            .collect()
    }

    /// The (predicate, object) of each `relationship:`.
    fn relationships(&self) -> Result<Vec<(&str, &str)>> {
        self.values("relationship")
            .map(|value| {
                let mut words = value.split(' ');
                match (words.next(), words.next()) {
                    (Some(predicate), Some(object)) => Ok((predicate, object)),
                    _ => bail!("{}: `relationship: {value}` has no object", self.id),
                }
            })
            .collect()
    }
}

fn first_word(value: &str) -> &str {
    value.split(' ').next().unwrap_or_default()
}

/// A pattern compiled once in a run.
fn regex(pattern: &'static str) -> &'static regex::Regex {
    use std::sync::{Mutex, OnceLock};
    static MADE: OnceLock<Mutex<HashMap<&'static str, &'static regex::Regex>>> = OnceLock::new();
    let mut made = MADE.get_or_init(Default::default).lock().unwrap();
    made.entry(pattern).or_insert_with(|| Box::leak(Box::new(regex::Regex::new(pattern).unwrap())))
}

struct Doc {
    stanzas: BTreeMap<String, Stanza>,
    /// The typedef that stands for each identifier a typedef's `xref:` gives.
    shorthand: HashMap<String, String>,
}

impl Doc {
    fn read(path: &str) -> Result<Doc> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
        Doc::parse(&text).with_context(|| format!("reading {path}"))
    }

    fn parse(text: &str) -> Result<Doc> {
        let mut read: Vec<Stanza> = Vec::new();
        for line in text.lines() {
            let line = line.trim_end();
            if line.starts_with('!') {
                continue;
            }
            if line.starts_with('[') {
                let typedef = match line {
                    "[Term]" => false,
                    "[Typedef]" => true,
                    _ => bail!("`{line}` is neither a [Term] nor a [Typedef]"),
                };
                read.push(Stanza { typedef, ..Stanza::default() });
                continue;
            }
            // The tag is all of the first word up to its last colon.
            let word = line.split(char::is_whitespace).next().unwrap_or_default();
            match word.rfind(':').filter(|at| *at > 0) {
                Some(at) => {
                    let Some(stanza) = read.last_mut() else { continue };
                    let (tag, value) = (&line[..at], line[at + 1..].trim_start());
                    if tag == "id" {
                        stanza.id = value.to_string();
                    }
                    stanza.tags.push((tag.to_string(), value.to_string()));
                }
                None if word.len() == line.len() => {}
                None => bail!("cannot read `{line}`"),
            }
        }
        let mut shorthand = HashMap::new();
        for stanza in read.iter().filter(|s| s.typedef) {
            for xref in stanza.names("xref") {
                let core = xref.starts_with("BFO:") || xref.starts_with("RO:");
                if core || !stanza.id.contains(':') {
                    shorthand.entry(xref.to_string()).or_insert_with(|| stanza.id.clone());
                }
            }
        }
        let stanzas = read.into_iter().map(|s| (s.id.clone(), s)).collect();
        Ok(Doc { stanzas, shorthand })
    }

    /// The stanza of an identifier, or of the typedef that stands for it.
    fn stanza(&self, id: &str) -> Option<&Stanza> {
        self.stanzas.get(id).or_else(|| self.stanzas.get(self.shorthand.get(id)?))
    }

    /// The identifier a relationship's predicate stands for.
    fn predicate<'a>(&'a self, code: &'a str) -> &'a str {
        let xrefs = self.stanza(code).map(|s| s.names("xref")).unwrap_or_default();
        xrefs
            .into_iter()
            .find(|x| {
                x.starts_with("BFO:") || x.starts_with("RO:") || (!code.contains(':') && x.contains(':'))
            })
            .unwrap_or(code)
    }

    /// `label (id)`, or the identifier alone where this document has no label for it.
    fn labelled(&self, id: &str) -> String {
        let label = match self.stanza(id) {
            Some(stanza) => stanza.name().filter(|n| !n.is_empty()),
            None => (id == IS_A).then_some("subClassOf"),
        };
        match label {
            Some(label) => format!("{label} ({id})"),
            None => id.to_string(),
        }
    }

    /// What a term has for the property changes are counted by.
    fn group(&self, id: &str, property: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(stanza) = self.stanza(id) {
            let tag = match property {
                "IAO:0100001" => "replaced_by",
                "oio:consider" => "consider",
                "oio:hasOBONamespace" => "namespace",
                "oio:creation_date" => "creation_date",
                "oio:created_by" => "created_by",
                _ => "",
            };
            out.extend(stanza.names(tag).into_iter().map(str::to_string));
            for value in stanza.values("property_value") {
                let Some(parts) = regex(r"^(\S+)\s+(.*)\s+(\S+)(?:\s+\{(.*)\})?$")
                    .captures(value)
                    .or_else(|| regex(r"^(\S+)\s+(\S+)(?:\s+\{(.*)\})?$").captures(value))
                else {
                    continue;
                };
                if self.predicate(&parts[1]) == property {
                    out.push(parts[2].to_string());
                }
            }
        }
        if out.is_empty() {
            match property {
                "id" => out.push(id.to_string()),
                "sh:prefix" => out.extend(id.split_once(':').map(|(prefix, _)| prefix.to_string())),
                _ => {}
            }
        }
        out
    }
}

/// One change: its kind, and its fields in the order they are written.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Change {
    kind: &'static str,
    fields: Vec<(&'static str, String)>,
}

/// The UUID of what `content` was given.
pub(super) fn uuid_of(content: sha1::Sha1) -> String {
    use sha1::Digest;
    let s: String = content.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-4{}-8{}-{}", &s[0..8], &s[8..12], &s[13..16], &s[17..20], &s[20..32])
}

impl Change {
    fn field(&self, name: &str) -> &str {
        self.fields.iter().find(|(f, _)| *f == name).map(|(_, v)| v.as_str()).unwrap_or("None")
    }

    /// The term the change is to.
    fn subject(&self) -> &str {
        match self.kind {
            "EdgeCreation" | "EdgeDeletion" | "MappingCreation" => self.field("subject"),
            _ => self.field("about_node"),
        }
    }

    /// A stable `uuid:` id derived from the change's content, shaped like a
    /// version-4 UUID so the id namespace is uniform.
    fn id(&self) -> String {
        use sha1::{Digest, Sha1};
        let mut h = Sha1::new();
        h.update(self.kind.as_bytes());
        for (k, v) in &self.fields {
            h.update([1u8]);
            h.update(k.as_bytes());
            h.update([2u8]);
            h.update(v.as_bytes());
        }
        format!("uuid:{}", uuid_of(h))
    }
}

fn synonym_predicate(scope: &str) -> Result<&'static str> {
    Ok(match scope {
        "EXACT" => "oio:hasExactSynonym",
        "BROAD" => "oio:hasBroadSynonym",
        "NARROW" => "oio:hasNarrowSynonym",
        "RELATED" => "oio:hasRelatedSynonym",
        other => bail!("`{other}` is no scope of a synonym"),
    })
}

/// What each of `these` holds that is not among `those`.
fn without<'a, T: PartialEq>(these: &'a [T], those: &'a [T]) -> impl Iterator<Item = &'a T> {
    these.iter().filter(move |t| !those.contains(t))
}

fn compare(old: &Doc, new: &Doc) -> Result<Vec<Change>> {
    let mut out: Vec<Change> = Vec::new();
    let nothing = Stanza::default();
    let ids: BTreeSet<&String> = old.stanzas.keys().chain(new.stanzas.keys()).collect();
    for id in ids {
        let (was, is) = (old.stanzas.get(id), new.stanzas.get(id));
        if let (Some(was), Some(is)) = (was, is) {
            if was.typedef != is.typedef {
                bail!("{id} is a [Term] in one document and a [Typedef] in the other");
            }
        }
        let (created, deleted) = (was.is_none(), is.is_none());
        let (was, is) = (was.unwrap_or(&nothing), is.unwrap_or(&nothing));
        let about = || ("about_node", id.clone());
        let mut say = |kind, fields| out.push(Change { kind, fields });

        if created {
            let kind = if is.typedef { "NodeCreation" } else { "ClassCreation" };
            let name = is.name().map(|name| ("name", name.to_string()));
            say(kind, std::iter::once(about()).chain(name).collect());
        }
        if deleted {
            say("NodeDeletion", vec![about()]);
        }

        // A tag is looked into where the lines it has differ, in anything.
        let differs = |tag| {
            let lines = |s: &Stanza| s.values(tag).map(str::to_string).collect::<BTreeSet<_>>();
            lines(was) != lines(is)
        };

        if !created && !deleted && differs("name") {
            match (was.name(), is.name()) {
                (before, Some(after)) => {
                    let mut fields: Vec<_> =
                        before.map(|b| ("old_value", b.to_string())).into_iter().collect();
                    fields.push(("new_value", after.to_string()));
                    fields.push(about());
                    say("NodeRename", fields);
                }
                (Some(before), None) => {
                    say("NodeDeletion", vec![("old_value", before.to_string()), about()])
                }
                (None, None) => {}
            }
        }

        if !deleted && differs("def") {
            match (was.definition()?, is.definition()?) {
                (Some(before), Some(after)) => say(
                    "NodeTextDefinitionChange",
                    vec![("old_value", before), ("new_value", after), about()],
                ),
                (Some(before), None) => say("RemoveTextDefinition", vec![("old_value", before), about()]),
                (None, Some(after)) => say("NewTextDefinition", vec![("new_value", after), about()]),
                (None, None) => {}
            }
        }

        if !deleted {
            let obsolete = |s: &Stanza| s.values("is_obsolete").next().is_some();
            match (obsolete(was), obsolete(is)) {
                (true, false) => say("NodeUnobsoletion", vec![about()]),
                (false, true) => match is.names("replaced_by").first() {
                    Some(by) => say(
                        "NodeObsoletionWithDirectReplacement",
                        vec![about(), ("has_direct_replacement", by.to_string())],
                    ),
                    None => say("NodeObsoletion", vec![about()]),
                },
                _ => {}
            }

            let (before, after) = (was.names("subset"), is.names("subset"));
            for subset in without(&before, &after) {
                say("RemoveNodeFromSubset", vec![about(), ("in_subset", subset.to_string())]);
            }
            for subset in without(&after, &before) {
                say("AddNodeToSubset", vec![about(), ("in_subset", subset.to_string())]);
            }

            if differs("synonym") {
                let (before, after) = (was.synonyms()?, is.synonyms()?);
                for (text, _) in without(&before, &after) {
                    say("RemoveSynonym", vec![("old_value", text.clone()), about()]);
                }
                for (text, scope) in without(&after, &before) {
                    let predicate = synonym_predicate(scope).with_context(|| id.clone())?.to_string();
                    say(
                        "NewSynonym",
                        vec![("new_value", text.clone()), about(), ("predicate", predicate)],
                    );
                }
            }

            let (before, after) = (was.names("xref"), is.names("xref"));
            let xref = || ("predicate", HAS_DBXREF.to_string());
            for object in without(&before, &after) {
                say("RemoveMapping", vec![about(), ("object", object.to_string()), xref()]);
            }
            for object in without(&after, &before) {
                say(
                    "MappingCreation",
                    vec![("subject", id.clone()), xref(), ("object", object.to_string())],
                );
            }
        }

        // The edges of a deleted node are deleted with it. Predicates are read as
        // the document compared from has them, on both sides.
        let edge = |predicate: &str, object: &str| {
            vec![
                ("subject", id.clone()),
                ("predicate", predicate.to_string()),
                ("object", object.to_string()),
            ]
        };
        let (before, after) = (was.names("is_a"), is.names("is_a"));
        for object in without(&before, &after) {
            say("EdgeDeletion", edge(IS_A, object));
        }
        for object in without(&after, &before) {
            say("EdgeCreation", edge(IS_A, object));
        }
        if differs("relationship") {
            let (before, after) = (was.relationships()?, is.relationships()?);
            for (predicate, object) in without(&before, &after) {
                say("EdgeDeletion", edge(old.predicate(predicate), object));
            }
            for (predicate, object) in without(&after, &before) {
                say("EdgeCreation", edge(old.predicate(predicate), object));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The line a mapping is broken after, where a blank allows it.
const WIDTH: usize = 80;

/// Write `key: text` as a line of a YAML mapping `indent` deep: the text plain
/// where a reader takes it for the same text, in single quotes where it would not,
/// and in double quotes where it holds a character outside printable ASCII. A text
/// that runs past the line's width goes on in the next, two deeper.
fn yaml_field(out: &mut String, indent: usize, key: &str, text: &str) {
    let _ = write!(out, "{:indent$}{key}:", "");
    let mut column = indent + key.chars().count() + 1;
    let next_line = format!("\n{:1$}", "", indent + 2);
    let chars: Vec<char> = text.chars().collect();
    if chars.iter().any(|c| !(' '..='~').contains(c)) {
        out.push_str(" \"");
        column += 2;
        let mut start = 0;
        for end in 0..=chars.len() {
            let c = chars.get(end).copied();
            if c.is_none_or(|c| c == '"' || c == '\\' || !(' '..='~').contains(&c)) {
                out.extend(&chars[start..end]);
                column += end - start;
                start = end;
                if let Some(c) = c {
                    let written = escaped(c);
                    out.push_str(&written);
                    column += written.len();
                    start = end + 1;
                }
            }
            let may_break = 0 < end && end + 1 < chars.len() && (c == Some(' ') || start >= end);
            if may_break && column + end.saturating_sub(start) > WIDTH {
                if start < end {
                    out.extend(&chars[start..end]);
                    start = end;
                }
                out.push('\\');
                out.push_str(&next_line);
                column = indent + 2;
                if chars[start] == ' ' {
                    out.push('\\');
                    column += 1;
                }
            }
        }
        out.push_str("\"\n");
        return;
    }
    let quoted = !is_plain(text);
    out.push_str(if quoted { " '" } else { " " });
    column += 1 + usize::from(quoted);
    let mut at = 0;
    while at < chars.len() {
        let blanks = chars[at..].iter().take_while(|c| **c == ' ').count();
        let ends = quoted && (at == 0 || at + blanks == chars.len());
        if blanks == 1 && column > WIDTH && !ends {
            out.push_str(&next_line);
            column = indent + 2;
        } else {
            out.extend(std::iter::repeat_n(' ', blanks));
            column += blanks;
        }
        at += blanks;
        while let Some(c) = chars.get(at).filter(|c| **c != ' ') {
            out.push(*c);
            column += 1;
            if quoted && *c == '\'' {
                out.push('\'');
                column += 1;
            }
            at += 1;
        }
    }
    out.push_str(if quoted { "'\n" } else { "\n" });
}

/// A character of a text in double quotes, by its escape.
fn escaped(c: char) -> String {
    let short = match c {
        '\0' => '0',
        '\u{7}' => 'a',
        '\u{8}' => 'b',
        '\t' => 't',
        '\n' => 'n',
        '\u{b}' => 'v',
        '\u{c}' => 'f',
        '\r' => 'r',
        '\u{1b}' => 'e',
        '"' | '\\' => c,
        '\u{85}' => 'N',
        '\u{a0}' => '_',
        '\u{2028}' => 'L',
        '\u{2029}' => 'P',
        _ => {
            return match c as u32 {
                n @ 0..=0xff => format!("\\x{n:02X}"),
                n @ 0x100..=0xffff => format!("\\u{n:04X}"),
                n => format!("\\U{n:08X}"),
            }
        }
    };
    format!("\\{short}")
}

/// Whether a text of printable ASCII is read as itself with no quotes about it.
fn is_plain(text: &str) -> bool {
    // What a reader takes for something other than text: a switch, a number, a
    // date, nothing.
    let other = regex(concat!(
        r"^(?:yes|Yes|YES|no|No|NO|true|True|TRUE|false|False|FALSE|on|On|ON|off|Off|OFF",
        r"|~|null|Null|NULL|<<|=|!|&|\*",
        r"|[-+]?[0-9][0-9_]*\.[0-9_]*(?:[eE][-+][0-9]+)?",
        r"|\.[0-9][0-9_]*(?:[eE][-+][0-9]+)?",
        r"|[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+\.[0-9_]*",
        r"|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN)",
        r"|[-+]?0b[0-1_]+|[-+]?0[0-7_]+|[-+]?(?:0|[1-9][0-9_]*)|[-+]?0x[0-9a-fA-F_]+",
        r"|[-+]?[1-9][0-9_]*(?::[0-5]?[0-9])+",
        r"|[0-9]{4}-[0-9]{2}-[0-9]{2}",
        r"|[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}(?:[Tt]|[ \t]+)[0-9]{1,2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]*)?",
        r"(?:[ \t]*(?:Z|[-+][0-9]{1,2}(?::[0-9]{2})?))?)$",
    ));
    let first = text.chars().next();
    !(text.is_empty()
        || text.starts_with(' ')
        || text.ends_with(' ')
        || text.starts_with("---")
        || text.starts_with("...")
        || first.is_some_and(|c| "#,[]{}&*!|>'\"%@`".contains(c))
        || (first.is_some_and(|c| "?:-".contains(c)) && matches!(text.as_bytes().get(1), None | Some(b' ')))
        || text.contains(": ")
        || text.ends_with(':')
        || text.contains(" #")
        || other.is_match(text))
}

fn render_yaml(changes: &[Change]) -> String {
    let mut out = String::new();
    for (i, change) in changes.iter().enumerate() {
        if i > 0 {
            out.push_str("\n---\n");
        }
        yaml_field(&mut out, 0, "id", &change.id());
        yaml_field(&mut out, 0, "type", change.kind);
        for (field, value) in &change.fields {
            yaml_field(&mut out, 0, field, value);
        }
    }
    out
}

/// One line of the KGCL language per change that has a sentence there.
fn render_kgcl(changes: &[Change]) -> String {
    let mut out = String::new();
    let mut unsaid = 0;
    for change in changes {
        let is = |field: &str| change.field(field);
        let said = |field: &str| match change.fields.iter().any(|(f, _)| *f == field) {
            true => super::kgx::py_str(change.field(field)),
            false => "None".to_string(),
        };
        let about = is("about_node").replace('\'', "");
        let line = match change.kind {
            "NodeRename" => format!("rename {about} from {} to {}", said("old_value"), said("new_value")),
            "NodeObsoletion" => format!("obsolete {about}"),
            "NodeObsoletionWithDirectReplacement" => {
                format!("obsolete {about} with replacement {}", is("has_direct_replacement"))
            }
            "NodeUnobsoletion" => format!("unobsolete {about}"),
            "NodeDeletion" => format!("delete {about}"),
            "NodeCreation" if change.fields.iter().any(|(f, _)| *f == "name") => {
                format!("create node {about} {}", said("name"))
            }
            "NodeCreation" | "ClassCreation" => format!("create {about}"),
            "NewSynonym" => format!("create synonym {} for {about}", said("new_value")),
            "RemoveSynonym" => format!("remove synonym {} for {about}", said("old_value")),
            "EdgeCreation" => {
                format!("create edge {} {} {}", is("subject"), is("predicate"), is("object"))
            }
            "EdgeDeletion" => {
                format!("delete edge {} {} {}", is("subject"), is("predicate"), is("object"))
            }
            "NewTextDefinition" => format!("add definition {} to {about}", said("new_value")),
            "NodeTextDefinitionChange" if is("old_value").is_empty() => {
                format!("change definition of {about} to {}", said("new_value"))
            }
            "NodeTextDefinitionChange" => {
                format!("change definition of {about} from {} to {}", said("old_value"), said("new_value"))
            }
            "RemoveTextDefinition" => format!("remove definition for {about}"),
            "AddNodeToSubset" => format!("add {about} to subset {}", is("in_subset")),
            "RemoveNodeFromSubset" => format!("remove {about} from subset {}", is("in_subset")),
            _ => {
                unsaid += 1;
                continue;
            }
        };
        out.push_str(&line);
        out.push('\n');
    }
    if unsaid > 0 {
        eprintln!("runoak: {unsaid} changes of mappings have no KGCL sentence and are not in the output");
    }
    out
}

/// Tab-separated rows under the fields they have, in the order the fields are first
/// met. A row without a field has nothing there. Lines end in CR LF.
fn table(rows: &[Vec<(String, String)>]) -> String {
    let mut fields: Vec<&str> = Vec::new();
    for (field, _) in rows.iter().flatten() {
        if !fields.contains(&field.as_str()) {
            fields.push(field);
        }
    }
    let cell = |text: &str| match text.contains(['\t', '"', '\r', '\n']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text.to_string(),
    };
    let line = |cells: Vec<String>| cells.join("\t") + "\r\n";
    let mut out = line(fields.iter().map(|f| cell(f)).collect());
    for row in rows {
        let of = |field: &str| row.iter().find(|(f, _)| f == field).map(|(_, v)| cell(v));
        out.push_str(&line(fields.iter().map(|f| of(f).unwrap_or_default()).collect()));
    }
    out
}

fn render_rows(changes: &[Change]) -> String {
    let rows: Vec<Vec<(String, String)>> = changes
        .iter()
        .map(|change| {
            let mut row = vec![("id".to_string(), change.id()), ("type".to_string(), change.kind.to_string())];
            row.extend(change.fields.iter().map(|(f, v)| (f.to_string(), v.clone())));
            // The two lists an obsoletion has beside its replacement, which hold nothing.
            if matches!(change.kind, "NodeObsoletion" | "NodeObsoletionWithDirectReplacement") {
                row.push(("has_nondirect_replacement".to_string(), String::new()));
                row.push(("associated_change_set".to_string(), String::new()));
            }
            row
        })
        .collect();
    table(&rows)
}

/// How many changes of each kind there are, for each value of the property they are
/// counted by. A term's value is the one it has in the document compared from, else
/// in the other.
fn counted(
    changes: &[Change],
    old: &Doc,
    new: &Doc,
    property: Option<&str>,
) -> BTreeMap<String, Vec<(&'static str, u64)>> {
    let mut groups: HashMap<&str, String> = HashMap::new();
    let mut counts: BTreeMap<String, BTreeMap<&'static str, u64>> = BTreeMap::new();
    for change in changes {
        let subject = change.subject();
        let group = groups.entry(subject).or_insert_with(|| {
            let values = property.map(|p| {
                let before = old.group(subject, p);
                if before.is_empty() { new.group(subject, p) } else { before }
            });
            match values.unwrap_or_default().as_slice() {
                [one] => one.clone(),
                [] => RESIDUAL.to_string(),
                many => {
                    eprintln!("runoak: {subject} has more than one {}: {many:?}", property.unwrap_or_default());
                    RESIDUAL.to_string()
                }
            }
        });
        *counts.entry(group.clone()).or_default().entry(change.kind).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(group, kinds)| {
            let sum = |of: &[&str]| of.iter().filter_map(|k| kinds.get(k)).sum::<u64>();
            let obsoletion = sum(&["NodeObsoletion", "NodeObsoletionWithDirectReplacement"]);
            let synonym = sum(&["NewSynonym", "RemoveSynonym"]);
            let mut row: Vec<(&'static str, u64)> = kinds.into_iter().collect();
            row.push(("All_Obsoletion", obsoletion));
            row.push(("All_Synonym", synonym));
            (group, row)
        })
        .collect()
}

fn render_md(changes: &[Change], new: &Doc) -> String {
    /// (kind, title, header)
    const SECTIONS: &[(&str, &str, &str)] = &[
        ("ClassCreation", "Classes added", "| Term |"),
        ("NodeCreation", "Other nodes added", "| Term |"),
        ("NodeDeletion", "Nodes removed", "| Term |"),
        ("NodeRename", "Nodes renamed", "| ID | Old Label | New Label |"),
        ("NewTextDefinition", "Text definitions added", "| Term | New Text Definition |"),
        ("RemoveTextDefinition", "Text definitions removed", "| Term | Removed Text Definition |"),
        (
            "NodeTextDefinitionChange",
            "Text definitions changed",
            "| Term | Old Text Definition | New Text Definition |",
        ),
        ("NewSynonym", "Synonyms added", "| Term | New Synonym | Predicate |"),
        ("RemoveSynonym", "Synonyms removed", "| Term | Removed Synonym |"),
        ("MappingCreation", "Mappings added", "| Subject | Predicate | Object |"),
        ("RemoveMapping", "Mappings removed", "| Subject | Predicate | Object |"),
        ("AddNodeToSubset", "Nodes added to subset", "| Term | Subset |"),
        ("RemoveNodeFromSubset", "Nodes removed from subset", "| Term | Subset |"),
        ("EdgeCreation", "Relationships added", "| Subject | Predicate | Object|"),
        ("EdgeDeletion", "Relationships removed", "| Subject| Predicate| Object|"),
        ("NodeObsoletionWithDirectReplacement", "Nodes obsoleted with replacement", "| Term | Replacement |"),
        ("NodeObsoletion", "Nodes obsoleted without replacement", "| Term |"),
        ("NodeUnobsoletion", "Nodes unobsoleted", "| Term |"),
    ];
    // Some rows have a run of blanks ahead of their last cell, which a table shows
    // as none.
    let (wide, wider) = (" ".repeat(16), " ".repeat(18));
    let mut out = String::new();
    for (kind, title, header) in SECTIONS {
        let rows: BTreeSet<String> = changes
            .iter()
            .filter(|c| c.kind == *kind)
            .map(|c| {
                let term = new.labelled(c.subject());
                let is = |field: &str| c.field(field);
                match *kind {
                    "NodeRename" => {
                        format!("| {} | {} | {} |", c.subject(), is("old_value"), is("new_value"))
                    }
                    "NewTextDefinition" => format!("| {term} | {} |", is("new_value")),
                    "RemoveTextDefinition" | "RemoveSynonym" => format!("| {term} | {} |", is("old_value")),
                    "NodeTextDefinitionChange" => {
                        format!("| {term} | {} |{wider}{} |", is("old_value"), is("new_value"))
                    }
                    "NewSynonym" => format!("| {term} | {} | {} |", is("new_value"), is("predicate")),
                    "MappingCreation" | "RemoveMapping" => {
                        format!("| {term} | {} | {} |", is("predicate"), new.labelled(is("object")))
                    }
                    "AddNodeToSubset" | "RemoveNodeFromSubset" => format!("| {term} | {} |", is("in_subset")),
                    "EdgeCreation" | "EdgeDeletion" => format!(
                        "| {term} | {} |{wide}{} |",
                        new.labelled(is("predicate")),
                        new.labelled(is("object"))
                    ),
                    "NodeObsoletionWithDirectReplacement" => {
                        format!("| {term} |{wider}{} |", new.labelled(is("has_direct_replacement")))
                    }
                    _ => format!("| {term} |"),
                }
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        let columns = header.matches('|').count() - 1;
        let _ = write!(
            out,
            "<details>\n<summary>{title}: {}</summary>\n\n{header}\n{}\n",
            rows.len(),
            "----|".repeat(columns)
        );
        for row in rows {
            out.push_str(&row);
            out.push('\n');
        }
        out.push_str("\n</details>\n\n");
    }
    out
}

pub struct DiffArgs {
    pub old_path: String,
    pub new_path: String,
    pub output: Option<String>,
    pub output_type: String,
    pub statistics: bool,
    pub group_by: Option<String>,
}

pub fn run(args: &DiffArgs) -> Result<()> {
    let report = report(args)?;
    match &args.output {
        Some(p) => std::fs::write(p, report).with_context(|| format!("writing {p}"))?,
        None => print!("{report}"),
    }
    Ok(())
}

fn report(args: &DiffArgs) -> Result<String> {
    let old = Doc::read(&args.old_path)?;
    let new = Doc::read(&args.new_path)?;
    let changes = compare(&old, &new)?;
    Ok(match (args.output_type.as_str(), args.statistics) {
        ("yaml", false) => render_yaml(&changes),
        ("kgcl", false) => render_kgcl(&changes),
        ("md", false) => render_md(&changes, &new),
        ("csv" | "tsv", false) => render_rows(&changes),
        ("csv" | "tsv", true) => {
            let rows: Vec<Vec<(String, String)>> = counted(&changes, &old, &new, args.group_by.as_deref())
                .into_iter()
                .map(|(group, kinds)| {
                    std::iter::once(("group".to_string(), group))
                        .chain(kinds.into_iter().map(|(k, n)| (k.to_string(), n.to_string())))
                        .collect()
                })
                .collect();
            table(&rows)
        }
        ("yaml", true) => {
            let mut out = String::new();
            for (group, kinds) in counted(&changes, &old, &new, args.group_by.as_deref()) {
                let _ = writeln!(out, "{group}:");
                for (kind, n) in kinds {
                    let _ = writeln!(out, "  {kind}: {n}");
                }
            }
            if out.is_empty() { "{}\n".to_string() } else { out }
        }
        (other, true) => bail!("unsupported --output-type `{other}` with --statistics (yaml, csv, tsv)"),
        (other, false) => bail!("unsupported --output-type `{other}` (yaml, kgcl, csv, tsv, md)"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/runoak-diff");

    fn recorded(name: &str) -> String {
        std::fs::read_to_string(format!("{DIR}/{name}")).unwrap()
    }

    /// What the command writes of the two documents of the fixture.
    fn written(output_type: &str, statistics: bool) -> String {
        report(&DiffArgs {
            old_path: format!("{DIR}/before.obo"),
            new_path: format!("{DIR}/after.obo"),
            output: None,
            output_type: output_type.to_string(),
            statistics,
            group_by: statistics.then(|| "oio:hasOBONamespace".to_string()),
        })
        .unwrap()
    }

    /// The parts of a text in alphabetical order, since a recording has them in the
    /// order of the run that made it.
    fn sorted<'a>(parts: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
        let mut parts: Vec<&str> = parts.collect();
        parts.sort_unstable();
        parts
    }

    #[test]
    fn the_yaml_report_has_every_change_as_recorded() {
        // The id of a change is its own in every recording.
        let changes = |text: &'static str| {
            sorted(text.split("\n---\n").map(|change| {
                let (id, change) = change.split_once('\n').unwrap();
                assert!(id.starts_with("id: uuid:"), "{id}");
                change
            }))
        };
        let (ours, theirs) = (written("yaml", false).leak(), recorded("report.yaml").leak());
        assert_eq!(changes(ours), changes(theirs));
    }

    #[test]
    fn the_kgcl_report_has_every_sentence_as_recorded() {
        let (ours, theirs) = (written("kgcl", false), recorded("report.kgcl"));
        assert_eq!(sorted(ours.split_inclusive('\n')), sorted(theirs.split_inclusive('\n')));
    }

    #[test]
    fn the_markdown_report_has_every_section_as_recorded() {
        let sections = |text: &'static str| {
            let mut sections: Vec<(&str, Vec<&str>, &str)> = text
                .split_inclusive("</details>\n\n")
                .map(|section| {
                    let (head, rows) = section.split_once("----|\n").unwrap();
                    let (rows, end) = rows.split_at(rows.find("\n\n").unwrap());
                    (head, sorted(rows.lines()), end)
                })
                .collect();
            sections.sort();
            sections
        };
        let (ours, theirs) = (written("md", false).leak(), recorded("report.md").leak());
        assert_eq!(sections(ours), sections(theirs));
    }

    /// The fields of a table, and its rows by the fields each has something under.
    fn rows(text: &str) -> (BTreeSet<&str>, Vec<BTreeMap<&str, &str>>) {
        let mut lines = text.split_terminator("\r\n").map(|line| line.split('\t').collect::<Vec<_>>());
        let fields = lines.next().unwrap();
        let mut rows: Vec<BTreeMap<&str, &str>> = lines
            .map(|cells| {
                assert_eq!(cells.len(), fields.len(), "{cells:?}");
                let row = fields.iter().copied().zip(cells);
                row.filter(|(field, cell)| !cell.is_empty() && *field != "id").collect()
            })
            .collect();
        rows.sort();
        (fields.into_iter().collect(), rows)
    }

    #[test]
    fn the_tables_have_every_row_as_recorded() {
        for (output_type, statistics, name) in
            [("csv", false, "report.csv"), ("tsv", false, "report.csv"), ("csv", true, "counts.csv")]
        {
            let (ours, theirs) = (written(output_type, statistics), recorded(name));
            assert_eq!(rows(&ours), rows(&theirs), "{name}");
        }
    }

    #[test]
    fn the_counts_are_as_recorded_in_yaml() {
        let read = |text: &str| serde_yaml::from_str::<BTreeMap<String, BTreeMap<String, u64>>>(text).unwrap();
        assert_eq!(read(&written("yaml", true)), read(&recorded("counts.yaml")));
    }
}
