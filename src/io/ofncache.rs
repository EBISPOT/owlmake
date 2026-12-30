//! The state an `*.ofn` file one command of a build hands another carries about
//! the ontology it stands in for, held in a companion file rather than in the
//! document's own bytes.
//!
//! Such a file has to carry things the syntax cannot say: the xmlns block of the
//! RDF/XML the ontology was read from, the syntax it was read in, which anonymous
//! expressions were ONE blank node, whether the prefix map was cleared, of which
//! datatype its bare strings are.
//!
//! Only a file of the run's own has a companion ([`companion_path`]): one in the
//! directory the run works in, which is removed when the run ends. A file a step
//! names is a document of the repository's and says what its text says, no more:
//! a step that reads one reads the same whichever command wrote it, and nothing
//! is left beside it.
//!
//! # What makes a companion honest
//!
//! State kept beside a file is a lie the moment something else rewrites the
//! file, and one path is written by a later step of the same build. So the
//! companion names the exact bytes it describes. A rewrite changes those bytes
//! and the fingerprint no longer matches, and a companion that does not match is
//! not consulted; it is never a stale answer.
//!
//! A rewrite that produces byte-identical output leaves the companion valid, and
//! that is correct rather than lucky: it describes the same document.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::io::imports::Origin;
use crate::model::{DocLabel, ImportSource, Opened, ReadFrom};

/// The state a companion carries.
#[derive(Default, Debug, Clone)]
pub struct Markers {
    /// The syntax of the document the ontology was read from, where that is not
    /// the functional one this file is in.
    pub syntax: Option<crate::io::Format>,
    pub prefixes_cleared: bool,
    /// Nothing is read for what the ontology says it imports
    /// ([`crate::model::Model::imports_unread`]).
    pub imports_unread: bool,
    /// The strings with no datatype are `xsd:string`
    /// ([`crate::model::Model::plain_literals_typed`]).
    pub strings_typed: bool,
    pub rdf_prefixes: Vec<(String, String)>,
    pub explicit_prefixes: Vec<(String, String)>,
    pub idspaces: Vec<(String, String)>,
    /// owner IRI → structure hashes of the anonymous expressions that shared a node.
    pub anonshare: HashMap<String, HashSet<u64>>,
    /// owner IRI → the `(class, property, filler)` keys the RDF scan derived.
    pub sharedowner: HashMap<String, HashSet<String>>,
    /// entity IRI → its label among the ontology and those it once imported, where
    /// it imports none of them any more.
    pub labels: HashMap<String, DocLabel>,
    /// The documents of the ontology's imports closure, where that outlives its
    /// imports ([`crate::model::ImportsClosure::outlives_imports`]) and no import
    /// says what it is of.
    pub closure: Vec<ImportSource>,
    /// The axioms of the document that a command made and none stated, each as a line of
    /// functional syntax, in order ([`crate::model::Model::made_of_one`]).
    pub made_of_one: Vec<String>,
    /// The counts of the run, where the document names its unnamed individuals by the
    /// numbers they have in the run ([`crate::io::hand_on`]).
    pub counts: Option<crate::io::Counts>,
    /// How the ontology came to be open.
    pub opened: Opened,
}

impl Markers {
    pub fn is_empty(&self) -> bool {
        self.syntax.is_none()
            && !self.prefixes_cleared
            && !self.imports_unread
            && !self.strings_typed
            && self.rdf_prefixes.is_empty()
            && self.explicit_prefixes.is_empty()
            && self.idspaces.is_empty()
            && self.anonshare.is_empty()
            && self.sharedowner.is_empty()
            && self.labels.is_empty()
            && self.closure.is_empty()
            && self.made_of_one.is_empty()
            && self.counts.is_none()
            && self.opened == Opened::default()
    }
}

/// Where a document's companion lives: a directory beside it. `None` for a
/// document that is not a file of the run's own, which has none.
pub fn companion_path(doc: &Path) -> Option<PathBuf> {
    if !crate::build::is_work_file(doc) {
        return None;
    }
    let dir = doc.parent()?;
    let name = doc.file_name()?.to_str()?;
    Some(dir.join(".omcache").join(format!("{name}.omcache")))
}

/// The fingerprint of the bytes a companion describes: length and a content
/// hash. Length alone is far too weak — a rewrite that preserves size is exactly
/// the case a cache must not survive — so the hash is over every byte.
pub fn fingerprint(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{}:{:016x}", bytes.len(), h)
}

fn enc(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .filter(|(p, ns)| !p.is_empty() && !p.contains(' ') && !ns.contains(' '))
        .map(|(p, ns)| format!("{p}={ns}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn dec(rest: &str) -> Vec<(String, String)> {
    rest.split_whitespace()
        .filter_map(|kv| kv.split_once('=').map(|(a, b)| (a.to_string(), b.to_string())))
        .collect()
}

/// Write the companion for a document whose bytes are `doc`. Best-effort: a
/// companion that cannot be written is a cache that will miss, not a failed
/// build, so the caller's write still stands.
pub fn write(doc_path: &Path, doc: &[u8], m: &Markers) {
    let Some(p) = companion_path(doc_path) else { return };
    if m.is_empty() {
        // Nothing to carry — and any companion left from a previous write
        // describes a document that no longer exists here.
        let _ = std::fs::remove_file(&p);
        return;
    }
    let mut out = String::new();
    out.push_str("#omcache 1\n");
    out.push_str(&format!("#doc {}\n", fingerprint(doc)));
    if let Some(syntax) = m.syntax {
        out.push_str(&format!("#syntax {syntax}\n"));
    }
    if let Some(crate::io::Counts { nodes, unlabelled, made }) = m.counts {
        out.push_str(&format!("#counts {nodes} {unlabelled} {made}\n"));
    }
    if m.prefixes_cleared {
        out.push_str("#prefixes-cleared\n");
    }
    if m.imports_unread {
        out.push_str("#imports-unread\n");
    }
    if m.strings_typed {
        out.push_str("#strings-typed\n");
    }
    for (tag, pairs) in [
        ("#rdfxmlns ", &m.rdf_prefixes),
        ("#explicit-prefixes ", &m.explicit_prefixes),
        ("#idspaces ", &m.idspaces),
    ] {
        let j = enc(pairs);
        if !j.is_empty() {
            out.push_str(tag);
            out.push_str(&j);
            out.push('\n');
        }
    }
    // Owner-keyed lines are the bulk — MONDO carries 2,189 `#sharedowner` lines
    // on a 102 MB document — so they are written straight out in sorted order
    // rather than through any intermediate structure.
    let mut owners: Vec<&String> = m.anonshare.keys().collect();
    owners.sort();
    for owner in owners {
        let sigs = &m.anonshare[owner];
        if owner.contains(' ') || sigs.is_empty() {
            continue;
        }
        let mut v: Vec<String> = sigs.iter().map(|h| format!("{h:x}")).collect();
        v.sort();
        out.push_str(&format!("#anonshare {owner} {}\n", v.join(" ")));
    }
    let mut owners: Vec<&String> = m.sharedowner.keys().collect();
    owners.sort();
    for owner in owners {
        let keys = &m.sharedowner[owner];
        if owner.contains(' ') || keys.is_empty() {
            continue;
        }
        let mut v: Vec<String> = keys.iter().map(|k| k.replace('\u{1}', "\u{2}")).collect();
        v.sort();
        if v.iter().any(|k| k.contains(' ')) {
            continue;
        }
        out.push_str(&format!("#sharedowner {owner} {}\n", v.join(" ")));
    }
    let mut labels: Vec<_> = m.labels.iter().collect();
    labels.sort_by_key(|(iri, _)| *iri);
    // A literal's text is quoted, and an IRI stands bare.
    for (iri, label) in labels.into_iter().filter(|(iri, _)| !iri.contains(' ')) {
        let label = match label {
            DocLabel::Literal(text) => serde_json::Value::from(text.as_str()).to_string(),
            DocLabel::Iri(iri) => iri.clone(),
        };
        out.push_str(&format!("#label {iri} {label}\n"));
    }
    // Whatever reads this runs in a folder of its own.
    for source in &m.closure {
        let (file, address) = match &source.origin {
            Origin::File(path) => (Some(std::path::absolute(path).unwrap_or_else(|_| path.clone())), None),
            Origin::Web(address) => (None, Some(address)),
        };
        out.push_str(&format!("#closure {}\n", serde_json::json!([source.iri, file, address])));
    }
    for axiom in &m.made_of_one {
        out.push_str(&format!("#made-of-one {}\n", serde_json::Value::from(axiom.as_str())));
    }
    if m.opened != Opened::default() {
        let Opened { from, unnamed, named, imports_named, read_back } = &m.opened;
        let (file, iri) = match from {
            Some(ReadFrom::File(path)) => (Some(std::path::absolute(path).unwrap_or_else(|_| path.clone())), None),
            Some(ReadFrom::Iri(iri)) => (None, Some(iri)),
            None => (None, None),
        };
        out.push_str(&format!("#opened {}\n", serde_json::json!([file, iri, unnamed, named, imports_named, read_back])));
    }
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&p, out);
}

/// Read the companion for `doc_path`, if it describes exactly the bytes `doc`.
///
/// A companion whose fingerprint does not match the document is IGNORED, not
/// repaired and not trusted: something rewrote the file since it was written,
/// and what it says about the old bytes says nothing about the new ones.
pub fn read(doc_path: &Path, doc: &[u8]) -> Option<Markers> {
    let p = companion_path(doc_path)?;
    let text = std::fs::read_to_string(&p).ok()?;
    let want = fingerprint(doc);
    let stamped = text.lines().find_map(|l| l.strip_prefix("#doc "))?;
    if stamped.trim() != want {
        return None;
    }
    let mut m = Markers::default();
    for l in text.lines() {
        if l.trim_end() == "#prefixes-cleared" {
            m.prefixes_cleared = true;
        } else if l.trim_end() == "#imports-unread" {
            m.imports_unread = true;
        } else if l.trim_end() == "#strings-typed" {
            m.strings_typed = true;
        } else if let Some(r) = l.strip_prefix("#syntax ") {
            m.syntax = crate::io::Format::from_name(r.trim()).ok();
        } else if let Some(r) = l.strip_prefix("#counts ") {
            let mut counts = r.split_whitespace().map(str::parse);
            let mut count = || counts.next()?.ok();
            m.counts = Some(crate::io::Counts { nodes: count()?, unlabelled: count()?, made: count()? });
        } else if let Some(r) = l.strip_prefix("#rdfxmlns ") {
            m.rdf_prefixes = dec(r);
        } else if let Some(r) = l.strip_prefix("#explicit-prefixes ") {
            m.explicit_prefixes = dec(r);
        } else if let Some(r) = l.strip_prefix("#idspaces ") {
            m.idspaces = dec(r);
        } else if let Some(r) = l.strip_prefix("#anonshare ") {
            let mut it = r.split_whitespace();
            if let Some(owner) = it.next() {
                m.anonshare.insert(
                    owner.to_string(),
                    it.filter_map(|h| u64::from_str_radix(h, 16).ok()).collect(),
                );
            }
        } else if let Some((iri, label)) = l.strip_prefix("#label ").and_then(|r| r.split_once(' ')) {
            let label = match serde_json::from_str(label) {
                Ok(text) => DocLabel::Literal(text),
                Err(_) => DocLabel::Iri(label.to_string()),
            };
            m.labels.insert(iri.to_string(), label);
        } else if let Some(r) = l.strip_prefix("#closure ") {
            let (iri, file, address): (String, Option<PathBuf>, Option<String>) = serde_json::from_str(r).ok()?;
            let origin = file.map(Origin::File).or(address.map(Origin::Web))?;
            m.closure.push(ImportSource { iri, origin, direct: false });
        } else if let Some(r) = l.strip_prefix("#made-of-one ") {
            m.made_of_one.push(serde_json::from_str(r).ok()?);
        } else if let Some(r) = l.strip_prefix("#opened ") {
            type Stated = (Option<PathBuf>, Option<String>, u32, u32, bool, u32);
            let (file, iri, unnamed, named, imports_named, read_back): Stated = serde_json::from_str(r).ok()?;
            let from = file.map(ReadFrom::File).or(iri.map(ReadFrom::Iri));
            m.opened = Opened { from, unnamed, named, imports_named, read_back };
        } else if let Some(r) = l.strip_prefix("#sharedowner ") {
            let mut it = r.split_whitespace();
            if let Some(owner) = it.next() {
                m.sharedowner.insert(
                    owner.to_string(),
                    it.map(|k| k.replace('\u{2}', "\u{1}")).collect(),
                );
            }
        }
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A working directory of a build: a document has a companion in no other.
    fn scratch(tag: &str) -> PathBuf {
        let d = crate::scratch::dir().join(format!(".owlmake-work-{tag}"));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample() -> Markers {
        let mut m = Markers { prefixes_cleared: true, syntax: Some(crate::io::Format::Obo), ..Default::default() };
        m.rdf_prefixes = vec![("obo".into(), "http://purl.obolibrary.org/obo/".into())];
        m.anonshare.insert("http://x/A".into(), [1u64, 2].into_iter().collect());
        m.sharedowner.insert("http://x/B".into(), ["k1\u{1}k2".to_string()].into_iter().collect());
        m.labels.insert("http://x/C".into(), DocLabel::Literal("a \"label\"\nof two lines".into()));
        m.labels.insert("http://x/D".into(), DocLabel::Iri("http://x/name".into()));
        m.closure = vec![
            ImportSource::file("http://x/part.owl".into(), "/a folder/part.ofn".into()),
            ImportSource { iri: "http://x/web.owl".into(), origin: Origin::Web("http://y/w.owl".into()), direct: false },
        ];
        m.made_of_one = vec!["EquivalentClasses(Annotation(rdfs:comment \"of\ntwo\") <http://x/A> <http://x/A>)".into()];
        m.opened = Opened { from: Some(ReadFrom::File("/a folder/x.ofn".into())), unnamed: 3, named: 4, imports_named: true, read_back: 1 };
        m
    }

    #[test]
    fn round_trips_through_the_companion() {
        let dir = scratch("roundtrip");
        let doc = dir.join("x.ofn");
        let bytes = b"Ontology(<http://x/>)\n";
        std::fs::write(&doc, bytes).unwrap();
        write(&doc, bytes, &sample());
        let back = read(&doc, bytes).expect("companion describes these bytes");
        assert!(back.prefixes_cleared);
        assert_eq!(back.syntax, Some(crate::io::Format::Obo));
        assert_eq!(back.rdf_prefixes.len(), 1);
        assert_eq!(back.anonshare["http://x/A"].len(), 2);
        assert_eq!(back.sharedowner["http://x/B"].iter().next().unwrap(), "k1\u{1}k2");
        assert_eq!(back.labels, sample().labels);
        assert_eq!(back.closure, sample().closure);
        assert_eq!(back.made_of_one, sample().made_of_one);
        assert_eq!(back.opened, sample().opened);
    }

    /// The guard that makes a companion honest: another step rewrites the
    /// document, and what the companion says about the old bytes is withdrawn.
    #[test]
    fn a_rewritten_document_withdraws_its_companion() {
        let dir = scratch("rewrite");
        let doc = dir.join("x.ofn");
        let before = b"Ontology(<http://x/>)\n";
        std::fs::write(&doc, before).unwrap();
        write(&doc, before, &sample());
        assert!(read(&doc, before).is_some());
        // Same length, different bytes — the case a length check would miss.
        let after = b"Ontology(<http://y/>)\n";
        assert_eq!(before.len(), after.len());
        std::fs::write(&doc, after).unwrap();
        assert!(read(&doc, after).is_none(), "a companion must not survive a rewrite");
    }

    #[test]
    fn nothing_to_carry_leaves_no_companion() {
        let dir = scratch("empty");
        let doc = dir.join("x.ofn");
        let bytes = b"Ontology(<http://x/>)\n";
        std::fs::write(&doc, bytes).unwrap();
        write(&doc, bytes, &sample());
        assert!(companion_path(&doc).unwrap().exists());
        write(&doc, bytes, &Markers::default());
        assert!(!companion_path(&doc).unwrap().exists(), "a stale companion is removed");
    }

    /// A file a step names is a document of the repository's, whatever its name
    /// and directory: it has no companion, to write or to read.
    #[test]
    fn a_file_of_the_repository_has_no_companion() {
        for doc in ["tmp/mondo.owl.ofn", "efo-edit.owl.ofn", "x.ofn", "tmp/.owlmake-work-1.ofn"] {
            assert_eq!(companion_path(Path::new(doc)), None, "{doc}");
        }
    }
}
