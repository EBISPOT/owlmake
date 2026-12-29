//! The prefixes the rules of a ruleset are read by, and its CURIEs are written with; and
//! the extended maps that say which namespace an IRI is meant to be in.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use anyhow::{bail, Context, Result};

/// Prefixes and the namespaces they stand for, in the order in which one is looked for
/// that shortens an IRI: of two namespaces of one length the first is used.
#[derive(Debug, Default)]
pub struct PrefixMap {
    declared: Vec<(String, String)>,
    /// The IRIs asked for as a CURIE that no namespace begins.
    unshortened: RefCell<BTreeSet<String>>,
}

impl PrefixMap {
    /// The prefixes `declared` declares, a later one of a name in place of an earlier.
    pub fn new(declared: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut names: Vec<String> = Vec::new();
        let mut namespaces: HashMap<String, String> = HashMap::new();
        for (name, namespace) in declared {
            if namespaces.insert(name.clone(), namespace).is_none() {
                names.push(name);
            }
        }
        let hashes: Vec<i32> = names.iter().map(|name| crate::owlapi_hash::java_string_hash(name)).collect();
        let declared = crate::hash_table::read_back(&hashes)
            .into_iter()
            .filter_map(|at| namespaces.remove_entry(&names[at]))
            .collect();
        PrefixMap { declared, unshortened: RefCell::default() }
    }

    /// The IRI `id` stands for, or `id` itself where it is an IRI or has no prefix. The
    /// prefix, where it is one that nothing declares.
    pub fn expand(&self, id: &str) -> std::result::Result<String, String> {
        if id.starts_with("http") {
            return Ok(id.to_string());
        }
        let Some((prefix, local)) = id.split_once(':') else { return Ok(id.to_string()) };
        match self.declared.iter().find(|(name, _)| name == prefix) {
            Some((_, namespace)) => Ok(format!("{namespace}{local}")),
            None => Err(prefix.to_string()),
        }
    }

    /// The IRI a ruleset names: a CURIE, or an IRI in angle brackets.
    pub fn entity(&self, written: &str) -> Result<String> {
        if let Some(iri) = written.strip_prefix('<').and_then(|w| w.strip_suffix('>')) {
            return Ok(iri.to_string());
        }
        if !written.contains(':') {
            bail!("`{written}` is no CURIE");
        }
        match self.expand(written) {
            Ok(iri) => Ok(iri),
            Err(prefix) => bail!("`{written}`: the prefix `{prefix}` is not declared"),
        }
    }

    /// The prefix and the local name of an IRI, by the longest namespace that begins it.
    pub fn split<'a>(&self, iri: &'a str) -> Option<(&str, &'a str)> {
        let mut found: Option<&(String, String)> = None;
        for prefix in &self.declared {
            if iri.starts_with(&prefix.1) && prefix.1.len() > found.map_or(0, |f| f.1.len()) {
                found = Some(prefix);
            }
        }
        if found.is_none() {
            self.unshortened.borrow_mut().insert(iri.to_string());
        }
        found.map(|(name, namespace)| (name.as_str(), &iri[namespace.len()..]))
    }

    /// An IRI as a CURIE, or as it is where no namespace begins it.
    pub fn shorten(&self, iri: &str) -> String {
        self.split(iri).map_or_else(|| iri.to_string(), |(name, local)| format!("{name}:{local}"))
    }

    /// Each IRI that was to be shortened and could not be.
    pub fn unshortened(&self) -> Vec<String> {
        self.unshortened.borrow().iter().cloned().collect()
    }
}

/// An extended prefix map: the one namespace each prefix has, and the other ways its IRIs
/// are written (`https://identifiers.org/uberon/UBERON:0000001`).
pub struct Extended(Vec<super::converter::Record>);

impl Extended {
    /// The map of that name, `obo` for the one owlmake has, or the one in a file.
    pub fn named(name: &str) -> Result<Extended> {
        let text = match name {
            "obo" => include_str!("prefix_maps/sssom-cli-obo.json").to_string(),
            file => std::fs::read_to_string(file).with_context(|| format!("reading the prefix map {file}"))?,
        };
        Ok(Extended(serde_json::from_str(&text).with_context(|| format!("the prefix map {name}"))?))
    }

    /// Each prefix, with its namespace.
    pub fn declared(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.0.iter().map(|record| (record.prefix.clone(), record.uri_prefix.clone()))
    }

    /// What writes an IRI in the namespace its prefix has, whichever way it is written.
    pub fn canonical(&self) -> impl Fn(&str) -> String + '_ {
        // The longest text of the map that an IRI begins with says which prefix it has. There
        // are thousands of texts and few lengths, so each length is looked up in turn.
        let mut namespaces: HashMap<&str, &str> = HashMap::new();
        for record in &self.0 {
            for written in std::iter::once(&record.uri_prefix).chain(&record.uri_prefix_synonyms) {
                namespaces.insert(written, &record.uri_prefix);
            }
        }
        let lengths: BTreeSet<usize> = namespaces.keys().map(|written| written.len()).collect();
        move |iri| {
            let known = lengths.iter().rev().filter_map(|length| iri.split_at_checked(*length));
            known
                .filter_map(|(start, local)| namespaces.get(start).map(|namespace| format!("{namespace}{local}")))
                .next()
                .unwrap_or_else(|| iri.to_string())
        }
    }
}
