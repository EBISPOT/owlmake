//! The IRIs of nodes that a change creates with a label and no name, and the ranges of
//! numbers that new IRIs are made of.
//!
//! Until all changes are read such a node has a place holder, an IRI under [`BASE`], and
//! then each is given an IRI: the lowest number of a range that no entity has, or one under
//! a prefix for the time being, made from the node's label. The same changes to the same
//! ontology so give the same IRIs.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};

use super::{Change, What};

pub(crate) const BASE: &str = "https://w3id.org/kgcl/autoid/";

/// Where the IRIs come from.
#[derive(Clone, Debug)]
pub(crate) enum Source {
    Range(Range),
    /// `prefix` and a UUID.
    ForTheTimeBeing { prefix: String },
}

/// The IRIs of `prefix` and a number of `width` digits, from `low` to `high`.
#[derive(Clone, Debug)]
pub(crate) struct Range {
    pub(crate) prefix: String,
    width: usize,
    pub(crate) low: i64,
    pub(crate) high: i64,
}

impl Range {
    /// The range options state: `above` is the number above its last, which has 1000 numbers
    /// where none is stated, and an IRI has 7 digits where `width` says nothing else.
    pub(crate) fn stated(prefix: &str, low: i64, above: Option<i64>, width: Option<usize>) -> Result<Range> {
        let high = above.unwrap_or(low + 1000) - 1;
        if low < 0 || high < low {
            bail!("Invalid range of IDs: from {low} to {high}");
        }
        let width = width.unwrap_or(7);
        if width == 0 {
            bail!("An ID has no digits: 0 is no width");
        }
        Ok(Range { prefix: prefix.to_string(), width, low, high })
    }

    /// The range the ID policy `file` allocates to the first of `owners` that has one.
    pub(crate) fn of_a_policy(file: &Path, owners: &[&str]) -> Result<Range> {
        let policy = crate::idpolicy::read(file, false)?;
        let of = |owner: &&str| policy.ranges.iter().find(|range| range.owner == *owner);
        let Some(range) = owners.iter().find_map(of) else {
            let there: Vec<&str> = policy.ranges.iter().map(|range| range.owner.as_str()).collect();
            bail!("{} has no range of IDs for {}, but for: {}", file.display(), owners.join(" or "), there.join(", "));
        };
        let Some(prefix) = policy.idprefix.clone() else {
            bail!("{} does not say what the IRI of an ID begins with (`idprefix`)", file.display());
        };
        Ok(Range { prefix, width: policy.iddigits as usize, low: range.low, high: range.high })
    }

    pub(crate) fn iris(&self) -> impl Iterator<Item = String> + '_ {
        let Range { prefix, width, low, high } = self;
        (*low..=*high).map(move |number| format!("{prefix}{number:0width$}"))
    }
}

/// The one ID policy in the folder the command runs in.
pub(crate) fn policy_here() -> Option<PathBuf> {
    let names = std::fs::read_dir(".").ok()?.filter_map(|file| Some(file.ok()?.file_name()));
    let mut policies = names.filter(|name| name.to_str().is_some_and(|name| name.ends_with("-idranges.owl")));
    let one = policies.next()?;
    policies.next().is_none().then(|| one.into())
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
            Source::Range(range) => range.iris().find(|iri| !taken.contains(iri)),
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
