//! The IRIs of nodes that a change creates with a label and no name.
//!
//! Until all changes are read such a node has a place holder, an IRI under [`BASE`], and
//! then each is given an IRI: the lowest number of a range that no entity has, or one under
//! a prefix for the time being, made from the node's label. The same changes to the same
//! ontology so give the same IRIs.

use std::collections::{BTreeMap, HashSet};

use super::{Change, What};

pub(crate) const BASE: &str = "https://w3id.org/kgcl/autoid/";

/// Where the IRIs come from.
#[derive(Clone, Debug)]
pub(crate) enum Source {
    /// `prefix` and a number of `width` digits, from `low` to `high`.
    Range { prefix: String, width: usize, low: i64, high: i64 },
    /// `prefix` and a UUID.
    ForTheTimeBeing { prefix: String },
}

/// Give the nodes of `changes` that have a place holder an IRI from `source` that `taken`
/// has not. An error is what a node lacks.
pub(crate) fn allocate(changes: &mut [Change], source: Option<&Source>, mut taken: HashSet<String>) -> Result<(), String> {
    let labels: BTreeMap<String, String> = changes
        .iter()
        .filter_map(|change| match &change.what {
            What::Create { node, .. } => Some((node.clone(), change.new.value.clone().unwrap_or_default())),
            _ => None,
        })
        .collect();
    let mut given: BTreeMap<String, String> = BTreeMap::new();
    for change in changes {
        for iri in change.what.iris() {
            if !iri.starts_with(BASE) {
                continue;
            }
            if !given.contains_key(iri.as_str()) {
                let source = source.ok_or(
                    "Cannot generate automatic IDs: no range of IDs is given (--auto-id-prefix and --auto-id-min, \
                     --auto-id-range-file, or --auto-id-temp-prefix)",
                )?;
                let label = labels.get(iri.as_str()).map_or("", String::as_str);
                let new = source.next(label, &taken).ok_or("Cannot generate automatic IDs: the range has no free ID left")?;
                taken.insert(new.clone());
                given.insert(iri.clone(), new);
            }
            iri.clone_from(&given[iri.as_str()]);
        }
    }
    Ok(())
}

impl Source {
    fn next(&self, label: &str, taken: &HashSet<String>) -> Option<String> {
        match self {
            Source::Range { prefix, width, low, high } => {
                (*low..=*high).map(|number| format!("{prefix}{number:0width$}")).find(|iri| !taken.contains(iri))
            }
            Source::ForTheTimeBeing { prefix } => {
                (0..).map(|time| format!("{prefix}{}", uuid(&format!("{time}\n{label}")))).find(|iri| !taken.contains(iri))
            }
        }
    }
}

/// A UUID that stands for `text`, of the version that is free to be made so.
fn uuid(text: &str) -> String {
    let hash = crate::cmd::config_check::sha256_hex(text.as_bytes());
    format!("{}-{}-8{}-8{}-{}", &hash[..8], &hash[8..12], &hash[13..16], &hash[17..20], &hash[20..32])
}
