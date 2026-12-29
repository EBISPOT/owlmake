//! The prefixes the rules of a ruleset are read by, and its CURIEs are written with.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use anyhow::{bail, Result};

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
