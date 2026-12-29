//! Changes written in the language, so that [`super::parse`] reads them again.

use super::{Change, NodeKind, Prefixes, Text, Way, What};

/// `change` as a line of the language, its IRIs shortened with `prefixes`, or `None` where
/// the language has no way to say it.
pub(crate) fn line(change: &Change, prefixes: &Prefixes) -> Option<String> {
    let id = |iri: &str| match prefixes.shorten(iri).filter(|curie| is_curie(curie)) {
        Some(curie) => curie,
        None => format!("<{iri}>"),
    };
    let text = |text: &Text| {
        let value = text.value.as_deref().unwrap_or_default().replace('\\', "\\\\").replace('"', "\\\"");
        match (&text.lang, &text.datatype) {
            (Some(lang), _) if !lang.is_empty() => format!("\"{value}\"@{lang}"),
            (_, Some(datatype)) => format!("\"{value}\"^^{}", id(datatype)),
            _ => format!("\"{value}\""),
        }
    };
    let (old, new) = (&change.old, &change.new);
    Some(match &change.what {
        What::Rename { node } => format!("rename {} from {} to {}", id(node), text(old), text(new)),
        What::Obsolete { node, replacement: Some(replacement), .. } => {
            format!("obsolete {} with replacement {}", id(node), id(replacement))
        }
        What::Obsolete { node, alternatives, .. } if !alternatives.is_empty() => {
            let alternatives: Vec<String> = alternatives.iter().map(|iri| id(iri)).collect();
            format!("obsolete {} with alternative {}", id(node), alternatives.join(","))
        }
        What::Obsolete { node, .. } => format!("obsolete {}", id(node)),
        What::Unobsolete { node } => format!("unobsolete {}", id(node)),
        What::Delete { node } => format!("delete {}", id(node)),
        What::NewSynonym { node, qualifier } => {
            let qualifier = qualifier.as_ref().map(|qualifier| format!("{qualifier} ")).unwrap_or_default();
            format!("create {qualifier}synonym {} for {}", text(new), id(node))
        }
        What::RemoveSynonym { node } => format!("remove synonym {} for {}", text(old), id(node)),
        What::ChangeSynonym { node } => format!("change synonym from {} to {} for {}", text(old), text(new), id(node)),
        What::NewLabel { node } => format!("add label {} to {}", text(new), id(node)),
        What::NewDefinition { node } => format!("add definition {} to {}", text(new), id(node)),
        What::RemoveDefinition { node } => format!("remove definition for {}", id(node)),
        What::ChangeDefinition { node } => {
            let from = old.value.as_ref().map(|_| format!("from {} ", text(old))).unwrap_or_default();
            format!("change definition of {} {from}to {}", id(node), text(new))
        }
        What::Create { kind, node } => {
            let kind = match kind {
                NodeKind::Class => "class",
                NodeKind::Relation => "relation",
                NodeKind::Instance => "instance",
                NodeKind::AnnotationProperty => "annotation property",
            };
            format!("create {kind} {} {}", id(node), text(new))
        }
        What::ChangeAnnotation { node, property } => {
            format!("change annotation of {} with {} from {} to {}", id(node), id(property), text(old), text(new))
        }
        What::AddToSubset { node, subset } => format!("add {} to subset {}", id(node), id(subset)),
        What::RemoveFromSubset { node, subset } => format!("remove {} from subset {}", id(node), id(subset)),
        What::NewEdge { subject, predicate, object } => {
            format!("create edge {} {} {}", id(subject), id(predicate), id(object))
        }
        What::DeleteEdge { subject, predicate, object } => {
            format!("delete edge {} {} {}", id(subject), id(predicate.as_ref()?), id(object))
        }
        What::ChangePredicate { subject, object, old, new } => {
            format!("change relationship between {} and {} from {} to {}", id(subject), id(object), id(old), id(new))
        }
        What::Move { way, subject, old, new } => {
            let way = match way {
                Way::Any => "move",
                Way::Deeper => "deepen",
                Way::Shallower => "shallow",
            };
            format!("{way} {} from {} to {}", id(subject), id(old), id(new))
        }
        What::Other { .. } => return None,
    })
}

/// Whether the language reads `text` as a CURIE.
fn is_curie(text: &str) -> bool {
    let is_part = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    text.split_once(':').is_some_and(|(prefix, local)| is_part(prefix) && is_part(local))
}
