//! KGCL, the Knowledge Graph Change Language: changes to an ontology, as text.
//!
//! ```text
//! rename EX:0000003 from 'kidney' to 'nephros'
//! create class EX:0000020 'liver'
//! create edge EX:0000020 rdfs:subClassOf 'organ'
//! obsolete EX:0000006 with replacement EX:0000005
//! ```
//!
//! [`parse`] reads the language, [`yaml`] its form as a list of objects, and [`write`]
//! writes it. [`apply`] works out what a change does to an ontology and [`pending`] keeps
//! changes in one, as annotations, until somebody applies them.

pub(crate) mod apply;
pub(crate) mod deprecate;
pub(crate) mod ids;
pub(crate) mod parse;
pub(crate) mod pending;
pub(crate) mod reader;
pub(crate) mod write;
pub(crate) mod yaml;

/// The value of a text a change names, with its language, or its datatype as an IRI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Text {
    pub value: Option<String>,
    pub lang: Option<String>,
    pub datatype: Option<String>,
}

/// The kinds of node a change can create.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Class,
    Relation,
    Instance,
    AnnotationProperty,
}

/// Which way a move takes a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    Any,
    /// To a parent below the one it had.
    Deeper,
    /// To a parent above the one it had.
    Shallower,
}

/// What is changed. A node, a property and a subset are each an IRI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum What {
    Rename { node: String },
    Obsolete { node: String, replacement: Option<String>, alternatives: Vec<String> },
    Unobsolete { node: String },
    Delete { node: String },
    NewSynonym { node: String, qualifier: Option<String> },
    RemoveSynonym { node: String },
    ChangeSynonym { node: String },
    NewLabel { node: String },
    NewDefinition { node: String },
    RemoveDefinition { node: String },
    ChangeDefinition { node: String },
    Create { kind: NodeKind, node: String },
    ChangeAnnotation { node: String, property: String },
    AddToSubset { node: String, subset: String },
    RemoveFromSubset { node: String, subset: String },
    NewEdge { subject: String, predicate: String, object: String },
    /// With no predicate, whatever edge there is.
    DeleteEdge { subject: String, predicate: Option<String>, object: String },
    ChangePredicate { subject: String, object: String, old: String, new: String },
    Move { way: Way, subject: String, old: String, new: String },
    /// A change the language's model has and nothing here applies, by its name.
    Other { name: String },
}

impl What {
    /// The IRIs the change names, each of which may be one yet to be given
    /// ([`ids`]).
    fn iris(&mut self) -> Vec<&mut String> {
        match self {
            What::Rename { node }
            | What::Unobsolete { node }
            | What::Delete { node }
            | What::NewSynonym { node, .. }
            | What::RemoveSynonym { node }
            | What::ChangeSynonym { node }
            | What::NewLabel { node }
            | What::NewDefinition { node }
            | What::RemoveDefinition { node }
            | What::ChangeDefinition { node }
            | What::Create { node, .. } => vec![node],
            What::Obsolete { node, replacement, alternatives } => {
                std::iter::once(node).chain(replacement).chain(alternatives).collect()
            }
            What::ChangeAnnotation { node, property } => vec![node, property],
            What::AddToSubset { node, subset } | What::RemoveFromSubset { node, subset } => vec![node, subset],
            What::NewEdge { subject, predicate, object } => vec![subject, predicate, object],
            What::DeleteEdge { subject, predicate, object } => {
                [subject, object].into_iter().chain(predicate).collect()
            }
            What::ChangePredicate { subject, object, old, new } => vec![subject, object, old, new],
            What::Move { subject, old, new, .. } => vec![subject, old, new],
            What::Other { .. } => vec![],
        }
    }

    /// Whether the change is to a node, whose texts have a language.
    pub(crate) fn is_of_a_node(&self) -> bool {
        !matches!(
            self,
            What::NewEdge { .. }
                | What::DeleteEdge { .. }
                | What::ChangePredicate { .. }
                | What::Move { .. }
                | What::Other { .. }
        )
    }
}

/// One change: what it is of, and the texts it takes away and puts in their place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub what: What,
    pub old: Text,
    pub new: Text,
    /// When it was made, where that is said.
    pub date: Option<jiff::Zoned>,
}

impl From<What> for Change {
    fn from(what: What) -> Change {
        Change { what, old: Text::default(), new: Text::default(), date: None }
    }
}

/// The namespaces a CURIE of a change is read with, and its IRIs are written with: those of
/// the document, those of the command line, and those every document has. The document's
/// come first.
#[derive(Clone, Debug, Default)]
pub(crate) struct Prefixes(std::collections::BTreeMap<String, String>);

impl Prefixes {
    /// Those the document of `model` declares, before the command line adds any to it.
    pub(crate) fn declared(model: &crate::model::Model) -> Prefixes {
        Prefixes(model.prefixes.mappings().map(|(prefix, namespace)| (prefix.clone(), namespace.clone())).collect())
    }

    /// These and the ones of the command line.
    pub(crate) fn beside(self, context: &crate::context::Context) -> Prefixes {
        let mut all: std::collections::BTreeMap<String, String> = [
            ("owl", "http://www.w3.org/2002/07/owl#"),
            ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
            ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
            ("xsd", "http://www.w3.org/2001/XMLSchema#"),
            ("xml", "http://www.w3.org/XML/1998/namespace"),
            ("AUTOID", ids::BASE),
        ]
        .map(|(prefix, namespace)| (prefix.to_string(), namespace.to_string()))
        .into();
        all.extend(context.entries());
        all.extend(self.0);
        Prefixes(all)
    }

    /// The IRI a CURIE names, or the CURIE as it is where its prefix has no namespace.
    pub(crate) fn expand(&self, curie: &str) -> String {
        match curie.split_once(':').and_then(|(prefix, local)| Some((self.0.get(prefix)?, local))) {
            Some((namespace, local)) => format!("{namespace}{local}"),
            None => curie.to_string(),
        }
    }

    /// `iri` by the longest namespace it is in, as the language has it. Of several prefixes of
    /// one it is the first that a hash table of them, each with its colon, holds.
    pub(crate) fn shorten(&self, iri: &str) -> Option<String> {
        self.shorten_by(iri, ":")
    }

    /// `iri` as the YAML form has it, which holds the prefixes without their colons.
    pub(crate) fn shorten_in_yaml(&self, iri: &str) -> Option<String> {
        self.shorten_by(iri, "")
    }

    fn shorten_by(&self, iri: &str, held_with: &str) -> Option<String> {
        let within = self.0.iter().filter(|(_, namespace)| !namespace.is_empty() && iri.starts_with(namespace.as_str()));
        let longest = within.clone().map(|(_, namespace)| namespace).max_by_key(|namespace| namespace.len())?;
        let of_it: Vec<&String> = within.filter(|(_, namespace)| *namespace == longest).map(|(prefix, _)| prefix).collect();
        let hashes: Vec<i32> =
            of_it.iter().map(|prefix| crate::owlapi_hash::java_string_hash(&format!("{prefix}{held_with}"))).collect();
        let first = crate::owlapi_hash::hashset_order_of(&hashes, self.0.len())[0];
        Some(format!("{}:{}", of_it[first], &iri[longest.len()..]))
    }
}
