//! What obsoleting an entity does to it and to what refers to it, as a profile says.
//!
//! A profile is a YAML file, or one of those known by name: `kgcl`, which is how it is done
//! where none is asked for, `obo`, `go`, `obi` and `basic`.

use anyhow::{anyhow, bail, Context, Result};
use serde_yaml::Value;

use super::Prefixes;

const LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";
const SEE_ALSO: &str = "http://www.w3.org/2000/01/rdf-schema#seeAlso";
const EDITOR_PREFERRED: &str = "http://purl.obolibrary.org/obo/IAO_0000111";
const DEFINITION: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const REPLACED_BY: &str = "http://purl.obolibrary.org/obo/IAO_0100001";
const CONSIDER: &str = "http://www.geneontology.org/formats/oboInOwl#consider";
const SKOS_DEFINITION: &str = "http://www.w3.org/2004/02/skos/core#definition";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    /// Take away the axioms that define the entity.
    pub undefine: bool,
    /// Take away the annotations of the entity that are not kept.
    pub strip: bool,
    /// Put the replacement in the entity's place in the axioms that refer to it, or take
    /// those away where nothing replaces it.
    pub rewire: bool,
    /// The properties whose values are kept, each with what is put before a value, if
    /// anything.
    pub kept: Vec<(String, Option<String>)>,
    /// The language a kept value is to be in, unless it is in none. One in another language
    /// goes, but only where one stays.
    pub only: Option<String>,
    pub replaced_by: Option<String>,
    pub consider: Option<String>,
}

impl Default for Profile {
    fn default() -> Profile {
        Profile {
            undefine: true,
            strip: true,
            rewire: true,
            kept: vec![(LABEL.to_string(), before("obsolete"))],
            only: Some("en".to_string()),
            replaced_by: Some(REPLACED_BY.to_string()),
            consider: Some(CONSIDER.to_string()),
        }
    }
}

/// What a profile's prefix puts before a value: with a space, unless it ends in `_` or `-`.
fn before(prefix: &str) -> Option<String> {
    let prefix = prefix.trim();
    match prefix {
        "" => None,
        _ if prefix.ends_with(['_', '-']) => Some(prefix.to_string()),
        _ => Some(format!("{prefix} ")),
    }
}

impl Profile {
    /// The profile `builtin:NAME`, or that of the file `name`.
    pub(crate) fn named(name: &str, prefixes: &Prefixes) -> Result<Profile> {
        match name.strip_prefix("builtin:") {
            Some(name) => {
                Profile::known(name).ok_or_else(|| anyhow!("No builtin deprecation profile named '{name}' (basic, go, kgcl, obi, obo)"))
            }
            None => std::fs::read_to_string(name)
                .map_err(anyhow::Error::from)
                .and_then(|text| Profile::read(&text, prefixes))
                .with_context(|| format!("Cannot read deprecation profile from '{name}'")),
        }
    }

    fn known(name: &str) -> Option<Profile> {
        let kept = |values: &[(&str, &str)]| {
            values.iter().map(|(property, prefix)| (property.to_string(), before(prefix))).collect()
        };
        let iri = |iri: &str| Some(iri.to_string());
        Some(match name {
            "kgcl" => Profile::default(),
            "obo" => Profile {
                kept: kept(&[(LABEL, "obsolete"), (EDITOR_PREFERRED, "obsolete"), (DEFINITION, "OBSOLETE.")]),
                only: None,
                ..Profile::default()
            },
            "go" => Profile {
                strip: false,
                rewire: false,
                kept: kept(&[(LABEL, "obsolete"), (DEFINITION, "OBSOLETE.")]),
                only: None,
                ..Profile::default()
            },
            "obi" => Profile {
                strip: false,
                rewire: false,
                kept: kept(&[(LABEL, "obsolete_"), (EDITOR_PREFERRED, "obsolete_")]),
                only: None,
                consider: iri(SEE_ALSO),
                ..Profile::default()
            },
            "basic" => Profile {
                rewire: false,
                kept: kept(&[(LABEL, "DEPRECATED"), (COMMENT, "DEPRECATED"), (SKOS_DEFINITION, "DEPRECATED")]),
                only: None,
                replaced_by: iri(SEE_ALSO),
                consider: iri(SEE_ALSO),
                ..Profile::default()
            },
            _ => return None,
        })
    }

    /// The profile a YAML text states. What it does not say is not done.
    fn read(text: &str, prefixes: &Prefixes) -> Result<Profile> {
        let stated: serde_yaml::Mapping = serde_yaml::from_str(text)?;
        let flag = |name: &str| match stated.get(name) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(on)) => Ok(*on),
            Some(_) => Err(anyhow!("`{name}` is neither true nor false")),
        };
        let text = |name: &str| match stated.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => super::yaml::scalar(value).map(Some).ok_or_else(|| anyhow!("`{name}` is no text")),
        };
        let iri = |name: &str| Ok::<_, anyhow::Error>(text(name)?.map(|iri| prefixes.expand(&iri)));
        let iris = |name: &str| match stated.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Sequence(items)) => {
                let read = |item| super::yaml::scalar(item).map(|iri| prefixes.expand(&iri));
                items.iter().map(read).collect::<Option<Vec<_>>>().map(Some).ok_or_else(|| anyhow!("`{name}` is no list of IRIs"))
            }
            Some(value) => match super::yaml::scalar(value) {
                Some(iri) => Ok(Some(vec![prefixes.expand(&iri)])),
                None => bail!("`{name}` is no list of IRIs"),
            },
        };
        let label = text("labelPrefix")?.as_deref().and_then(before);
        let value = text("annotationValuePrefix")?.as_deref().and_then(before);
        let mut kept: Vec<(String, Option<String>)> = Vec::new();
        let preserved = iris("preservedAnnotationAssertionPropertyIris")?.unwrap_or_default();
        for property in iris("labelPropertyIris")?.unwrap_or_else(|| vec![LABEL.to_string()]) {
            if !preserved.contains(&property) {
                kept.push((property, label.clone()));
            }
        }
        kept.extend(preserved.into_iter().map(|property| (property, value.clone())));
        Ok(Profile {
            undefine: flag("removeLogicalDefinition")?,
            strip: flag("removeAnnotationAssertions")?,
            rewire: flag("rewireAxioms")?,
            kept,
            only: text("onlyLanguage")?,
            replaced_by: iri("replacedByAnnotationPropertyIri")?,
            consider: iri("alternateEntityAnnotationPropertyIri")?,
        })
    }
}
