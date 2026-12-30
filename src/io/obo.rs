//! OBO 1.4 flat-file format support, implementing the OBO ↔ OWL 2 mapping for
//! the constructs used by CL/UBERON/MONDO and the rest of the OBO library.
//!
//! Reader: parses header + `[Term]`/`[Typedef]`/`[Instance]` stanzas into
//! horned-owl axioms.
//! Writer: renders an ontology back to OBO for the OBO-expressible fragment.
//!
//! ID expansion follows the document's `idspace:` declarations, then the standard
//! OBO PURL convention:
//! `PREFIX:LOCAL` ⇄ `http://purl.obolibrary.org/obo/PREFIX_LOCAL`.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::io::{BufRead, Read, Write};

use anyhow::{Context, Result};
use horned_owl::model::{
    Annotation, AnnotationAssertion, AnnotationSubject, AnnotationValue, AsymmetricObjectProperty,
    Build, ClassAssertion, ClassExpression as CE, Component, DeclareAnnotationProperty,
    DeclareClass, DeclareNamedIndividual, DeclareObjectProperty, DisjointClasses,
    EquivalentClasses, FunctionalObjectProperty, Individual, InverseFunctionalObjectProperty,
    InverseObjectProperties, Literal, MutableOntology, ObjectPropertyAssertion,
    ObjectPropertyDomain, ObjectPropertyExpression as OPE, ObjectPropertyRange,
    ReflexiveObjectProperty, RcStr, SubAnnotationPropertyOf, SubClassOf, SubObjectPropertyOf,
    SymmetricObjectProperty, TransitiveObjectProperty,
};
use horned_owl::ontology::set::SetOntology;
use std::collections::BTreeSet;

use crate::emulation::Behaviour;
use crate::model::{default_prefixes, Model};
use crate::io::natural_order::NaturalOrder;
use crate::owlapi_hash::axiom_annotations_hash;

mod said;

use said::Axiom;

const OBO_BASE: &str = "http://purl.obolibrary.org/obo/";
/// The ontology of a document that has no `ontology:` line.
const NO_ONTOLOGY: &str = "TEMP";
const OIO: &str = "http://www.geneontology.org/formats/oboInOwl#";
const RDFS_LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
const RDFS_COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";
const IAO_DEF: &str = "http://purl.obolibrary.org/obo/IAO_0000115";
const OWL_DEPRECATED: &str = "http://www.w3.org/2002/07/owl#deprecated";
const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
const IAO_TERM_REPLACED_BY: &str = "http://purl.obolibrary.org/obo/IAO_0100001";
const IAO_OBSOLESCENCE_REASON: &str = "http://purl.obolibrary.org/obo/IAO_0000231";
const IAO_TERMS_MERGED: &str = "http://purl.obolibrary.org/obo/IAO_0000227";

/// Expand a CURIE to a full IRI string: a declared OBO-style prefix is
/// `http://purl.obolibrary.org/obo/<prefix>_<local>`, and a full IRI stands.
pub fn expand_id(id: &str) -> String {
    let id = id.trim();
    if id.starts_with("http://") || id.starts_with("https://") {
        return id.to_string();
    }
    match id.split_once(':') {
        Some((pre, local)) => format!("{OBO_BASE}{pre}_{local}"),
        None => format!("{OBO_BASE}{id}"),
    }
}

/// Expand an id read from an OBO document to its IRI. A prefixed id whose
/// local part is not canonical — it carries an underscore, a space or a
/// character outside the id alphabet — keeps prefix and local part apart with
/// `#` and escapes the local part.
pub fn expand_obo_id(id: &str) -> String {
    let id = id.trim();
    if id.starts_with("http://") || id.starts_with("https://") {
        return id.to_string();
    }
    match id.split_once(':') {
        // `ncithesaurus:Nuclear_Structure` is `…/obo/ncithesaurus_#Nuclear_Structure`.
        Some((pre, local)) if local.contains('_') => {
            format!("{OBO_BASE}{pre}_#{}", url_encode_local(local))
        }
        Some((pre, local)) => format!("{OBO_BASE}{pre}_{}", url_encode_local(local)),
        None => format!("{OBO_BASE}{id}"),
    }
}

/// The local part of an id as its IRI carries it: letters, digits and `.-*_`
/// stand, a space becomes `_`, and any other character is `%XX`-escaped — a
/// character outside ASCII as the escape of `?`.
fn url_encode_local(local: &str) -> String {
    let mut out = String::with_capacity(local.len());
    for c in local.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '.' | '-' | '*' | '_' => out.push(c),
            ' ' => out.push('_'),
            c if c.is_ascii() => out.push_str(&format!("%{:02X}", c as u32)),
            _ => out.push_str("%3F"),
        }
    }
    out
}

/// Undo [`url_encode_local`] on a canonical id's local part.
fn url_decode_local(local: &str) -> String {
    let bytes = local.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 3 <= bytes.len() {
            if let Ok(b) = u8::from_str_radix(&local[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| local.to_string())
}

/// What a document being parsed says of its ids, and what its tags have made so
/// far.
#[derive(Default)]
struct Document {
    /// Its `idspace:` lines: the namespace each prefix stands for.
    id_spaces: HashMap<String, String>,
    /// The annotation properties a tag or qualifier has introduced; [`load`]
    /// declares these and no other annotation property. A property met only as a
    /// `property_value:` predicate, as a subset or synonym-type id, or as the
    /// `rdfs:label` of an xref's description is named, not introduced.
    tag_properties: BTreeSet<String>,
    /// The first reason the document cannot be read, met where a tag is
    /// translated; [`load`] fails with it.
    error: Option<String>,
    /// The namespace an unprefixed id lives in:
    /// `http://purl.obolibrary.org/obo/<ontology>#`, the ontology being the
    /// header's `ontology:` id as written, or `TEMP`.
    default_id_space: String,
    /// The ids in the `xref:`s of each `[Typedef]`, by the `[Typedef]`'s id: the
    /// names [`expand_curie`], [`property_iri`] and [`tag_iri`] take a relation by.
    typedef_xrefs: HashMap<String, Vec<String>>,
    /// The bare names used both as an id and as a tag or a qualifier, and which of
    /// the two came first ([`first_uses`]): one name is one address throughout the
    /// document.
    first_uses: HashMap<String, NameUse>,
}

/// What a bare name of a document is used as.
#[derive(Clone, Copy, PartialEq)]
enum NameUse {
    /// The id of a frame, or one a clause names: in the document's own id space.
    Id,
    /// A qualifier, or a tag the format has no rule for: in the oboInOwl
    /// namespace.
    Tag,
}

/// Holds [`DOCUMENT`] for one document from its first line to its last. What the
/// document imports is parsed in between, where it names it, and leaves the
/// document as it was.
struct Parsing {
    outer: Document,
}

impl Parsing {
    fn begin() -> Self {
        Parsing { outer: DOCUMENT.take() }
    }
}

impl Drop for Parsing {
    fn drop(&mut self) {
        DOCUMENT.set(std::mem::take(&mut self.outer));
    }
}

/// `f` of the document being parsed.
fn document<T>(f: impl FnOnce(&mut Document) -> T) -> T {
    DOCUMENT.with(|d| f(&mut d.borrow_mut()))
}

/// Fail the read of the document being parsed with what `why` says, unless
/// something fails it already.
fn refuse_document(why: impl FnOnce() -> String) {
    document(|d| {
        d.error.get_or_insert_with(why);
    });
}

thread_local! {
    /// The document being parsed. It is a thread-local rather than a parameter
    /// because the tag handlers that go by it (every id a frame names, and every
    /// `qualifier_anns` call site) sit several layers below [`load`], and only
    /// the reader ever touches it.
    static DOCUMENT: std::cell::RefCell<Document> = std::cell::RefCell::new(Document::default());
    /// Whether documents are read in the OWL API 4.5.6 profile ([`reading_456`]).
    static READS_456: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `read` with every OBO document it reads taken as the OWL API 4.5.6
/// profile takes it ([`Model::owlapi_456`]):
///
///  * `replaced_by:` and `consider:` give the id they hold, a string, and not
///    the IRI of what it names;
///  * `idspace:` lines bind nothing;
///  * an `owl:`, `rdf:`, `rdfs:` or `xsd:` id names what any other prefix does,
///    in a build that reproduces it ([`Behaviour::VocabularyIdsLoseTheAddress`]);
///  * an id whose local part holds a `_` is `PREFIX#_LOCAL` under the OBO base;
///  * a tag or a qualifier outside the OBO vocabulary is in the oboInOwl
///    namespace, whatever a `[Typedef]` of its name says;
///  * `id`, `created_by` and `creation_date` are given no label.
pub(crate) fn reading_456<T>(read: impl FnOnce() -> T) -> T {
    let before = READS_456.with(|r| r.replace(true));
    let out = read();
    READS_456.with(|r| r.set(before));
    out
}

fn reads_456() -> bool {
    READS_456.with(|r| r.get())
}

/// Whether an `owl:`, `rdf:`, `rdfs:` or `xsd:` id is read as the term of that vocabulary.
fn reads_vocabulary_ids() -> bool {
    !(reads_456() && Behaviour::VocabularyIdsLoseTheAddress.is_reproduced())
}

/// `prop`, recorded as introduced by a tag of the document being parsed.
fn tag_prop(prop: &str) -> &str {
    document(|d| d.tag_properties.insert(prop.to_string()));
    prop
}

/// Expand an OBO id, honouring the document's `idspace:` declarations before
/// falling back to the OBO PURL convention. Every id the reader expands goes
/// through here, because the writer renders an IRI in a declared non-OBO
/// namespace as a CURIE: COHO's `id: coho:COHO_0000460` must come back as
/// `http://www.ebi.ac.uk/coho/COHO_0000460`, and CL's
/// `{sssom:mapping_justification="…"}` as
/// `https://w3id.org/sssom/mapping_justification`, not
/// `…/obo/sssom_mapping_justification`.
fn expand_curie(id: &str) -> String {
    if id.contains(' ') {
        refuse_document(|| format!("spaces not allowed: '{id}'"));
    }
    let id = id.trim();
    if ["http:", "https:", "ftp:", "urn:"].iter().any(|scheme| id.starts_with(scheme)) {
        return id.to_string();
    }
    if let Some(iri) = vocabulary_iri(id).filter(|_| reads_vocabulary_ids()) {
        return iri;
    }
    match id.split_once(':') {
        Some((pre, local)) if local.contains('_') && reads_456() => {
            format!("{OBO_BASE}{pre}#_{}", url_encode_local(local))
        }
        Some((pre, local)) => {
            if let Some(ns) = document(|d| d.id_spaces.get(pre).cloned()) {
                return format!("{ns}{local}");
            }
            expand_obo_id(id)
        }
        None => match expanded_shorthand_id(id) {
            Some(expanded) => expand_curie(&expanded),
            None if document(|d| d.first_uses.get(id) == Some(&NameUse::Tag)) => format!("{OIO}{}", url_encode_local(id)),
            // An unprefixed id lives in the document's own id space.
            None => format!("{}{}", document(|d| d.default_id_space.clone()), url_encode_local(id)),
        },
    }
}

/// The id a bare id stands for: what the `xref:` of the `[Typedef]` it names
/// gives, and what that gives in its turn while it is bare too. It is the first
/// xref that is not the id itself, or a later one that is an RO or BFO id.
/// `None` for an id nothing renames. Two that rename each other fail the read
/// ([`load`] reports it).
fn expanded_shorthand_id(id: &str) -> Option<String> {
    let next = |id: &str| {
        document(|d| {
            let mut others = d.typedef_xrefs.get(id)?.iter().filter(|x| *x != id);
            let first = others.next()?;
            Some(others.filter(|x| x.starts_with("RO") || x.starts_with("BFO")).last().unwrap_or(first).clone())
        })
    };
    let mut seen = vec![id.to_string()];
    while let Some(expanded) = next(&seen[seen.len() - 1]) {
        if seen.contains(&expanded) {
            refuse_document(|| format!("relations that rename each other: {}", seen.join(", ")));
            return None;
        }
        let bare = !expanded.contains(':');
        seen.push(expanded);
        if !bare {
            break;
        }
    }
    (seen.len() > 1).then(|| seen.remove(seen.len() - 1))
}

/// The IRI of the property an id names as a relation, a subset, a synonym type,
/// or the property or bare value of a `property_value:`. An id with an RO xref in
/// its `[Typedef]` is the property of the first; any other names what
/// [`expand_curie`] says.
fn property_iri(id: &str) -> String {
    let equivalent =
        document(|d| d.typedef_xrefs.get(id)?.iter().find(|x| *x == "RO" || x.starts_with("RO:")).cloned());
    expand_curie(equivalent.as_deref().unwrap_or(id))
}

/// The IRI an `owl:`, `rdf:`, `rdfs:` or `xsd:` id names when its local name is a
/// term of that vocabulary (`rdfs:seeAlso`, `owl:Thing`, `xsd:string`); any other
/// id in those namespaces expands as an OBO id does.
fn vocabulary_iri(id: &str) -> Option<String> {
    let (prefix, local) = id.split_once(':')?;
    let (ns, terms): (&str, &[&str]) = match prefix {
        "owl" => ("http://www.w3.org/2002/07/owl#", OWL_TERMS),
        "rdf" => ("http://www.w3.org/1999/02/22-rdf-syntax-ns#", RDF_TERMS),
        "rdfs" => ("http://www.w3.org/2000/01/rdf-schema#", RDFS_TERMS),
        "xsd" => ("http://www.w3.org/2001/XMLSchema#", XSD_TERMS),
        _ => return None,
    };
    terms.contains(&local).then(|| format!("{ns}{local}"))
}

/// The id that [`vocabulary_iri`] reads as `iri`.
fn vocabulary_id(iri: &str) -> Option<String> {
    let (ns, local) = iri.split_once('#')?;
    let prefix = match ns {
        "http://www.w3.org/2002/07/owl" => "owl",
        "http://www.w3.org/1999/02/22-rdf-syntax-ns" => "rdf",
        "http://www.w3.org/2000/01/rdf-schema" => "rdfs",
        "http://www.w3.org/2001/XMLSchema" => "xsd",
        _ => return None,
    };
    let id = format!("{prefix}:{local}");
    vocabulary_iri(&id).is_some().then_some(id)
}

/// The terms of the OWL namespace an id names by their prefixed name: the RDF
/// vocabulary, the datatypes and the OWL/XML element names.
const OWL_TERMS: &[&str] = &[
    "AllDifferent", "AllDisjointClasses", "AllDisjointProperties", "Annotation",
    "AnnotationProperty", "AntisymmetricProperty", "AsymmetricProperty", "Axiom", "Class",
    "DataRange", "DataRestriction", "Datatype", "DatatypeProperty", "DeprecatedClass",
    "DeprecatedProperty", "FunctionalDataProperty", "FunctionalObjectProperty",
    "FunctionalProperty", "Individual", "InverseFunctionalProperty", "IrreflexiveProperty",
    "NamedIndividual", "NegativeDataPropertyAssertion", "NegativeObjectPropertyAssertion",
    "NegativePropertyAssertion", "Nothing", "ObjectProperty", "ObjectRestriction", "Ontology",
    "OntologyProperty", "ReflexiveProperty", "Restriction", "SelfRestriction",
    "SymmetricProperty", "Thing", "TransitiveProperty", "allValuesFrom", "annotatedProperty",
    "annotatedSource", "annotatedTarget", "assertionProperty", "backwardCompatibleWith",
    "bottomDataProperty", "bottomObjectProperty", "cardinality", "complementOf",
    "dataPropertyDomain", "dataPropertyRange", "datatypeComplementOf", "declaredAs",
    "deprecated", "differentFrom", "disjointDataProperties", "disjointObjectProperties",
    "disjointUnionOf", "disjointWith", "distinctMembers", "equivalentClass",
    "equivalentDataProperty", "equivalentObjectProperty", "equivalentProperty", "hasKey",
    "hasSelf", "hasValue", "imports", "incompatibleWith", "intersectionOf",
    "inverseObjectPropertyExpression", "inverseOf", "maxCardinality", "maxQualifiedCardinality",
    "members", "minCardinality", "minQualifiedCardinality", "object", "objectPropertyDomain",
    "objectPropertyRange", "onClass", "onDataRange", "onDatatype", "onProperty", "oneOf",
    "predicate", "priorVersion", "propertyChain", "propertyChainAxiom", "propertyDisjointWith",
    "qualifiedCardinality", "sameAs", "someValuesFrom", "sourceIndividual", "subDataPropertyOf",
    "subObjectPropertyOf", "subject", "targetIndividual", "targetValue", "topDataProperty",
    "topObjectProperty", "unionOf", "versionIRI", "versionInfo", "withRestrictions", "real",
    "rational", "DataProperty", "EntityAnnotation", "AnonymousIndividual", "nodeID",
    "annotationURI", "Import", "Label", "Comment", "Documentation", "Literal", "ObjectInverseOf",
    "DataComplementOf", "DataOneOf", "DatatypeRestriction", "FacetRestriction", "DataUnionOf",
    "DataIntersectionOf", "facet", "datatypeIRI", "ObjectIntersectionOf", "ObjectUnionOf",
    "ObjectComplementOf", "ObjectOneOf", "ObjectSomeValuesFrom", "ObjectAllValuesFrom",
    "ObjectHasSelf", "ObjectHasValue", "ObjectMinCardinality", "ObjectExactCardinality",
    "ObjectMaxCardinality", "DataSomeValuesFrom", "DataAllValuesFrom", "DataHasValue",
    "DataMinCardinality", "DataExactCardinality", "DataMaxCardinality", "SubClassOf",
    "EquivalentClasses", "DisjointClasses", "DisjointUnion", "UnionOf", "SubObjectPropertyOf",
    "ObjectPropertyChain", "EquivalentObjectProperties", "DisjointObjectProperties",
    "ObjectPropertyDomain", "ObjectPropertyRange", "InverseObjectProperties",
    "FunctionalObjectProperty", "InverseFunctionalObjectProperty", "SymmetricObjectProperty",
    "AsymmetricObjectProperty", "ReflexiveObjectProperty", "IrreflexiveObjectProperty",
    "TransitiveObjectProperty", "SubDataPropertyOf", "EquivalentDataProperties",
    "DisjointDataProperties", "DataPropertyDomain", "DataPropertyRange", "SameIndividual",
    "DifferentIndividuals", "ClassAssertion", "ObjectPropertyAssertion", "DataPropertyAssertion",
    "HasKey", "Declaration", "AnnotationAssertion", "AnnotationPropertyDomain",
    "AnnotationPropertyRange", "SubAnnotationPropertyOf", "DatatypeDefinition", "Prefix", "name",
    "IRI", "abbreviatedIRI", "AbbreviatedIRI", "DLSafeRule", "Body", "Head", "ClassAtom",
    "DataRangeAtom", "ObjectPropertyAtom", "DataPropertyAtom", "BuiltInAtom", "SameIndividualAtom",
    "DifferentIndividualsAtom", "Variable", "DescriptionGraphRule",
];

/// The terms of the RDF namespace an id names by their prefixed name.
const RDF_TERMS: &[&str] = &[
    "Description", "List", "PlainLiteral", "Property", "XMLLiteral", "first", "langString", "nil",
    "object", "predicate", "rest", "subject", "type",
];

/// The terms of the RDFS namespace an id names by their prefixed name.
const RDFS_TERMS: &[&str] = &[
    "Class", "Datatype", "Literal", "Resource", "comment", "domain", "isDefinedBy", "label",
    "range", "seeAlso", "subClassOf", "subPropertyOf",
];

/// The datatypes of the XML Schema namespace an id names by their prefixed name.
const XSD_TERMS: &[&str] = &[
    "string", "normalizedString", "token", "language", "Name", "NCName", "NMTOKEN", "decimal",
    "integer", "nonNegativeInteger", "nonPositiveInteger", "positiveInteger", "negativeInteger",
    "long", "int", "short", "byte", "unsignedLong", "unsignedInt", "unsignedShort",
    "unsignedByte", "double", "float", "boolean", "hexBinary", "base64Binary", "anyURI",
    "dateTime", "dateTimeStamp",
];

/// The annotation property a tag or a qualifier key names: `name` is
/// `rdfs:label`, `comment` `rdfs:comment`, `is_obsolete` `owl:deprecated`, `def`
/// `IAO:0000115`, `xref` `oboInOwl:hasDbXref` and so on through the OBO
/// annotation vocabulary; an id with a prefix or a scheme expands as an id; a
/// bare name that the document uses as an id first ([`first_uses`]) names what
/// that id does; any other name is in the oboInOwl namespace. A name with a
/// space names no property, and the read fails ([`load`] reports it).
fn tag_iri(tag: &str) -> String {
    if let Some(iri) = annotation_vocabulary(tag) {
        return iri.to_string();
    }
    if reads_456() {
        let vocabulary = vocabulary_iri(tag).filter(|_| reads_vocabulary_ids());
        return vocabulary.unwrap_or_else(|| format!("{OIO}{tag}"));
    }
    if tag.contains(' ') {
        refuse_document(|| format!("spaces not allowed: '{tag}'"));
    }
    if tag.contains(':') || document(|d| d.first_uses.get(tag) == Some(&NameUse::Id)) {
        expand_curie(tag)
    } else {
        format!("{OIO}{}", url_encode_local(tag))
    }
}

/// The property each tag of the OBO annotation vocabulary maps to.
fn annotation_vocabulary(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "is_obsolete" => OWL_DEPRECATED,
        "name" => RDFS_LABEL,
        "comment" => RDFS_COMMENT,
        "expand_expression_to" => IAO_EXPAND_EXPRESSION_TO,
        "expand_assertion_to" => IAO_EXPAND_ASSERTION_TO,
        "def" => IAO_DEF,
        "is_anti_symmetric" => IAO_ANTISYMMETRIC,
        "replaced_by" => IAO_TERM_REPLACED_BY,
        "shorthand" => "http://www.geneontology.org/formats/oboInOwl#shorthand",
        "consider" => "http://www.geneontology.org/formats/oboInOwl#consider",
        "id" => "http://www.geneontology.org/formats/oboInOwl#id",
        "created_by" => "http://www.geneontology.org/formats/oboInOwl#created_by",
        "creation_date" => "http://www.geneontology.org/formats/oboInOwl#creation_date",
        "format-version" => "http://www.geneontology.org/formats/oboInOwl#hasOBOFormatVersion",
        "treat-xrefs-as-is_a" => "http://www.geneontology.org/formats/oboInOwl#treat-xrefs-as-is_a",
        "treat-xrefs-as-has-subclass" => {
            "http://www.geneontology.org/formats/oboInOwl#treat-xrefs-as-has-subclass"
        }
        "treat-xrefs-as-relationship" => {
            "http://www.geneontology.org/formats/oboInOwl#treat-xrefs-as-relationship"
        }
        "treat-xrefs-as-genus-differentia" => {
            "http://www.geneontology.org/formats/oboInOwl#treat-xrefs-as-genus-differentia"
        }
        "treat-xrefs-as-reverse-genus-differentia" => {
            "http://www.geneontology.org/formats/oboInOwl#treat-xrefs-as-reverse-genus-differentia"
        }
        "treat-xrefs-as-equivalent" => {
            "http://www.geneontology.org/formats/oboInOwl#treat-xrefs-as-equivalent"
        }
        "namespace" => "http://www.geneontology.org/formats/oboInOwl#hasOBONamespace",
        "xref" => "http://www.geneontology.org/formats/oboInOwl#hasDbXref",
        "alt_id" => "http://www.geneontology.org/formats/oboInOwl#hasAlternativeId",
        "subset" => "http://www.geneontology.org/formats/oboInOwl#inSubset",
        "scope" => "http://www.geneontology.org/formats/oboInOwl#hasScope",
        "BROAD" => "http://www.geneontology.org/formats/oboInOwl#hasBroadSynonym",
        "NARROW" => "http://www.geneontology.org/formats/oboInOwl#hasNarrowSynonym",
        "EXACT" => "http://www.geneontology.org/formats/oboInOwl#hasExactSynonym",
        "RELATED" => "http://www.geneontology.org/formats/oboInOwl#hasRelatedSynonym",
        "has_synonym_type" => "http://www.geneontology.org/formats/oboInOwl#hasSynonymType",
        "subsetdef" => "http://www.geneontology.org/formats/oboInOwl#SubsetProperty",
        "synonymtypedef" => "http://www.geneontology.org/formats/oboInOwl#SynonymTypeProperty",
        "namespace-id-rule" => "http://www.geneontology.org/formats/oboInOwl#NamespaceIdRule",
        "logical-definition-view-relation" => {
            "http://www.geneontology.org/formats/oboInOwl#logical-definition-view-relation"
        }
        _ => return None,
    })
}

/// Compress a full IRI to an OBO id where possible (inverse of [`expand_id`]).
pub fn compress_iri(iri: &str) -> String {
    if let Some(rest) = iri.strip_prefix(OBO_BASE) {
        // An ontology-local `#` namespace (e.g. `obo/mondo#disease_has_basis_in`)
        // is written as the bare local name, and the reader re-expands a bare
        // relation/typedef id back into the ontology's `#` namespace. (Emitting
        // `mondo#…` instead would make a reload double-prefix it to
        // `mondo#mondo#…`.)
        if let Some((_, local)) = rest.rsplit_once('#') {
            return local.to_string();
        }
        if let Some(idx) = rest.find('_') {
            // Only treat as PREFIX_LOCAL when the suffix looks like a local id.
            let (pre, local) = rest.split_at(idx);
            let local = &local[1..];
            if !pre.is_empty() && !local.is_empty() && !local.contains('_') {
                return format!("{pre}:{}", url_decode_local(local));
            }
        }
        return rest.to_string();
    }
    iri.to_string()
}

/// Whether this process leaves individuals to `owl-axioms`, as the OBO files
/// `om ontology-release-runner` writes do: they have frames for classes and properties alone.
static INDIVIDUALS_IN_AXIOMS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether every OBO file the run writes from here on leaves individuals to `owl-axioms`.
pub fn leave_individuals_to_axioms(leave: bool) {
    INDIVIDUALS_IN_AXIOMS.store(leave, std::sync::atomic::Ordering::Relaxed);
}

/// Whether a named individual is written as an `[Instance]` frame.
fn writes_instances() -> bool {
    !Behaviour::OboLosesIndividuals.is_reproduced() && !INDIVIDUALS_IN_AXIOMS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether an `[Instance]` frame is read, and not the end of what is.
fn reads_instances() -> bool {
    !Behaviour::OboReadingStopsAtInstance.is_reproduced() && !INDIVIDUALS_IN_AXIOMS.load(std::sync::atomic::Ordering::Relaxed)
}

// === Reader ==============================================================

/// One `tag: value` line of the header or of a frame.
struct Clause {
    tag: String,
    /// For a tag read by [`ValueGrammar::Unquoted`] or [`ValueGrammar::Id`], the
    /// value with its escapes resolved; for any other tag, the text after the tag
    /// with its `!` comment removed, which the tag's own rule reads.
    value: String,
    /// The `{key="value"}` qualifiers of a value read by a grammar here, in
    /// document order. Every other tag reads its qualifiers from `value`.
    quals: Vec<(String, String)>,
}

#[derive(Default)]
struct Stanza {
    tags: Vec<Clause>,
}

impl Stanza {
    fn get(&self, key: &str) -> Option<&str> {
        self.tags.iter().find(|c| c.tag == key).map(|c| c.value.as_str())
    }
    fn all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> {
        self.clauses(key).map(|c| c.value.as_str())
    }
    fn clauses<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Clause> {
        self.tags.iter().filter(move |c| c.tag == key)
    }
}

/// The tags a `[Term]` (and an `[Instance]`) frame reads by a rule of its own.
/// Any other tag is a custom tag: an unquoted string asserted with the property
/// [`tag_iri`] names.
const TERM_TAGS: &[&str] = &[
    "id", "is_anonymous", "builtin", "is_obsolete", "name", "comment", "created_by", "namespace",
    "alt_id", "is_a", "union_of", "equivalent_to", "disjoint_from", "replaced_by", "consider",
    "def", "subset", "synonym", "xref", "property_value", "intersection_of", "relationship",
    "creation_date",
];

/// The tags a `[Typedef]` frame reads by a rule of its own; any other tag is a
/// custom tag, as in a `[Term]`.
const TYPEDEF_TAGS: &[&str] = &[
    "id", "is_anonymous", "builtin", "is_obsolete", "is_anti_symmetric", "is_cyclic",
    "is_reflexive", "is_symmetric", "is_asymmetric", "is_transitive", "is_functional",
    "is_inverse_functional", "is_metadata_tag", "is_class_level", "name", "comment",
    "created_by", "namespace", "alt_id", "subset", "is_a", "union_of", "equivalent_to",
    "disjoint_from", "replaced_by", "consider", "inverse_of", "transitive_over", "disjoint_over",
    "domain", "range", "def", "synonym", "xref", "property_value", "intersection_of",
    "relationship", "creation_date", "holds_over_chain", "equivalent_to_chain",
    "expand_assertion_to", "expand_expression_to",
];

/// The frames of a document, each opened by its name in brackets on a line of its
/// own. A document with any other is not read.
const FRAMES: [&str; 3] = ["Term", "Typedef", "Instance"];

/// The header tags read by a rule of their own; every other header tag is an
/// unquoted string.
const HEADER_TAGS: &[&str] = &["synonymtypedef", "subsetdef", "date", "property_value", "import", "idspace"];

/// The header tags that make no ontology annotation of the property their name is.
const HEADER_RULES: &[&str] = &[
    "data-version", "ontology", "import", "idspace", "subsetdef", "synonymtypedef", "property_value", "owl-axioms",
];

/// How a tag's value is read off its line.
#[derive(Clone, Copy, PartialEq)]
enum ValueGrammar {
    /// The text up to the first unescaped `!` or `{`, escapes resolved and
    /// trailing white space dropped; then a qualifier block and a `!` comment, and
    /// in a frame one more qualifier block.
    Unquoted,
    /// One id, up to the first unescaped space, `!` or `{`; then a qualifier block
    /// and a `!` comment. `optional` allows the id to be empty.
    Id { optional: bool },
    /// An `import:` IRI: the text up to the first unescaped `!` or `{`; a
    /// qualifier block after it is skipped.
    Import,
    /// The tag's own rule, applied where the tag is translated.
    Own,
}

/// The grammar of `tag` in a frame of `kind`, or in the header when `kind` is
/// `None`.
fn value_grammar(kind: Option<&str>, tag: &str) -> ValueGrammar {
    let own = match kind {
        None => return match tag {
            "import" => ValueGrammar::Import,
            t if HEADER_TAGS.contains(&t) => ValueGrammar::Own,
            _ => ValueGrammar::Unquoted,
        },
        Some("Typedef") => match tag {
            "name" | "comment" | "created_by" => return ValueGrammar::Unquoted,
            "id" | "namespace" | "alt_id" | "subset" | "disjoint_over" => {
                return ValueGrammar::Id { optional: false }
            }
            "creation_date" => return ValueGrammar::Id { optional: true },
            t => TYPEDEF_TAGS.contains(&t),
        },
        Some(kind) => match tag {
            "name" | "comment" | "created_by" | "subset" => return ValueGrammar::Unquoted,
            "id" | "namespace" | "alt_id" => return ValueGrammar::Id { optional: false },
            "creation_date" => return ValueGrammar::Id { optional: true },
            t => TERM_TAGS.contains(&t) || (kind == "Instance" && t == "instance_of"),
        },
    };
    if own {
        ValueGrammar::Own
    } else {
        ValueGrammar::Unquoted
    }
}

/// The tag a deprecated tag name stands for.
fn current_tag(tag: &str) -> &str {
    match tag {
        "inverse_of_on_instance_level" => "inverse_of",
        "xref_analog" | "xref_unknown" => "xref",
        "instance_level_is_transitive" => "is_transitive",
        _ => tag,
    }
}

/// The synonym scope a deprecated `<scope>_synonym:` tag gives its quoted text.
fn deprecated_synonym_scope(tag: &str) -> Option<&'static str> {
    match tag {
        "exact_synonym" => Some("EXACT"),
        "narrow_synonym" => Some("NARROW"),
        "broad_synonym" => Some("BROAD"),
        "related_synonym" => Some("RELATED"),
        _ => None,
    }
}

/// A position in one line of an OBO document, with the primitives a clause is
/// read by.
struct Cursor<'a> {
    line: &'a str,
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(line: &'a str) -> Self {
        Cursor { line, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.line[self.pos.min(self.line.len())..]
    }

    fn at_end(&self) -> bool {
        self.pos >= self.line.len()
    }

    fn at(&self, c: char) -> bool {
        self.rest().starts_with(c)
    }

    fn consume(&mut self, s: &str) -> bool {
        if !self.at_end() && self.rest().starts_with(s) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }

    /// Step over spaces (a tab is not one).
    fn spaces(&mut self) {
        while self.at(' ') {
            self.pos += 1;
        }
    }

    /// The text up to the first character of `stops` that no backslash escapes,
    /// or to the end of the line, with its escapes resolved. A backslash that
    /// ends the line escapes nothing and is refused.
    fn until(&mut self, stops: &str) -> Result<String> {
        self.until_one(|c, _| stops.contains(c))
    }

    /// The id of an xref, and the spaces after it. The id runs to a `"`, `]`, `!`
    /// or `{`, or to a `,` before a space, so the spaces inside it are its own (the
    /// erroneous `PMID: 5466382`), and so is a comma (`…/wiki/1,2-Dioxane`).
    fn xref_id(&mut self) -> Result<String> {
        self.spaces();
        let id = self.until_one(|c, after| "\"]!{".contains(c) || (c == ',' && after.starts_with(' ')))?;
        Ok(id.trim().to_string())
    }

    /// As [`Cursor::until`], up to the first character `stops` holds of, given
    /// with the text after it.
    fn until_one(&mut self, stops: impl Fn(char, &str) -> bool) -> Result<String> {
        let rest = self.rest();
        let mut i = 0;
        let mut escaped = false;
        while let Some(c) = rest[i..].chars().next() {
            if c == '\\' {
                escaped = true;
                match rest[i + 1..].chars().next() {
                    Some(next) => i += 1 + next.len_utf8(),
                    None => anyhow::bail!("a backslash ends the line, escaping nothing"),
                }
                continue;
            }
            if stops(c, &rest[i + c.len_utf8()..]) {
                break;
            }
            i += c.len_utf8();
        }
        self.pos += i;
        let text = &rest[..i];
        Ok(if escaped { unescape_obo(text) } else { text.to_string() })
    }

    /// [`Cursor::until`], then past the stop character.
    fn through(&mut self, stop: &str) -> Result<String> {
        let text = self.until(stop)?;
        self.pos += 1;
        Ok(text)
    }

    /// Past an id, and the spaces before it.
    fn id(&mut self) -> Result<()> {
        self.spaces();
        if self.until(" !{")?.is_empty() {
            anyhow::bail!("expected an id but found: {}", self.rest());
        }
        Ok(())
    }

    /// Past a quoted text.
    fn quoted(&mut self) -> Result<()> {
        if !self.consume("\"") {
            anyhow::bail!("expected a quoted text but found: {}", self.rest());
        }
        self.through("\"").map(drop)
    }

    /// Past an xref: its id, its quoted description and its qualifiers.
    fn xref(&mut self) -> Result<()> {
        if self.xref_id()?.is_empty() {
            return Ok(());
        }
        if self.at('"') {
            self.quoted()?;
        }
        self.spaces();
        self.qualifier_block(&mut Vec::new())
    }

    /// Past a list of xrefs in brackets.
    fn xref_list(&mut self) -> Result<()> {
        if !self.consume("[") {
            anyhow::bail!("expected an xref list, or at least an empty list '[]'");
        }
        self.xref()?;
        while self.consume(",") {
            self.xref()?;
        }
        self.spaces();
        if !self.consume("]") {
            anyhow::bail!("missing closing ']' for the xref list");
        }
        Ok(())
    }

    /// A `{key="value", …}` block, when the cursor is at one.
    fn qualifier_block(&mut self, quals: &mut Vec<(String, String)>) -> Result<()> {
        if self.consume("{") {
            self.qualifier(quals)?;
            while self.consume(",") {
                self.qualifier(quals)?;
            }
            self.spaces();
            if !self.consume("}") {
                anyhow::bail!("missing closing '}}' for trailing qualifier block");
            }
        }
        Ok(())
    }

    /// One `key="value"` (or `key=value`) of a qualifier block. The key is the
    /// text before the `=`, spaces after it included.
    fn qualifier(&mut self, quals: &mut Vec<(String, String)>) -> Result<()> {
        self.spaces();
        if !self.rest().contains('=') {
            anyhow::bail!("missing '=' in trailing qualifier block");
        }
        let key = self.through("=")?;
        self.spaces();
        let value = if self.consume("\"") { self.through("\"")? } else { self.until(" ,}")? };
        quals.push((key, value));
        self.spaces();
        Ok(())
    }

    /// A `!` comment, which runs to the end of the line.
    fn comment(&mut self) {
        self.spaces();
        if self.at('!') {
            self.pos = self.line.len();
        }
    }

    /// The end of the line, after any spaces.
    fn end(&mut self) -> Result<()> {
        self.spaces();
        if self.at_end() {
            Ok(())
        } else {
            anyhow::bail!("expected the end of the line but found: {}", self.rest())
        }
    }
}

/// Java's `\s`: the white space trailing an unquoted value that is dropped.
fn trim_java_space(s: &str) -> &str {
    s.trim_end_matches([' ', '\t', '\n', '\u{b}', '\u{c}', '\r'])
}

/// Read the value of a clause whose text after the tag's `:` is `text`, by
/// `grammar`; `in_frame` is false for a header clause.
fn read_value(text: &str, grammar: ValueGrammar, in_frame: bool) -> Result<(String, Vec<(String, String)>)> {
    let mut c = Cursor::new(text);
    if c.at_end() {
        anyhow::bail!("expected a value after the tag, found the end of the line");
    }
    c.spaces();
    let mut quals = Vec::new();
    let value = match grammar {
        ValueGrammar::Unquoted => {
            let value = trim_java_space(&c.until("!{")?).to_string();
            if c.at('{') {
                c.qualifier_block(&mut quals)?;
            }
            c.comment();
            if in_frame {
                c.spaces();
                c.qualifier_block(&mut quals)?;
                c.comment();
            }
            value
        }
        ValueGrammar::Id { optional } => {
            let value = c.until(" !{")?;
            if value.is_empty() && !optional {
                anyhow::bail!("expected an id");
            }
            c.spaces();
            c.qualifier_block(&mut quals)?;
            c.comment();
            value
        }
        ValueGrammar::Import => {
            let value = trim_java_space(&c.until("!{")?).to_string();
            c.spaces();
            if c.at('{') {
                c.through("}")?;
            }
            c.comment();
            value
        }
        ValueGrammar::Own => unreachable!("a tag with a rule of its own is read by that rule"),
    };
    c.comment();
    c.end()?;
    Ok((value, quals))
}

/// Check the text of a clause whose tag has a rule of its own, in a frame of
/// `kind` or in the header: what the rule reads, then a qualifier block and a
/// comment, and nothing else. The rule itself takes the parts it finds and leaves
/// the rest.
fn check_own(kind: Option<&str>, tag: &str, text: &str) -> Result<()> {
    let mut c = Cursor::new(text);
    match tag {
        "is_a" | "union_of" | "equivalent_to" | "disjoint_from" | "replaced_by" | "consider" | "inverse_of"
        | "transitive_over" | "domain" | "range" | "instance_of" => c.id()?,
        "relationship" | "holds_over_chain" | "equivalent_to_chain" => {
            c.id()?;
            c.id()?;
        }
        "intersection_of" => {
            c.id()?;
            c.spaces();
            if kind != Some("Typedef") {
                c.until(" !{")?;
            }
        }
        "def" | "expand_assertion_to" | "expand_expression_to" => {
            c.quoted()?;
            c.spaces();
            if c.at('[') {
                c.xref_list()?;
            }
        }
        "synonym" => {
            c.quoted()?;
            // Its scope and its type.
            for _ in 0..2 {
                c.spaces();
                if !c.at('[') {
                    c.until(" !{")?;
                }
            }
            c.spaces();
            c.xref_list()?;
        }
        "xref" => c.xref()?,
        "property_value" => {
            for _ in 0..2 {
                c.spaces();
                if c.at('"') {
                    c.quoted()?;
                } else {
                    c.id()?;
                }
            }
            c.spaces();
            if c.at('"') {
                c.quoted()?;
            } else {
                c.until(" !{")?;
            }
        }
        "subsetdef" | "synonymtypedef" => {
            c.id()?;
            c.spaces();
            c.quoted()?;
            if tag == "synonymtypedef" {
                c.spaces();
                c.until(" !{")?;
            }
        }
        t if t == "builtin" || t.starts_with("is_") => {
            if !c.consume("true") && !c.consume("false") {
                anyhow::bail!("expected true or false");
            }
        }
        _ => return Ok(()),
    }
    c.spaces();
    c.qualifier_block(&mut Vec::new())?;
    c.comment();
    c.end()
}

/// The lines of an OBO document, each without its end: a line feed, a carriage
/// return, or a carriage return and the line feed after it.
struct Lines<R> {
    reader: R,
    /// Whether the last line ended in a carriage return, which a line feed next in
    /// the document belongs to.
    after_return: bool,
}

impl<R: BufRead> Lines<R> {
    fn of(reader: R) -> Self {
        Lines { reader, after_return: false }
    }
}

impl<R: BufRead> Iterator for Lines<R> {
    type Item = std::io::Result<Vec<u8>>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut line = Vec::new();
        // Whether the document has a line here, which an empty one is too.
        let mut started = false;
        loop {
            let read = match self.reader.fill_buf() {
                Ok(read) => read,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Some(Err(e)),
            };
            if read.is_empty() {
                return started.then_some(Ok(line));
            }
            if std::mem::take(&mut self.after_return) && read[0] == b'\n' {
                self.reader.consume(1);
                continue;
            }
            started = true;
            let end = memchr::memchr2(b'\n', b'\r', read);
            line.extend_from_slice(&read[..end.unwrap_or(read.len())]);
            self.after_return = end.is_some_and(|i| read[i] == b'\r');
            let taken = end.map_or(read.len(), |i| i + 1);
            self.reader.consume(taken);
            if end.is_some() {
                return Some(Ok(line));
            }
        }
    }
}

/// Load an ontology from OBO format.
///
/// Every line of the document is one of the format's: blank, a `!` comment, a
/// `tag: value`, or the `[Term]`, `[Typedef]` or `[Instance]` that opens a frame,
/// whose next line is the frame's `id:`. A document with any other line is refused,
/// so that a file in another syntax is not read as an ontology that holds none of it.
pub fn load<R: BufRead>(reader: R) -> Result<Model> {
    let (ont, declared) = read(reader, false)?;
    let mut m = Model::from_parts(ont, default_prefixes());
    // OBO carries no document prefix map, so a model read from OBO must not claim
    // one: every prefix such a document ends up declaring is either a builtin or
    // generated from an entity's namespace. Converting a two-term obo yields an
    // xmlns block of owl/rdf/xml/xsd/rdfs plus a generated `oboInOwl`, with no
    // `obo` (the only IRI in that namespace is a CLASS, and classes do not require
    // a namespace declaration) and no `dc`; its functional syntax declares only
    // `:`/owl/rdf/xml/xsd/rdfs, spelling every other IRI in full.
    // `default_prefixes()` above is still the map used to EXPAND CURIEs
    // while parsing — it is just not the document's own declaration set.
    m.format_prefixes_cleared = true;
    m.obo_source = true;
    // …but the document's own `idspace:` lines ARE its prefix declarations, and an
    // obo→obo trip has to give them back: consulting them only to expand CURIEs
    // during the parse and then dropping them would lose every declaration the writer
    // had just made. MONDO's `mondo.obo` is the case — a build step re-reads the
    // written target and re-serialises that model, so a declaration lost on read never
    // comes back.
    //
    // They are what this document's own construction bound, so a functional
    // or RDF/XML write of it declares them too.
    for (prefix, ns) in declared {
        let _ = m.prefixes.add_prefix(&prefix, &ns);
        if !m.explicit_prefixes.iter().any(|(p, _)| *p == prefix) {
            m.explicit_prefixes.push((prefix.clone(), ns.clone()));
        }
        if !m.built_prefixes.iter().any(|(p, _)| *p == prefix) {
            m.built_prefixes.push((prefix, ns));
        }
    }
    Ok(m)
}

/// What an OBO document states, and the prefixes its `idspace:` lines bind. `written` says
/// that it is the one being written ([`said`]), which nothing else is read after.
fn read<R: BufRead>(reader: R, written: bool) -> Result<(SetOntology<RcStr>, Vec<(String, String)>)> {
    let b = Build::new();
    let mut ont: SetOntology<RcStr> = SetOntology::new();

    let mut header = Stanza::default();
    let mut stanzas: Vec<(String, Stanza)> = Vec::new();
    let mut current: Option<(String, Stanza)> = None;

    let mut garbled = 0usize;
    for (n, line) in Lines::of(reader).enumerate() {
        let line = String::from_utf8(line?).unwrap_or_else(|e| {
            garbled += 1;
            String::from_utf8_lossy(e.as_bytes()).into_owned()
        });
        let line = line.as_str();
        let line = if n == 0 { line.strip_prefix('\u{feff}').unwrap_or(line) } else { line };
        let refuse = |why: &str| anyhow::anyhow!("OBO line {}: {why}: {line}", n + 1);
        // The line after the one that opens a frame is the frame's `id:`, and stands
        // at the start of its line; anywhere else a blank line and a comment are
        // nothing, and the spaces before a tag or a `[` are none of it. A tab is no
        // space: it is part of the tag it stands before.
        let opens_frame = current.as_ref().is_some_and(|(_, frame)| frame.tags.is_empty());
        let rest = if opens_frame { line } else { line.trim_start_matches(' ') };
        if !opens_frame && (rest.is_empty() || rest.starts_with('!')) {
            continue;
        }
        if !opens_frame && rest.starts_with('[') {
            let Some((kind, after)) =
                FRAMES.iter().find_map(|kind| Some((*kind, rest[1..].strip_prefix(kind)?.strip_prefix(']')?)))
            else {
                return Err(refuse("expected a [Term], a [Typedef] or an [Instance] frame"));
            };
            if let Some(s) = current.take() {
                stanzas.push(s);
            }
            if kind == "Instance" && !reads_instances() {
                eprintln!(
                    "error: `[Instance]` frames are not read by a build that emulates a tool \
                     version or an ODK release; parsing stopped at line {}",
                    n + 1
                );
                break;
            }
            if !after.trim_start_matches(' ').is_empty() {
                return Err(refuse("expected the end of the line after the frame's name"));
            }
            current = Some((kind.to_string(), Stanza::default()));
            continue;
        }
        if opens_frame && !line.starts_with("id:") {
            return Err(refuse("expected the frame's `id:`, which is its first line"));
        }
        // `raw` is what follows the tag's `:`, and `value` the same without its `!`
        // comment and the spaces around it.
        let Some((key, raw)) = rest.split_once(':') else {
            return Err(refuse("expected a tag and the `:` after it"));
        };
        let value = clause_text(raw);
        let kind = current.as_ref().map(|(kind, _)| kind.as_str());
        let mut tag = current_tag(key).to_string();
        if kind == Some("Typedef") && tag == "is_metadata" {
            tag = "is_metadata_tag".to_string();
        }
        let refuse = |e: anyhow::Error| refuse(&e.to_string());
        let deprecated_synonym = deprecated_synonym_scope(&tag).filter(|_| kind.is_some());
        let clause = match (deprecated_synonym, value_grammar(kind, &tag)) {
            // A deprecated `exact_synonym: "…" […]` is a synonym of that scope;
            // its `[…]` list is required.
            (Some(scope), _) if value.starts_with('"') => {
                let rest = parse_quoted(value).map_or("", |(_, rest)| rest);
                if !rest.trim_start_matches(' ').starts_with('[') {
                    return Err(refuse(anyhow::anyhow!("expected an xref list, or at least an empty list '[]'")));
                }
                let value = format!("{} {scope}{rest}", &value[..value.len() - rest.len()]);
                check_own(kind, "synonym", &value).map_err(refuse)?;
                Clause { tag: "synonym".to_string(), value, quals: Vec::new() }
            }
            // Unquoted, it is a synonym all the same: an unquoted string with no
            // scope, which reads as RELATED.
            (Some(_), _) => {
                let (text, quals) = read_value(raw, ValueGrammar::Unquoted, true).map_err(refuse)?;
                Clause { tag: "synonym".to_string(), value: format!("\"{}\" RELATED", escape(&text)), quals }
            }
            (None, ValueGrammar::Own) => {
                check_own(kind, &tag, value).map_err(refuse)?;
                Clause { tag, value: value.to_string(), quals: Vec::new() }
            }
            (None, grammar) => {
                let (value, quals) = read_value(raw, grammar, kind.is_some()).map_err(refuse)?;
                Clause { tag, value, quals }
            }
        };
        match &mut current {
            Some((_, s)) => s.tags.push(clause),
            None => header.tags.push(clause),
        }
    }
    if let Some(s) = current.take() {
        if s.1.tags.is_empty() {
            anyhow::bail!("could not read the OBO document: it ends where the `id:` of its last [{}] frame is expected", s.0);
        }
        stanzas.push(s);
    }
    if garbled > 0 {
        eprintln!("warning: {garbled} lines of the OBO document are not UTF-8; what is not is read as U+FFFD");
    }
    let stanzas = one_frame_each(stanzas);

    // `idspace: PREFIX NAMESPACE [description]` header lines: the document's own
    // CURIE bindings, consulted by `expand_curie` for the rest of the parse.
    let _parsing = Parsing::begin();
    document(|d| {
        for (_, st) in stanzas.iter().filter(|(kind, _)| kind == "Typedef") {
            let Some(id) = st.get("id") else { continue };
            let xrefs = st.all("xref").filter_map(|x| Cursor::new(x).xref_id().ok()).filter(|x| !x.is_empty());
            d.typedef_xrefs.entry(id.to_string()).or_default().extend(xrefs);
        }
        for line in header.all("idspace").into_iter().filter(|_| !reads_456()) {
            let mut it = line.split_whitespace();
            if let (Some(prefix), Some(ns)) = (it.next(), it.next()) {
                d.id_spaces.insert(prefix.to_string(), ns.to_string());
            }
        }
    });

    if !reads_456() {
        let uses = first_uses(&header, &stanzas);
        document(|d| d.first_uses = uses);
    }

    // Header → ontology id + annotations. A document with no `ontology:` line
    // is the ontology `TEMP`, and `TEMP` is the idspace its bare local names
    // resolve in.
    let ontology_id: &str = header.get("ontology").unwrap_or(NO_ONTOLOGY);
    document(|d| d.default_id_space = format!("{OBO_BASE}{ontology_id}#"));
    {
        let iri = match header.get("ontology") {
            None => format!("{OBO_BASE}{NO_ONTOLOGY}"),
            Some(name) => ontology_iri(name),
        };
        // `data-version:` is the version IRI relative to the ontology id (the
        // inverse of the writer's `data_version`), so a release `.obo` keeps its
        // `owl:versionIRI` through an obo→owl conversion.
        let viri = header.get("data-version").map(|dv| b.iri(ontology_version_iri(&iri, dv.trim())));
        ont.insert(Component::OntologyID(horned_owl::model::OntologyID {
            iri: Some(b.iri(iri)),
            viri,
        }));
    }

    // `import:` header lines → owl:imports, so downstream merge/import-removal
    // (e.g. the release pipeline) sees the document's full import closure.
    for imp in header.all("import") {
        ont.insert(Component::Import(horned_owl::model::Import(b.iri(imp.trim()))));
    }

    // The header `default-namespace` is applied as `hasOBONamespace` to every
    // term/typedef that does not declare its own `namespace`.
    let default_ns = header.get("default-namespace").map(|s| s.to_string());

    // `synonymtypedef:`/`subsetdef:` header lines declare an annotation property
    // that is a sub-property of oboInOwl:SynonymTypeProperty / :SubsetProperty.
    // The quoted description is carried as `rdfs:label` for a synonymtypedef but
    // as `rdfs:comment` for a subsetdef.
    for (tag, parent, descr_prop) in [
        ("synonymtypedef", "SynonymTypeProperty", RDFS_LABEL),
        ("subsetdef", "SubsetProperty", RDFS_COMMENT),
    ] {
        // The tag introduces the oboInOwl parent property; the subset or synonym
        // type it names is only named, so it stays undeclared.
        if header.all(tag).next().is_some() {
            tag_prop(&format!("{OIO}{parent}"));
        }
        for s in header.all(tag) {
            let (id, rest) = split_id(s);
            let iri = property_iri(&id);
            insert_annotated(
                &mut ont,
                Component::SubAnnotationPropertyOf(SubAnnotationPropertyOf {
                    sub: b.annotation_property(iri.as_str()),
                    sup: b.annotation_property(format!("{OIO}{parent}").as_str()),
                }),
                qualifier_anns(&b, s),
            );
            if let Some((name, after)) = parse_quoted(rest.trim_start_matches(' ')) {
                // The line has to have a description, and an empty one describes nothing.
                if !name.is_empty() || Behaviour::OboEmptyDescriptionIsStated.is_reproduced() {
                    assert_ann(&b, &mut ont, &iri, tag_prop(descr_prop), &name);
                }
                // A synonym type's scope is the synonym property its
                // synonyms take.
                let scope = after.split_whitespace().next().filter(|s| !s.starts_with('{'));
                if let (true, Some(scope)) = (tag == "synonymtypedef", scope) {
                    // `hasScope` and the synonym property it names are both
                    // introduced here.
                    ont.insert(Component::AnnotationAssertion(AnnotationAssertion {
                        subject: AnnotationSubject::IRI(b.iri(iri.as_str())),
                        ann: ann_iri(
                            &b,
                            tag_prop(&format!("{OIO}hasScope")),
                            tag_prop(&tag_iri(scope)),
                        ),
                    }));
                }
            }
        }
    }

    // Metadata-tag properties (`is_metadata_tag: true`) are annotation
    // properties: a `relationship:` using one is an annotation assertion, not a
    // logical existential, and the typedef is declared as an AnnotationProperty.
    let mut metadata_tags: BTreeSet<String> = BTreeSet::new();
    // The ids of the class-level relations (`is_class_level: true`), as written:
    // a relation clause naming one by that id states a value restriction.
    let mut class_level: BTreeSet<String> = BTreeSet::new();
    for (_, st) in stanzas.iter().filter(|(kind, _)| kind == "Typedef") {
        let Some(id) = st.get("id") else { continue };
        if st.get("is_class_level").and_then(|v| v.split_whitespace().next()) == Some("true") {
            class_level.insert(id.to_string());
        }
        if st.get("is_metadata_tag") == Some("true") {
            metadata_tags.insert(property_iri(id));
        }
    }


    // The header's annotations, each with the tag it is read from: a header
    // `property_value:`/`remark:` line is an ontology-level annotation, so the
    // primary ontology's header survives a merge.
    let mut stated: Vec<(&str, Annotation<RcStr>)> = Vec::new();
    for pv in header.all("property_value") {
        if let Some((mut ann, quals)) = property_value_annotation(&b, pv) {
            ann.ann = quals.into_iter().collect();
            stated.push(("property_value", ann));
        }
    }
    // Every other header tag is an ontology annotation, annotated with the
    // clause's qualifiers: `remark:` an `rdfs:comment`, any other tag the property
    // `tag_iri` names (`format-version` is `oboInOwl:hasOBOFormatVersion`,
    // `saved-by` `oboInOwl:saved-by`). `date:` is the date [`HeaderDate`] reads,
    // written by its pattern, and its qualifiers are text it ignores; every
    // `date:` must be a date, and the first is the ontology's. The tags with
    // rules of their own are read above and below ([`HEADER_RULES`]).
    let mut dated = false;
    for c in &header.tags {
        if HEADER_RULES.contains(&c.tag.as_str()) {
            continue;
        }
        if c.tag == "date" {
            let Some(date) = HeaderDate::read(&unescape_obo(&c.value)) else {
                anyhow::bail!("could not read the OBO document: the header date is no date of the form dd:MM:yyyy HH:mm: {}", c.value);
            };
            if !std::mem::replace(&mut dated, true) {
                stated.push((c.tag.as_str(), ann(&b, tag_prop(&tag_iri("date")), &date.obo())));
            }
            continue;
        }
        // `remark` names `rdfs:comment` without introducing it.
        let prop = if c.tag == "remark" { RDFS_COMMENT.to_string() } else { tag_prop(&tag_iri(&c.tag)).to_string() };
        let mut a = ann(&b, &prop, &c.value);
        a.ann = quals_anns(&b, &c.quals).into_iter().collect();
        stated.push((c.tag.as_str(), a));
    }
    // The ontology takes them tag by tag, in the order a hash set of the
    // header's tag names iterates them, a tag's in document order, and holds
    // of them what an ontology holds of what it is given.
    let mut names: Vec<&str> = Vec::new();
    for c in &header.tags {
        if !names.contains(&c.tag.as_str()) {
            names.push(&c.tag);
        }
    }
    let hashes: Vec<i32> = names.iter().map(|t| crate::owlapi_hash::java_string_hash(t)).collect();
    let rank: HashMap<&str, usize> =
        crate::owlapi_hash::hashset_order(&hashes).into_iter().enumerate().map(|(r, i)| (names[i], r)).collect();
    stated.sort_by_key(|(tag, _)| rank[tag]);
    for a in crate::owlapi_annotations::hold(stated.into_iter().map(|(_, a)| a).collect()) {
        ont.insert(Component::OntologyAnnotation(horned_owl::model::OntologyAnnotation(a)));
    }
    // The `owl-axioms:` header clause carries, in OWL functional syntax, the axioms
    // OBO has no tag for (ClassAssertion, DifferentIndividuals,
    // IrreflexiveObjectProperty, extra DisjointClasses/SubClassOf, re-declarations,
    // …). Its value, an unquoted string with its escapes resolved, is one
    // functional-syntax `Ontology(…)` document. Every axiom in it joins the model, and so
    // does every annotation of it, which is one of the ontology that no header line says in
    // full; its own name does not. A value that does not parse fails the read.
    let mut in_header: Vec<Axiom> = Vec::new();
    let annotated = !Behaviour::OboLosesLanguages.is_reproduced();
    for oa in header.all("owl-axioms") {
        let oa = super::remint_anon_labels(oa);
        let (mut parsed, ..) = super::ofn_read::read("", &oa)
            .context("the owl-axioms header clause is not an ontology in functional syntax")?;
        super::bare_labels(&mut parsed);
        for ac in parsed {
            match ac.component {
                Component::OntologyID(_) => continue,
                Component::OntologyAnnotation(_) if !annotated => continue,
                _ => in_header.push(ac),
            }
        }
    }
    let mut rejoined: Vec<Axiom> = Vec::new();
    if !Behaviour::OboViewTakesEveryDefinition.is_reproduced() && header.get("logical-definition-view-relation").is_some() {
        rejoined = rejoin_definitions(&mut in_header);
    }
    for ac in &in_header {
        ont.insert(ac.clone());
    }
    // Its anonymous individuals are the document's only ones, and what the
    // document imports is numbered after them.
    if !written {
        super::imports::named_first(header.all("import").map(|iri| iri.trim().to_string()));
    }

    for (kind, st) in &stanzas {
        match kind.as_str() {
            "Term" => term_to_owl(&b, &mut ont, st, default_ns.as_deref(), &metadata_tags, &class_level),
            "Typedef" => typedef_to_owl(&b, &mut ont, st, default_ns.as_deref(), &metadata_tags),
            "Instance" => instance_to_owl(&b, &mut ont, st, default_ns.as_deref(), &metadata_tags),
            _ => {}
        }
    }

    // What a line says in part and the `owl-axioms:` in full is the statement in full.
    if annotated && !in_header.is_empty() {
        let address = |name: &str| (!name.contains(' ')).then(|| property_iri(name));
        said::stated_in_full(&mut ont, &in_header, &address);
    }

    under_view_relation(&b, &mut ont);
    for definition in rejoined {
        ont.insert(definition);
    }
    if let Some(e) = document(|d| d.error.take()) {
        anyhow::bail!("could not read the OBO document: {e}");
    }
    declare_tag_properties(&b, &mut ont);

    let declared: Vec<(String, String)> =
        document(|d| std::mem::take(&mut d.id_spaces)).into_iter().collect();
    Ok((ont, declared))
}

/// How each bare name a document uses both as an id and as a tag or a qualifier is
/// used first. The header comes first, then the `[Typedef]`s of the metadata tags, the
/// other `[Typedef]`s, the `[Term]`s and the relation of the logical definition view,
/// the frames of a kind in the order a hash map of their ids iterates them. A frame
/// gives its own id, then its clauses by tag, in the order a hash set of its tag names
/// iterates them, and a clause what [`names_used`] says.
fn first_uses(header: &Stanza, stanzas: &[(String, Stanza)]) -> HashMap<String, NameUse> {
    // Names as a hash map of them iterates.
    fn in_map_order<'a, T>(named: impl Iterator<Item = (&'a str, T)>) -> Vec<T> {
        let (names, items): (Vec<&str>, Vec<T>) = named.unzip();
        let hashes: Vec<i32> = names.iter().map(|n| crate::owlapi_hash::java_string_hash(n)).collect();
        let mut items: Vec<Option<T>> = items.into_iter().map(Some).collect();
        crate::owlapi_hash::hashset_order(&hashes).into_iter().filter_map(|i| items[i].take()).collect()
    }
    let metadata = |kind: &str, st: &Stanza| kind == "Typedef" && st.get("is_metadata_tag") == Some("true");
    let metadata_tags: HashSet<&str> =
        stanzas.iter().filter(|(kind, st)| metadata(kind, st)).filter_map(|(_, st)| st.get("id")).collect();
    let used_by = |kind: Option<&str>, st: &Stanza, c: &Clause| {
        names_used(kind, kind.is_some_and(|kind| metadata(kind, st)), c, &metadata_tags)
    };
    let view = header.get("logical-definition-view-relation").filter(|relation| !relation.contains(':'));

    let mut uses: HashMap<String, NameUse> = HashMap::new();
    let mut as_id: HashSet<String> = view.into_iter().map(str::to_string).collect();
    let mut as_tag: HashSet<String> = HashSet::new();
    let each = std::iter::once((None, header)).chain(stanzas.iter().map(|(kind, st)| (Some(kind.as_str()), st)));
    for (kind, st) in each {
        for (_, name, used) in st.tags.iter().flat_map(|c| used_by(kind, st, c)) {
            match expanded_shorthand_id(&name) {
                // A name an xref renames is that xref's IRI however it is used, and what
                // the xref holds, which may be a bare name in its turn, is an id.
                Some(expanded) => {
                    uses.insert(name, NameUse::Id);
                    as_id.insert(expanded);
                }
                None if used == NameUse::Id => drop(as_id.insert(name)),
                None => drop(as_tag.insert(name)),
            }
        }
    }
    let mut undecided: HashSet<String> = as_id.intersection(&as_tag).cloned().collect();

    let of_kind = |kind: &str| -> Vec<&Stanza> {
        in_map_order(stanzas.iter().filter(|(k, _)| k == kind).map(|(_, st)| (st.get("id").unwrap_or(""), st)))
    };
    let frames = std::iter::once((None, header)).chain(["Typedef", "Term", "Instance"].into_iter().flat_map(|kind| {
        let mut frames = of_kind(kind);
        frames.sort_by_key(|st| kind == "Typedef" && !metadata(kind, st));
        frames.into_iter().map(move |st| (Some(kind), st))
    }));
    for (kind, st) in frames {
        if undecided.is_empty() {
            break;
        }
        let mut here: Vec<(&str, Turn, String, NameUse)> = Vec::new();
        for c in &st.tags {
            for (turn, name, used) in used_by(kind, st, c) {
                let (name, used) = expanded_shorthand_id(&name).map_or((name, used), |expanded| (expanded, NameUse::Id));
                if undecided.contains(&name) {
                    here.push((&c.tag, turn, name, used));
                }
            }
        }
        if here.iter().any(|(_, _, a, used)| here.iter().any(|(_, _, b, other)| a == b && used != other)) {
            let mut tags: Vec<&str> = Vec::new();
            for c in &st.tags {
                if !tags.contains(&c.tag.as_str()) {
                    tags.push(&c.tag);
                }
            }
            let tags = in_map_order(tags.into_iter().map(|t| (t, t)));
            here.sort_by_key(|(tag, turn, _, _)| (*turn != Turn::Frame, tags.iter().position(|t| t == tag), *turn));
        }
        for (_, _, name, used) in here {
            if undecided.remove(&name) {
                uses.insert(name, used);
            }
        }
    }
    uses.extend(undecided.into_iter().map(|name| (name, NameUse::Id)));
    uses
}

/// When a name is used among those of a frame's clauses of one tag.
#[derive(Clone, Copy, PartialEq, PartialOrd, Eq, Ord)]
enum Turn {
    /// The frame's own id, before anything else of the frame.
    Frame,
    /// With the clause it stands in, or before every other.
    First,
    /// After the first use of every clause of the tag.
    Then,
}

/// The bare names a clause uses as an id, as a tag or as a qualifier, in the order it
/// uses them. `kind` is that of its frame, `None` for the header, and `metadata` says
/// whether the frame is a metadata tag's. The names are the ids it expands, its tag
/// where a property is named for it, and its qualifiers, which come before its ids
/// everywhere but in a header clause and in the `alt_id:` of a `[Term]`. A name with a
/// `:` is no bare name, and what stands for text is none.
fn names_used(
    kind: Option<&str>,
    metadata: bool,
    c: &Clause,
    metadata_tags: &HashSet<&str>,
) -> Vec<(Turn, String, NameUse)> {
    let tag = c.tag.as_str();
    let relation = kind == Some("Typedef") && !metadata;
    let (ids_turn, quals_turn) = match (kind, tag) {
        (_, "alt_id") => (Turn::First, Turn::Then),
        (_, "intersection_of" | "union_of") => (Turn::Then, Turn::First),
        _ => (Turn::First, Turn::First),
    };
    let ids = ids_used(kind, metadata, c, metadata_tags);
    let named = names_tag(kind, metadata, c).then(|| tag.to_string());

    // An object property's `alt_id:` is an entity of its own and annotates nothing, its
    // `intersection_of:` and `union_of:` say nothing, and nor does a metadata tag's `is_a:`.
    let annotated = match tag {
        "alt_id" | "intersection_of" | "union_of" => !relation,
        "is_a" => !metadata || !Behaviour::OboReadingLosesMetadataParents.is_reproduced(),
        "import" | "idspace" | "date" | "owl-axioms" | "ontology" | "data-version" => kind.is_some(),
        _ => true,
    };
    let mut quals: Vec<(Turn, String, NameUse)> = Vec::new();
    if annotated {
        let in_value = c.value.contains('{') && value_grammar(kind, tag) == ValueGrammar::Own;
        let written = if in_value { parse_qualifiers(&c.value) } else { Vec::new() };
        let keys = c.quals.iter().chain(&written).filter(|(key, _)| !shapes_the_axiom(key));
        quals.extend(keys.map(|(key, _)| (quals_turn, key.clone(), NameUse::Tag)));
        // The relation and the filler of a general class inclusion.
        if kind == Some("Term") && matches!(tag, "is_a" | "relationship" | "disjoint_from" | "equivalent_to") {
            let first = |wanted: &str| written.iter().find(|(key, _)| key == wanted).map(|(_, id)| id.clone());
            if let Some(relation) = first("gci_relation").filter(|relation| !relation.is_empty()) {
                let ids = std::iter::once(relation).chain(first("gci_filler"));
                quals.extend(ids.map(|id| (quals_turn, id, NameUse::Id)));
            }
        }
    }

    let own_id = if tag == "id" && kind.is_some() { Some(c.value.clone()) } else { None };
    let mut names: Vec<_> = own_id.into_iter().map(|id| (Turn::Frame, id, NameUse::Id)).collect();
    let values = named
        .into_iter()
        .map(|tag| (ids_turn, tag, NameUse::Tag))
        .chain(ids.into_iter().map(|id| (ids_turn, id, NameUse::Id)));
    if kind.is_none() && tag != "property_value" || tag == "alt_id" {
        names.extend(values);
        names.append(&mut quals);
    } else {
        names.append(&mut quals);
        names.extend(values);
    }
    names.retain(|(_, name, used)| {
        !name.contains(':') && (*used == NameUse::Id || annotation_vocabulary(name).is_none())
    });
    names
}

/// The ids a clause expands, in the order it does ([`names_used`]).
fn ids_used(kind: Option<&str>, metadata: bool, c: &Clause, metadata_tags: &HashSet<&str>) -> Vec<String> {
    let first = |n: usize| clause_ids(&c.value).take(n).collect();
    match (kind, c.tag.as_str()) {
        (_, "property_value") => {
            [property_of_value(&c.value).map(|(id, _)| id), id_value(&c.value)].into_iter().flatten().collect()
        }
        (None, "subsetdef" | "synonymtypedef") => first(1),
        (None, _) => Vec::new(),
        (_, "subset") => vec![c.value.clone()],
        (_, "replaced_by" | "consider") => first(1),
        // Its type comes before a scope that names a property.
        (_, "synonym") => {
            let (scope, kind) = scope_and_type(parse_quoted(c.value.trim()).map_or("", |(_, after)| after));
            kind.into_iter().chain(scope.filter(|scope| scope_property(scope).is_none())).collect()
        }
        (_, "is_a") if metadata && !Behaviour::OboReadingLosesMetadataParents.is_reproduced() => first(1),
        // Every other clause of a metadata tag is text.
        _ if metadata => Vec::new(),
        (_, "alt_id") => vec![c.value.clone()],
        // An object property is related to another entity through a metadata tag only.
        (Some("Typedef"), "relationship") => {
            let mut ids: Vec<String> = first(2);
            ids.truncate(if metadata_tags.contains(ids.first().map_or("", String::as_str)) { 2 } else { 1 });
            ids
        }
        (Some("Typedef"), "intersection_of" | "union_of") => Vec::new(),
        (_, "relationship" | "intersection_of") => first(2),
        (_, "is_a" | "disjoint_from" | "equivalent_to" | "union_of") => first(1),
        (Some("Typedef"), "holds_over_chain" | "equivalent_to_chain") => first(2),
        (Some("Typedef"), "inverse_of" | "domain" | "range" | "transitive_over") => first(1),
        (Some("Instance"), "instance_of") => first(1),
        _ => Vec::new(),
    }
}

/// Whether a clause names a property for its tag ([`tag_iri`]): a tag with no rule of
/// its own, one whose value is text or a truth value, and any relational one in a
/// metadata tag's frame.
fn names_tag(kind: Option<&str>, metadata: bool, c: &Clause) -> bool {
    let tag = c.tag.as_str();
    match kind {
        None => !HEADER_RULES.contains(&tag) && tag != "remark",
        Some(kind) => {
            let relational = match tag {
                "is_a" => return false,
                "property_value" => return false,
                "relationship" | "intersection_of" | "union_of" | "disjoint_from" | "equivalent_to" => true,
                "domain" | "range" | "inverse_of" | "transitive_over" | "holds_over_chain" | "equivalent_to_chain" => {
                    kind == "Typedef"
                }
                "instance_of" => kind == "Instance",
                "is_transitive" | "is_symmetric" | "is_reflexive" | "is_asymmetric" | "is_functional"
                | "is_inverse_functional" => kind == "Typedef" && c.value.starts_with("true"),
                _ => false,
            };
            !relational || metadata
        }
    }
}

/// `stanzas` with those of one kind and one id as one frame, where the first of
/// them stands: the document states each clause of any of them of the same
/// thing, and it is the frame as a whole that has a namespace or lacks one.
fn one_frame_each(stanzas: Vec<(String, Stanza)>) -> Vec<(String, Stanza)> {
    let mut at: HashMap<(String, String), usize> = HashMap::new();
    let mut frames: Vec<(String, Stanza)> = Vec::with_capacity(stanzas.len());
    for (kind, st) in stanzas {
        let first = st.get("id").map(|id| *at.entry((kind.clone(), id.to_string())).or_insert(frames.len()));
        match first.filter(|i| *i < frames.len()) {
            Some(i) => frames[i].1.tags.extend(st.tags.into_iter().filter(|c| c.tag != "id")),
            None => frames.push((kind, st)),
        }
    }
    frames
}

/// The OBO built-in annotation properties, each with the canonical `rdfs:label`
/// a tag that introduces it gives it (`hasExactSynonym` → "has_exact_synonym").
fn obo_builtin_annotation_properties() -> [(String, &'static str); 31] {
    // Full IRIs so the IAO_* and oboInOwl meta-properties (SubsetProperty …) sit
    // alongside the oboInOwl synonym/xref properties.
    const OBO: &str = "http://purl.obolibrary.org/obo/";
    [
        (format!("{OIO}hasExactSynonym"), "has_exact_synonym"),
        (format!("{OIO}hasNarrowSynonym"), "has_narrow_synonym"),
        (format!("{OIO}hasBroadSynonym"), "has_broad_synonym"),
        (format!("{OIO}hasRelatedSynonym"), "has_related_synonym"),
        (format!("{OIO}hasSynonymType"), "has_synonym_type"),
        (format!("{OIO}hasScope"), "has_scope"),
        (format!("{OIO}hasDbXref"), "database_cross_reference"),
        (format!("{OIO}hasOBONamespace"), "has_obo_namespace"),
        (format!("{OIO}hasOBOFormatVersion"), "has_obo_format_version"),
        (format!("{OIO}hasAlternativeId"), "has_alternative_id"),
        (format!("{OIO}inSubset"), "in_subset"),
        (format!("{OIO}SubsetProperty"), "subset_property"),
        (format!("{OIO}SynonymTypeProperty"), "synonym_type_property"),
        (format!("{OIO}NamespaceIdRule"), "namespace-id-rule"),
        (format!("{OIO}logical-definition-view-relation"), "logical-definition-view-relation"),
        (format!("{OIO}consider"), "consider"),
        (format!("{OIO}shorthand"), "shorthand"),
        (format!("{OIO}id"), "id"),
        (format!("{OIO}created_by"), "created by"),
        (format!("{OIO}creation_date"), "creation date"),
        (format!("{OIO}treat-xrefs-as-is_a"), "treat-xrefs-as-is_a"),
        (format!("{OIO}treat-xrefs-as-has-subclass"), "treat-xrefs-as-has-subclass"),
        (format!("{OIO}treat-xrefs-as-relationship"), "treat-xrefs-as-relationship"),
        (format!("{OIO}treat-xrefs-as-genus-differentia"), "treat-xrefs-as-genus-differentia"),
        (
            format!("{OIO}treat-xrefs-as-reverse-genus-differentia"),
            "treat-xrefs-as-reverse-genus-differentia",
        ),
        (format!("{OIO}treat-xrefs-as-equivalent"), "treat-xrefs-as-equivalent"),
        (format!("{OBO}IAO_0000115"), "definition"),
        (format!("{OBO}IAO_0000424"), "expand expression to"),
        (format!("{OBO}IAO_0000425"), "expand assertion to"),
        (format!("{OBO}IAO_0000427"), "antisymmetric property"),
        (format!("{OBO}IAO_0100001"), "term replaced by"),
    ]
}

/// Declare every annotation property a tag of the document introduced (see
/// [`Document::tag_properties`]), and give each built-in one among them its canonical
/// `rdfs:label` unless the document labels it itself. Nothing else is declared
/// here: a class named only by `is_a:` or `disjoint_from:`, a relation with no
/// `[Typedef]` frame and a `property_value:` predicate stay undeclared, and a
/// writer declares what the written axioms name.
fn declare_tag_properties(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>) {
    let unlabelled = |iri: &str| {
        reads_456() && ["id", "created_by", "creation_date"].iter().any(|tag| iri.strip_prefix(OIO) == Some(tag))
    };
    let labels: HashMap<String, &str> =
        obo_builtin_annotation_properties().into_iter().filter(|(iri, _)| !unlabelled(iri)).collect();
    let labelled: HashSet<String> = ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::AnnotationAssertion(ax) if ax.ann.ap.0.as_ref() == RDFS_LABEL => match &ax.subject {
                AnnotationSubject::IRI(i) => Some(i.to_string()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    for prop in document(|d| d.tag_properties.clone()) {
        ont.insert(Component::DeclareAnnotationProperty(DeclareAnnotationProperty(
            b.annotation_property(prop.as_str()),
        )));
        if let Some(label) = labels.get(&prop) {
            if !labelled.contains(&prop) {
                assert_ann(b, ont, &prop, RDFS_LABEL, label);
            }
        }
    }
}

/// The IRIs the `import:` lines of an OBO document's header name, in document order.
pub(crate) fn imports(text: &str) -> Vec<String> {
    let mut named = Vec::new();
    for line in Lines::of(text.as_bytes()).map_while(std::io::Result::ok) {
        let line = String::from_utf8_lossy(&line);
        let line = split_comment(&line).0.trim();
        if line.starts_with('[') && line.ends_with(']') {
            break;
        }
        if let Some(("import", iri)) = line.split_once(':').map(|(tag, value)| (tag.trim_end(), value)) {
            named.extend(read_value(iri, ValueGrammar::Import, false).map(|(iri, _)| iri));
        }
    }
    named
}

/// `line` without its `!` comment and the spaces before one, and whether it ends
/// inside a quoted text. A `!` that a backslash escapes, or that stands in a quoted
/// text, starts no comment.
fn split_comment(line: &str) -> (&str, bool) {
    let bytes = line.as_bytes();
    let mut in_quote = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 2; // skip escaped char
                continue;
            }
            b'"' => in_quote = !in_quote,
            b'!' if !in_quote => return (line[..i].trim_end_matches(' '), false),
            _ => {}
        }
        i += 1;
    }
    (line, in_quote)
}

/// The text of a clause that follows its tag's `:`, without its `!` comment and the
/// spaces around it. The spaces at the end of a quoted text that does not close are
/// part of that text ([`parse_quoted`]).
fn clause_text(raw: &str) -> &str {
    let (text, open) = split_comment(raw);
    let text = text.trim_start_matches(' ');
    if open { text } else { text.trim_end_matches(' ') }
}

/// An OBO-native string annotation.
///
/// `xsd:string`, explicitly, NOT `Literal::Simple`. An untyped, language-free
/// literal has two spellings and they are NOT equal: an OBO read produces
/// `xsd:string`, a functional-syntax or RDF/XML read produces `rdf:PlainLiteral`
/// — see `Model::plain_literals_typed`. Both serialize bare, so the difference is
/// invisible until one subject carries literals from BOTH kinds of source, and
/// then it decides their order: literals compare on the datatype IRI first, and
/// `…/1999/02/22-rdf-syntax-ns#PlainLiteral` sorts before
/// `…/2001/XMLSchema#string`.
///
/// OBA is exactly that case. `oba-full.owl` merges `oba-edit.obo` with its import
/// closure collapsed, so a class can hold one `hasExactSynonym` from the OBO edit
/// file and another from the functional `patterns/definitions.owl`; the
/// pattern-derived one comes first whatever the alphabet says — in a two-file
/// merge of `"aaa from obo"` and `"zzz from ofn"`, the OFN literal leads.
///
/// `Literal::Simple` stays what an OFN/RDF-XML read produces, and every writer
/// already renders an `xsd:string` datatype bare, so nothing else changes.
fn ann(b: &Build<RcStr>, prop: &str, value: &str) -> Annotation<RcStr> {
    Annotation { ann: Default::default(),
        ap: b.annotation_property(prop),
        av: AnnotationValue::Literal(Literal::Datatype {
            literal: value.to_string(),
            datatype_iri: b.iri(XSD_STRING_IRI),
        }),
    }
}

/// An annotation whose value is an IRI (e.g. a synonym-type id).
fn ann_iri(b: &Build<RcStr>, prop: &str, iri: &str) -> Annotation<RcStr> {
    Annotation { ann: Default::default(),
        ap: b.annotation_property(prop),
        av: AnnotationValue::IRI(b.iri(iri)),
    }
}

/// The id a clause's text starts with and the text after it. A space (a tab is
/// not one), a `{qualifier}` block and a comment end an id, and a backslash
/// before a character that would makes it part of the id. The id is empty in a
/// text that starts with none.
fn split_id(text: &str) -> (String, &str) {
    let text = text.trim_start_matches(' ');
    let mut escaped = false;
    let end = text
        .find(|c: char| {
            let ends = !escaped && matches!(c, ' ' | '{' | '!');
            escaped = !escaped && c == '\\';
            ends
        })
        .unwrap_or(text.len());
    (unescape_obo(&text[..end]), &text[end..])
}

/// The id a clause's text starts with.
fn clause_id(text: &str) -> String {
    split_id(text).0
}

/// Every id a clause's text starts with, up to its `{qualifier}` block or its
/// comment.
fn clause_ids(text: &str) -> impl Iterator<Item = String> + '_ {
    let mut rest = text;
    std::iter::from_fn(move || {
        let (id, after) = split_id(rest);
        rest = after;
        (!id.is_empty()).then_some(id)
    })
}

/// Split a clause's text into what precedes its `{qualifier}` block and the
/// block.
fn split_qualifier_block(v: &str) -> (&str, &str) {
    match qualifier_block_start(v) {
        Some(i) => (v[..i].trim_end(), &v[i..]),
        None => (v, ""),
    }
}

/// A header `date:` value: an instant read by the pattern `dd:MM:yyyy HH:mm`,
/// in UTC.
///
/// Each field is a number with an optional minus sign after any spaces or tabs,
/// the separators stand as they are, and anything after the minutes is
/// ignored. One there is not is no date; where the run reproduces that, a field carries
/// out of its range into the next one (`32:13:2021 25:61` is `02:02:2022 02:01`). The calendar is the Julian one
/// before 15 October 1582 and the Gregorian one from then on: a date before
/// 1582 is counted in the Julian calendar (`29:02:1500` is a day of its own), a
/// date of a later year in the Gregorian one, and a date of 1582 in the
/// Gregorian one unless it falls before the change, where the Julian one
/// counts it (`05:10:1582` is `15:10:1582`).
struct HeaderDate {
    /// Milliseconds from 1970-01-01T00:00 UTC.
    millis: i64,
}

/// The fixed day number of 1 January 1970, day 1 being 1 January 1 of the
/// proleptic Gregorian calendar.
const EPOCH_DAY: i64 = 719_163;
/// The fixed day number of 15 October 1582, the first day of the Gregorian
/// calendar.
const GREGORIAN_CHANGE: i64 = 577_736;
const DAY_MILLIS: i64 = 86_400_000;

impl HeaderDate {
    /// `None` when `text` does not begin with a date there is.
    fn read(text: &str) -> Option<HeaderDate> {
        let mut rest = text;
        let mut fields = [0i32; 5];
        for (i, sep) in [Some(':'), Some(':'), Some(' '), Some(':'), None].into_iter().enumerate() {
            rest = rest.trim_start_matches([' ', '\t']);
            let (negative, digits) = match rest.strip_prefix('-') {
                Some(d) => (true, d),
                None => (false, rest),
            };
            let n = digits.bytes().take_while(u8::is_ascii_digit).count();
            if n == 0 {
                return None;
            }
            // A number beyond 64 bits saturates; the field keeps its low 32 bits.
            let value = digits[..n].parse::<i64>().unwrap_or(i64::MAX);
            fields[i] = (if negative { -value } else { value }) as i32;
            rest = &digits[n..];
            if let Some(sep) = sep {
                rest = rest.strip_prefix(sep)?;
            }
        }
        let [day, month, year, hour, minute] = fields;
        let time = (i64::from(hour) * 60 + i64::from(minute)) * 60_000;
        let carried = time.div_euclid(DAY_MILLIS);
        // The month carries into the year in 32 bits.
        let (mut y, mut m) = (year, month.wrapping_sub(1));
        if m > 11 {
            y = y.wrapping_add(m / 12);
            m %= 12;
        } else if m < 0 {
            y = y.wrapping_add(m.div_euclid(12));
            m = m.rem_euclid(12);
        }
        let (y, m) = (i64::from(y), i64::from(m) + 1);
        let gregorian = carried + days_from_civil(y, m, 1) + EPOCH_DAY + i64::from(day) - 1;
        let julian = carried + julian_fixed_day(y, m, 1) + i64::from(day) - 1;
        let fixed = if year < 1582 || gregorian < GREGORIAN_CHANGE { julian } else { gregorian };
        let millis = (fixed - EPOCH_DAY).wrapping_mul(DAY_MILLIS).wrapping_add(time.rem_euclid(DAY_MILLIS));
        let date = HeaderDate { millis };
        let (y, m, d, _, h, min) = date.fields();
        let there_is = (d, m, y, h, min) == (day.into(), month.into(), year.into(), hour.into(), minute.into());
        (there_is || Behaviour::OboReadingMakesUpDates.is_reproduced()).then_some(date)
    }

    /// The date's year, month, day, day of the week (0 for Sunday), hour and
    /// minute, in the calendar of its day.
    fn fields(&self) -> (i64, i64, i64, usize, i64, i64) {
        let fixed = self.millis.div_euclid(DAY_MILLIS) + EPOCH_DAY;
        let minutes = self.millis.rem_euclid(DAY_MILLIS) / 60_000;
        let (y, m, d) = if fixed >= GREGORIAN_CHANGE {
            civil_from_days(fixed - EPOCH_DAY)
        } else {
            julian_from_fixed_day(fixed)
        };
        (y, m, d, fixed.rem_euclid(7) as usize, minutes / 60, minutes % 60)
    }

    /// The date by its pattern; a year before 1 is the year before Christ it is
    /// (`0000` is `0001`).
    fn obo(&self) -> String {
        let (y, m, d, _, hour, minute) = self.fields();
        let year_of_era = if y <= 0 { 1 - y } else { y };
        format!("{d:02}:{m:02}:{year_of_era:04} {hour:02}:{minute:02}")
    }

    /// The date as `EEE MMM dd HH:mm:ss zzz yyyy` (`Mon Jan 06 09:00:00 UTC
    /// 2020`), the year unpadded: the text that orders the date clauses of a
    /// header.
    fn sort_text(&self) -> String {
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let (y, m, d, weekday, hour, minute) = self.fields();
        let year_of_era = if y <= 0 { 1 - y } else { y };
        format!("{} {} {d:02} {hour:02}:{minute:02}:00 UTC {year_of_era}", DAYS[weekday], MONTHS[(m - 1) as usize])
    }
}

/// The fixed day number (see [`EPOCH_DAY`]) of the given date of the Julian
/// calendar (`month` 1 to 12, `year` 0 the year before 1).
fn julian_fixed_day(year: i64, month: i64, day: i64) -> i64 {
    let mut days = -2 + 365 * (year - 1) + day + (year - 1).div_euclid(4) + (367 * month - 362).div_euclid(12);
    if month > 2 {
        days -= if year.rem_euclid(4) == 0 { 1 } else { 2 };
    }
    days
}

/// The date of the Julian calendar a fixed day number names, as (year, month,
/// day).
fn julian_from_fixed_day(fixed: i64) -> (i64, i64, i64) {
    let year = (4 * (fixed + 1) + 1464).div_euclid(1461);
    let mut prior = fixed - julian_fixed_day(year, 1, 1);
    if fixed >= julian_fixed_day(year, 3, 1) {
        prior += if year.rem_euclid(4) == 0 { 1 } else { 2 };
    }
    let month = (12 * prior + 373).div_euclid(367);
    (year, month, fixed - julian_fixed_day(year, month, 1) + 1)
}

/// The days from 1970-01-01 to the given date of the proleptic Gregorian
/// calendar (`month` 1 to 12).
pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The proleptic Gregorian date `days` after 1970-01-01, as (year, month, day).
pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn assert_ann(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, subj: &str, prop: &str, value: &str) {
    ont.insert(Component::AnnotationAssertion(AnnotationAssertion {
        subject: AnnotationSubject::IRI(b.iri(subj)),
        ann: ann(b, prop, value),
    }));
}

/// Assert an annotation assertion carrying its own axiom-level annotations
/// (e.g. an OBO `def:`/`synonym:` line's `[dbxref]` list, which the OBO→OWL
/// mapping turns into `oboInOwl:hasDbXref` annotations on the axiom).
fn assert_ann_with(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    subj: &str,
    prop: &str,
    value: &str,
    axiom_anns: Vec<Annotation<RcStr>>,
) {
    tag_prop(prop);
    if axiom_anns.is_empty() {
        assert_ann(b, ont, subj, prop, value);
        return;
    }
    ont.insert(horned_owl::model::AnnotatedComponent {
        component: Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(b.iri(subj)),
            ann: ann(b, prop, value),
        }),
        ann: axiom_anns.into_iter().collect(),
    });
}

/// The pointer a `replaced_by:` or a `consider:` makes from `subj` to the entity
/// `id` names: its IRI, or in the OWL API 4.5.6 profile the id ([`reading_456`]).
fn assert_pointer(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    subj: &str,
    prop: &str,
    id: &str,
    axiom_anns: Vec<Annotation<RcStr>>,
) {
    if reads_456() {
        assert_ann_with(b, ont, subj, prop, id, axiom_anns);
    } else {
        assert_ann_iri_with(b, ont, subj, prop, &expand_curie(id), axiom_anns);
    }
}

/// Like [`assert_ann_with`] but with an IRI value (e.g. `consider`/`replaced_by`
/// point at another term, and that pointer is an IRI, not a literal id string).
fn assert_ann_iri_with(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    subj: &str,
    prop: &str,
    iri: &str,
    axiom_anns: Vec<Annotation<RcStr>>,
) {
    tag_prop(prop);
    if axiom_anns.is_empty() {
        assert_ann_iri(b, ont, subj, prop, iri);
        return;
    }
    ont.insert(horned_owl::model::AnnotatedComponent {
        component: Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(b.iri(subj)),
            ann: ann_iri(b, prop, iri),
        }),
        ann: axiom_anns.into_iter().collect(),
    });
}

/// The xref ids of the `[xref, xref, …]` list in the remainder of a
/// `def:`/`synonym:` value (the part after the quoted string), in document
/// order, with their escapes resolved. The list stands before the qualifier
/// block, and ends at the first `]` that no backslash escapes and no quoted
/// description holds; a list with none fails the read ([`load`] reports it).
fn parse_bracket_xrefs(rest: &str) -> Vec<(String, Option<String>)> {
    let before_quals = &rest[..qualifier_block_start(rest).unwrap_or(rest.len())];
    let Some(start) = before_quals.find('[') else { return Vec::new() };
    match read_bracket_xrefs(&mut Cursor::new(&rest[start + 1..])) {
        Ok(ids) => ids,
        Err(e) => {
            refuse_document(|| format!("{e}: {rest}"));
            Vec::new()
        }
    }
}

/// The ids of an xref list whose `[` the cursor has passed, up to its `]`, each
/// as [`Cursor::xref_id`] reads one, and the quoted description after it.
fn read_bracket_xrefs(list: &mut Cursor) -> Result<Vec<(String, Option<String>)>> {
    let mut ids = Vec::new();
    loop {
        let id = list.xref_id()?;
        let mut description = None;
        if list.consume("\"") {
            description = Some(list.through("\"")?);
            list.until(",]")?;
        }
        if !id.is_empty() {
            ids.push((id, description));
        }
        if list.consume("]") {
            return Ok(ids);
        }
        if !list.consume(",") {
            anyhow::bail!("missing closing ']' for the xref list");
        }
    }
}

/// Build `oboInOwl:hasDbXref` axiom annotations, each labelled with its description, for each xref in an OBO
/// `[dbxref]` list found in the remainder `rest` (the text after the quoted
/// string).
fn dbxref_anns(b: &Build<RcStr>, rest: &str) -> Vec<Annotation<RcStr>> {
    let described = !Behaviour::OboReadingLosesDescriptions.is_reproduced();
    parse_bracket_xrefs(rest)
        .iter()
        .map(|(x, description)| {
            let mut xref = ann(b, tag_prop(&format!("{OIO}hasDbXref")), x);
            xref.ann.extend(description.iter().filter(|_| described).map(|text| ann(b, RDFS_LABEL, text)));
            xref
        })
        .collect()
}

/// Where the `{…}` qualifier block of a clause's text starts: its first `{`
/// that no backslash escapes and no quoted string holds.
fn qualifier_block_start(rest: &str) -> Option<usize> {
    let mut quoted = false;
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '"' => quoted = !quoted,
            '{' if !quoted => return Some(i),
            _ => {}
        }
    }
    None
}

/// The `(key, value)` pairs of the qualifier block in a clause's text, in
/// document order (a key may repeat, e.g. several `source=`). A block that does
/// not parse fails the read ([`load`] reports it).
fn parse_qualifiers(rest: &str) -> Vec<(String, String)> {
    let mut quals = Vec::new();
    if let Some(start) = qualifier_block_start(rest) {
        if let Err(e) = Cursor::new(&rest[start..]).qualifier_block(&mut quals) {
            refuse_document(|| format!("{e}: {rest}"));
        }
    }
    quals
}

/// Axiom-level annotations for a tag's trailing `{…}` qualifier block.
fn qualifier_anns(b: &Build<RcStr>, rest: &str) -> Vec<Annotation<RcStr>> {
    quals_anns(b, &parse_qualifiers(rest))
}

/// Whether a qualifier shapes the axiom itself and so is no annotation of it:
/// `cardinality`/`minCardinality`/`maxCardinality` (`relation_ce` builds the
/// qualified cardinality restriction of an `intersection_of`, and the
/// relationship handler its exact axiom), `all_some`/`all_only`, and
/// `gci_relation`/`gci_filler`, which build a GCI's subject. The snake-case
/// `min_cardinality`/`max_cardinality` are annotations like any other key.
fn shapes_the_axiom(key: &str) -> bool {
    matches!(
        key,
        "cardinality" | "minCardinality" | "maxCardinality" | "all_some" | "all_only" | "gci_relation" | "gci_filler"
    )
}

/// The axiom annotations `quals` make, each with the property [`tag_iri`] names
/// for its key.
fn quals_anns(b: &Build<RcStr>, quals: &[(String, String)]) -> Vec<Annotation<RcStr>> {
    quals
        .iter()
        .filter(|(k, _)| !shapes_the_axiom(k))
        .map(|(k, v)| ann(b, tag_prop(&tag_iri(k)), v))
        .collect()
}

/// Declare the class a relation is restricted to — the filler of a
/// `relationship:`, of a relation `intersection_of:` or of a GCI — as the
/// document's own: unlike a class named only by `is_a:`, `disjoint_from:`, a
/// genus or a `union_of:`, a filler is declared even where no frame defines it.
fn declare_filler(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, iri: &str) -> horned_owl::model::Class<RcStr> {
    let class = b.class(iri);
    ont.insert(Component::DeclareClass(DeclareClass(class.clone())));
    class
}

/// The class expression a relation clause makes of the relation `rel` and the
/// filler `filler` (ids as written), by the clause's qualifiers `quals`: an
/// exact cardinality above zero; `rel only not filler` for a cardinality or a
/// maximum of zero; the intersection of a minimum and a maximum given together;
/// a minimum or a maximum alone; `rel only filler` under `all_only`, intersected
/// with `rel some filler` under `all_some` too; `rel value filler` for a
/// class-level relation; `rel some filler` otherwise. Of a repeated qualifier
/// the first counts, and a negative cardinality counts as none. The filler is
/// declared a class whichever expression it is in.
fn relation_ce(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    rel: &str,
    filler: &str,
    quals: &[(String, String)],
    class_level: &BTreeSet<String>,
) -> CE<RcStr> {
    let filler_iri = expand_curie(filler);
    let class = declare_filler(b, ont, &filler_iri);
    let ope = OPE::ObjectProperty(b.object_property(property_iri(rel)));
    match relation_to(ope, CE::Class(class), quals) {
        CE::ObjectSomeValuesFrom { ope, .. } if class_level.contains(rel) => {
            CE::ObjectHasValue { ope, i: Individual::Named(b.named_individual(filler_iri.as_str())) }
        }
        expression => expression,
    }
}

/// [`relation_ce`] of a relation and a class, but for a class-level relation.
fn relation_to(ope: OPE<RcStr>, class: CE<RcStr>, quals: &[(String, String)]) -> CE<RcStr> {
    let ope = || ope.clone();
    let bce = || Box::new(class.clone());
    let first = |key: &str| quals.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    let count = |key: &str| first(key).map_or(-1, qualifier_int);
    let flag = |key: &str| first(key).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let (exact, min, max) = (count("cardinality"), count("minCardinality"), count("maxCardinality"));
    if exact > 0 {
        CE::ObjectExactCardinality { n: exact as u32, ope: ope(), bce: bce() }
    } else if exact == 0 || max == 0 {
        CE::ObjectAllValuesFrom { ope: ope(), bce: Box::new(CE::ObjectComplementOf(bce())) }
    } else if min > -1 && max > -1 {
        CE::ObjectIntersectionOf(vec![
            CE::ObjectMinCardinality { n: min as u32, ope: ope(), bce: bce() },
            CE::ObjectMaxCardinality { n: max as u32, ope: ope(), bce: bce() },
        ])
    } else if min > -1 {
        CE::ObjectMinCardinality { n: min as u32, ope: ope(), bce: bce() }
    } else if max > -1 {
        CE::ObjectMaxCardinality { n: max as u32, ope: ope(), bce: bce() }
    } else if flag("all_only") && flag("all_some") {
        CE::ObjectIntersectionOf(vec![
            CE::ObjectSomeValuesFrom { ope: ope(), bce: bce() },
            CE::ObjectAllValuesFrom { ope: ope(), bce: bce() },
        ])
    } else if flag("all_only") {
        CE::ObjectAllValuesFrom { ope: ope(), bce: bce() }
    } else {
        CE::ObjectSomeValuesFrom { ope: ope(), bce: bce() }
    }
}

/// A cardinality qualifier's value: an integer with an optional sign. Any other
/// value fails the read ([`load`] reports it).
fn qualifier_int(v: &str) -> i32 {
    v.parse().unwrap_or_else(|_| {
        refuse_document(|| format!("a cardinality is not an integer: \"{v}\""));
        -1
    })
}

/// The subject a term's clause states its axiom of: the term `iri`, or under
/// `gci_relation` and `gci_filler` qualifiers, the term intersected with the
/// relation expression of the two. An empty `gci_relation` names no relation,
/// and one with no `gci_filler` fails the read ([`load`] reports it).
fn clause_subject(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    iri: &str,
    quals: &[(String, String)],
    class_level: &BTreeSet<String>,
) -> CE<RcStr> {
    let first = |key: &str| quals.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    let term = CE::Class(b.class(iri));
    let Some(rel) = first("gci_relation").filter(|r| !r.is_empty()) else { return term };
    let Some(filler) = first("gci_filler") else {
        refuse_document(|| format!("a gci_relation qualifier with no gci_filler: {rel}"));
        return term;
    };
    CE::ObjectIntersectionOf(vec![term, relation_ce(b, ont, rel, filler, &[], class_level)])
}

/// Insert a logical axiom carrying axiom-level annotations (e.g. `is_a`/
/// `relationship` lines whose `{source=…}` qualifiers map to annotations).
fn insert_annotated(
    ont: &mut SetOntology<RcStr>,
    component: Component<RcStr>,
    anns: Vec<Annotation<RcStr>>,
) {
    if anns.is_empty() {
        ont.insert(component);
    } else {
        ont.insert(horned_owl::model::AnnotatedComponent {
            component,
            ann: anns.into_iter().collect(),
        });
    }
}

/// Assert an annotation whose value is an IRI (rather than a literal).
fn assert_ann_iri(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, subj: &str, prop: &str, iri: &str) {
    ont.insert(Component::AnnotationAssertion(AnnotationAssertion {
        subject: AnnotationSubject::IRI(b.iri(subj)),
        ann: Annotation { ann: Default::default(),
            ap: b.annotation_property(prop),
            av: AnnotationValue::IRI(b.iri(iri)),
        },
    }));
}

const IAO_ANTISYMMETRIC: &str = "http://purl.obolibrary.org/obo/IAO_0000427";

/// Each boolean `tag` of a stanza, `true` or `false`, as an `xsd:boolean`
/// annotation of the property [`tag_iri`] names on `subj`; a trailing `{…}`
/// qualifier block annotates the assertion.
fn boolean_tags(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, subj: &str, st: &Stanza, tags: &[&str]) {
    for tag in tags {
        for v in st.all(tag) {
            boolean_clause(b, ont, subj, v, &tag_iri(tag));
        }
    }
}

/// A boolean clause's value `v`, `true` or `false`, as an `xsd:boolean`
/// annotation of `prop` on `subj`, annotated with the clause's qualifiers.
fn boolean_clause(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, subj: &str, v: &str, prop: &str) {
    let Some(value @ ("true" | "false")) = v.split_whitespace().next() else { return };
    insert_annotated(
        ont,
        Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(b.iri(subj)),
            ann: Annotation {
                ann: Default::default(),
                ap: b.annotation_property(tag_prop(prop)),
                av: AnnotationValue::Literal(Literal::Datatype {
                    literal: value.to_string(),
                    datatype_iri: b.iri(XSD_BOOLEAN),
                }),
            },
        }),
        qualifier_anns(b, v),
    );
}

/// Assert an annotation whose value is a datatyped literal.
fn assert_ann_typed(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    subj: &str,
    prop: &str,
    value: &str,
    datatype: &str,
) {
    ont.insert(Component::AnnotationAssertion(AnnotationAssertion {
        subject: AnnotationSubject::IRI(b.iri(subj)),
        ann: Annotation { ann: Default::default(),
            ap: b.annotation_property(prop),
            av: AnnotationValue::Literal(Literal::Datatype {
                literal: value.to_string(),
                datatype_iri: b.iri(datatype),
            }),
        },
    }));
}

/// The id of the property a `property_value:` states and the text after it.
fn property_of_value(v: &str) -> Option<(String, &str)> {
    let (id, rest) = value_part(v)?;
    (!rest.is_empty()).then_some((id, rest))
}

/// The first of the parts a `property_value:` is made of, which are a property, a
/// value and a datatype, and the text after it. Each may be quoted, and a quoted
/// one may be empty. `None` where the text has no more parts.
fn value_part(text: &str) -> Option<(String, &str)> {
    let (part, rest) = match parse_quoted(text) {
        Some(quoted) => quoted,
        None => Some(split_id(text)).filter(|(id, _)| !id.is_empty())?,
    };
    Some((part, rest.trim_start()))
}

/// The id a `property_value:` with no datatype has for its value.
fn id_value(v: &str) -> Option<String> {
    let (_, rest) = property_of_value(v)?;
    let (value, rest) = value_part(rest)?;
    value_part(rest).is_none().then_some(value)
}

/// What an OBO `property_value:` states. A value is a literal where a datatype
/// follows it and an id where none does, quoted or not:
///   `property_value: REL "literal" DATATYPE`
///   `property_value: REL literal DATATYPE`
///   `property_value: REL "TARGET_ID"`
///   `property_value: REL TARGET_ID`
/// Parse an OBO `property_value` body into its `Annotation` plus any trailing
/// `{…}` qualifier annotations. Used both for term/typedef assertions and for
/// the ontology header (where it becomes an `OntologyAnnotation`).
fn property_value_annotation(
    b: &Build<RcStr>,
    value: &str,
) -> Option<(Annotation<RcStr>, Vec<Annotation<RcStr>>)> {
    let (rel, rest) = property_of_value(value)?;
    let prop = property_iri(&rel);
    let anns = qualifier_anns(b, value);
    let (value, rest) = value_part(rest)?;
    let av = match value_part(rest) {
        Some((datatype, _)) => AnnotationValue::Literal(Literal::Datatype {
            literal: value,
            datatype_iri: b.iri(datatype_of_value(&datatype)),
        }),
        None => AnnotationValue::IRI(b.iri(property_iri(&value))),
    };
    Some((Annotation { ann: Default::default(), ap: b.annotation_property(prop.as_str()), av }, anns))
}

fn assert_property_value(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    subj: &str,
    value: &str,
) {
    if let Some((ann, anns)) = property_value_annotation(b, value) {
        insert_annotated(
            ont,
            Component::AnnotationAssertion(AnnotationAssertion {
                subject: AnnotationSubject::IRI(b.iri(subj)),
                ann,
            }),
            anns,
        );
    }
}

/// The datatype a `property_value:` names: `xsd:` and a local name, or an IRI in full.
/// It is one of OWL 2's datatype map, and any other fails the read ([`load`] reports
/// it): `xsd:date` is not one, and `rdf:langString` is no IRI.
fn datatype_of_value(datatype: &str) -> String {
    let iri = match datatype.strip_prefix("xsd:") {
        Some(local) => format!("http://www.w3.org/2001/XMLSchema#{local}"),
        None => datatype.to_string(),
    };
    if !crate::io::entities::is_builtin(crate::io::entities::Kind::Datatype, &iri) {
        refuse_document(|| format!("{iri} is not a built in datatype"));
    }
    iri
}

/// The character a backslash and `c` stand for, in a quoted text and out of one:
/// `\n` a line break, `\t` a tab, `\W` a space, and any other `c` itself. The text of
/// a `def:` or a `comment:` with a `\n` runs over two lines, as its author wrote it.
fn escaped_char(c: char) -> char {
    match c {
        'n' => '\n',
        't' => '\t',
        'W' => ' ',
        other => other,
    }
}

/// An OBO text with its escapes resolved ([`escaped_char`]). Unquoted values such as
/// `comment:` are unescaped too.
fn unescape_obo(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            out.push(escaped_char(c));
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else {
            out.push(c);
        }
    }
    if escaped {
        out.push('\\');
    }
    out
}

/// Parse an OBO-quoted string at the start of `s` (which must begin with `"`),
/// its escapes resolved ([`escaped_char`]). Returns the
/// unescaped content and the remainder after the closing quote. A text whose quote
/// is not closed runs to the end of the line: its brackets, its `{` and its `!` are
/// text, and nothing remains after it.
fn parse_quoted(s: &str) -> Option<(String, &str)> {
    let mut chars = s.char_indices();
    if chars.next().map(|(_, c)| c) != Some('"') {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for (idx, c) in chars {
        if escaped {
            out.push(escaped_char(c));
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return Some((out, &s[idx + c.len_utf8()..]));
        } else {
            out.push(c);
        }
    }
    Some((out, ""))
}

/// The property of `oboInOwl` that states a synonym of one of the four scopes.
fn scope_property(scope: &str) -> Option<&'static str> {
    Some(match scope {
        "EXACT" => "hasExactSynonym",
        "NARROW" => "hasNarrowSynonym",
        "BROAD" => "hasBroadSynonym",
        "RELATED" => "hasRelatedSynonym",
        _ => return None,
    })
}

/// The scope a synonym states and the type after it, each where there is one, given what
/// follows its text.
fn scope_and_type(after: &str) -> (Option<String>, Option<String>) {
    let mut ids = clause_ids(after.split('[').next().unwrap_or(""));
    (ids.next(), ids.next())
}

/// Each `synonym: "text" SCOPE TYPE [xrefs]` of a frame as an annotation of `iri` under the
/// property of its scope: one of the four of `oboInOwl`, or the property the scope names
/// where it is not one of them (`synonym: "s" foo []`). One without a scope is a related
/// synonym. Its type and its xrefs annotate the assertion.
fn synonyms_to_owl(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, iri: &str, st: &Stanza) {
    for c in st.clauses("synonym") {
        let Some((text, after)) = parse_quoted(c.value.trim()) else { continue };
        let (scope, kind) = scope_and_type(after);
        let mut anns = dbxref_anns(b, after);
        if let Some(kind) = kind {
            anns.push(ann_iri(b, tag_prop(&format!("{OIO}hasSynonymType")), &property_iri(&kind)));
        }
        anns.extend(qualifier_anns(b, after));
        anns.extend(quals_anns(b, &c.quals));
        let scope = scope.as_deref().unwrap_or("RELATED");
        match scope_property(scope) {
            Some(name) => assert_ann_with(b, ont, iri, &format!("{OIO}{name}"), &text, anns),
            // An id names a property here, as one does in a `property_value:`.
            None => insert_annotated(
                ont,
                Component::AnnotationAssertion(AnnotationAssertion {
                    subject: AnnotationSubject::IRI(b.iri(iri)),
                    ann: ann(b, &property_iri(scope), &text),
                }),
                anns,
            ),
        }
    }
}

/// The tags a `[Term]` and an `[Instance]` frame read alike, as annotation
/// assertions on the frame's `iri`: its id, names, namespace, provenance,
/// `property_value:`s, definition, comments, synonyms, xrefs, subsets,
/// obsolescence and alternative ids.
#[allow(clippy::too_many_arguments)]
fn frame_annotations_to_owl(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    st: &Stanza,
    iri: &str,
    default_ns: Option<&str>,
) {
    // Every frame carries its OBO id as an `oboInOwl:id` annotation.
    assert_clauses(b, ont, iri, st, "id", &format!("{OIO}id"));

    // EVERY `name:` clause, not just the first. One line is written per
    // `rdfs:label` (see the `name` emission), so a stanza can legitimately carry
    // several: GO:0051705 in MONDO has both "multi-organism behavior" and
    // "obsolete multi-organism behavior". Reading only the first would halve them
    // on an obo→obo trip, which MONDO's build performs — a step re-reads the
    // written target and the artefact's write re-serialises it.
    assert_clauses(b, ont, iri, st, "name", RDFS_LABEL);
    // `hasOBONamespace`: explicit `namespace`, else the header default.
    frame_namespace(b, ont, iri, st, default_ns);
    assert_clauses(b, ont, iri, st, "created_by", &format!("{OIO}created_by"));
    assert_clauses(b, ont, iri, st, "creation_date", &format!("{OIO}creation_date"));
    for pv in st.all("property_value") {
        assert_property_value(b, ont, iri, pv);
    }
    definitions_to_owl(b, ont, iri, st);
    // Every `comment:` line, not just the first — CL has 28 terms carrying two
    // (e.g. alveolar macrophage's marker-set note alongside its morphology note),
    // and taking only the first would drop them on an obo→owl→obo trip.
    assert_clauses(b, ont, iri, st, "comment", RDFS_COMMENT);
    synonyms_to_owl(b, ont, iri, st);
    xrefs_to_owl(b, ont, iri, st);
    frame_subsets(b, ont, iri, st);
    // `is_obsolete:` (possibly with a trailing `{source=…}` qualifier, which
    // becomes an axiom annotation on the owl:deprecated assertion), and the other
    // boolean tags a term can carry.
    boolean_tags(b, ont, iri, st, &["is_obsolete", "builtin", "is_anonymous"]);
    // Obsolescence pointers: a frame's own `replaced_by:`/`consider:` tags point
    // at other entities, and that pointer is an **IRI** (e.g.
    // `<obo/UBERON_0000965>`), not a literal id string.
    for rb in st.all("replaced_by") {
        let t = clause_id(rb);
        assert_pointer(b, ont, iri, IAO_TERM_REPLACED_BY, &t, qualifier_anns(b, rb));
    }
    for c in st.all("consider") {
        let t = clause_id(c);
        assert_pointer(b, ont, iri, &format!("{OIO}consider"), &t, qualifier_anns(b, c));
    }
    assert_clauses(b, ont, iri, st, "alt_id", &format!("{OIO}hasAlternativeId"));
}

/// Each `def:` of a frame as an `IAO:0000115` assertion, with its `[dbxref]` list
/// and its qualifiers as axiom annotations.
fn definitions_to_owl(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, iri: &str, st: &Stanza) {
    for raw in st.all("def") {
        if let Some((def, rest)) = parse_quoted(raw) {
            let mut anns = dbxref_anns(b, rest);
            anns.extend(qualifier_anns(b, rest));
            assert_ann_with(b, ont, iri, IAO_DEF, &def, anns);
        }
    }
}

/// Each `xref:` of a frame as an `oboInOwl:hasDbXref` assertion. The quoted
/// description after the id (`xref: CARO:0000030 "asexual organism"`) is an
/// `rdfs:label` of the axiom, and the qualifiers annotate it.
fn xrefs_to_owl(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, iri: &str, st: &Stanza) {
    for x in st.all("xref") {
        let mut clause = Cursor::new(x);
        let id = match clause.xref_id() {
            Ok(id) => id,
            Err(e) => {
                refuse_document(|| format!("{e}: {x}"));
                continue;
            }
        };
        if id.is_empty() {
            continue;
        }
        let mut anns: Vec<_> = parse_quoted(clause.rest()).map(|(label, _)| ann(b, RDFS_LABEL, &label)).into_iter().collect();
        anns.extend(qualifier_anns(b, x));
        assert_ann_with(b, ont, iri, &format!("{OIO}hasDbXref"), &id, anns);
    }
}

/// Each `tag` clause of a frame as an annotation assertion of `prop` on `subj`,
/// annotated with the clause's qualifiers.
fn assert_clauses(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, subj: &str, st: &Stanza, tag: &str, prop: &str) {
    for c in st.clauses(tag) {
        assert_ann_with(b, ont, subj, prop, &c.value, quals_anns(b, &c.quals));
    }
}

/// A frame's `oboInOwl:hasOBONamespace`: each `namespace:` clause, or the
/// header's `default-namespace` when it has none.
fn frame_namespace(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, subj: &str, st: &Stanza, default_ns: Option<&str>) {
    let prop = format!("{OIO}hasOBONamespace");
    if st.get("namespace").is_some() {
        assert_clauses(b, ont, subj, st, "namespace", &prop);
    } else if let Some(ns) = default_ns {
        assert_ann(b, ont, subj, tag_prop(&prop), ns);
    }
}

/// Each `subset:` of a frame as an `oboInOwl:inSubset` of the subset's IRI.
fn frame_subsets(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, subj: &str, st: &Stanza) {
    for c in st.clauses("subset") {
        if c.value.contains(' ') {
            refuse_document(|| format!("spaces not allowed: '{}'", c.value));
        }
        let sid = c.value.as_str();
        insert_annotated(
            ont,
            Component::AnnotationAssertion(AnnotationAssertion {
                subject: AnnotationSubject::IRI(b.iri(subj)),
                ann: ann_iri(b, tag_prop(&format!("{OIO}inSubset")), &property_iri(sid)),
            }),
            quals_anns(b, &c.quals),
        );
    }
}

/// Each clause of a frame whose tag the frame has no rule for, as an annotation
/// assertion of the property [`tag_iri`] names, annotated with its qualifiers.
fn custom_tags(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, subj: &str, st: &Stanza, own: impl Fn(&str) -> bool) {
    for c in st.tags.iter().filter(|c| !own(&c.tag)) {
        assert_ann_with(b, ont, subj, &tag_iri(&c.tag), &c.value, quals_anns(b, &c.quals));
    }
}

#[allow(clippy::too_many_arguments)]
fn term_to_owl(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    st: &Stanza,
    default_ns: Option<&str>,
    metadata_tags: &BTreeSet<String>,
    class_level: &BTreeSet<String>,
) {
    let id = match st.get("id") {
        Some(i) => i,
        None => return,
    };
    let iri = expand_curie(id);
    ont.insert(Component::DeclareClass(DeclareClass(b.class(iri.clone()))));
    frame_annotations_to_owl(b, ont, st, &iri, default_ns);
    custom_tags(b, ont, &iri, st, |tag| TERM_TAGS.contains(&tag));
    // Each alt_id is also materialised as its own *deprecated* class, merged
    // into (replaced_by) the primary term with obsolescence reason "terms
    // merged": owl:deprecated + IAO_0100001 + IAO_0000231.
    for a in st.all("alt_id") {
        let alt = expand_curie(a);
        if alt != *iri {
            ont.insert(Component::DeclareClass(DeclareClass(b.class(alt.as_str()))));
            assert_ann_typed(b, ont, &alt, OWL_DEPRECATED, "true", XSD_BOOLEAN);
            assert_ann_iri(b, ont, &alt, IAO_TERM_REPLACED_BY, &iri);
            assert_ann_iri(b, ont, &alt, IAO_OBSOLESCENCE_REASON, IAO_TERMS_MERGED);
        }
    }

    // Logical axioms.
    for parent in st.all("is_a") {
        let pid = clause_id(parent);
        let sub = clause_subject(b, ont, &iri, &parse_qualifiers(parent), class_level);
        insert_annotated(
            ont,
            Component::SubClassOf(SubClassOf {
                sub,
                sup: CE::Class(b.class(expand_curie(&pid))),
            }),
            qualifier_anns(b, parent),
        );
    }
    // Each `relationship:` line is one axiom: an annotation assertion when the
    // relation is a metadata tag, otherwise the term's subclass axiom of the
    // relation expression the line's qualifiers make, annotated with the rest.
    for rel in st.all("relationship") {
        let mut parts = clause_ids(rel);
        if let (Some(r), Some(target)) = (parts.next(), parts.next()) {
            let rel_iri = expand_curie(&r);
            if metadata_tags.contains(&rel_iri) {
                insert_annotated(
                    ont,
                    Component::AnnotationAssertion(AnnotationAssertion {
                        subject: AnnotationSubject::IRI(b.iri(iri.as_str())),
                        ann: ann_iri(b, &rel_iri, &expand_curie(&target)),
                    }),
                    qualifier_anns(b, rel),
                );
            } else {
                let quals = parse_qualifiers(rel);
                let sub = clause_subject(b, ont, &iri, &quals, class_level);
                let sup = relation_ce(b, ont, &r, &target, &quals, class_level);
                insert_annotated(ont, Component::SubClassOf(SubClassOf { sub, sup }), quals_anns(b, &quals));
            }
        }
    }
    for d in st.all("disjoint_from") {
        let did = clause_id(d);
        let sub = clause_subject(b, ont, &iri, &parse_qualifiers(d), class_level);
        insert_annotated(
            ont,
            Component::DisjointClasses(DisjointClasses(vec![sub, CE::Class(b.class(expand_curie(&did)))])),
            qualifier_anns(b, d),
        );
    }
    // intersection_of lines combine into one EquivalentClasses(X, And(...)).
    let inter: Vec<&str> = st.all("intersection_of").collect();
    if !inter.is_empty() {
        let mut conj: Vec<CE<RcStr>> = Vec::new();
        let mut anns: Vec<Annotation<RcStr>> = Vec::new();
        for line in inter {
            anns.extend(qualifier_anns(b, line));
            match clause_ids(line).collect::<Vec<_>>().as_slice() {
                [genus] => conj.push(CE::Class(b.class(expand_curie(genus)))),
                [rel, filler] => {
                    conj.push(relation_ce(b, ont, rel, filler, &parse_qualifiers(line), class_level))
                }
                _ => {}
            }
        }
        if conj.len() >= 2 {
            insert_annotated(
                ont,
                Component::EquivalentClasses(EquivalentClasses(vec![
                    CE::Class(b.class(iri.clone())),
                    CE::ObjectIntersectionOf(conj),
                ])),
                anns,
            );
        }
    }
    // union_of lines combine into one EquivalentClasses(X, Or(...)).
    let union: Vec<&str> = st.all("union_of").collect();
    if union.len() >= 2 {
        let mut disj: Vec<CE<RcStr>> = Vec::new();
        let mut anns: Vec<Annotation<RcStr>> = Vec::new();
        for line in union {
            anns.extend(qualifier_anns(b, line));
            if let Some(member) = clause_ids(line).next() {
                disj.push(CE::Class(b.class(expand_curie(&member))));
            }
        }
        if disj.len() >= 2 {
            insert_annotated(
                ont,
                Component::EquivalentClasses(EquivalentClasses(vec![
                    CE::Class(b.class(iri.clone())),
                    CE::ObjectUnionOf(disj),
                ])),
                anns,
            );
        }
    }
    for line in st.all("equivalent_to") {
        let eq = clause_id(line);
        let sub = clause_subject(b, ont, &iri, &parse_qualifiers(line), class_level);
        insert_annotated(
            ont,
            Component::EquivalentClasses(EquivalentClasses(vec![sub, CE::Class(b.class(expand_curie(&eq)))])),
            qualifier_anns(b, line),
        );
    }
}

/// A clause of a relation that OWL has no statement for, as an annotation of the property
/// [`tag_iri`] names for its tag: the literal of the ids it holds, which is written as the
/// clause again. Where the run reproduces that, it is the literal of the first.
fn assert_ids(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>, iri: &str, tag: &str, clause: &str) {
    let first_alone = Behaviour::OboReadingLosesRelationLines.is_reproduced();
    let ids: Vec<String> = clause_ids(clause).take(if first_alone { 1 } else { 2 }).collect();
    if !ids.is_empty() {
        assert_ann_with(b, ont, iri, &tag_iri(tag), &ids.join(" "), qualifier_anns(b, clause));
    }
}

/// A `[Typedef]` frame: an annotation property when it is a metadata tag
/// (`is_metadata_tag: true`), an object property otherwise. Both take the
/// annotation tags a `[Term]` takes. An object property's relational tags are
/// axioms (`is_a`, `domain`, `inverse_of`, the chains, a characteristic stated
/// true, …), and its `relationship:` is an annotation assertion when the relation
/// is a metadata tag. A metadata tag is below the ones its `is_a:` name, and every other
/// clause is an annotation of the property [`tag_iri`] names for the tag, a relational one
/// valued with the literal of the clause's ids ([`assert_ids`]). So is each clause of an
/// object property that states no axiom: a `relationship:` of any other relation, an
/// `intersection_of:` and a `union_of:`.
fn typedef_to_owl(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    st: &Stanza,
    default_ns: Option<&str>,
    metadata_tags: &BTreeSet<String>,
) {
    let id = match st.get("id") {
        Some(i) => i,
        None => return,
    };
    let iri = property_iri(id);
    let metadata = st.get("is_metadata_tag") == Some("true");
    if metadata {
        ont.insert(Component::DeclareAnnotationProperty(DeclareAnnotationProperty(
            b.annotation_property(iri.as_str()),
        )));
    } else {
        ont.insert(Component::DeclareObjectProperty(DeclareObjectProperty(
            b.object_property(iri.clone()),
        )));
    }
    assert_clauses(b, ont, &iri, st, "id", &format!("{OIO}id"));
    // Every `name:` clause — see the term reader above.
    assert_clauses(b, ont, &iri, st, "name", RDFS_LABEL);
    frame_namespace(b, ont, &iri, st, default_ns);
    frame_subsets(b, ont, &iri, st);
    custom_tags(b, ont, &iri, st, |tag| TYPEDEF_TAGS.contains(&tag));
    // `disjoint_over: R` has no axiom of its own: the id is a literal of the tag's
    // property.
    assert_clauses(b, ont, &iri, st, "disjoint_over", &tag_iri("disjoint_over"));
    definitions_to_owl(b, ont, &iri, st);
    // Every `comment:` line, not just the first — CL has 28 terms carrying two
    // (e.g. alveolar macrophage's marker-set note alongside its morphology note),
    // and taking only the first would drop them on an obo→owl→obo trip.
    assert_clauses(b, ont, &iri, st, "comment", RDFS_COMMENT);
    // A bare id its xref renames is the `shorthand` of the IRI that names. One
    // with no such xref is the IRI's own local name.
    if !id.contains(':') && expanded_shorthand_id(id).is_some() {
        assert_ann(b, ont, &iri, tag_prop(&format!("{OIO}shorthand")), id);
    }
    xrefs_to_owl(b, ont, &iri, st);
    boolean_tags(
        b,
        ont,
        &iri,
        st,
        &["is_metadata_tag", "is_class_level", "is_anti_symmetric", "is_cyclic"],
    );
    // A characteristic of an object property is an axiom when it holds; stated
    // not to hold, or of a metadata tag, it is the tag's own annotation.
    for tag in ["is_transitive", "is_symmetric", "is_reflexive", "is_asymmetric", "is_functional", "is_inverse_functional"] {
        for v in st.all(tag) {
            if !metadata && v.split_whitespace().next() == Some("true") {
                let ope = OPE::ObjectProperty(b.object_property(iri.clone()));
                let axiom = match tag {
                    "is_transitive" => Component::TransitiveObjectProperty(TransitiveObjectProperty(ope)),
                    "is_symmetric" => Component::SymmetricObjectProperty(SymmetricObjectProperty(ope)),
                    "is_reflexive" => Component::ReflexiveObjectProperty(ReflexiveObjectProperty(ope)),
                    "is_asymmetric" => Component::AsymmetricObjectProperty(AsymmetricObjectProperty(ope)),
                    "is_functional" => Component::FunctionalObjectProperty(FunctionalObjectProperty(ope)),
                    _ => Component::InverseFunctionalObjectProperty(InverseFunctionalObjectProperty(ope)),
                };
                insert_annotated(ont, axiom, qualifier_anns(b, v));
            } else {
                boolean_clause(b, ont, &iri, v, &tag_iri(tag));
            }
        }
    }
    assert_clauses(b, ont, &iri, st, "created_by", &format!("{OIO}created_by"));
    assert_clauses(b, ont, &iri, st, "creation_date", &format!("{OIO}creation_date"));
    for pv in st.all("property_value") {
        assert_property_value(b, ont, &iri, pv);
    }
    // Obsolescence on a typedef behaves exactly as on a term: `owl:deprecated true`
    // plus the obsolescence pointers (`replaced_by` → IAO_0100001, `consider` →
    // oboInOwl:consider) on the property. Without this the deprecation metadata the
    // release carries is lost.
    boolean_tags(b, ont, &iri, st, &["is_obsolete", "builtin", "is_anonymous"]);
    for rb in st.all("replaced_by") {
        let t = clause_id(rb);
        assert_pointer(b, ont, &iri, IAO_TERM_REPLACED_BY, &t, qualifier_anns(b, rb));
    }
    for c in st.all("consider") {
        let t = clause_id(c);
        assert_pointer(b, ont, &iri, &format!("{OIO}consider"), &t, qualifier_anns(b, c));
    }
    // The OBO macro tags map back to their IAO annotation properties (the value is
    // a quoted Manchester template, so the leading `"` must be consumed).
    for (tag, prop) in [
        ("expand_expression_to", IAO_EXPAND_EXPRESSION_TO),
        ("expand_assertion_to", IAO_EXPAND_ASSERTION_TO),
    ] {
        for v in st.all(tag) {
            if let Some((text, rest)) = parse_quoted(v) {
                assert_ann_with(b, ont, &iri, prop, &text, dbxref_anns(b, rest));
            }
        }
    }
    synonyms_to_owl(b, ont, &iri, st);
    if metadata {
        assert_clauses(b, ont, &iri, st, "alt_id", &format!("{OIO}hasAlternativeId"));
        for tag in [
            "domain", "range", "inverse_of", "transitive_over", "holds_over_chain", "equivalent_to_chain",
            "equivalent_to", "disjoint_from", "intersection_of", "union_of", "relationship",
        ] {
            for v in st.all(tag) {
                assert_ids(b, ont, &iri, tag, v);
            }
        }
        if !Behaviour::OboReadingLosesMetadataParents.is_reproduced() {
            for line in st.all("is_a") {
                let axiom = Component::SubAnnotationPropertyOf(SubAnnotationPropertyOf {
                    sub: b.annotation_property(iri.as_str()),
                    sup: b.annotation_property(property_iri(&clause_id(line))),
                });
                insert_annotated(ont, axiom, qualifier_anns(b, line));
            }
        }
        return;
    }
    // OWL has no expression that is a definition of a relation.
    if !Behaviour::OboReadingLosesRelationLines.is_reproduced() {
        for tag in ["intersection_of", "union_of"] {
            for v in st.all(tag) {
                assert_ids(b, ont, &iri, tag, v);
            }
        }
    }
    // Each alt_id of an object property is a deprecated object property of its
    // own, merged into this one.
    for a in st.all("alt_id") {
        let alt = expand_curie(a);
        if alt != iri {
            ont.insert(Component::DeclareObjectProperty(DeclareObjectProperty(b.object_property(alt.as_str()))));
            assert_ann_typed(b, ont, &alt, OWL_DEPRECATED, "true", XSD_BOOLEAN);
            assert_ann_iri(b, ont, &alt, IAO_TERM_REPLACED_BY, &iri);
            assert_ann_iri(b, ont, &alt, IAO_OBSOLESCENCE_REASON, IAO_TERMS_MERGED);
        }
    }
    for line in st.all("is_a") {
        let parent = clause_id(line);
        let axiom = Component::SubObjectPropertyOf(SubObjectPropertyOf {
            sub: horned_owl::model::SubObjectPropertyExpression::ObjectPropertyExpression(
                OPE::ObjectProperty(b.object_property(iri.clone())),
            ),
            sup: OPE::ObjectProperty(b.object_property(property_iri(&parent))),
        });
        insert_annotated(ont, axiom, qualifier_anns(b, line));
    }
    for rel in st.all("relationship") {
        let mut parts = clause_ids(rel);
        if let (Some(r), Some(target)) = (parts.next(), parts.next()) {
            // Its qualifiers introduce the properties they name whether it states an axiom
            // or not.
            let anns = qualifier_anns(b, rel);
            let rel_iri = expand_curie(&r);
            if !metadata_tags.contains(&rel_iri) {
                if !Behaviour::OboReadingLosesRelationLines.is_reproduced() {
                    assert_ids(b, ont, &iri, "relationship", rel);
                }
            } else {
                insert_annotated(
                    ont,
                    Component::AnnotationAssertion(AnnotationAssertion {
                        subject: AnnotationSubject::IRI(b.iri(iri.as_str())),
                        ann: ann_iri(b, &rel_iri, &expand_curie(&target)),
                    }),
                    anns,
                );
            }
        }
    }
    // An object property's `equivalent_to:` and `disjoint_from:` relate it to
    // another object property.
    for line in st.all("equivalent_to") {
        let other = clause_id(line);
        insert_annotated(
            ont,
            Component::EquivalentObjectProperties(horned_owl::model::EquivalentObjectProperties(vec![
                OPE::ObjectProperty(b.object_property(iri.clone())),
                OPE::ObjectProperty(b.object_property(property_iri(&other))),
            ])),
            qualifier_anns(b, line),
        );
    }
    for line in st.all("disjoint_from") {
        let other = clause_id(line);
        insert_annotated(
            ont,
            Component::DisjointObjectProperties(horned_owl::model::DisjointObjectProperties(vec![
                OPE::ObjectProperty(b.object_property(iri.clone())),
                OPE::ObjectProperty(b.object_property(property_iri(&other))),
            ])),
            qualifier_anns(b, line),
        );
    }
    // A trailing `{qualifier=…}` block on `domain:`/`range:` is axiom annotations,
    // exactly as on `is_a:`/`relationship:` — splitting on whitespace and keeping
    // the first token would throw them away, losing RO's domain/range comments
    // (`{IAO:0000116="This is redundant with the more specific …"}`) on an obo→obo
    // trip. The writer emits them, so the reader has to keep them.
    for d in st.all("domain") {
        insert_annotated(
            ont,
            Component::ObjectPropertyDomain(ObjectPropertyDomain {
                ope: OPE::ObjectProperty(b.object_property(iri.clone())),
                ce: CE::Class(b.class(expand_curie(&clause_id(d)))),
            }),
            qualifier_anns(b, d),
        );
    }
    for r in st.all("range") {
        insert_annotated(
            ont,
            Component::ObjectPropertyRange(ObjectPropertyRange {
                ope: OPE::ObjectProperty(b.object_property(iri.clone())),
                ce: CE::Class(b.class(expand_curie(&clause_id(r)))),
            }),
            qualifier_anns(b, r),
        );
    }
    for line in st.all("inverse_of") {
        let inv = clause_id(line);
        let axiom = Component::InverseObjectProperties(InverseObjectProperties(
            OPE::ObjectProperty(b.object_property(iri.clone())),
            OPE::ObjectProperty(b.object_property(property_iri(&inv))),
        ));
        insert_annotated(ont, axiom, qualifier_anns(b, line));
    }
    // `holds_over_chain: R1 R2` → `R1 ∘ R2 ⊑ this`, a SubObjectPropertyOf over a
    // property chain. `equivalent_to_chain` is the same axiom, annotated as the
    // chain that holds in both directions, which OWL cannot state.
    let chains = st.all("holds_over_chain").map(|c| (c, false)).chain(st.all("equivalent_to_chain").map(|c| (c, true)));
    for (chain, reversible) in chains {
        let links: Vec<OPE<RcStr>> =
            clause_ids(chain).map(|t| OPE::ObjectProperty(b.object_property(property_iri(&t)))).collect();
        if links.len() >= 2 {
            let axiom = Component::SubObjectPropertyOf(SubObjectPropertyOf {
                sub: horned_owl::model::SubObjectPropertyExpression::ObjectPropertyChain(links),
                sup: OPE::ObjectProperty(b.object_property(iri.clone())),
            });
            let mut anns = qualifier_anns(b, chain);
            anns.extend(reversible.then(|| ann(b, REVERSIBLE_CHAIN, "true")));
            insert_annotated(ont, axiom, anns);
        }
    }
    // `transitive_over: R` → `this ∘ R ⊑ this`.
    for line in st.all("transitive_over") {
        let to = clause_id(line);
        let axiom = Component::SubObjectPropertyOf(SubObjectPropertyOf {
            sub: horned_owl::model::SubObjectPropertyExpression::ObjectPropertyChain(vec![
                OPE::ObjectProperty(b.object_property(iri.clone())),
                OPE::ObjectProperty(b.object_property(property_iri(&to))),
            ]),
            sup: OPE::ObjectProperty(b.object_property(iri.clone())),
        });
        insert_annotated(ont, axiom, qualifier_anns(b, line));
    }
}

/// An `[Instance]` frame is a named individual. `instance_of: C` is
/// `ClassAssertion(C x)` and `relationship: R y` is `ObjectPropertyAssertion(R x
/// y)` — an annotation assertion instead when `R` is a metadata tag, as in a
/// `[Term]` — each carrying its `{…}` qualifiers as axiom annotations. Every other
/// tag reads as it does in a `[Term]`.
fn instance_to_owl(
    b: &Build<RcStr>,
    ont: &mut SetOntology<RcStr>,
    st: &Stanza,
    default_ns: Option<&str>,
    metadata_tags: &BTreeSet<String>,
) {
    let Some(id) = st.get("id") else { return };
    let iri = expand_curie(id);
    ont.insert(Component::DeclareNamedIndividual(DeclareNamedIndividual(
        b.named_individual(iri.as_str()),
    )));
    frame_annotations_to_owl(b, ont, st, &iri, default_ns);
    custom_tags(b, ont, &iri, st, |tag| TERM_TAGS.contains(&tag) || tag == "instance_of");
    for class in st.all("instance_of") {
        let cid = clause_id(class);
        insert_annotated(
            ont,
            Component::ClassAssertion(ClassAssertion {
                ce: CE::Class(b.class(expand_curie(&cid))),
                i: Individual::Named(b.named_individual(iri.as_str())),
            }),
            qualifier_anns(b, class),
        );
    }
    for rel in st.all("relationship") {
        let mut parts = clause_ids(rel);
        let (Some(r), Some(target)) = (parts.next(), parts.next()) else { continue };
        let rel_iri = expand_curie(&r);
        let target_iri = expand_curie(&target);
        let component = if metadata_tags.contains(&rel_iri) {
            Component::AnnotationAssertion(AnnotationAssertion {
                subject: AnnotationSubject::IRI(b.iri(iri.as_str())),
                ann: ann_iri(b, &rel_iri, &target_iri),
            })
        } else {
            // The frame declares the individual it relates to, as a `[Term]`
            // declares the filler of its `relationship:`.
            ont.insert(Component::DeclareNamedIndividual(DeclareNamedIndividual(
                b.named_individual(target_iri.as_str()),
            )));
            Component::ObjectPropertyAssertion(ObjectPropertyAssertion {
                ope: OPE::ObjectProperty(b.object_property(property_iri(&r))),
                from: Individual::Named(b.named_individual(iri.as_str())),
                to: Individual::Named(b.named_individual(target_iri)),
            })
        };
        insert_annotated(ont, component, qualifier_anns(b, rel));
    }
}

// === Writer ==============================================================

/// Write an ontology to OBO format. Renders the OBO-expressible fragment;
/// axioms outside it are skipped.
const OWL_DEPRECATED_W: &str = "http://www.w3.org/2002/07/owl#deprecated";
const IAO_REPLACED_BY_W: &str = "http://purl.obolibrary.org/obo/IAO_0100001";
const RDFS_SEEALSO: &str = "http://www.w3.org/2000/01/rdf-schema#seeAlso";
const OWL_NS: &str = "http://www.w3.org/2002/07/owl#";
/// What annotates the axiom of an `equivalent_to_chain:`.
const REVERSIBLE_CHAIN: &str = "http://purl.obolibrary.org/obo/IAO_isReversiblePropertyChain";
const IAO_EXPAND_EXPRESSION_TO: &str = "http://purl.obolibrary.org/obo/IAO_0000424";
const IAO_EXPAND_ASSERTION_TO: &str = "http://purl.obolibrary.org/obo/IAO_0000425";

/// Writer-side rendering context: the CURIE prefixes usable in the output plus a
/// record of which ones the body actually referenced, so the header can list the
/// matching `idspace:` lines.
#[derive(Default)]
struct Ctx {
    /// (prefix, namespace), longest namespace first so the most specific wins.
    idspaces: Vec<(String, String)>,
    /// The ontology's `default-namespace` (oboInOwl:default-namespace), if any. A
    /// term/typedef whose own `namespace:` equals it is written WITHOUT the tag —
    /// `namespace:` is emitted only when it differs from the default.
    default_namespace: Option<String>,
    /// OBO relation shorthands (`oboInOwl:shorthand`) keyed by property IRI. OBO
    /// §5.9.3 "Special Rules for Relations": a property carrying one is written
    /// under that name everywhere, so RO_0000057 appears as `has_participant`
    /// throughout CL's released `cl.obo`, never as `RO:0000057`.
    shorthands: HashMap<String, String>,
    /// The IRIs of `shorthands` that the document declares as object or annotation
    /// properties.
    properties: std::collections::HashSet<String>,
    /// Property IRIs carrying `oboInOwl:is_metadata_tag`. An annotation assertion
    /// with an IRI value on a [Term] is a `relationship:` iff its property is one of
    /// these, else a `property_value:` — so a property with a shorthand but no
    /// `is_metadata_tag` (CL's `rdfs:seeAlso`, which carries a `seeAlso` shorthand)
    /// stays a `property_value:`.
    metadata_tags: std::collections::HashSet<String>,
    /// Per subject IRI, the subject's `rdfs:label` values in the order the source
    /// document carried them. Two labels can land in the same slot of the
    /// subject's assertion set, and then the one read first is the one the
    /// `! …` comments name.
    label_order: HashMap<String, Vec<String>>,
    used: std::cell::RefCell<BTreeSet<String>>,
    /// `Model::owlapi_456` — this document quotes a `property_value:` literal
    /// only when it must (see [`pv_literal_token`]).
    owlapi_456: bool,
    /// The natural order of the document's objects, in which the axioms the
    /// writer hashes store their sets.
    order: NaturalOrder,
    /// The namespace the reader takes a name with no prefix to be in.
    default_id_space: String,
    /// The bare names that stand for something else than one in that namespace: the
    /// shorthands, and the properties of oboInOwl that a tag or a qualifier names.
    taken: HashSet<String>,
    /// The properties of `shorthands` that the reader knows by them: a cross-reference of
    /// the relation says what the shorthand stands for, and it is no other's.
    known_by_shorthand: HashSet<String>,
}

/// The OBO identifier of an entity, by which a report or a file is named: a CURIE in the
/// document's own prefixes, a bare name, or the full IRI. Two entities may have one.
pub struct IdCtx(Ctx);

/// The shorthand that is the id of each of `entities`, which have several: the
/// first of them, in the order the ontology holds an entity's annotations.
fn first_shorthands(model: &Model, entities: &std::collections::HashSet<&str>) -> HashMap<String, String> {
    if entities.is_empty() {
        return HashMap::new();
    }
    let order = model.natural_order();
    let mut assertions = 0;
    let mut of: HashMap<&str, Vec<(i32, Option<&str>)>> = HashMap::new();
    for ac in model.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        assertions += 1;
        let AnnotationSubject::IRI(entity) = &aa.subject else { continue };
        if !entities.contains(entity.as_ref()) {
            continue;
        }
        let property = aa.ann.ap.0.as_ref();
        let hash = crate::owlapi_hash::annotation_assertion_hash(entity, property, &aa.ann.av, &ac.ann, order);
        let shorthand = match &aa.ann.av {
            AnnotationValue::Literal(l) if property.strip_prefix(OIO) == Some("shorthand") => Some(l.literal().as_str()),
            _ => None,
        };
        of.entry(entity).or_default().push((hash, shorthand));
    }
    let mut first = HashMap::new();
    for (entity, annotations) in of {
        let hashes: Vec<i32> = annotations.iter().map(|(hash, _)| *hash).collect();
        let held = crate::owlapi_hash::subject_assertion_order(&hashes, hashes.len(), assertions);
        if let Some(shorthand) = held.into_iter().find_map(|i| annotations[i].1) {
            first.insert(entity.to_string(), shorthand.to_string());
        }
    }
    first
}

impl IdCtx {
    pub fn new(model: &Model) -> IdCtx {
        IdCtx(Ctx::new(model))
    }

    pub fn id(&self, iri: &str) -> String {
        self.0.short_id(iri)
    }
}

impl Ctx {
    fn new(model: &Model) -> Ctx {
        // The prefixes an id is shortened with are the ones the source document
        // declared, and, for a cleaned write, the ones the command line adds
        // (`explicit_prefixes`). Anything else falls to `id_impl`'s mechanical
        // id rule: a bare local name, or the full IRI.
        //
        // An OWL source's declarations are its xmlns or `Prefix(…)` bindings
        // (`idspaces`, `rdf_prefixes`), however few: one declaring none beyond
        // the built-in ones abbreviates nothing. A namespace that appears only
        // through a default `xmlns="…"` (cl-full.owl's dc/terms/skos) is not a
        // declaration either. An OBO source's declarations are its `idspace:`
        // lines, which its reader records in `explicit_prefixes`.
        //
        // A brand-new ontology (`Model::format_is_new`) has no source document:
        // the one it was built from declared for itself, and the new ontology
        // took its axioms and none of its bindings. It declares what its own
        // construction bound and what a cleaned write adds, and nothing else.
        let scanned =
            !model.format_is_new && (!model.idspaces.is_empty() || !model.rdf_prefixes.is_empty());
        let mut idspaces: Vec<(String, String)> = Vec::new();
        let mut keep = |prefix: &str, ns: &str| {
            if !prefix.is_empty()
                && crate::io::idspace_namespace(ns)
                && !idspaces.iter().any(|(p, _)| p == prefix)
            {
                idspaces.push((prefix.to_string(), ns.to_string()));
            }
        };
        if model.format_is_new {
            for (prefix, ns) in model.explicit_prefixes.iter().chain(&model.built_prefixes) {
                keep(prefix, ns);
            }
        } else if scanned && model.explicit_prefixes.is_empty() {
            for (prefix, ns) in crate::io::declared_idspaces(model) {
                keep(&prefix, &ns);
            }
        } else if model.obo_source && !scanned {
            for (prefix, ns) in &model.explicit_prefixes {
                keep(prefix, ns);
            }
        } else {
            // A prefix the command line adds replaces the source's binding of
            // its name. The source's own follow, every prefix name kept rather
            // than one per namespace: its xmlns or `Prefix(…)` bindings when it
            // has them (carried through a pipeline by the OFN `#rdfxmlns`
            // comment), and otherwise the prefix map a pipeline built. A
            // namespace nothing bound has no prefix to shorten with.
            for (prefix, ns) in &model.explicit_prefixes {
                keep(prefix, ns);
            }
            if model.rdf_prefixes.is_empty() {
                for (prefix, ns) in model.prefixes.mappings() {
                    keep(prefix, ns);
                }
            } else {
                for (prefix, ns) in &model.rdf_prefixes {
                    keep(prefix, ns);
                }
            }
        }
        // Sort by namespace length, longest first (so an IRI matches the most
        // specific namespace — `gwas_trait:` before `efo:`). For two prefixes that
        // share ONE namespace (aliases, e.g. `ICD11` and `icd11.foundation` for
        // `http://id.who.int/icd/entity/`), the LONGEST prefix wins, ties broken by
        // the alphabetically-GREATEST (ASCII): `icd11.foundation` (16) beats `ICD11`
        // (5); `icd10cm` beats `ICD10CM` (both 7, lowercase 'i' > 'I'); `dcterms`
        // beats `terms`. So the tie-break is (prefix length desc, prefix string
        // desc). This only reorders same-namespace aliases; different namespaces of
        // equal length can't both prefix one IRI, so their relative order is
        // immaterial to `id_impl`.
        idspaces.sort_by(|a, b| {
            b.1.len()
                .cmp(&a.1.len())
                .then_with(|| b.0.len().cmp(&a.0.len()))
                .then_with(|| b.0.cmp(&a.0))
        });
        let mut shorthands = HashMap::new();
        let mut several: std::collections::HashSet<&str> = Default::default();
        let mut metadata_tags: std::collections::HashSet<String> = std::collections::HashSet::new();
        for ac in model.ont.iter() {
            if let Component::AnnotationAssertion(aa) = &ac.component {
                if aa.ann.ap.0.as_ref() == format!("{OIO}shorthand") {
                    if let (AnnotationSubject::IRI(subj), AnnotationValue::Literal(lit)) =
                        (&aa.subject, &aa.ann.av)
                    {
                        let text = match lit {
                            Literal::Simple { literal } => literal,
                            Literal::Language { literal, .. } => literal,
                            Literal::Datatype { literal, .. } => literal,
                        };
                        if shorthands.insert(subj.as_ref().to_string(), text.clone()).is_some() {
                            several.insert(subj.as_ref());
                        }
                    }
                } else if aa.ann.ap.0.as_ref() == format!("{OIO}is_metadata_tag") {
                    if let AnnotationSubject::IRI(subj) = &aa.subject {
                        metadata_tags.insert(subj.as_ref().to_string());
                    }
                }
            }
        }
        shorthands.extend(first_shorthands(model, &several));
        let mut properties: std::collections::HashSet<String> = Default::default();
        if !shorthands.is_empty() {
            for ac in model.ont.iter() {
                let property = match &ac.component {
                    Component::DeclareObjectProperty(p) => p.0 .0.as_ref(),
                    Component::DeclareAnnotationProperty(p) => p.0 .0.as_ref(),
                    _ => continue,
                };
                if shorthands.contains_key(property) {
                    properties.insert(property.to_string());
                }
            }
        }
        // The ontology-level `oboInOwl:default-namespace` annotation, if present.
        let default_namespace = model.ont.iter().find_map(|ac| {
            if let Component::OntologyAnnotation(oa) = &ac.component {
                if oa.0.ap.0.as_ref() == format!("{OIO}default-namespace") {
                    if let AnnotationValue::Literal(lit) = &oa.0.av {
                        return Some(match lit {
                            Literal::Simple { literal }
                            | Literal::Language { literal, .. }
                            | Literal::Datatype { literal, .. } => literal.clone(),
                        });
                    }
                }
            }
            None
        });
        Ctx {
            idspaces,
            default_namespace,
            shorthands,
            properties,
            metadata_tags,
            label_order: model.owl_label_order.clone(),
            used: std::cell::RefCell::new(BTreeSet::new()),
            owlapi_456: model.owlapi_456,
            order: model.natural_order(),
            ..Ctx::default()
        }
        .with_names(model)
    }

    /// With what the reader goes by to tell what a bare name stands for.
    fn with_names(mut self, model: &Model) -> Ctx {
        let correct = [Behaviour::OboIdsLoseTheAddress, Behaviour::OboShorthandLosesTheAddress];
        if correct.iter().all(|fault| fault.is_reproduced()) {
            return self;
        }
        let ontology = model.ont.iter().find_map(|ac| match &ac.component {
            Component::OntologyID(id) => id.iri.as_ref().map(|iri| ontology_tag(iri)),
            _ => None,
        });
        self.default_id_space = format!("{OBO_BASE}{}#", ontology.unwrap_or_default());
        self.taken = self.shorthands.values().cloned().collect();
        let mut xrefs: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut in_oio = |property: &horned_owl::model::AnnotationProperty<RcStr>| {
            if let Some(local) = property.0.strip_prefix(OIO).filter(|local| !self.taken.contains(*local)) {
                self.taken.insert(local.to_string());
            }
        };
        for ac in model.ont.iter() {
            match &ac.component {
                Component::AnnotationAssertion(aa) => {
                    in_oio(&aa.ann.ap);
                    let AnnotationSubject::IRI(subject) = &aa.subject else { continue };
                    if aa.ann.ap.0.strip_prefix(OIO) == Some("hasDbXref") && self.properties.contains(subject.as_ref()) {
                        let xref = match &aa.ann.av {
                            AnnotationValue::Literal(l) => l.literal().as_str(),
                            AnnotationValue::IRI(i) => i.as_ref(),
                            AnnotationValue::AnonymousIndividual(_) => continue,
                        };
                        xrefs.entry(subject.as_ref()).or_default().push(xref_id_desc(xref.trim()).0);
                    }
                }
                Component::OntologyAnnotation(oa) => in_oio(&oa.0.ap),
                _ => {}
            }
            ac.ann.iter().for_each(|a| in_oio(&a.ap));
        }
        // Of the annotation properties, a metadata tag alone has a frame.
        let relations: HashSet<&str> = model
            .ont
            .iter()
            .filter_map(|ac| match &ac.component {
                Component::DeclareObjectProperty(p) => Some(p.0 .0.as_ref()),
                _ => None,
            })
            .chain(self.metadata_tags.iter().map(String::as_str))
            .collect();
        let mut of_name: HashMap<&str, usize> = HashMap::new();
        for shorthand in self.shorthands.values() {
            *of_name.entry(shorthand).or_default() += 1;
        }
        let known = self.properties.iter().filter(|property| {
            let shorthand = self.shorthands[*property].as_str();
            let mut xrefs = xrefs.remove(property.as_str()).unwrap_or_default();
            xrefs.sort_by_key(|xref| fold(xref));
            relations.contains(property.as_str())
                && of_name[shorthand] == 1
                && !shorthand.contains(|c: char| c == ':' || c.is_whitespace() || "\"{}!\\".contains(c))
                && self.stands_for(shorthand, &xrefs).as_deref() == Some(property.as_str())
        });
        self.known_by_shorthand = known.cloned().collect();
        self
    }

    /// The IRI the reader takes the bare name of a relation for whose frame has the
    /// cross-references `xrefs`, in this order, as [`property_iri`] and [`expand_curie`] do;
    /// `None` where the two take it for different ones.
    fn stands_for(&self, name: &str, xrefs: &[&str]) -> Option<String> {
        let relation = xrefs.iter().find(|x| **x == "RO" || x.starts_with("RO:"));
        let mut others = xrefs.iter().filter(|x| **x != name);
        let expanded = others.next().map(|first| {
            others.filter(|x| x.starts_with("RO") || x.starts_with("BFO")).next_back().unwrap_or(first)
        });
        let of_expanded = match expanded {
            Some(expanded) => self.address(expanded).filter(|_| expanded.contains(':')),
            None => Some(format!("{}{}", self.default_id_space, url_encode_local(name))),
        }?;
        match relation {
            Some(relation) => self.address(relation).filter(|iri| *iri == of_expanded),
            None => Some(of_expanded),
        }
    }

    /// The OBO id for an IRI: the one [`Ctx::short_id`] gives it where the reader takes that
    /// for the IRI ([`Ctx::address`]), and the IRI itself where it does not.
    ///
    /// It is the id of a class, and of whatever an annotation's IRI value names:
    /// `seeAlso UBPROP:0000113` and `replaced_by: RO:0002131`, though the first is a
    /// property with the shorthand `dental_formula` and the second one with `overlaps`.
    /// An object or annotation property has the id [`Ctx::property_id`] gives it.
    fn id(&self, iri: &str) -> String {
        if !Behaviour::OboSeeAlsoIsAnotherProperty.is_reproduced() {
            if let Some(id) = vocabulary_id(iri) {
                return id;
            }
        }
        let id = self.short_id(iri);
        if Behaviour::OboIdsLoseTheAddress.is_reproduced() || self.address(&id).as_deref() == Some(iri) {
            id
        } else {
            iri.to_string()
        }
    }
    /// The IRI the reader takes `name` for, as [`expand_curie`] does; `None` for one that
    /// it does not read as a name, or takes by what else the document says of it.
    fn address(&self, name: &str) -> Option<String> {
        if name.is_empty() || name.contains(|c: char| c.is_whitespace() || "\"{}!\\".contains(c)) {
            return None;
        }
        if ["http:", "https:", "ftp:", "urn:"].iter().any(|scheme| name.starts_with(scheme)) {
            return Some(name.to_string());
        }
        match name.split_once(':') {
            Some((prefix, local)) => Some(vocabulary_iri(name).unwrap_or_else(|| {
                match self.idspaces.iter().find(|(p, _)| p == prefix) {
                    Some((_, ns)) => format!("{ns}{local}"),
                    None => expand_obo_id(name),
                }
            })),
            None if self.taken.contains(name) => None,
            None => Some(format!("{}{}", self.default_id_space, url_encode_local(name))),
        }
    }
    /// Whether the reader takes `key` before a qualifier's `=` for `property`, as
    /// [`tag_iri`] does.
    fn is_the_key_of(&self, key: &str, property: &str) -> bool {
        match annotation_vocabulary(key) {
            Some(iri) => iri == property,
            None if shapes_the_axiom(key) => false,
            None if key.contains(':') => self.address(key).as_deref() == Some(property),
            // A relation's shorthand is one, where its frame says what it stands for.
            None if self.known_by_shorthand.contains(property) => self.shorthands[property] == key,
            None => property.strip_prefix(OIO).is_some_and(|local| local == key && url_encode_local(key) == key),
        }
    }
    /// Whether the annotation property `iri` has a frame, whose `is_a:` says what it is below.
    fn is_a_metadata_tag(&self, iri: &str) -> bool {
        self.metadata_tags.contains(iri) && !Behaviour::OboReadingLosesMetadataParents.is_reproduced()
    }
    /// A declared idspace prefix first, then OBO 1.4 table 5.9.2 (§"Translation of OWL IRIs
    /// to OBO IDs"). This is *not* the inverse of [`expand_id`]: it drops namespaces it cannot
    /// reconstruct (`obo/cl#cellxgene_subset` → `cellxgene_subset`), so two IRIs may have one.
    fn short_id(&self, iri: &str) -> String {
        for (prefix, ns) in &self.idspaces {
            if let Some(local) = iri.strip_prefix(ns.as_str()) {
                // An empty local part is allowed: an IRI that *is* a declared
                // namespace shortens to `prefix:` — EFO's annotation property
                // `http://www.ebi.ac.uk/efo/gwas_trait` is written `gwas_trait:`
                // (its own prefix), not `efo:gwas_trait`. idspaces are sorted
                // longest-namespace-first, so this exact match wins over `efo:`.
                self.used.borrow_mut().insert(prefix.clone());
                return format!("{prefix}:{local}");
            }
        }
        // The OWL namespace keeps its prefix even when undeclared (`owl:versionInfo`
        // in every released `.obo`), unlike rdf/rdfs which fall through to the
        // `#`-stripping rule below and render bare (`seeAlso`).
        if let Some(local) = iri.strip_prefix(OWL_NS) {
            if !local.is_empty() && !local.contains('/') {
                return format!("owl:{local}");
            }
        }
        let id = match iri.rfind('/') {
            Some(i) => &iri[i + 1..],
            None => iri,
        };
        // Row 2, NonCanonical-Prefixed-ID: `…/ubprop#_upper_level` → `ubprop:upper_level`.
        if let Some((pre, local)) = id.split_once("#_") {
            if !pre.is_empty() && !local.is_empty() && !local.contains('#') {
                return format!("{pre}:{local}");
            }
            return iri.to_string();
        }
        // Row 3, Unprefixed-ID: `…/obo/cl#cellxgene_subset` → `cellxgene_subset`.
        if let Some((pre, local)) = id.split_once('#') {
            if local.is_empty() || local.contains('#') {
                return iri.to_string();
            }
            // An id of the OBO space is percent-decoded, as reading it escapes it again. Any
            // other IRI ends in no id: `…/books?id=1#v=onepage&q=filling%20fat` is
            // `v=onepage&q=filling%20fat`.
            let local = if iri.starts_with(OBO_BASE) { percent_decode(local) } else { local.to_string() };
            return if pre == "_" { format!("_:{local}") } else { local };
        }
        // Row 4, Canonical-Prefixed-ID: the LAST `_` of the id (the part after the
        // final `/`) splits idspace from local id, and does so for *any* IRI,
        // not just obo-PURLs — `CL_0000540` → `CL:0000540`,
        // `EFO_0008992` → `EFO:0008992` (`http://www.ebi.ac.uk/efo/…`),
        // `DHBA_10333` → `DHBA:10333` (`https://purl.brain-bican.org/…`),
        // `Ontology_extensions` → `Ontology:extensions` (a GO-wiki link). Only the *local*
        // part is percent-decoded: `…/Chinois_(R%C3%A9union)` → `Chinois:(Réunion)` but
        // `…/Gourmanch%C3%A9_language` → `Gourmanch%C3%A9:language`. No
        // `idspace:` line is emitted for these; the reader re-splits at the last `_`.
        if let Some((pre, local)) = canonical_prefixed_id(id) {
            return format!("{pre}:{}", percent_decode(local));
        }
        iri.to_string()
    }
    /// The id of an object or annotation property: its `oboInOwl:shorthand`, or
    /// [`Ctx::id`] of its IRI where it has none. A class of the same IRI keeps the id
    /// the IRI gives it, so the two are told apart in the document.
    fn property_id(&self, iri: &str) -> String {
        let shorthand = self.shorthands.get(iri).filter(|_| {
            Behaviour::OboShorthandLosesTheAddress.is_reproduced() || self.known_by_shorthand.contains(iri)
        });
        shorthand.cloned().unwrap_or_else(|| self.id(iri))
    }
    /// The id of the frame that the annotations of `iri` are written in: a property's own
    /// where the document declares it one.
    fn frame_id(&self, iri: &str) -> String {
        if self.properties.contains(iri) { self.property_id(iri) } else { self.id(iri) }
    }
    /// The id a named individual is written under — its own `[Instance]` frame and
    /// every `relationship:` that names it: the OBO id when the reader expands that
    /// back to the same IRI, else the full IRI. Rows 2–4 of table 5.9.2 drop part
    /// of an IRI outside the obo PURL space (`…/resource/Northern_America` would
    /// be `Northern:America`), and an individual written that way comes back as a
    /// different one.
    fn individual_id(&self, iri: &str) -> String {
        let id = self.id(iri);
        if self.expands_to(&id, iri) {
            id
        } else {
            iri.to_string()
        }
    }
    /// Whether the reader expands `id` to `iri`.
    fn expands_to(&self, id: &str, iri: &str) -> bool {
        if id.starts_with("http://") || id.starts_with("https://") {
            return id == iri;
        }
        if !Behaviour::OboIdsLoseTheAddress.is_reproduced() {
            return self.address(id).as_deref() == Some(iri);
        }
        let declared = id
            .split_once(':')
            .and_then(|(prefix, local)| Some((self.idspaces.iter().find(|(p, _)| p == prefix)?, local)));
        match declared {
            Some(((_, ns), local)) => iri.strip_prefix(ns.as_str()) == Some(local),
            None => expand_obo_id(id) == iri,
        }
    }
    /// The IRI shortened against a namespace the DOCUMENT declares, or `None` when
    /// none covers it. A declared binding is the only thing that may shorten a
    /// value: a prefix invented for the occasion would announce an `idspace:` for a
    /// namespace the document never named.
    fn declared_curie(&self, iri: &str) -> Option<String> {
        for (prefix, ns) in &self.idspaces {
            if let Some(local) = iri.strip_prefix(ns.as_str()) {
                if local.is_empty() {
                    continue;
                }
                self.used.borrow_mut().insert(prefix.clone());
                return Some(format!("{prefix}:{local}"));
            }
        }
        None
    }
}

/// OBO 1.4 §5.9.2 row 4, Canonical-Prefixed-ID: the LAST `_` of an id (the part
/// of an IRI after the final `/`) splits idspace from local id. A
/// single-underscore id always splits (`CL_0000540`, `FOO_baz`,
/// `Ontology_extensions`); a multi-underscore idspace splits only when the local
/// id is numeric (`NCBITaxon_Union_0000030` → `NCBITaxon_Union:0000030`, but
/// `valid_for_gocam` does not split). An id with no `_` (an ORCID, a DOI, a
/// GitHub issue URL) is not an OBO id.
pub(crate) fn canonical_prefixed_id(id: &str) -> Option<(&str, &str)> {
    let p = id.rfind('_')?;
    let (pre, local) = (&id[..p], &id[p + 1..]);
    let single = !pre.contains('_');
    let numeric_local = local.bytes().all(|b| b.is_ascii_digit());
    (!pre.is_empty() && !local.is_empty() && (single || numeric_local)).then_some((pre, local))
}

/// Case-insensitive sort key for the repeated clauses of a tag (`xref:`,
/// `synonym:`, `is_a:` …) — CL's `cl.obo` has `xref: ncithesaurus:…` between
/// `MA:…` and `VHOG:…`, which only a case-folding comparison produces.
///
/// The comparison upper-cases to decide but returns the lower-case difference, so
/// the effective key is `lowercase(uppercase(c))` per single UTF-16 unit.
///
/// Plain `str::to_lowercase` is nearly right, but it is the full Unicode mapping
/// and can EXPAND: `'İ'` (U+0130) becomes `i` + U+0307 COMBINING DOT ABOVE where a
/// char-to-char fold yields just `'i'`. That trailing U+0307 sorts after every
/// ASCII letter, which would put HPO's Turkish `İdrar yolu…` after `Infekce…`
/// instead of before `Infections…` — 3241 `synonym:` lines of
/// `hp-international.obo`.
fn fold(s: &str) -> String {
    /// A length-preserving single-character case map: a multi-char Unicode
    /// expansion is declined (`'ß'.to_uppercase()` is `"SS"`, so `'ß'` is left
    /// as it is).
    fn single(c: char, mut it: impl Iterator<Item = char>) -> char {
        let first = it.next().unwrap_or(c);
        if it.next().is_some() {
            c
        } else {
            first
        }
    }
    s.chars()
        .map(|c| {
            let upper = single(c, c.to_uppercase());
            // The one mapping where declining the expansion is wrong: the
            // single-character lower case of U+0130 is defined as U+0069.
            if upper == '\u{130}' {
                return 'i';
            }
            single(upper, upper.to_lowercase())
        })
        .collect()
}

/// The synonym scope an `oboInOwl:hasScope` value names: `EXACT` and the like for
/// the property of synonyms of that scope, and the local name of any other in the
/// oboInOwl namespace.
fn synonym_scope(av: &AnnotationValue<RcStr>) -> Option<String> {
    let AnnotationValue::IRI(i) = av else { return None };
    Some(qualifier_key_tag(i.as_ref()).unwrap_or(i.as_ref().strip_prefix(OIO)?).to_string())
}

/// The OBO tag an `oboInOwl:` boolean annotation property stands for.
fn boolean_tag(local: &str) -> Option<&'static str> {
    Some(match local {
        "builtin" => "builtin",
        "is_anonymous" => "is_anonymous",
        "is_cyclic" => "is_cyclic",
        "is_reflexive" => "is_reflexive",
        "is_symmetric" => "is_symmetric",
        "is_functional" => "is_functional",
        "is_inverse_functional" => "is_inverse_functional",
        "is_asymmetric" => "is_asymmetric",
        _ => return None,
    })
}

/// A conjunct a `relationship:` clause stands for besides its own: its axiom
/// annotations and its extra qualifiers.
type AbsorbedConjunct = (BTreeSet<Annotation<RcStr>>, Vec<(String, String)>);

/// All the OBO-renderable facts about one term/typedef subject, grouped so the
/// stanza can be emitted faithfully (axiom-annotation `[xref]`/`TYPE`/`{qual}`
/// blocks included) and re-read to the same axioms.
#[derive(Default, Clone)]
struct SubjData {
    id: Option<String>,
    name: Option<(String, BTreeSet<Annotation<RcStr>>)>,
    // Additional `rdfs:label` values beyond the primary `name`, each with its own
    // axiom annotations. An entity may carry several labels (OBI:0000295 is both
    // "is_input_of" and "is specified input of"); one `name:` line is written per
    // label, sorted, carrying any `{key="…"}` qualifiers (GSSO's translated
    // labels have a `{terms:isReferencedBy="…"}` source).
    extra_names: Vec<(String, BTreeSet<Annotation<RcStr>>)>,
    /// `rdfs:label` values asserted WITHOUT a language tag (a plain/`xsd:string`
    /// literal). An entity's display name — used in the `! <label>` end-of-line
    /// comments — comes from the language-neutral label when one exists, in
    /// preference to any `@en` (etc.) label. RO:0002211 carries both
    /// `"regulates (processual)"` (no tag) and `"regulates"@en`, and the
    /// `! regulates (processual) …` comment comes from the untagged one.
    label_no_lang: BTreeSet<String>,
    /// Every `rdfs:label` axiom on the subject: (value, language tag, axiom
    /// annotations). The `!`-comment name is the label whose axiom lands in the
    /// minimum hash bucket (see [`pick_comment_name`]).
    label_axioms: Vec<(String, Option<String>, BTreeSet<Annotation<RcStr>>)>,
    /// Count of ALL annotation-assertion axioms on the subject — it sizes the hash
    /// table whose bucket order picks the `!`-comment label.
    ann_count: usize,
    namespace: Vec<(String, BTreeSet<Annotation<RcStr>>)>,
    /// Each `IAO:0000115` definition, with its axiom's annotations and hash. A term may
    /// carry more than one (RO's `overlaps` has two); one `def:` line is written for each,
    /// sorted, identical ones collapsed.
    defs: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    /// Each `rdfs:comment`, with its axiom's annotations and hash.
    comments: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    /// (scope, text, axiom annotations, the axiom's hash).
    ///
    /// The hash orders synonym clauses whose values tie, and the text's language is part
    /// of it: 5,956 lines of `hp-international.obo` stand by it.
    synonyms: Vec<(String, String, BTreeSet<Annotation<RcStr>>, i32)>,
    /// Each with the hash of its axiom, which says which of two of one value is met first.
    xrefs: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    /// (rendered subset name, axiom annotations, the axiom's hash, which orders two
    /// `subset:` clauses of one subset).
    subsets: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    alt_ids: Vec<(String, BTreeSet<Annotation<RcStr>>)>,
    replaced_by: Vec<(String, BTreeSet<Annotation<RcStr>>)>,
    consider: Vec<(String, BTreeSet<Annotation<RcStr>>)>,
    /// Each with the hash of its axiom.
    created_by: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    creation_date: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    disjoint_over: Vec<(String, BTreeSet<Annotation<RcStr>>)>,
    /// The values of annotations whose property's tag relates the subject to
    /// another entity (`domain`, `inverse_of`, `is_a`, … — see [`RELATION_TAGS`]),
    /// each with its tag and the assertion's axiom annotations.
    tag_values: Vec<(String, String, BTreeSet<Annotation<RcStr>>)>,
    /// The axiom hash of each annotation whose tag may come last in the frame, with the
    /// tag: two such tags of one bucket stand in the order their annotations were met.
    tag_hashes: Vec<(String, i32)>,
    deprecated: bool,
    // Axiom annotations on the `owl:deprecated true` assertion — a `{source=…}`
    // qualifier on the `is_obsolete: true` line.
    deprecated_anns: BTreeSet<Annotation<RcStr>>,
    /// The axiom annotations of an `owl:deprecated false`, which is `is_obsolete: false`.
    not_deprecated: Option<BTreeSet<Annotation<RcStr>>>,
    /// `IAO:0000231` obsolescence reason. `IAO:0000227` ("terms merged") marks the
    /// stub that a primary term's `alt_id:` expands to; see [`fold_alt_ids`].
    obsolescence_reason: Option<String>,
    /// OBO macro expansions (`IAO:0000424`/`IAO:0000425`) — Typedef-only tags,
    /// written as `expand_expression_to: "…" []`, not `property_value:`.
    expand_expression_to: Vec<(String, BTreeSet<Annotation<RcStr>>)>,
    expand_assertion_to: Vec<(String, BTreeSet<Annotation<RcStr>>)>,
    shorthand: Option<String>,
    is_metadata_tag: bool,
    is_class_level: bool,
    // (predicate-obo, printed value, is_iri, datatype-curie, anns, the axiom's
    // hash, which breaks ties between clauses of one predicate and value)
    property_values: Vec<(String, String, bool, Option<String>, BTreeSet<Annotation<RcStr>>, i32)>,
    // (parent, anns, extra `{gci_*}` qualifiers from a General Class Inclusion,
    // source SubClassOf axiom's hash, which breaks ties between equal clauses)
    is_a: Vec<(String, BTreeSet<Annotation<RcStr>>, Vec<(String, String)>, i32)>,
    // (rel, target, anns, extra `{gci_*}` qualifiers, source axiom hash)
    relationships: Vec<(String, String, BTreeSet<Annotation<RcStr>>, Vec<(String, String)>, i32)>,
    /// For a `relationship:` clause that stands for several conjuncts of one
    /// superclass over its relation and filler, keyed by (rel, target, source
    /// axiom hash): the other conjuncts' axiom annotations and extra qualifiers,
    /// whose qualifiers follow the clause's own (see [`absorb_quals`]).
    absorbed: HashMap<(String, String, i32), Vec<AbsorbedConjunct>>,
    /// An individual's `instance_of:` clauses: each named class it is asserted to
    /// belong to, with that ClassAssertion's axiom annotations.
    instance_of: Vec<(String, BTreeSet<Annotation<RcStr>>)>,
    /// An individual's object property assertions, each a `relationship:` clause
    /// of its [Instance] frame: (relation, target, axiom annotations).
    assertions: Vec<(String, String, BTreeSet<Annotation<RcStr>>)>,
    // Shorthand-property annotations with an IRI value whose routing
    // (`relationship:` in a [Term] vs `property_value:` in a [Typedef]) depends on
    // the subject's stanza type, which is only known at write time. (predicate-obo,
    // value, anns, the axiom's hash)
    rel_or_pv: Vec<(String, String, BTreeSet<Annotation<RcStr>>, i32)>,
    // each line's tokens, plus any clause qualifiers (a cardinality bound), and
    // the annotations and hash of its axiom
    intersection_of: Vec<(Vec<String>, Vec<(String, String)>, BTreeSet<Annotation<RcStr>>, i32)>,
    union_of: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    equivalent_to: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    disjoint_from: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    // Typedef-only property axioms, each with its axiom's hash, whose bucket
    // breaks ties between clauses of one value.
    domain: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    range: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    inverse_of: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    /// The characteristic axioms on a named property, by the tag each is written
    /// as (`is_transitive`, `is_functional`, …): one annotation set and axiom
    /// hash per axiom, each axiom its own clause carrying its annotations as
    /// qualifiers.
    characteristics: BTreeMap<&'static str, Vec<(BTreeSet<Annotation<RcStr>>, i32)>>,
    // `oboInOwl:is_transitive` on a Typedef: its value is the
    // `is_transitive:` tag (true *or* false), not a `property_value:`. The axiom
    // (`TransitiveObjectProperty`) covers the true case; this carries an explicit
    // `false` (EFO marks several relations non-transitive) that would otherwise leak.
    transitive_anno: Option<bool>,
    // The other boolean tags an annotation states (`builtin`, `is_anonymous`,
    // `is_anti_symmetric`, `is_cyclic`, a characteristic stated as an annotation,
    // and `is_metadata_tag`/`is_class_level` stated false), by tag: each is
    // written as the tag itself, not as a `property_value:`.
    bool_tags: BTreeMap<&'static str, bool>,
    /// The property chains the property holds over: the links, and the axiom's
    /// annotations and hash.
    chains: Vec<(Vec<String>, BTreeSet<Annotation<RcStr>>, i32)>,
    sub_property_of: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)>,
    // An annotation property declared via a header `subsetdef:`/`synonymtypedef:`
    // (sub-property of oboInOwl:SubsetProperty / SynonymTypeProperty).
    subset_property: bool,
    synonymtype_property: bool,
    /// The axiom annotations of the sub-property axiom that makes this a subset
    /// or a synonym type: the qualifiers of its header line.
    header_def_anns: BTreeSet<Annotation<RcStr>>,
    // A synonym type's `oboInOwl:hasScope`: the scope (`EXACT`, …) of the
    // synonym property it names.
    synonym_scope: Option<String>,
    /// The class has a `[Term]` frame whatever clauses it ends up with: an
    /// axiom whose translation starts on the class's frame names it — a
    /// subclass axiom with the class as subclass, an equivalence of two members
    /// with the class as its named member — even when that axiom goes to the
    /// header's `owl-axioms` and the frame stays empty.
    framed: bool,
}

impl SubjData {
    /// What the axioms about a class say of it, without its annotations.
    fn class_axioms(&self) -> SubjData {
        SubjData {
            is_a: self.is_a.clone(),
            relationships: self.relationships.clone(),
            absorbed: self.absorbed.clone(),
            intersection_of: self.intersection_of.clone(),
            union_of: self.union_of.clone(),
            equivalent_to: self.equivalent_to.clone(),
            disjoint_from: self.disjoint_from.clone(),
            framed: self.framed,
            ..Default::default()
        }
    }
    /// The rest of it: what its annotations say.
    fn without_class_axioms(&self) -> SubjData {
        SubjData {
            is_a: Vec::new(),
            relationships: Vec::new(),
            absorbed: HashMap::new(),
            intersection_of: Vec::new(),
            union_of: Vec::new(),
            equivalent_to: Vec::new(),
            disjoint_from: Vec::new(),
            framed: false,
            ..self.clone()
        }
    }
    /// Add what the axioms about an object property say, as [`typedef_frame`] holds it.
    fn add_property_axioms(&mut self, axioms: SubjData) {
        self.sub_property_of = axioms.sub_property_of;
        self.chains = axioms.chains;
        self.characteristics = axioms.characteristics;
        self.domain = axioms.domain;
        self.range = axioms.range;
        self.inverse_of = axioms.inverse_of;
        self.equivalent_to = axioms.equivalent_to;
        self.disjoint_from = axioms.disjoint_from;
        self.framed |= axioms.framed;
    }
}

/// What the [Term] and [Typedef] frames are written of, where it is not what the document
/// says of the frame's IRI as a whole.
#[derive(Default)]
struct Frames {
    /// Of a [Term], by the IRI of its class: a merged term's, which has no annotations, and
    /// that of a class whose IRI also names an individual and which has an `alt_id:` that
    /// the individual has not.
    terms: BTreeMap<String, SubjData>,
    /// The same of a [Typedef]. A property whose IRI is a class's too has the annotations of
    /// the IRI and the axioms about the property.
    typedefs: BTreeMap<String, SubjData>,
    /// The [Term] and [Typedef] frames of an id that no class or property of the document
    /// has, by the id.
    terms_by_id: BTreeMap<String, SubjData>,
    typedefs_by_id: BTreeMap<String, SubjData>,
}

impl Frames {
    fn of<'a>(&'a self, iri: &str, kind: Stanza2, data: &'a BTreeMap<String, SubjData>) -> Option<&'a SubjData> {
        let own = match kind {
            Stanza2::Term => self.terms.get(iri),
            Stanza2::ObjectProperty | Stanza2::AnnotationProperty => self.typedefs.get(iri),
            Stanza2::Instance => None,
        };
        own.or_else(|| data.get(iri))
    }
}

const OWL_THING: &str = "http://www.w3.org/2002/07/owl#Thing";
const OWL_NOTHING: &str = "http://www.w3.org/2002/07/owl#Nothing";

fn ce_is_top_or_bottom(ce: &CE<RcStr>) -> bool {
    matches!(ce, CE::Class(c) if c.0.as_ref() == OWL_THING || c.0.as_ref() == OWL_NOTHING)
}

fn ce_named_class(ce: &CE<RcStr>) -> bool {
    matches!(ce, CE::Class(_))
}

/// A filler has no OBO spelling unless it is a named class.
fn filler_bad(bce: &CE<RcStr>) -> bool {
    ce_is_top_or_bottom(bce) || !ce_named_class(bce)
}

/// Which `SubClassOf` axioms have no OBO clause and go to the `owl-axioms:` bag.
fn subclassof_untranslatable(sub: &CE<RcStr>, sup: &CE<RcStr>) -> bool {
    if ce_is_top_or_bottom(sub) || ce_is_top_or_bottom(sup) {
        return true;
    }
    // GCI reduction: subject must be a named class or a 2-part `C ⊓ ∃R.F`.
    let sub_is_class = match sub {
        CE::Class(_) => true,
        CE::ObjectIntersectionOf(xs) if xs.len() == 2 => {
            let has_c = xs.iter().any(ce_named_class);
            let has_restr = xs.iter().any(|x| matches!(x,
                CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(_), bce }
                    if ce_named_class(bce)));
            has_c && has_restr
        }
        _ => false,
    };
    if !sub_is_class {
        return true;
    }
    match sup {
        CE::Class(_) => false,
        CE::ObjectSomeValuesFrom { bce, .. } | CE::ObjectAllValuesFrom { bce, .. } => filler_bad(bce),
        CE::ObjectMinCardinality { bce, .. }
        | CE::ObjectExactCardinality { bce, .. }
        | CE::ObjectMaxCardinality { bce, .. } => filler_bad(bce),
        CE::ObjectIntersectionOf(ops) => {
            if ops.is_empty() {
                return true;
            }
            ops.iter().any(|op| match op {
                CE::ObjectSomeValuesFrom { bce, .. }
                | CE::ObjectAllValuesFrom { bce, .. }
                | CE::ObjectMinCardinality { bce, .. }
                | CE::ObjectExactCardinality { bce, .. }
                | CE::ObjectMaxCardinality { bce, .. } => filler_bad(bce),
                _ => true,
            })
        }
        _ => true,
    }
}

fn ec_untranslatable(ops: &[CE<RcStr>], order: NaturalOrder) -> bool {
    if ops.len() != 2 {
        return true;
    }
    if ops.iter().any(ce_is_top_or_bottom) {
        return true;
    }
    let (ce1_named, ce2) = if ce_named_class(&ops[0]) {
        (true, &ops[1])
    } else if ce_named_class(&ops[1]) {
        (true, &ops[0])
    } else {
        (false, &ops[1])
    };
    if !ce1_named {
        return true;
    }
    let correct = !Behaviour::OboGivesAnotherDefinitionsGenus.is_reproduced();
    match ce2 {
        CE::Class(_) => false,
        CE::ObjectIntersectionOf(list) if correct => !several(list) || !list.iter().all(|op| is_read_as_written(op, order)),
        CE::ObjectUnionOf(list) if correct && !several(list) => true,
        CE::ObjectUnionOf(list) => list.iter().any(|o| !ce_named_class(o)),
        CE::ObjectIntersectionOf(list) => list.iter().any(|op| definition_operand(op, order).is_none()),
        // `NamedClass ≡ ObjectOneOf(individuals)` (an enumeration — IAO_0000078 ≡
        // {IAO_0000002 … IAO_0000428}) has no OBO spelling, so it is parked in
        // `owl-axioms:` together with the class's Declaration and one for every
        // NamedIndividual in the enumeration. It is what MONDO's
        // `mondo-international.obo` bag holds for IAO_0000078 / IAO_0000225 /
        // IAO_0000409.
        CE::ObjectOneOf(_) => true,
        _ => true,
    }
}

/// Whether `members` are two or more, as the reader takes no fewer lines for a definition.
fn several(members: &[CE<RcStr>]) -> bool {
    members.iter().any(|m| *m != members[0])
}

/// Whether the `intersection_of:` line of an operand is read as the operand. One of an
/// `and` within the definition is that of the last part of it, and one by the inverse of a
/// relation does not say the relation.
fn is_read_as_written(operand: &CE<RcStr>, order: NaturalOrder) -> bool {
    let Some(DefinitionOperand { relation, filler, quals }) = definition_operand(operand, order) else { return false };
    let class = CE::Class(horned_owl::model::Class(Build::new().iri(filler)));
    let line = match relation {
        None => class,
        Some(OPE::InverseObjectProperty(_)) => return false,
        Some(relation) => {
            let quals: Vec<(String, String)> = quals.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            relation_to(relation.clone(), class, &quals)
        }
    };
    let subject = CE::Class(horned_owl::model::Class(Build::new().iri(OWL_THING)));
    let below = |sup: &CE<RcStr>| {
        let component = Component::SubClassOf(SubClassOf { sub: subject.clone(), sup: sup.clone() });
        Axiom { component, ann: BTreeSet::new() }
    };
    crate::identity::compared(&below(&line)) == crate::identity::compared(&below(operand))
}

fn dc_untranslatable(ops: &[CE<RcStr>]) -> bool {
    ops.len() != 2 || ops.iter().any(ce_is_top_or_bottom) || !ops.iter().all(ce_named_class)
}

/// The first and last members, in canonical order, of an equivalence or
/// disjointness of two object properties, or of more where the run reproduces a
/// clause of those, every one a named property; `None` otherwise, when the axiom has
/// no OBO clause.
fn property_ends(members: &[OPE<RcStr>]) -> Option<(String, String)> {
    if members.len() < 2 || members.len() > 2 && !Behaviour::OboKeepsTwoOfSeveralRelations.is_reproduced() {
        return None;
    }
    let mut named: Vec<&str> = Vec::new();
    for m in members {
        match m {
            OPE::ObjectProperty(p) if !is_top_or_bottom_property(p.0.as_ref()) => {
                named.push(p.0.as_ref())
            }
            _ => return None,
        }
    }
    named.sort_unstable_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
    Some((named[0].to_string(), named[named.len() - 1].to_string()))
}

fn opr_untranslatable(ope: &OPE<RcStr>, ce: &CE<RcStr>) -> bool {
    matches!(ope, OPE::InverseObjectProperty(_)) || ce_is_top_or_bottom(ce) || !ce_named_class(ce)
}

/// A subclass axiom with a clause of its own whose superclass, or a conjunct of
/// it, restricts an inverse property: its `relationship:` would have no
/// relation to name, so no OBO document can state it.
fn relates_through_an_inverse(c: &Component<RcStr>) -> bool {
    let Component::SubClassOf(sc) = c else { return false };
    if subclassof_untranslatable(&sc.sub, &sc.sup) {
        return false;
    }
    let inverse = |ce: &CE<RcStr>| {
        matches!(
            ce,
            CE::ObjectSomeValuesFrom { ope: OPE::InverseObjectProperty(_), .. }
                | CE::ObjectAllValuesFrom { ope: OPE::InverseObjectProperty(_), .. }
                | CE::ObjectMinCardinality { ope: OPE::InverseObjectProperty(_), .. }
                | CE::ObjectExactCardinality { ope: OPE::InverseObjectProperty(_), .. }
                | CE::ObjectMaxCardinality { ope: OPE::InverseObjectProperty(_), .. }
        )
    };
    match &sc.sup {
        CE::ObjectIntersectionOf(ops) => ops.iter().any(inverse),
        sup => inverse(sup),
    }
}

fn sop_untranslatable(
    ax: &horned_owl::model::SubObjectPropertyOf<RcStr>,
) -> bool {
    use horned_owl::model::SubObjectPropertyExpression as SOPE;
    let top_or_bottom =
        |o: &OPE<RcStr>| matches!(o, OPE::ObjectProperty(p) if is_top_or_bottom_property(p.0.as_ref()));
    match &ax.sub {
        // A chain becomes `holds_over_chain`/`transitive_over` only when it is
        // exactly two named properties, neither top nor bottom, under a named
        // super-property that is neither; anything else (an inverse element, 3+
        // links) is untranslatable.
        SOPE::ObjectPropertyChain(v) => {
            v.len() != 2
                || v.iter().any(|o| matches!(o, OPE::InverseObjectProperty(_)) || top_or_bottom(o))
                || matches!(ax.sup, OPE::InverseObjectProperty(_))
                || top_or_bottom(&ax.sup)
        }
        // One with a side that is top or bottom has no line, and is among what the
        // lines leave (see `save`).
        SOPE::ObjectPropertyExpression(sub) if top_or_bottom(sub) || top_or_bottom(&ax.sup) => false,
        SOPE::ObjectPropertyExpression(OPE::ObjectProperty(_)) => {
            matches!(ax.sup, OPE::InverseObjectProperty(_))
        }
        SOPE::ObjectPropertyExpression(OPE::InverseObjectProperty(_)) => true,
    }
}

/// A class or an object property that another has taken the place of: deprecated, with the
/// obsolescence reason "terms merged" and a replacement. It is an `alt_id:` of its
/// replacement and has no annotations of its own in the document.
struct MergedTerm {
    /// The id of the replacement, whose frame the `alt_id:` is in. Of several it is the one
    /// that the entity's annotations hold last.
    into: String,
    /// The annotations the `alt_id:` does not say, which `owl-axioms:` does: those that
    /// have nothing to do with the merge, and any other replacement or reason.
    rest: Vec<horned_owl::model::AnnotatedComponent<RcStr>>,
}

/// The merged terms of the document, by IRI. An annotation property is none, as an `alt_id:`
/// is of a class or an object property.
fn merged_terms(ctx: &Ctx, model: &Model) -> BTreeMap<String, MergedTerm> {
    let reason = |ac: &horned_owl::model::AnnotatedComponent<RcStr>| match &ac.component {
        Component::AnnotationAssertion(aa) if aa.ann.ap.0.as_ref() == IAO_OBSOLESCENCE_REASON => match &aa.ann.av {
            AnnotationValue::IRI(i) => Some(i.as_ref() == IAO_TERMS_MERGED),
            _ => None,
        },
        _ => None,
    };
    let mut merged: HashMap<&str, Vec<(i32, &horned_owl::model::AnnotatedComponent<RcStr>)>> = model
        .ont
        .iter()
        .filter(|ac| reason(ac) == Some(true))
        .filter_map(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) => match &aa.subject {
                AnnotationSubject::IRI(s) => Some((s.as_ref(), Vec::new())),
                _ => None,
            },
            _ => None,
        })
        .collect();
    if merged.is_empty() {
        return BTreeMap::new();
    }
    let mut kinds: HashSet<&str> = HashSet::new();
    let mut assertions = 0;
    for ac in model.ont.iter() {
        match &ac.component {
            Component::DeclareClass(c) => _ = kinds.insert(c.0 .0.as_ref()),
            Component::DeclareObjectProperty(p) => _ = kinds.insert(p.0 .0.as_ref()),
            Component::AnnotationAssertion(aa) => {
                assertions += 1;
                let AnnotationSubject::IRI(subject) = &aa.subject else { continue };
                if let Some(of_it) = merged.get_mut(subject.as_ref()) {
                    let property = aa.ann.ap.0.as_ref();
                    of_it.push((
                        crate::owlapi_hash::annotation_assertion_hash(subject, property, &aa.ann.av, &ac.ann, ctx.order),
                        ac,
                    ));
                }
            }
            _ => {}
        }
    }
    let mut out = BTreeMap::new();
    for (iri, annotations) in merged {
        if !kinds.contains(iri) {
            continue;
        }
        let hashes: Vec<i32> = annotations.iter().map(|(hash, _)| *hash).collect();
        let held = crate::owlapi_hash::subject_assertion_order(&hashes, hashes.len(), assertions);
        let (mut deprecated, mut is_merged, mut into) = (false, false, None);
        for &i in &held {
            let Component::AnnotationAssertion(aa) = &annotations[i].1.component else { continue };
            match (aa.ann.ap.0.as_ref(), &aa.ann.av) {
                (OWL_DEPRECATED, value) => deprecated |= matches!(value, AnnotationValue::Literal(l) if l.literal() == "true"),
                (IAO_OBSOLESCENCE_REASON, AnnotationValue::IRI(i)) => is_merged = i.as_ref() == IAO_TERMS_MERGED,
                (IAO_TERM_REPLACED_BY, AnnotationValue::Literal(l)) => into = Some((i, l.literal().clone())),
                (IAO_TERM_REPLACED_BY, AnnotationValue::IRI(by)) => into = Some((i, ctx.id(by.as_ref()))),
                _ => {}
            }
        }
        let Some((kept, into)) = into.filter(|(_, into)| deprecated && is_merged && !into.trim().is_empty()) else {
            continue;
        };
        let rest = held
            .into_iter()
            .filter(|&i| {
                let ac = annotations[i].1;
                let Component::AnnotationAssertion(aa) = &ac.component else { return false };
                match aa.ann.ap.0.as_ref() {
                    OWL_DEPRECATED => false,
                    IAO_OBSOLESCENCE_REASON => reason(ac) != Some(true),
                    IAO_TERM_REPLACED_BY => {
                        let replaced_by = |av: &AnnotationValue<RcStr>| match av {
                            AnnotationValue::Literal(l) => Some(l.literal().clone()),
                            AnnotationValue::IRI(by) => Some(ctx.id(by.as_ref())),
                            AnnotationValue::AnonymousIndividual(_) => None,
                        };
                        i != kept && replaced_by(&aa.ann.av).as_ref() != Some(&into)
                    }
                    _ => true,
                }
            })
            .map(|i| annotations[i].1.clone())
            .collect();
        out.insert(iri.to_string(), MergedTerm { into, rest });
    }
    out
}

/// A clause of a tag whose value is empty, or white space alone, cannot be
/// written as OBO, so the assertion is parked in the `owl-axioms:` bag instead.
/// EFO's IAO_0000115 EFO_0010180 "", hasExactSynonym OBI_0000512 "", and
/// rdfs:comment EFO_0007034 "" are three. A property with no tag is a
/// `property_value:` whatever its value, an empty `IAO_0000117` among them.
fn empty_scalar_clause(aa: &horned_owl::model::AnnotationAssertion<RcStr>) -> bool {
    let blank = matches!(
        &aa.ann.av,
        AnnotationValue::Literal(l) if l.literal().trim().is_empty() && !is_boolean_literal(l)
    );
    blank && annotation_tag(aa.ann.ap.0.as_ref()).is_some()
}

/// An `xsd:boolean` literal, whose clause value is `true` or `false` whatever
/// its lexical form.
fn is_boolean_literal(l: &Literal<RcStr>) -> bool {
    matches!(l, Literal::Datatype { datatype_iri, .. }
        if datatype_iri.as_ref() == "http://www.w3.org/2001/XMLSchema#boolean")
}

/// Every tag the OBO format defines.
const OBO_TAGS: &[&str] = &[
    "format-version", "ontology", "data-version", "date", "saved-by", "auto-generated-by",
    "import", "subsetdef", "synonymtypedef", "default-namespace", "idspace",
    "treat-xrefs-as-equivalent", "treat-xrefs-as-reverse-genus-differentia",
    "treat-xrefs-as-genus-differentia", "treat-xrefs-as-relationship", "treat-xrefs-as-is_a",
    "treat-xrefs-as-has-subclass", "owl-axioms", "remark", "id", "name", "namespace", "alt_id",
    "def", "comment", "subset", "synonym", "xref", "builtin", "property_value", "is_a",
    "intersection_of", "union_of", "equivalent_to", "disjoint_from", "relationship",
    "created_by", "creation_date", "is_obsolete", "replaced_by", "is_anonymous", "domain",
    "range", "is_anti_symmetric", "is_cyclic", "is_reflexive", "is_symmetric", "is_transitive",
    "is_functional", "is_inverse_functional", "transitive_over", "holds_over_chain",
    "equivalent_to_chain", "disjoint_over", "expand_assertion_to", "expand_expression_to",
    "is_class_level", "is_metadata_tag", "consider", "inverse_of", "is_asymmetric",
    "namespace-id-rule", "logical-definition-view-relation", "scope", "has_synonym_type",
    "BROAD", "NARROW", "EXACT", "RELATED",
];

/// The tag a frame clause spells an annotation of `prop` as: its tag by
/// [`annotation_tag`], else its own OBO id when that is a tag (`obo/q#comment`
/// in ontology `q` is `comment`), when that tag is one of [`FRAME_TAGS`] or
/// [`RELATION_TAGS`].
fn frame_tag(ctx: &Ctx, prop: &str) -> Option<&'static str> {
    let tag = match annotation_tag(prop) {
        Some(tag) => tag,
        None if prop.starts_with(OIO) => return None,
        None => {
            let id = ctx.id(prop);
            OBO_TAGS.iter().find(|t| **t == id).copied()?
        }
    };
    (FRAME_TAGS.contains(&tag) || RELATION_TAGS.contains(&tag)).then_some(tag)
}

/// The tags whose frame clauses the writer makes from annotation assertions of
/// their properties.
const FRAME_TAGS: &[&str] = &[
    "name", "def", "comment", "is_obsolete", "replaced_by", "consider", "namespace", "alt_id",
    "subset", "xref", "created_by", "creation_date", "disjoint_over", "is_metadata_tag",
    "is_class_level", "is_transitive", "is_anti_symmetric", "builtin", "is_anonymous", "is_cyclic",
    "is_reflexive", "is_symmetric", "is_functional", "is_inverse_functional", "is_asymmetric",
    "expand_assertion_to", "expand_expression_to", "EXACT", "NARROW", "BROAD", "RELATED",
];

/// The tags that say something of a property and have a place in a [Typedef]. A class that an
/// annotation says one of has the clause too, at the end of its [Term].
const TAGS_OF_A_PROPERTY: &[&str] = &[
    "disjoint_over", "is_anti_symmetric", "is_cyclic", "is_reflexive", "is_symmetric", "is_transitive",
    "is_functional", "is_inverse_functional", "is_asymmetric", "is_metadata_tag", "is_class_level",
    "expand_assertion_to", "expand_expression_to",
];

/// The tags that relate a frame's subject to another entity. An annotation of a
/// property with one of these tags is a clause of that tag whose value is the
/// annotation's (an IRI's OBO id).
const RELATION_TAGS: &[&str] = &[
    "is_a", "intersection_of", "union_of", "equivalent_to", "disjoint_from", "relationship", "domain",
    "range", "inverse_of", "transitive_over", "holds_over_chain", "equivalent_to_chain",
];

/// The tags with no place of their own in a frame, those of the header but for `date`
/// among them. A plain text that a property with one of these tags gives a frame's
/// subject is a clause of the tag, below every other clause, and reading the clause gives
/// the statement back.
const LAST_TAGS: &[&str] = &[
    "format-version", "ontology", "data-version", "saved-by", "auto-generated-by", "import",
    "subsetdef", "synonymtypedef", "default-namespace", "idspace", "treat-xrefs-as-equivalent",
    "treat-xrefs-as-reverse-genus-differentia", "treat-xrefs-as-genus-differentia",
    "treat-xrefs-as-relationship", "treat-xrefs-as-is_a", "treat-xrefs-as-has-subclass", "owl-axioms",
    "remark", "namespace-id-rule", "logical-definition-view-relation", "scope", "has_synonym_type",
];

/// The tag of [`LAST_TAGS`] an annotation is a clause of. Its value is a text: an IRI and
/// a literal of another datatype are a `property_value:`, which says what they are. So is
/// a value of a property the tag is not read as.
fn last_tag(ann: &Annotation<RcStr>) -> Option<&'static str> {
    let text = match &ann.av {
        AnnotationValue::Literal(Literal::Simple { .. } | Literal::Language { .. }) => true,
        AnnotationValue::Literal(Literal::Datatype { datatype_iri, .. }) => {
            datatype_iri.as_ref() == "http://www.w3.org/2001/XMLSchema#string"
        }
        _ => false,
    };
    let prop = ann.ap.0.as_ref();
    annotation_tag(prop).filter(|tag| {
        let read_as = annotation_vocabulary(tag).map_or_else(|| format!("{OIO}{tag}"), str::to_string);
        text && LAST_TAGS.contains(tag) && read_as == prop
    })
}

/// The OBO tag an annotation property is written as, when it has one: its entry
/// in the tag map, else the local name of an `oboInOwl:` property that names a
/// tag. A property with no tag is written as a `property_value:`.
fn annotation_tag(prop: &str) -> Option<&'static str> {
    if let Some(tag) = qualifier_key_tag(prop) {
        return Some(tag);
    }
    let local = match prop.strip_prefix(OBO_BASE) {
        Some("IAO_xref") => return Some("xref"),
        Some("IAO_id") => return Some("id"),
        Some("IAO_namespace") => return Some("namespace"),
        _ => prop.strip_prefix(OIO)?,
    };
    OBO_TAGS.iter().find(|t| **t == local).copied()
}

/// An assertion of a property with no tag whose value is a literal of a datatype
/// outside OWL 2's datatype map: it has no `property_value:` spelling.
fn unspellable_property_value(ann: &Annotation<RcStr>) -> bool {
    let p = ann.ap.0.as_ref();
    annotation_tag(p).is_none() && p != format!("{OIO}shorthand") && unspellable_datatype(&ann.av)
}

/// The subjects whose annotation assertions become clauses: each class and
/// object property the document declares, other than the top and bottom ones;
/// each declared annotation property with an `oboInOwl:is_metadata_tag`
/// assertion; and, where the writer spells [Instance] frames, each named
/// individual. Another subject's assertions have no line and do not start a frame.
fn translated_subjects(model: &Model) -> HashSet<String> {
    let metadata_tag = format!("{OIO}is_metadata_tag");
    let tagged: HashSet<&str> = model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::AnnotationAssertion(aa) if aa.ann.ap.0.as_ref() == metadata_tag => {
                match &aa.subject {
                    AnnotationSubject::IRI(s) => Some(s.as_ref()),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect();
    let instances = writes_instances();
    let mut out = HashSet::new();
    for ac in model.ont.iter() {
        let subject = match &ac.component {
            Component::DeclareClass(c)
                if c.0 .0.as_ref() != OWL_THING && c.0 .0.as_ref() != OWL_NOTHING =>
            {
                Some(c.0 .0.as_ref())
            }
            Component::DeclareObjectProperty(p) if !is_top_or_bottom_property(p.0 .0.as_ref()) => {
                Some(p.0 .0.as_ref())
            }
            Component::DeclareAnnotationProperty(p) if tagged.contains(p.0 .0.as_ref()) => {
                Some(p.0 .0.as_ref())
            }
            Component::DeclareNamedIndividual(i) if instances => Some(i.0 .0.as_ref()),
            Component::ClassAssertion(ca) if instances => match &ca.i {
                Individual::Named(i) => Some(i.0.as_ref()),
                _ => None,
            },
            Component::ObjectPropertyAssertion(opa) if instances => match &opa.from {
                Individual::Named(i) => Some(i.0.as_ref()),
                _ => None,
            },
            _ => None,
        };
        if let Some(s) = subject {
            out.insert(s.to_string());
        }
    }
    out
}

/// The annotation properties whose own assertions describe a header line: the
/// declared ones, and every sub-property of another (a `subsetdef:` takes its
/// description from its property's comment, a `synonymtypedef:` from its
/// label). Their assertions are recorded whether or not they are translated.
fn header_described(model: &Model) -> HashSet<String> {
    model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::DeclareAnnotationProperty(p) => Some(p.0 .0.as_ref().to_string()),
            Component::SubAnnotationPropertyOf(sp) => Some(sp.sub.0.as_ref().to_string()),
            _ => None,
        })
        .collect()
}

/// A literal annotation value whose datatype is outside OWL 2's datatype map —
/// `xsd:date`, a datatype of the document's own — has no `property_value:`
/// spelling.
fn unspellable_datatype(av: &AnnotationValue<RcStr>) -> bool {
    match av {
        AnnotationValue::Literal(Literal::Datatype { datatype_iri, .. }) => {
            !crate::io::entities::is_builtin(crate::io::entities::Kind::Datatype, datatype_iri.as_ref())
        }
        _ => false,
    }
}

/// The `oboInOwl:id`s that are not the id of the frame they are stated of,
/// which the OWL API 4.5.6 profile keeps among the `owl-axioms:`.
fn conflicting_ids<'a>(ctx: &Ctx, model: &'a Model) -> Vec<&'a horned_owl::model::AnnotatedComponent<RcStr>> {
    let id = format!("{OIO}id");
    let translated = translated_subjects(model);
    model
        .ont
        .iter()
        .filter(|ac| {
            let Component::AnnotationAssertion(aa) = &ac.component else { return false };
            let AnnotationSubject::IRI(subject) = &aa.subject else { return false };
            let stated = match &aa.ann.av {
                AnnotationValue::Literal(l) => l.literal().clone(),
                AnnotationValue::IRI(i) => ctx.id(i),
                AnnotationValue::AnonymousIndividual(_) => return false,
            };
            aa.ann.ap.0.as_ref() == id
                && translated.contains(subject.as_ref())
                && !stated.trim().is_empty()
                && ctx.frame_id(subject) != stated
        })
        .collect()
}

fn collect_untranslatable<'a>(
    ctx: &Ctx,
    model: &'a Model,
    merged: &BTreeMap<String, MergedTerm>,
) -> Vec<&'a horned_owl::model::AnnotatedComponent<RcStr>> {
    use horned_owl::model::AnnotationSubject as AS;
    // Under a declared `logical-definition-view-relation`, every EquivalentClasses
    // axiom is rewritten before anything is decided, so translatability must be
    // judged on the REWRITTEN axiom: `HP:0000002 ≡ has_part some (…)` is
    // untranslatable as it stands, and is one of `hp-base.obo`'s 12,806
    // `intersection_of:` clauses once unwrapped.
    let view_rel = declares_view_relation(model);
    // A subset's comment is its `subsetdef:` line's description, which the header
    // writes even when it is empty; it is never a frame's `comment:` clause.
    let subset_property = format!("{OIO}SubsetProperty");
    let subsets: HashSet<&str> = model
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::SubAnnotationPropertyOf(ax) if ax.sup.0.as_ref() == subset_property => {
                Some(ax.sub.0.as_ref())
            }
            _ => None,
        })
        .collect();
    let instances = writes_instances();
    let translated = translated_subjects(model);
    let order = model.natural_order();
    let mut out = Vec::new();
    for ac in model.ont.iter() {
        let unt = match &ac.component {
            Component::AnnotationAssertion(aa) => match &aa.subject {
                AS::IRI(s) if !translated.contains(s.as_ref()) => false,
                AS::IRI(s) if aa.ann.ap.0.as_ref() == RDFS_COMMENT && subsets.contains(s.as_ref()) => {
                    false
                }
                AS::IRI(s) => {
                    merged.get(s.as_ref()).is_some_and(|of_it| of_it.rest.contains(ac))
                        || empty_scalar_clause(aa)
                        || unspellable_property_value(&aa.ann)
                }
                _ => false,
            },
            // An individual's [Instance] frame spells a class assertion as
            // `instance_of:` and an object property assertion as `relationship:`
            // when every entity in it is named. Anything else — a class
            // expression, an anonymous individual, an inverse property — has no
            // OBO spelling. With no [Instance] frames neither has one, and a class
            // assertion is among what the lines leave (see `save`).
            Component::ClassAssertion(ax) => {
                instances && !matches!((&ax.ce, &ax.i), (CE::Class(_), Individual::Named(_)))
            }
            Component::ObjectPropertyAssertion(ax) => {
                !instances
                    || !matches!(
                        (&ax.ope, &ax.from, &ax.to),
                        (OPE::ObjectProperty(_), Individual::Named(_), Individual::Named(_))
                    )
            }
            Component::DisjointUnion(_)
            | Component::IrreflexiveObjectProperty(_)
            | Component::Rule(_)
            | Component::DataPropertyAssertion(_)
            | Component::HasKey(_)
            | Component::SameIndividual(_)
            | Component::DifferentIndividuals(_)
            | Component::NegativeObjectPropertyAssertion(_)
            | Component::NegativeDataPropertyAssertion(_)
            | Component::SubDataPropertyOf(_)
            | Component::DataPropertyDomain(_)
            | Component::DataPropertyRange(_)
            | Component::FunctionalDataProperty(_)
            | Component::EquivalentDataProperties(_)
            | Component::DisjointDataProperties(_)
            | Component::DatatypeDefinition(_)
            | Component::AnnotationPropertyDomain(_)
            | Component::AnnotationPropertyRange(_) => true,
            Component::SubClassOf(ax) => {
                subclassof_untranslatable(&ax.sub, &ax.sup) || relates_through_an_inverse(&ac.component)
            }
            Component::EquivalentClasses(ax) => {
                if view_rel {
                    match &rewrite_logical_definition_view(ac).component {
                        Component::EquivalentClasses(r) => ec_untranslatable(&r.0, order),
                        _ => ec_untranslatable(&ax.0, order),
                    }
                } else {
                    ec_untranslatable(&ax.0, order)
                }
            }
            Component::DisjointClasses(ax) => dc_untranslatable(&ax.0),
            Component::ObjectPropertyRange(ax) => opr_untranslatable(&ax.ope, &ax.ce),
            // A domain on an inverse property, or one that is owl:Thing or
            // owl:Nothing, or a class expression.
            Component::ObjectPropertyDomain(ax) if !Behaviour::OboLosesDomains.is_reproduced() => {
                opr_untranslatable(&ax.ope, &ax.ce)
            }
            Component::ObjectPropertyDomain(ax) => {
                matches!(ax.ope, OPE::InverseObjectProperty(_)) || ce_is_top_or_bottom(&ax.ce)
            }
            // A characteristic, or an inverse pair, on an inverse property.
            Component::TransitiveObjectProperty(ax) => matches!(ax.0, OPE::InverseObjectProperty(_)),
            Component::SymmetricObjectProperty(ax) => matches!(ax.0, OPE::InverseObjectProperty(_)),
            Component::ReflexiveObjectProperty(ax) => matches!(ax.0, OPE::InverseObjectProperty(_)),
            Component::AsymmetricObjectProperty(ax) => matches!(ax.0, OPE::InverseObjectProperty(_)),
            Component::FunctionalObjectProperty(ax) => matches!(ax.0, OPE::InverseObjectProperty(_)),
            Component::InverseFunctionalObjectProperty(ax) => {
                matches!(ax.0, OPE::InverseObjectProperty(_))
            }
            Component::InverseObjectProperties(ax) => {
                !matches!((&ax.0, &ax.1), (OPE::ObjectProperty(_), OPE::ObjectProperty(_)))
            }
            Component::EquivalentObjectProperties(ax) => property_ends(&ax.0).is_none(),
            Component::DisjointObjectProperties(ax) => property_ends(&ax.0).is_none(),
            Component::SubObjectPropertyOf(ax) => sop_untranslatable(ax),
            // A SubAnnotationPropertyOf whose super-property is oboInOwl:SubsetProperty
            // or SynonymTypeProperty becomes a `subsetdef:`/`synonymtypedef:` header
            // line (translatable), and one of a metadata tag the `is_a:` of its
            // [Typedef]. Any other super-property (EFO's created_by ⊑
            // dc:creator and skos:prefLabel ⊑ rdfs:label) has no OBO spelling — the
            // sub-property is not a Typedef frame — so it goes in the bag.
            Component::SubAnnotationPropertyOf(ax) => {
                let sup = ax.sup.0.as_ref();
                sup != format!("{OIO}SubsetProperty")
                    && sup != format!("{OIO}SynonymTypeProperty")
                    && !ctx.is_a_metadata_tag(ax.sub.0.as_ref())
            }
            _ => false,
        };
        if unt {
            out.push(ac);
        }
    }
    out
}

/// State each logical definition of a document that names a
/// `logical-definition-view-relation:` under that relation: `X ≡ A and …`, the
/// `intersection_of:` lines of `X` or an axiom of `owl-axioms:`, is `X ≡ R some
/// (A and …)`. An equivalence of no named class, or of more than one, stands as
/// it is. [`rewrite_logical_definition_view`] is what writes one back.
fn under_view_relation(b: &Build<RcStr>, ont: &mut SetOntology<RcStr>) {
    let prop = format!("{OIO}logical-definition-view-relation");
    let Some(relation) = ont.iter().find_map(|ac| match &ac.component {
        Component::OntologyAnnotation(oa) if oa.0.ap.0.as_ref() == prop => match &oa.0.av {
            AnnotationValue::Literal(l) => Some(expand_curie(l.literal())),
            AnnotationValue::IRI(i) => Some(i.to_string()),
            AnnotationValue::AnonymousIndividual(_) => None,
        },
        _ => None,
    }) else {
        return;
    };
    let definitions: Vec<horned_owl::model::AnnotatedComponent<RcStr>> = ont
        .iter()
        .filter(|ac| match &ac.component {
            Component::EquivalentClasses(eq) => eq.0.iter().filter(|x| matches!(x, CE::Class(_))).count() == 1,
            _ => false,
        })
        .cloned()
        .collect();
    for mut ac in definitions {
        ont.remove(&ac);
        if let Component::EquivalentClasses(eq) = &mut ac.component {
            for x in eq.0.iter_mut().filter(|x| !matches!(x, CE::Class(_))) {
                let ope = OPE::ObjectProperty(b.object_property(relation.as_str()));
                *x = CE::ObjectSomeValuesFrom { ope, bce: Box::new(x.clone()) };
            }
        }
        ont.insert(ac);
    }
}

/// The two axioms a definition is made of: the class is below the expression, and the
/// expression below the class. A document with a view relation states a definition that is
/// not by the relation so, since each it states as one is read as one by the relation.
fn in_two_axioms(ac: &Axiom) -> Vec<Axiom> {
    let Component::EquivalentClasses(EquivalentClasses(members)) = &ac.component else { return vec![ac.clone()] };
    let Some(class) = members.iter().find(|m| ce_named_class(m)) else { return vec![ac.clone()] };
    let others = members.iter().filter(|m| *m != class);
    let both = others.flat_map(|other| [(class, other), (other, class)]);
    both.map(|(sub, sup)| Axiom {
        component: Component::SubClassOf(SubClassOf { sub: sub.clone(), sup: sup.clone() }),
        ann: ac.ann.clone(),
    })
    .collect()
}

/// Take each definition that `axioms` state as [`in_two_axioms`] out of them, as the one
/// axiom it is.
fn rejoin_definitions(axioms: &mut Vec<Axiom>) -> Vec<Axiom> {
    let turned = |ac: &Axiom| match &ac.component {
        Component::SubClassOf(SubClassOf { sub, sup }) if ce_named_class(sub) && !ce_named_class(sup) => Some(Axiom {
            component: Component::SubClassOf(SubClassOf { sub: sup.clone(), sup: sub.clone() }),
            ann: ac.ann.clone(),
        }),
        _ => None,
    };
    let stated: HashSet<Axiom> = axioms.iter().cloned().collect();
    let mut halves: HashSet<Axiom> = HashSet::new();
    let mut definitions: Vec<Axiom> = Vec::new();
    for ac in axioms.iter() {
        let Some(other) = turned(ac).filter(|other| stated.contains(other)) else { continue };
        if let Component::SubClassOf(SubClassOf { sub, sup }) = &ac.component {
            let component = Component::EquivalentClasses(EquivalentClasses(vec![sub.clone(), sup.clone()]));
            definitions.push(Axiom { component, ann: ac.ann.clone() });
        }
        halves.extend([ac.clone(), other]);
    }
    axioms.retain(|ac| !halves.contains(ac));
    definitions
}

/// Whether `ac` is a definition by the view relation, which the reader makes of what
/// [`rewrite_logical_definition_view`] makes of it: `X ≡ R some (A and …)`, for one class X
/// that is stated by no other relation.
fn is_by_the_view_relation(ctx: &Ctx, relation: &AnnotationValue<RcStr>, ac: &Axiom) -> bool {
    let Component::EquivalentClasses(EquivalentClasses(members)) = &ac.component else { return true };
    let relation = match relation {
        AnnotationValue::Literal(l) => ctx.address(l.literal()),
        AnnotationValue::IRI(i) => Some(i.to_string()),
        AnnotationValue::AnonymousIndividual(_) => None,
    };
    let named = members.iter().filter(|m| ce_named_class(m)).count();
    named != 1
        || members.iter().filter(|m| !ce_named_class(m)).all(|m| match m {
            CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), bce } => {
                relation.as_deref() == Some(p.0.as_ref()) && !ce_named_class(bce)
            }
            _ => false,
        })
}

/// The value of the ontology's `oboInOwl:logical-definition-view-relation`.
fn view_relation(model: &Model) -> Option<&AnnotationValue<RcStr>> {
    let prop = format!("{OIO}logical-definition-view-relation");
    model.ont.iter().find_map(|ac| match &ac.component {
        Component::OntologyAnnotation(oa) if oa.0.ap.0.as_ref() == prop => Some(&oa.0.av),
        _ => None,
    })
}

/// Whether the ontology declares `oboInOwl:logical-definition-view-relation`.
fn declares_view_relation(model: &Model) -> bool {
    view_relation(model).is_some()
}

/// Say which logical definitions a document with a view relation cannot state:
/// one that is no `X ≡ R some …` is not in the document, and one of another
/// relation reads back as one of the view relation.
fn report_definitions_outside_the_view(
    ctx: &Ctx,
    relation: &AnnotationValue<RcStr>,
    equivs: &[&horned_owl::model::AnnotatedComponent<RcStr>],
) {
    let is_relation = |iri: &str| match relation {
        AnnotationValue::Literal(l) => ctx.property_id(iri) == *l.literal(),
        AnnotationValue::IRI(i) => iri == i.as_ref(),
        AnnotationValue::AnonymousIndividual(_) => false,
    };
    let (mut left_out, mut reread) = (BTreeSet::new(), BTreeSet::new());
    for ac in equivs {
        let Component::EquivalentClasses(eq) = &ac.component else { continue };
        let mut named = eq.0.iter().filter_map(|x| match x {
            CE::Class(c) => Some(c.0.as_ref()),
            _ => None,
        });
        let (Some(class), None) = (named.next(), named.next()) else { continue };
        for x in &eq.0 {
            match x {
                CE::Class(_) => {}
                CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(p), .. } if is_relation(p.0.as_ref()) => {}
                CE::ObjectSomeValuesFrom { .. } => _ = reread.insert(ctx.id(class)),
                _ => _ = left_out.insert(ctx.id(class)),
            }
        }
    }
    let relation = match relation {
        AnnotationValue::Literal(l) => l.literal().clone(),
        AnnotationValue::IRI(i) => ctx.id(i.as_ref()),
        AnnotationValue::AnonymousIndividual(_) => return,
    };
    for (classes, what) in [
        (left_out, "left out of the file"),
        (reread, "written without their own relation, so the file states them under this one"),
    ] {
        if !classes.is_empty() {
            let named: Vec<&str> = classes.iter().take(5).map(String::as_str).collect();
            eprintln!(
                "warning: logical-definition-view-relation: {relation}: the file can only state logical \
                 definitions under `{relation}`; {} are {what}: {}{}",
                classes.len(),
                named.join(", "),
                if classes.len() > named.len() { ", …" } else { "" }
            );
        }
    }
}

/// One `EquivalentClasses` axiom under the `logical-definition-view-relation`
/// rewrite — see the call site in `save`. Returns the axiom unchanged when it does
/// not have exactly one named-class operand.
fn rewrite_logical_definition_view(
    ac: &horned_owl::model::AnnotatedComponent<RcStr>,
) -> horned_owl::model::AnnotatedComponent<RcStr> {
    use horned_owl::model::EquivalentClasses;
    let Component::EquivalentClasses(eq) = &ac.component else { return ac.clone() };
    let mut named = 0usize;
    let mut xs: Vec<CE<RcStr>> = Vec::new();
    for x in &eq.0 {
        match x {
            CE::Class(_) => {
                named += 1;
                xs.push(x.clone());
            }
            // The property is only CHECKED against the declared view relation (a
            // mismatch is logged, not acted on), so unwrap whatever it is.
            CE::ObjectSomeValuesFrom { bce, .. } => xs.push((**bce).clone()),
            // Anything else is logged as unexpected and DROPPED, not carried over.
            _ => {}
        }
    }
    if named != 1 {
        return ac.clone();
    }
    // The operands are collected into a set, so equal ones collapse.
    let mut deduped: Vec<CE<RcStr>> = Vec::new();
    for x in xs {
        if !deduped.contains(&x) {
            deduped.push(x);
        }
    }
    // The rewritten axiom is rebuilt with its operands sorted, and the FIRST
    // operand becomes the frame subject, so for two named classes the clause
    // lands on the smaller IRI — `equivalent_to: NBO:0001786` belongs in the
    // NBO:0000313 frame, not the other way round.
    deduped.sort_by(crate::io::owlfunc::cmp_ce);
    horned_owl::model::AnnotatedComponent {
        component: Component::EquivalentClasses(EquivalentClasses(deduped)),
        ann: ac.ann.clone(),
    }
}

/// The token a `property_value:` literal writes. A document written under the
/// OWL API 4.5.6 profile ([`crate::model::Model::owlapi_456`]) quotes a
/// literal only when it must — a value with no space that carries a `:` is
/// written bare, verbatim, where no character of it ends the value or the line
/// ([`Behaviour::OboLinesBreak`]). Every other document quotes every literal.
fn pv_literal_token(val: &str, owlapi_456: bool) -> String {
    let ends_a_value = |c: char| c.is_whitespace() || "\"{}!\\".contains(c);
    let stands_bare = Behaviour::OboLinesBreak.is_reproduced() || !val.contains(ends_a_value);
    if owlapi_456 && !val.contains(' ') && val.contains(':') && stands_bare {
        val.to_string()
    } else {
        format!("\"{}\"", escape(val))
    }
}

/// The token an id is as the value of a `property_value:`. A document written
/// under the OWL API 4.5.6 profile quotes one with a space in it or no `:`, as
/// it quotes a literal.
fn pv_id_token(id: &str, owlapi_456: bool) -> String {
    if owlapi_456 {
        pv_literal_token(id, true)
    } else {
        id.to_string()
    }
}

thread_local! {
    /// [`Model::owlapi_456`](crate::model::Model::owlapi_456) of the document
    /// being written, for the escapes: that profile leaves a `}` in a value and
    /// a `[` in a list of xrefs as they are.
    static FEWER_ESCAPES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A frame may carry at most one of its single-valued tags: a term with two
/// definitions cannot be written as OBO, nor a [Typedef] (each frame is paired
/// with whether it is one) with two domains. The document is refused before a
/// line of it is written.
/// Clauses that come out identical are one clause: a label stated plain, as an
/// `xsd:string` and with a language tag is one `name:`.
fn check_frame_structure<'a>(frames: impl Iterator<Item = (&'a str, &'a SubjData, Stanza2)>) -> Result<()> {
    fn distinct<'b, T: PartialEq + 'b>(items: impl Iterator<Item = T>) -> usize {
        let mut seen: Vec<T> = Vec::new();
        for item in items {
            if !seen.contains(&item) {
                seen.push(item);
            }
        }
        seen.len()
    }
    for (subj, sd, kind) in frames {
        let typedef = matches!(kind, Stanza2::ObjectProperty | Stanza2::AnnotationProperty);
        let tag_values = |tag: &'static str| sd.tag_values.iter().filter(move |(t, _, _)| t == tag).map(|(_, v, a)| (v, a));
        // A characteristic is one clause per axiom, plus one for an annotation
        // stating it.
        let characteristic = |tag: &str| {
            let stated = if tag == "is_transitive" {
                sd.transitive_anno.is_some()
            } else {
                sd.bool_tags.contains_key(tag)
            };
            sd.characteristics.get(tag).map_or(0, Vec::len) + usize::from(stated)
        };
        let id = sd.id.as_deref().unwrap_or(subj);
        let typedef_counts = [
            ("domain", distinct(sd.domain.iter().map(|(v, a, _)| (v, a)).chain(tag_values("domain")))),
            ("range", distinct(sd.range.iter().map(|(v, a, _)| (v, a)).chain(tag_values("range")))),
        ];
        if let Some((tag, _)) = typedef_counts.iter().find(|(_, n)| typedef && *n > 1) {
            anyhow::bail!(
                "OBO STRUCTURE ERROR Ontology does not conform to OBO structure rules:\n\
                 multiple {tag} tags not allowed. in frame: {id}"
            );
        }
        // An intersection is two or more `intersection_of:` clauses; one alone
        // states nothing a reader can take back.
        if sd.intersection_of.len() + tag_values("intersection_of").count() == 1 {
            anyhow::bail!(
                "OBO STRUCTURE ERROR Ontology does not conform to OBO structure rules:\n\
                 single intersection_of tags are not allowed in frame: {id}"
            );
        }
        let counts = [
            ("name", distinct(sd.name.iter().chain(&sd.extra_names).filter(|(t, _)| !t.is_empty()))),
            ("def", distinct(sd.defs.iter().map(|(t, a, _)| (t, a)))),
            ("comment", distinct(sd.comments.iter().map(|(t, a, _)| (t, a)))),
            ("is_reflexive", characteristic("is_reflexive")),
            ("is_symmetric", characteristic("is_symmetric")),
            ("is_transitive", characteristic("is_transitive")),
            ("is_functional", characteristic("is_functional")),
            ("is_inverse_functional", characteristic("is_inverse_functional")),
            ("created_by", distinct(sd.created_by.iter().map(|(v, a, _)| (v, a)))),
            ("creation_date", distinct(sd.creation_date.iter().map(|(v, a, _)| (v, a)))),
        ];
        if let Some((tag, _)) = counts.iter().find(|(_, n)| *n > 1) {
            anyhow::bail!(
                "OBO STRUCTURE ERROR Ontology does not conform to OBO structure rules:\n\
                 multiple {tag} tags not allowed. in frame: {id}"
            );
        }
    }
    Ok(())
}

/// The faults by which a statement of the ontology is lost, or said in part: where a run
/// reproduces every one, what the lines leave is not looked for.
const LOSSES: &[Behaviour] = &[
    Behaviour::OboLosesWhatHasNoFrame,
    Behaviour::OboLosesUnnamedValues,
    Behaviour::OboLosesAnnotationsOfAnnotations,
    Behaviour::OboLosesLanguages,
    Behaviour::OboAddressesBecomeTexts,
    Behaviour::OboDropsValues,
    Behaviour::OboLosesDeclared,
];

/// The fault by which an axiom that no line says in full is lost. `framed` says of an IRI
/// whether it has a frame.
fn lost_by(ac: &Axiom, framed: &dyn Fn(&str) -> bool) -> Behaviour {
    let nested = |a: &Annotation<RcStr>| !a.ann.is_empty();
    let has_language = |av: &AnnotationValue<RcStr>| matches!(av, AnnotationValue::Literal(Literal::Language { .. }));
    let (subject, value, own) = match &ac.component {
        Component::AnnotationAssertion(aa) => (Some(&aa.subject), Some(&aa.ann.av), aa.ann.ann.iter()),
        // Its annotations are those of a statement.
        Component::OntologyAnnotation(oa) => (None, Some(&oa.0.av), oa.0.ann.iter()),
        c if crate::io::entities::declaration(c).is_some() => return Behaviour::OboLosesDeclared,
        _ => (None, None, Default::default()),
    };
    let annotations: Vec<&Annotation<RcStr>> = own.chain(&ac.ann).collect();
    let mut values = value.into_iter().chain(annotations.iter().map(|a| &a.av));
    match subject {
        Some(AnnotationSubject::AnonymousIndividual(_)) => return Behaviour::OboLosesWhatHasNoFrame,
        Some(AnnotationSubject::IRI(iri)) if !framed(iri) => return Behaviour::OboLosesWhatHasNoFrame,
        _ => {}
    }
    match value {
        Some(AnnotationValue::AnonymousIndividual(_)) => Behaviour::OboLosesUnnamedValues,
        _ if annotations.iter().any(|a| nested(a)) => Behaviour::OboLosesAnnotationsOfAnnotations,
        _ if values.clone().any(has_language) => Behaviour::OboLosesLanguages,
        _ if values.any(|av| matches!(av, AnnotationValue::IRI(_))) => Behaviour::OboAddressesBecomeTexts,
        _ => Behaviour::OboDropsValues,
    }
}

/// The tags whose value is an id, and so one word.
const ID_TAGS: &[&str] = &[
    "replaced_by", "consider", "alt_id", "subset", "namespace", "creation_date", "disjoint_over", "is_a", "union_of",
    "equivalent_to", "disjoint_from", "domain", "range", "inverse_of", "transitive_over",
];

/// The annotations that no line can say: one of an address that no name of the document is
/// read as ([`Ctx::address`]), such as `mailto:a@b.org`, and one whose value is more than the
/// word its line has.
fn without_a_line<'a>(ctx: &Ctx, model: &'a Model) -> Vec<&'a Axiom> {
    let (addresses, words) =
        (!Behaviour::OboIdsLoseTheAddress.is_reproduced(), !Behaviour::OboLinesBreak.is_reproduced());
    let named = |iri: &str| ctx.address(&ctx.id(iri)).as_deref() == Some(iri);
    let nameless: HashSet<&str> = model
        .ont
        .iter()
        .filter(|_| addresses)
        .filter_map(|ac| crate::io::entities::declaration(&ac.component))
        .map(|(_, iri)| iri)
        .filter(|iri| !named(iri))
        .collect();
    let has_no_line = |ac: &&Axiom| match &ac.component {
        Component::AnnotationAssertion(aa) => {
            let property = aa.ann.ap.0.as_ref();
            let of_nameless = matches!(&aa.subject, AnnotationSubject::IRI(iri) if nameless.contains(iri.as_ref()));
            of_nameless
                || match &aa.ann.av {
                    AnnotationValue::IRI(iri) => addresses && !named(iri),
                    AnnotationValue::Literal(l) => {
                        words
                            && frame_tag(ctx, property).is_some_and(|tag| ID_TAGS.contains(&tag))
                            && l.literal().trim().contains(char::is_whitespace)
                    }
                    AnnotationValue::AnonymousIndividual(_) => false,
                }
        }
        Component::OntologyAnnotation(oa) => {
            matches!(&oa.0.av, AnnotationValue::IRI(iri) if addresses && annotation_tag(&oa.0.ap.0).is_none() && !named(iri))
        }
        _ if nameless.is_empty() => false,
        c => match crate::io::entities::declaration(c) {
            Some((_, iri)) => nameless.contains(iri),
            None => {
                let signature = crate::io::entities::axiom_signature(model, ac);
                signature.iter().any(|(_, iri)| nameless.contains(iri.as_str()))
            }
        },
    };
    let mut without: Vec<&Axiom> = model.ont.iter().filter(has_no_line).collect();
    if addresses {
        without.extend(misleading_references(ctx, model));
    }
    without
}

/// The cross-references of relations by which the reader would take a relation for another
/// one: `xref: RO:0000057` makes a relation that one, and any makes one of a bare name what
/// it names ([`property_iri`]).
fn misleading_references<'a>(ctx: &Ctx, model: &'a Model) -> Vec<&'a Axiom> {
    let mut references: BTreeMap<&str, Vec<(&str, &Axiom)>> = BTreeMap::new();
    for ac in model.ont.iter() {
        match &ac.component {
            Component::DeclareObjectProperty(p) => _ = references.entry(p.0 .0.as_ref()).or_default(),
            Component::DeclareAnnotationProperty(p) if ctx.metadata_tags.contains(p.0 .0.as_ref()) => {
                _ = references.entry(p.0 .0.as_ref()).or_default()
            }
            _ => {}
        }
    }
    for ac in model.ont.iter() {
        let Component::AnnotationAssertion(aa) = &ac.component else { continue };
        let (AnnotationSubject::IRI(subject), Some("hasDbXref")) = (&aa.subject, aa.ann.ap.0.strip_prefix(OIO)) else { continue };
        let xref = match &aa.ann.av {
            AnnotationValue::Literal(l) => l.literal().as_str(),
            AnnotationValue::IRI(i) => i.as_ref(),
            AnnotationValue::AnonymousIndividual(_) => continue,
        };
        if let Some(of_it) = references.get_mut(subject.as_ref()) {
            of_it.push((xref_id_desc(xref.trim()).0, ac));
        }
    }
    let is_ro = |xref: &str| xref == "RO" || xref.starts_with("RO:");
    let mut misleading: Vec<&Axiom> = Vec::new();
    for (relation, mut xrefs) in references {
        xrefs.sort_by_key(|(xref, _)| fold(xref));
        let id = ctx.property_id(relation);
        let bare = !id.contains(':');
        let names: Vec<&str> = xrefs.iter().map(|(xref, _)| *xref).collect();
        let read = match names.iter().find(|xref| is_ro(xref)) {
            _ if bare => ctx.stands_for(&id, &names),
            Some(ro) => ctx.address(ro),
            None => Some(relation.to_string()),
        };
        if read.as_deref() != Some(relation) {
            misleading.extend(xrefs.iter().filter(|(xref, _)| bare || is_ro(xref)).map(|(_, ac)| *ac));
        }
    }
    misleading
}

/// The definitions of a class beside the one its lines state: a frame states one
/// intersection and one union, and the first of each kind is that one.
fn beside_another_definition<'a>(model: &'a Model, view: Option<&AnnotationValue<RcStr>>) -> Vec<&'a Axiom> {
    let order = model.natural_order();
    let mut of_class: BTreeMap<(String, bool), Vec<&Axiom>> = BTreeMap::new();
    for ac in model.ont.iter() {
        let Component::EquivalentClasses(_) = &ac.component else { continue };
        let stated = if view.is_some() { rewrite_logical_definition_view(ac) } else { ac.clone() };
        let Component::EquivalentClasses(eq) = &stated.component else { continue };
        if ec_untranslatable(&eq.0, order) {
            continue;
        }
        let class = eq.0.iter().find_map(|m| match m {
            CE::Class(c) => Some(c.0.to_string()),
            _ => None,
        });
        let union = eq.0.iter().any(|m| matches!(m, CE::ObjectUnionOf(_)));
        if let Some(class) = class.filter(|_| union || eq.0.iter().any(|m| matches!(m, CE::ObjectIntersectionOf(_)))) {
            of_class.entry((class, union)).or_default().push(ac);
        }
    }
    let beside = of_class.into_values().filter(|definitions| definitions.len() > 1).flat_map(|mut definitions| {
        definitions.sort();
        definitions.split_off(1)
    });
    beside.collect()
}

/// Write `model` as an OBO document.
///
/// What the lines of the document do not say goes into its `owl-axioms:`, so that reading
/// it gives the ontology back; the reader tells what that is ([`said`]). An axiom that has a
/// line which says something else is given none.
pub fn save<W: Write>(model: &Model, writer: &mut W) -> Result<()> {
    FEWER_ESCAPES.set(model.owlapi_456);
    let ctx = Ctx::new(model);
    let view = view_relation(model);
    let mut in_header: Vec<&Axiom> = Vec::new();
    if !Behaviour::OboRunsDefinitionsTogether.is_reproduced() {
        in_header.extend(beside_another_definition(model, view));
    }
    if let Some(relation) = view.filter(|_| !Behaviour::OboViewTakesEveryDefinition.is_reproduced()) {
        in_header.extend(model.ont.iter().filter(|ac| !is_by_the_view_relation(&ctx, relation, ac)));
    }
    let known: HashSet<*const Axiom> = in_header.iter().map(|ac| *ac as *const Axiom).collect();
    in_header.extend(without_a_line(&ctx, model).into_iter().filter(|ac| !known.contains(&(*ac as *const Axiom))));
    let mut no_lines: HashSet<*const Axiom> = in_header.iter().map(|ac| *ac as *const Axiom).collect();
    let mut only_declared: HashSet<&str> = HashSet::new();
    let mut document = render(model, &ctx, &no_lines, &only_declared)?;
    let without_line = collect_untranslatable(&ctx, model, &document.merged);
    in_header.extend(without_line.into_iter().filter(|ac| !no_lines.contains(&(*ac as *const Axiom))));
    if model.owlapi_456 {
        in_header.extend(conflicting_ids(&ctx, model));
    }
    let stated = in_header.len();
    while !LOSSES.iter().all(|fault| fault.is_reproduced()) {
        in_header.truncate(stated);
        let mut header: Vec<u8> = Vec::new();
        document.write_header(&mut header)?;
        let (lines, _) =
            read((&header[..]).chain(&document.body[..]), true).context("what the document's lines say cannot be read back")?;
        let left = said::left_by(model, lines, &in_header, &|name| ctx.address(name).or_else(|| document.address(name)));
        let framed = |iri: &str| document.framed.contains(iri);
        let is_lost = |ac: &&Axiom| !lost_by(ac, &framed).is_reproduced();
        let before = no_lines.len() + only_declared.len();
        // What is declared and nothing more has a frame, where it is a thing of a frame.
        only_declared.extend(left.unsaid.iter().filter(|ac| is_lost(ac)).filter_map(|ac| match &ac.component {
            Component::DeclareClass(c) => Some(c.0 .0.as_ref()),
            Component::DeclareObjectProperty(p) => Some(p.0 .0.as_ref()),
            Component::DeclareNamedIndividual(i) if writes_instances() => Some(i.0 .0.as_ref()),
            _ => None,
        }));
        if !left.made_up.is_empty() {
            no_lines.extend(left.unsaid_at_all.iter().filter(|ac| is_lost(ac)).map(|ac| *ac as *const Axiom));
        }
        in_header.extend(left.unsaid.iter().filter(|ac| is_lost(ac)));
        in_header.extend(left.said_twice);
        if no_lines.len() + only_declared.len() == before {
            if left.with_returns > 0 {
                eprintln!(
                    "warning: OBO has no way to write a carriage return: {} statements have a line break in its place",
                    left.with_returns
                );
            }
            for ac in &left.made_up {
                let said = crate::io::owlfunc::render_component_line(ac);
                eprintln!("warning: the OBO file says what the ontology does not: {said}");
            }
            break;
        }
        document = render(model, &ctx, &no_lines, &only_declared)?;
    }
    // The `owl-axioms:` clause — OWL functional syntax carrying the axioms OBO has
    // no tag for, escaped as an unquoted value (a tab stays as it is).
    // `--clean-obo drop-untranslatable-axioms` leaves the clause out (see
    // `Model::obo_drop_untranslatable`).
    if !model.obo_drop_untranslatable {
        // A definition in the clause is under the view relation as an
        // `intersection_of:` is, so it is written without it.
        let mut rewritten: Vec<Axiom> = Vec::new();
        if let Some(relation) = view {
            for ac in &in_header {
                match Behaviour::OboViewTakesEveryDefinition.is_reproduced() || is_by_the_view_relation(&ctx, relation, ac) {
                    true => rewritten.push(rewrite_logical_definition_view(ac)),
                    false => rewritten.extend(in_two_axioms(ac)),
                }
            }
            in_header = rewritten.iter().collect();
        }
        // Functional syntax states no axiom with a language that is none, such as `25 °c`.
        let before = in_header.len();
        if !Behaviour::OboLosesLanguages.is_reproduced() {
            in_header.retain(|ac| !crate::strings::has_no_such_language(ac));
        }
        if in_header.len() < before {
            eprintln!(
                "warning: {} statements have a text in a language whose name is none: the OBO file has the text alone",
                before - in_header.len()
            );
        }
        let labels = (model.obo_axioms_labelled && !in_header.is_empty()).then(|| crate::io::comment_labels(model));
        if let Some(block) = crate::io::owlfunc::render_owl_axioms(&in_header, model, labels.as_ref())? {
            document.header.push(HeaderClause::new("owl-axioms", &block, None, escape_name(&block)));
        }
    }
    document.write_header(writer)?;
    writer.write_all(&document.body)?;
    Ok(())
}

/// An OBO document, but for what its `owl-axioms:` line is to say.
struct Rendered {
    header: Vec<HeaderClause>,
    /// The frames.
    body: Vec<u8>,
    merged: BTreeMap<String, MergedTerm>,
    /// The IRIs of the frames.
    framed: HashSet<String>,
    /// The IRI of each relation that has its shorthand for its id, by the shorthand.
    shorthands: HashMap<String, String>,
}

impl Rendered {
    /// The IRI that the name of a relation stands for.
    fn address(&self, name: &str) -> Option<String> {
        self.shorthands.get(name).cloned()
    }

    fn write_header<W: Write>(&self, writer: &mut W) -> Result<()> {
        let header = &self.header;
        // `format-version` is always 1.2, the version of the document this writer
        // produces, whatever `oboInOwl:hasOBOFormatVersion` the model carries: a 1.4
        // source written back out says 1.2 like every other OBO file.
        writeln!(writer, "format-version: 1.2")?;
        for tag in header_tag_order(header) {
            if tag == "format-version" {
                continue;
            }
            let mut clauses: Vec<&HeaderClause> = header.iter().filter(|c| c.tag == tag).collect();
            clauses.sort_by(|a, b| {
                clause_value_cmp(&a.key.0, &b.key.0).then_with(|| match (&a.key.1, &b.key.1) {
                    (Some(x), Some(y)) => clause_value_cmp(x, y),
                    (x, y) => x.is_some().cmp(&y.is_some()),
                })
            });
            for clause in clauses {
                if let Some(text) = &clause.text {
                    writeln!(writer, "{tag}: {text}")?;
                }
            }
        }
        writeln!(writer)?;
        Ok(())
    }
}

/// The document of `model`, in which no line says one of the axioms `no_lines`, and each of
/// `only_declared` has a frame.
fn render(
    model: &Model,
    ctx: &Ctx,
    no_lines: &HashSet<*const Axiom>,
    only_declared: &HashSet<&str>,
) -> Result<Rendered> {
    let refuses_inverses = Behaviour::OboRefusesInverses.is_reproduced();
    if let Some(ac) = model.ont.iter().find(|ac| refuses_inverses && relates_through_an_inverse(&ac.component)) {
        anyhow::bail!(
            "the ontology cannot be saved in OBO format: {} relates its class through an inverse \
             property, which a `relationship:` clause has no relation id for",
            crate::io::owlfunc::render_component_line(ac)
        );
    }
    if let Some(ac) = model.ont.iter().find(|ac| {
        refuses_inverses
            && matches!(&ac.component, Component::ObjectPropertyRange(r) if matches!(r.ope, OPE::InverseObjectProperty(_)))
    }) {
        anyhow::bail!(
            "the ontology cannot be saved in OBO format: {} states the range of an inverse \
             property, which no [Typedef] stands for",
            crate::io::owlfunc::render_component_line(ac)
        );
    }
    let mut classes: BTreeSet<String> = BTreeSet::new();
    let mut obj_props: BTreeSet<String> = BTreeSet::new();
    let mut ann_props: BTreeSet<String> = BTreeSet::new();
    let mut individuals: BTreeSet<String> = BTreeSet::new();
    let mut data: BTreeMap<String, SubjData> = BTreeMap::new();
    let mut property_axioms: BTreeMap<String, SubjData> = BTreeMap::new();
    let mut ont_iri: Option<String> = None;
    let mut ont_version_iri: Option<String> = None;
    let mut header_anns: Vec<(Annotation<RcStr>, BTreeSet<Annotation<RcStr>>)> = Vec::new();
    let mut imports: Vec<String> = Vec::new();

    // Per-subject count of annotation-assertion axioms. A subject's assertions sit
    // in a hash table whose size — hence its bucket order — is fixed by this count,
    // and that order is what breaks ties between clauses of equal value (see
    // `owlapi_aa_bucket`).
    let mut aa_counts: HashMap<String, usize> = HashMap::new();
    // Every `SubClassOf` axiom sits in one ontology-wide hash table; its size (from
    // this total) fixes the bucket order that breaks `is_a:`/`relationship:` clause
    // ties (see `crate::owlapi_hash::axiom_hash`).
    let mut subclass_count: usize = 0;
    // So does each kind of property axiom a [Typedef] writes a clause for, by the
    // tag that clause is written as.
    let mut property_counts: HashMap<&'static str, usize> = HashMap::new();
    // Axioms are consumed one type at a time out of a per-type hash table, so
    // EquivalentClasses axioms arrive in hash-bucket order — which decides which
    // definition reaches a frame FIRST, and therefore whether a later one with an
    // unspellable operand is dropped whole or merely trimmed (see the
    // `ObjectIntersectionOf` arm of `record_ac`). Hold them back and replay them in
    // that order.
    let mut equivs: Vec<&horned_owl::model::AnnotatedComponent<RcStr>> = Vec::new();
    let translated = translated_subjects(model);
    let described = header_described(model);
    for ac in model.ont.iter() {
        let untranslated = match &ac.component {
            Component::AnnotationAssertion(aa) => match &aa.subject {
                AnnotationSubject::IRI(s) => {
                    !translated.contains(s.as_ref()) && !described.contains(s.as_ref())
                }
                _ => true,
            },
            _ => false,
        };
        let without_line = !no_lines.is_empty() && no_lines.contains(&(ac as *const Axiom));
        if without_line {
        } else if matches!(ac.component, Component::EquivalentClasses(_)) {
            equivs.push(ac);
        } else if !untranslated {
            record_ac(ac, ctx, &mut classes, &mut obj_props, &mut ann_props, &mut individuals, &mut data, &mut property_axioms, &mut ont_iri, &mut ont_version_iri, &mut header_anns, &mut imports);
        }
        match &ac.component {
            Component::AnnotationAssertion(aa) => {
                if let AnnotationSubject::IRI(subj) = &aa.subject {
                    *aa_counts.entry(subj.as_ref().to_string()).or_insert(0) += 1;
                }
            }
            Component::SubClassOf(_) => subclass_count += 1,
            c => {
                if let Some(tag) = clause_kind(c) {
                    *property_counts.entry(tag).or_insert(0) += 1;
                }
            }
        }
    }
    // When the ontology declares `logical-definition-view-relation`, EVERY
    // EquivalentClasses axiom is rewritten before translation — each
    // `ObjectSomeValuesFrom(p, filler)` operand is replaced by its FILLER, any other
    // anonymous operand is dropped, and the rewrite applies only when exactly one
    // operand is a named class. HPO declares the view relation `has_part`, so
    // `HP:0000002 ≡ has_part some (PATO:0000119 and inheres_in some
    // UBERON:0000468 and …)` becomes `HP:0000002 ≡ (PATO:0000119 and …)` and yields
    // three `intersection_of:` lines; without the rewrite the equivalence is a bare
    // someValuesFrom and no clause comes out of it at all — 12,806 missing lines in
    // `hp-base.obo`.
    //
    // The rewrite precedes the read of the EquivalentClasses axiom set, so the
    // hash-bucket order below is over the REWRITTEN axioms.
    let rewritten: Vec<horned_owl::model::AnnotatedComponent<RcStr>> =
        if let Some(relation) = view_relation(model) {
            if Behaviour::OboViewTakesEveryDefinition.is_reproduced() {
                report_definitions_outside_the_view(ctx, relation, &equivs);
            }
            equivs.iter().map(|ac| rewrite_logical_definition_view(ac)).collect()
        } else {
            Vec::new()
        };
    let equivs: Vec<&horned_owl::model::AnnotatedComponent<RcStr>> =
        if rewritten.is_empty() { equivs } else { rewritten.iter().collect() };
    {
        let eq_cap = owlapi_set_cap(equivs.len());
        let mut keyed: Vec<(usize, usize, &horned_owl::model::AnnotatedComponent<RcStr>)> = equivs
            .iter()
            .enumerate()
            .map(|(i, ac)| {
                let Component::EquivalentClasses(eq) = &ac.component else { unreachable!() };
                let h = crate::owlapi_hash::equivalent_classes_hash(&eq.0, &ac.ann, ctx.order) as u32;
                let spread = h ^ (h >> 16);
                ((spread as usize) & (eq_cap - 1), i, *ac)
            })
            .collect();
        keyed.sort_by_key(|(b, i, _)| (*b, *i));
        for (_, _, ac) in keyed {
            record_ac(ac, ctx, &mut classes, &mut obj_props, &mut ann_props, &mut individuals, &mut data, &mut property_axioms, &mut ont_iri, &mut ont_version_iri, &mut header_anns, &mut imports);
        }
    }
    let merged = merged_terms(ctx, model);
    let mut frames = Frames::default();
    for property in obj_props.iter().chain(&ann_props) {
        let axioms = property_axioms.remove(property).unwrap_or_default();
        if merged.contains_key(property) && obj_props.contains(property) {
            frames.typedefs.insert(property.clone(), axioms);
        } else if classes.contains(property) {
            if !frames.typedefs.contains_key(property) {
                let mut own = data.get(property).map(SubjData::without_class_axioms).unwrap_or_default();
                own.add_property_axioms(axioms);
                frames.typedefs.insert(property.clone(), own);
            }
        } else if axioms.framed {
            data.entry(property.clone()).or_default().add_property_axioms(axioms);
        }
    }
    for iri in only_declared {
        data.entry(iri.to_string()).or_default().framed = true;
    }
    // A declared class or object property with annotation assertions has a frame
    // whatever its assertions come to: one whose value is an anonymous
    // individual, say, writes no clause. A merged one has those of its axioms.
    for subject in translated.iter().filter(|s| aa_counts.contains_key(*s) && !merged.contains_key(*s)) {
        if classes.contains(subject) {
            data.entry(subject.clone()).or_default().framed = true;
        }
        if obj_props.contains(subject) {
            match frames.typedefs.get_mut(subject) {
                Some(own) => own.framed = true,
                None => data.entry(subject.clone()).or_default().framed = true,
            }
        }
    }
    fold_merged_terms(ctx, &merged, &classes, &obj_props, &individuals, &mut data, &mut frames);
    let subclass_cap = owlapi_set_cap(subclass_count);
    let property_caps: HashMap<&'static str, usize> =
        property_counts.into_iter().map(|(tag, n)| (tag, owlapi_set_cap(n))).collect();
    AA_ALL_CAP.with(|c| c.set(owlapi_set_cap(aa_counts.values().sum())));
    // The header's clauses as the ontology adds them: its imports, its id and
    // version, then its annotations in the ontology's order — by property, then
    // value — which is the order that settles where two tags of one rank fall.
    let mut header: Vec<HeaderClause> = Vec::new();
    for imp in &imports {
        header.push(HeaderClause::new("import", imp, None, escape_name(imp)));
    }
    {
        // An ANONYMOUS ontology still has the tag, with an empty value: the
        // fourteen `*-minimal.obo` subsets are written from ontologies that carry
        // no IRI, and each has a bare `ontology: ` line.
        let short = ont_iri.as_deref().map(ontology_tag).unwrap_or_default();
        // The reader calls an ontology that states no name `TEMP`.
        let unnamed = short == NO_ONTOLOGY && !Behaviour::OboIdsLoseTheAddress.is_reproduced();
        if !unnamed {
            header.push(HeaderClause::new("ontology", &short, None, escape_name(&short)));
        }
    }
    if let Some(dv) = data_version_tag(ont_iri.as_deref(), ont_version_iri.as_deref()) {
        header.push(HeaderClause::new("data-version", &dv, None, escape_name(&dv)));
    }
    header_anns.sort_by(|(a, _), (b, _)| {
        crate::owlapi_hash::iri_cmp(a.ap.0.as_ref(), b.ap.0.as_ref())
            .then_with(|| a.av.cmp(&b.av))
    });
    // A tag's clause equal to one the header already holds is not added again; a
    // `property_value:` is.
    for (ann, quals) in &header_anns {
        let Some(clause) = header_annotation_clause(ctx, ann, quals, model.owlapi_456) else { continue };
        let held = |c: &HeaderClause| c.tag == clause.tag && c.key == clause.key && c.text == clause.text;
        if clause.tag == "property_value" || !header.iter().any(held) {
            header.push(clause);
        }
    }

    // The label of every subject that has one, keyed by the *rendered* OBO id, so
    // referring clauses can carry the trailing `! label` comment. A property
    // written under its relation shorthand is included: it IS labelled in *value*
    // position (`inverse_of: has_participant ! has participant`, a [Typedef]'s
    // `is_a: transitively_anteriorly_connected_to ! transitively anteriorly
    // connected to`) and unlabelled only as the head of a `RELATION FILLER` clause,
    // which `label_comment_pred` takes care of.
    // A `! label` comment resolves from class and property labels only — never a
    // NamedIndividual's. So a relationship whose value is an individual (uberon's
    // `dc-contributor <ORCID>`, a labelled `owl:NamedIndividual`) gets no comment,
    // while one whose value is a labelled class (CL's `RO:0002292 <ncbigene IRI>`,
    // "expresses LHX6") does. Keep only class/property labels here so
    // `label_comment` naturally omits the individual ones.
    //
    // Two entities can have one id: a relation with a shorthand, and one whose IRI ends in
    // `#` and that name. The first of them names it, a class before an object property, an
    // object property before an annotation property, and of one kind by IRI.
    //
    // A frame names its id even where it has no name: a [Term] of the id `RO:0000050` that is
    // only an `alt_id:` line leaves a reference to that id without one, though a property of
    // the id has a label.
    let has_frame = |sd: &SubjData| has_content(sd) || sd.framed;
    let mut terms: Vec<FrameOf> = Vec::new();
    for class in &classes {
        if let Some(sd) = frames.of(class, Stanza2::Term, &data).filter(|sd| has_frame(sd)) {
            terms.push((ctx.id(class), class, Stanza2::Term, sd));
        }
    }
    terms.extend(frames.terms_by_id.iter().map(|(id, sd)| (id.clone(), id.as_str(), Stanza2::Term, sd)));
    terms.sort_by(|a, b| a.0.cmp(&b.0));
    let term_ids: HashSet<&str> = terms.iter().map(|(id, ..)| id.as_str()).collect();
    let mut labels: HashMap<String, String> = HashMap::new();
    for (kind, of_kind) in [&classes, &obj_props, &ann_props].into_iter().enumerate() {
        let mut named: Vec<(&String, &SubjData)> =
            data.iter().filter(|(iri, sd)| sd.name.is_some() && of_kind.contains(*iri) && !merged.contains_key(*iri)).collect();
        named.sort_by(|(a, _), (b, _)| crate::owlapi_hash::iri_cmp(a, b));
        for (iri, sd) in named {
            // The `! label` comment is the `rdfs:label` whose annotation-assertion
            // axiom lands in the minimum hash bucket — the table sized to the
            // subject's total annotation-assertion count. That picks OBI:0000295
            // ("is specified input of"), PR:000003918 ("serum albumin"), part_of
            // and the GSSO multilingual labels.
            if let Some(name) = pick_comment_name(ctx, iri, sd) {
                let id = if kind == 0 { ctx.id(iri) } else { ctx.property_id(iri) };
                if kind == 0 || !term_ids.contains(id.as_str()) {
                    labels.entry(id).or_insert(name);
                }
            }
        }
    }
    // An id no frame of the document names — that of an entity an import
    // labels, or of an individual — is commented with the name the ontologies
    // give the entity it stands for, while the document imports any and has
    // their labels. A cleaned document is written from its own frames and names
    // nothing else. The ids are only compared, so they use none of the document's
    // prefixes.
    let importing = model.ont.iter().any(|ac| matches!(ac.component, horned_owl::model::Component::Import(_)));
    if let Some(closure) = model.imports_closure.as_ref().filter(|closure| importing && !model.obo_cleaned && !closure.labels.is_empty()) {
        let used = ctx.used.borrow().clone();
        for (iri, name) in closure.names(&crate::cmd::banner_doc_of(model, true)) {
            let property = obj_props.contains(&iri) || ann_props.contains(&iri);
            let mut ids = vec![ctx.id(&iri)];
            if property && ctx.shorthands.contains_key(&iri) {
                ids.push(ctx.property_id(&iri));
            }
            // An id under a prefix of the document's own stands for the OBO IRI
            // that a reader of the id alone takes it for, and one with no
            // prefix, a relation's shorthand, for what its frame's `xref:` says.
            for id in ids {
                let stands_for = match id.contains(':') {
                    true => Some(id.as_str()),
                    false => data.get(&iri).filter(|_| property).and_then(|sd| expanded_shorthand(&id, sd)),
                };
                if stands_for.is_some_and(|id| vocabulary_iri(id).unwrap_or_else(|| expand_obo_id(id)) == iri) {
                    labels.entry(id).or_insert_with(|| name.clone());
                }
            }
        }
        *ctx.used.borrow_mut() = used;
    }

    // Nor has a frame named a merged term, or a property whose id is a nameless [Term]'s.
    if importing && !model.obo_cleaned {
        for iri in merged.keys().chain(obj_props.iter().filter(|p| !term_ids.is_empty() && term_ids.contains(ctx.id(p).as_str()))) {
            if let Some(name) = data.get(iri).filter(|sd| sd.name.is_some()).and_then(|sd| pick_comment_name(ctx, iri, sd)) {
                labels.entry(ctx.id(iri)).or_insert(name);
            }
        }
    }

    // A label is a remark at the end of a line, and has to end where the line does.
    if !Behaviour::OboLinesBreak.is_reproduced() {
        for label in labels.values_mut().filter(|label| label.contains(['\n', '\r'])) {
            *label = label.split(['\n', '\r']).map(str::trim).collect::<Vec<_>>().join(" ");
        }
    }

    // The body is buffered because the header's `idspace:` lines can only be
    // known once every clause has been rendered (see `Ctx`), and the header is
    // written first.
    let mut body: Vec<u8> = Vec::new();

    // A class declared but with no stanza content (a bare reference, e.g. an
    // imported filler used in a relationship) gets no `[Term]` stanza — it is
    // re-declared from its references on reload, which is why a released `.obo` has
    // far fewer `[Term]` stanzas than declared classes. Emitting a stub stanza
    // would add a spurious `oboInOwl:id`.
    // Stanzas are ordered by their rendered id with a plain case-SENSITIVE
    // comparison — so every CURIE typedef (`BFO:0000066`, `RO:0000052`) precedes
    // every shorthand one (`aboral_to`, `part_of`), because an uppercase letter
    // sorts before a lowercase one. This is not the IRI order a `BTreeSet` gives
    // (`BFO_0000050` = part_of before `BFO_0000066`).
    let stanza = |out: &mut Vec<u8>, id: &str, iri: &str, kind: Stanza2, sd: &SubjData| {
        let cap = owlapi_set_cap(aa_counts.get(iri).copied().unwrap_or(0));
        write_stanza(out, ctx, &labels, id, iri, sd, kind, cap, subclass_cap, &property_caps)
    };
    for of_one_id in terms.chunk_by(|a, b| a.0 == b.0) {
        writeln!(body, "[Term]")?;
        write_frame(&mut body, of_one_id, &stanza)?;
        writeln!(body)?;
    }
    // Every `[Typedef]` — an object property with content, and an annotation
    // property explicitly tagged `is_metadata_tag` — belongs to ONE id-sorted run,
    // interleaved (`RO:0002131` between `CL:…` and `IAO:…`), not
    // object properties first and metadata tags appended. A bare-referenced object
    // property (a relationship predicate with no typedef content) is re-declared
    // from its use on reload, so it gets no stanza; likewise a subset or synonym
    // type that is not tagged, which is only a header `subsetdef:` or
    // `synonymtypedef:` line.
    let mut typedefs: Vec<FrameOf> = Vec::new();
    for prop in &obj_props {
        if let Some(sd) = frames.of(prop, Stanza2::ObjectProperty, &data).filter(|sd| has_frame(sd)) {
            typedefs.push((ctx.property_id(prop), prop, Stanza2::ObjectProperty, sd));
        }
    }
    typedefs.extend(frames.typedefs_by_id.iter().map(|(id, sd)| (id.clone(), id.as_str(), Stanza2::ObjectProperty, sd)));
    for prop in ann_props.difference(&obj_props) {
        let own = frames.of(prop, Stanza2::AnnotationProperty, &data);
        if let Some(sd) = own.filter(|s| s.is_metadata_tag || s.bool_tags.get("is_metadata_tag") == Some(&false)) {
            typedefs.push((ctx.property_id(prop), prop, Stanza2::AnnotationProperty, sd));
        }
    }
    typedefs.sort_by(|a, b| a.0.cmp(&b.0));
    for of_one_id in typedefs.chunk_by(|a, b| a.0 == b.0) {
        writeln!(body, "[Typedef]")?;
        write_frame(&mut body, of_one_id, &stanza)?;
        writeln!(body)?;
    }
    // Every named individual with content is an `[Instance]` frame, after the
    // `[Typedef]` run and in the same rendered-id order. An individual that is also
    // a class or a property keeps both frames, each written from its own content;
    // the annotations they share appear in both.
    let mut instance_order: Vec<(String, &String)> =
        individuals.iter().map(|i| (ctx.individual_id(i), i)).collect();
    instance_order.sort();
    let has_instance = |iri: &String, sd: &SubjData| instance_has_content(sd) || only_declared.contains(iri.as_str());
    for (id, individual) in instance_order {
        match data.get(individual) {
            Some(sd) if has_instance(individual, sd) => {
                writeln!(body, "[Instance]")?;
                stanza(&mut body, &id, individual, Stanza2::Instance, sd)?;
                writeln!(body)?;
            }
            _ => {}
        }
    }

    // `subsetdef:` / `synonymtypedef:` header lines (reconstructed from the
    // sub-property-of oboInOwl:SubsetProperty / SynonymTypeProperty axioms plus
    // the property's comment / label).
    // (id, description, the line's qualifier block)
    let mut subsetdefs: Vec<(String, String, String)> = Vec::new();
    let mut syntypedefs: Vec<(String, String, Option<String>, String)> = Vec::new();
    for (iri, sd) in &data {
        if sd.subset_property {
            let descr = sd.comments.first().map(|(t, ..)| t.clone()).unwrap_or_default();
            subsetdefs.push((ctx.property_id(iri), descr, clause_quals(ctx, &sd.header_def_anns)));
        } else if sd.synonymtype_property {
            let descr = sd.name.as_ref().map(|(t, _)| t.clone()).unwrap_or_default();
            syntypedefs.push((ctx.property_id(iri), descr, sd.synonym_scope.clone(), clause_quals(ctx, &sd.header_def_anns)));
        }
    }
    subsetdefs.sort_by_key(|(id, d, _)| (fold(id), d.clone()));
    subsetdefs.dedup();
    syntypedefs.sort_by_key(|(id, d, _, _)| (fold(id), d.clone()));
    syntypedefs.dedup();

    if model.obo_structure_check {
        for tag in ["ontology", "format-version", "date", "default-namespace", "saved-by", "auto-generated-by"] {
            if header.iter().filter(|c| c.tag == tag).count() > 1 {
                anyhow::bail!(
                    "OBO STRUCTURE ERROR Ontology does not conform to OBO structure rules:\n\
                     multiple {tag} tags not allowed. in frame: the header"
                );
            }
        }
        let kinds = [(&classes, Stanza2::Term), (&individuals, Stanza2::Instance), (&obj_props, Stanza2::ObjectProperty)];
        let checked = kinds
            .into_iter()
            .flat_map(|(iris, kind)| iris.iter().map(move |iri| (iri, kind)))
            .filter_map(|(iri, kind)| Some((iri.as_str(), frames.of(iri, kind, &data)?, kind)))
            // An annotation property has a frame only as a metadata tag.
            .chain(typedefs.iter().filter(|(_, _, k, _)| *k == Stanza2::AnnotationProperty).map(|(_, iri, k, sd)| (*iri, *sd, *k)));
        check_frame_structure(checked)?;
    }
    // The trailing space is deliberate: `idspace:` has an optional third
    // (quoted description) field, and its separator is always emitted.
    let used = ctx.used.borrow();
    // An OWL document that was read has an xmlns map (`rdf_prefixes`), however few
    // prefixes it declares; one that declares none beyond the built-in ones has
    // been scanned and found to list nothing, which is not the same as there
    // having been no document to scan.
    let scanned = !model.idspaces.is_empty() || !model.rdf_prefixes.is_empty();
    let mut idspaces: Vec<(String, String)> = if model.format_is_new {
        // A brand-new ontology declares what its ids were shortened against:
        // what its own construction bound and what a cleaned write adds.
        ctx.idspaces.clone()
    } else if !scanned || !model.explicit_prefixes.is_empty() {
        // No scanned prefix map (an obo→obo trip, or a pipeline-built model). An
        // `idspace:` line belongs only to a prefix that actually *shortened an id*
        // in the body — a declared-but-unused alias is dropped. CL declares both
        // `terms:` and `dcterms:` for `http://purl.org/dc/terms/` but only ever
        // renders `terms:`, so its header lists `idspace: terms` and not `dcterms`;
        // EFO uses both (`dcterms:` 20k times, `terms:` once) and lists both — hence
        // the filter on `used`.
        // Emit an `idspace:` for every prefix actually used to shorten an id, plus —
        // for a *declared* namespace that no used prefix covers — its first-declared
        // prefix, so the namespace is still represented. This is why CL lists
        // `idspace: swrl` (declared, but never shortening an obo id, and the only
        // prefix for `swrl#`) yet omits `dcterms`/`dce` (declared-but-unused aliases
        // of `dc/terms/` and `dc/elements/`, which `terms`/`dc` already cover).
        // `declared` names get an `idspace:` when their namespace isn't already
        // covered by a *used* prefix; it is the CURIE map plus the document xmlns
        // (`rdf_prefixes`) — so e.g. CL's `sssom`, declared in `cl.owl`'s header but
        // abbreviating nothing (its xref stays a full IRI), still gets a line, while
        // `terms` stays suppressed because `dcterms` covers its namespace.
        //
        // A document declaring only owl/rdf/xsd/rdfs/obo therefore converts to OBO
        // with NO `idspace:` lines at all, and every IRI outside those namespaces
        // stays full.
        let declared: std::collections::HashSet<&str> = model
            .prefixes
            .mappings()
            .map(|(p, _)| p.as_str())
            .chain(model.rdf_prefixes.iter().map(|(p, _)| p.as_str()))
            .collect();
        // Every explicit prefix (`Model::explicit_prefixes`) gets an
        // `idspace:`, whether or not it shortens an id (so mondo's `ICD11`
        // appears with zero references).
        let explicit: std::collections::HashSet<&str> =
            model.explicit_prefixes.iter().map(|(p, _)| p.as_str()).collect();
        let used_ns: std::collections::HashSet<&str> = ctx
            .idspaces
            .iter()
            .filter(|(p, _)| used.contains(p))
            .map(|(_, n)| n.as_str())
            .collect();
        let mut covered_ns: std::collections::HashSet<&str> = std::collections::HashSet::new();
        ctx.idspaces
            .iter()
            .filter(|(p, n)| {
                if used.contains(p) || explicit.contains(p.as_str()) {
                    return true;
                }
                if declared.contains(p.as_str())
                    && !used_ns.contains(n.as_str())
                    && covered_ns.insert(n.as_str())
                {
                    return true;
                }
                false
            })
            .map(|(p, n)| (p.clone(), n.clone()))
            .collect()
    } else {
        // An OWL source: emit the exact prefix set the document declares.
        crate::io::declared_idspaces(model)
    };
    // Header order: case-insensitive by prefix, ties broken by the prefix ASCENDING
    // (so a same-fold pair like `ICD10CM`/`icd10cm` lists uppercase first — the
    // OPPOSITE of the abbreviation tie-break, which prefers the alpha-greatest).
    idspaces.sort_by(|a, b| fold(&a.0).cmp(&fold(&b.0)).then_with(|| a.0.cmp(&b.0)));
    for (prefix, ns) in &idspaces {
        header.push(HeaderClause::new("idspace", prefix, Some(ns), format!("{prefix} {ns} ")));
    }
    drop(used);
    for (id, descr, quals) in &subsetdefs {
        header.push(HeaderClause::new("subsetdef", id, Some(descr), format!("{id} \"{}\"{quals}", escape(descr))));
    }
    for (id, descr, scope, quals) in &syntypedefs {
        let text = match scope {
            Some(scope) => format!("{id} \"{}\" {scope}{quals}", escape(descr)),
            None => format!("{id} \"{}\"{quals}", escape(descr)),
        };
        header.push(HeaderClause::new("synonymtypedef", id, Some(descr), text));
    }
    let framed = terms.iter().chain(&typedefs).map(|(_, iri, ..)| iri.to_string());
    let framed = framed.chain(individuals.iter().filter(|i| data.get(*i).is_some_and(|sd| has_instance(i, sd))).cloned()).collect();
    let by_shorthand = typedefs.iter().filter(|(id, iri, ..)| ctx.shorthands.get(*iri) == Some(id));
    let shorthands = by_shorthand.map(|(id, iri, ..)| (id.clone(), iri.to_string())).collect();
    Ok(Rendered { header, body, merged, framed, shorthands })
}

/// One clause of the header frame.
struct HeaderClause {
    tag: String,
    /// The clause's first and second values, which order the clauses of a tag.
    key: (String, Option<String>),
    /// What the line holds after `TAG: `; `None` for a clause written nowhere,
    /// a `property_value:` whose value is an anonymous individual.
    text: Option<String>,
}

impl HeaderClause {
    fn new(tag: &str, first: &str, second: Option<&String>, text: String) -> Self {
        HeaderClause { tag: tag.to_string(), key: (first.to_string(), second.cloned()), text: Some(text) }
    }
}

/// A header tag's rank: the header lists its tags by rank, and a tag with no
/// rank of its own comes after every tag that has one.
fn header_rank(tag: &str) -> u32 {
    match tag {
        "format-version" => 0,
        "data-version" => 10,
        "date" => 15,
        "saved-by" => 20,
        "auto-generated-by" => 25,
        "subsetdef" => 35,
        "synonymtypedef" => 40,
        "default-namespace" => 45,
        "namespace-id-rule" => 46,
        "idspace" => 50,
        "treat-xrefs-as-equivalent" => 55,
        "treat-xrefs-as-genus-differentia" => 60,
        "treat-xrefs-as-relationship" => 65,
        "treat-xrefs-as-is_a" => 70,
        "remark" => 75,
        "import" => 80,
        "ontology" => 85,
        "property_value" => 100,
        "owl-axioms" => 110,
        _ => 10000,
    }
}

/// The header's tags in the order they are written: by rank, and tags of one
/// rank in the order a hash set of every tag the header holds iterates them —
/// by bucket, then by which entered the set first.
fn header_tag_order(header: &[HeaderClause]) -> Vec<&str> {
    let mut tags: Vec<&str> = Vec::new();
    for c in header {
        if !tags.contains(&c.tag.as_str()) {
            tags.push(&c.tag);
        }
    }
    let hashes: Vec<i32> = tags.iter().map(|t| java_hash(t)).collect();
    let mut ordered: Vec<&str> =
        crate::owlapi_hash::hashset_order(&hashes).into_iter().map(|i| tags[i]).collect();
    ordered.sort_by_key(|t| header_rank(t));
    ordered
}

/// Two clause values compared case-insensitively, then case-sensitively.
fn clause_value_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fold(a).cmp(&fold(b)).then_with(|| a.cmp(b))
}

/// The header clause an ontology annotation becomes. A property with a tag is
/// that tag's clause — `rdfs:comment` a `remark:` — qualified by the
/// annotation's own annotations; any other property is a `property_value:`.
/// `None` for an annotation with no clause at all: a blank value of a tag, a
/// literal outside OWL 2's datatype map, a relation shorthand.
fn header_annotation_clause(
    ctx: &Ctx,
    ann: &Annotation<RcStr>,
    quals: &BTreeSet<Annotation<RcStr>>,
    owlapi_456: bool,
) -> Option<HeaderClause> {
    let prop = ann.ap.0.as_ref();
    let tag = match annotation_tag(prop) {
        Some("comment") => Some("remark"),
        tag => tag,
    };
    let Some(tag) = tag else {
        if prop == format!("{OIO}shorthand") || unspellable_datatype(&ann.av) {
            return None;
        }
        let pred = ctx.property_id(prop);
        let (dbxrefs, pieces) = ax_ann_pieces(ctx, quals);
        let rendered = render_quals(&quals_with_xrefs(&dbxrefs, &pieces));
        let (val, is_iri, dt) = ann_value_ctx(ctx, &ann.av);
        let text = match &ann.av {
            AnnotationValue::AnonymousIndividual(_) => None,
            _ if is_iri => Some(format!("{pred} {}{rendered}", pv_id_token(&val, owlapi_456))),
            // A literal `property_value` must carry a datatype — a bare quoted
            // value is misread as an IRI. Default to xsd:string.
            _ => Some(format!(
                "{pred} {} {}{rendered}",
                pv_literal_token(&val, owlapi_456),
                dt.unwrap_or_else(|| "xsd:string".into())
            )),
        };
        return Some(HeaderClause { tag: "property_value".into(), key: (pred, Some(val)), text });
    };
    let val = match &ann.av {
        AnnotationValue::Literal(l) if is_boolean_literal(l) => {
            let lexical = l.literal().trim();
            (lexical == "true" || lexical == "1").to_string()
        }
        av => ann_value_ctx(ctx, av).0,
    };
    if val.trim().is_empty() {
        return None;
    }
    // A date is written as [`HeaderDate`] reads it, and one it cannot read is
    // not written. Dates order by their sort text.
    if tag == "date" {
        return HeaderDate::read(&val).map(|date| HeaderClause::new(tag, &date.sort_text(), None, date.obo()));
    }
    let (dbxrefs, syn_type, mut pieces) = match tag {
        "EXACT" | "NARROW" | "BROAD" | "RELATED" | "synonym" => synonym_ann_pieces(ctx, quals),
        _ => {
            let (dbxrefs, pieces) = ax_ann_pieces(ctx, quals);
            (dbxrefs, None, pieces)
        }
    };
    let bracket = |xrefs: &[DbXref]| {
        if xrefs.is_empty() {
            String::new()
        } else {
            format!(" {}", render_bracket(xrefs))
        }
    };
    let clause = match tag {
        // A definition's xrefs are its bracket list.
        "def" => {
            let text = format!("{}{}{}", escape_name(&val), bracket(&dbxrefs), render_quals(&quals_with_xrefs_hashset(quals.len(), &[], &pieces)));
            HeaderClause::new(tag, &val, None, text)
        }
        // A synonym is its text and scope, then its type; its xrefs are its
        // bracket list.
        "EXACT" | "NARROW" | "BROAD" | "RELATED" | "synonym" => {
            let mut values = vec![escape_name(&val)];
            let scope = (tag != "synonym").then(|| tag.to_string());
            if let Some(scope) = &scope {
                values.push(scope.clone());
                values.extend(syn_type.map(|t| escape_name(&t)));
            }
            let text = format!("{}{}{}", values.join(" "), bracket(&dbxrefs), render_quals(&quals_with_xrefs_hashset(quals.len(), &[], &pieces)));
            HeaderClause::new("synonym", &val, scope.as_ref(), text)
        }
        // An xref's literal label is its description: `<ID "description">`.
        "xref" => {
            let label = quals
                .iter()
                .filter(|q| q.ap.0.as_ref() == RDFS_LABEL)
                .filter_map(|q| match &q.av {
                    AnnotationValue::Literal(l) => Some(l.literal().trim().to_string()),
                    _ => None,
                })
                .next_back();
            pieces.retain(|q| !(q.0 == RDFS_LABEL && !q.3));
            let xref = match label.filter(|l| !l.is_empty()) {
                Some(l) => format!("<{} \"{l}\">", val.trim()),
                None => val.trim().to_string(),
            };
            let text = format!("{}{}", escape_name(&xref), render_quals(&quals_with_xrefs_hashset(quals.len(), &dbxrefs, &pieces)));
            HeaderClause::new(tag, &val, None, text)
        }
        _ => {
            let text = format!("{}{}", escape_name(&val), render_quals(&quals_with_xrefs_hashset(quals.len(), &dbxrefs, &pieces)));
            HeaderClause::new(tag, &val, None, text)
        }
    };
    Some(clause)
}

/// The name the `ontology:` tag gives an ontology: an IRI under the OBO PURL
/// base without the base, wherever in the IRI it stands, and without a trailing
/// `.owl` when there is one; any other IRI whole. HPO's `…/obo/test_obo` is
/// `test_obo` and its `…/obo/hp.obo` is `hp.obo`; a subset of RO's that is named
/// by an IRI, `…/obo/ro/subsets/http://purl.obolibrary.org/obo/valid_for_gocam.owl`,
/// is `ro/subsets/valid_for_gocam`.
pub(crate) fn ontology_name(iri: &str) -> String {
    if !iri.starts_with(OBO_BASE) {
        return iri.to_string();
    }
    let name = iri.replace(OBO_BASE, "");
    name.strip_suffix(".owl").unwrap_or(&name).to_string()
}

/// The `data-version:` header value: the version IRI relative to the ontology
/// id. An IRI under the OBO PURL base is read without the base. The id is the
/// `ontology:` value, a name for an ontology under that base and the whole IRI
/// for any other; the first `<id>/` in the version and every `/<id>.owl` go.
/// CL's `…/obo/cl/releases/2026-06-08/cl.owl` becomes `releases/2026-06-08`, and
/// `http://example.org/x/1.0` of `http://example.org/x` becomes `1.0`, while
/// EFO's `http://www.ebi.ac.uk/efo/releases/v3.91.0/efo.owl` of
/// `http://www.ebi.ac.uk/efo/efo.owl` holds neither and stands whole.
pub(crate) fn data_version(ont_iri: Option<&str>, version_iri: Option<&str>) -> Option<String> {
    let version = version_iri?;
    let version = version.replace(OBO_BASE, "");
    let Some(iri) = ont_iri else { return Some(version) };
    let id = ontology_name(iri);
    Some(version.replacen(&format!("{id}/"), "", 1).replace(&format!("/{id}.owl"), ""))
}

/// What the `ontology:` tag of the document says: the ontology's name ([`ontology_name`]),
/// and its IRI where the reader takes the name for another.
///
/// [`NO_ONTOLOGY`] is what no tag says.
fn ontology_tag(iri: &str) -> String {
    let name = ontology_name(iri);
    let read = if name == NO_ONTOLOGY { format!("{OBO_BASE}{NO_ONTOLOGY}") } else { ontology_iri(&name) };
    if Behaviour::OboIdsLoseTheAddress.is_reproduced() || read == iri {
        name
    } else {
        iri.to_string()
    }
}

/// The `data-version:` value ([`data_version`]), or the version IRI where the reader takes
/// that for another.
fn data_version_tag(ont_iri: Option<&str>, version_iri: Option<&str>) -> Option<String> {
    let version = data_version(ont_iri, version_iri)?;
    let read = ontology_version_iri(ont_iri.unwrap_or_default(), &version);
    match version_iri {
        Some(iri) if !Behaviour::OboIdsLoseTheAddress.is_reproduced() && read != iri => Some(iri.to_string()),
        _ => Some(version),
    }
}

/// The IRI the reader gives an ontology whose `ontology:` tag says `name`.
fn ontology_iri(name: &str) -> String {
    if name.starts_with("http") {
        name.to_string()
    } else {
        format!("{OBO_BASE}{name}.owl")
    }
}

/// The version IRI of the ontology `iri` whose `data-version:` tag says `version`: a release
/// `.obo` keeps its `owl:versionIRI` through an obo→owl conversion.
fn ontology_version_iri(iri: &str, version: &str) -> String {
    if version.starts_with("http") {
        version.to_string()
    } else if let Some(name) = iri.strip_prefix(OBO_BASE).and_then(|s| s.strip_suffix(".owl")) {
        format!("{OBO_BASE}{name}/{version}/{name}.owl")
    } else {
        format!("{iri}/{version}")
    }
}

/// Give the frame of each merged term's replacement an `alt_id:`, and the merged term none
/// but that of its axioms.
///
/// In OWL, `alt_id: X` on term T is a *separate* deprecated class X carrying
/// `IAO:0100001 replaced_by T` plus obsolescence reason `IAO:0000227` ("terms
/// merged"), and a reader of the clause makes those of it: CL's 76 merged ids are 76
/// `alt_id:` lines and no `[Term]`. A merged term that axioms are about has a frame of those
/// axioms: EMAPA:16045 is an `intersection_of:` and a `relationship:`.
///
/// The replacement is named by its id, and the frame is that of the class or the property
/// which has the id. One no entity of the document has is a frame of its `alt_id:` lines
/// alone: CHEBI:16422, which CHEBI:2709 names, `RO:0002131`, where the property's own frame
/// is `overlaps`, and an IRI that GENEPIO:0001629 states as a text.
fn fold_merged_terms(
    ctx: &Ctx,
    merged: &BTreeMap<String, MergedTerm>,
    classes: &BTreeSet<String>,
    obj_props: &BTreeSet<String>,
    individuals: &BTreeSet<String>,
    data: &mut BTreeMap<String, SubjData>,
    frames: &mut Frames,
) {
    if merged.is_empty() {
        return;
    }
    for class in merged.keys().filter(|iri| classes.contains(*iri)) {
        frames.terms.insert(class.clone(), data.get(class).map(SubjData::class_axioms).unwrap_or_default());
    }
    let class_of: HashMap<String, &String> = classes.iter().rev().map(|iri| (ctx.id(iri), iri)).collect();
    let property_of: HashMap<String, &String> = obj_props.iter().rev().map(|iri| (ctx.property_id(iri), iri)).collect();
    for (iri, term) in merged {
        for (kind, own, by_id, of_id) in [
            (classes, &mut frames.terms, &mut frames.terms_by_id, &class_of),
            (obj_props, &mut frames.typedefs, &mut frames.typedefs_by_id, &property_of),
        ] {
            if !kind.contains(iri) {
                continue;
            }
            let frame = match of_id.get(&term.into).copied() {
                Some(into) => {
                    // An individual of the same IRI has no part in the merge.
                    if individuals.contains(into) && !own.contains_key(into) {
                        own.insert(into.clone(), data.get(into).cloned().unwrap_or_default());
                    }
                    match own.get_mut(into) {
                        Some(frame) => frame,
                        None => data.entry(into.clone()).or_default(),
                    }
                }
                None => by_id.entry(term.into.clone()).or_default(),
            };
            // The id may be there already, stated by `oboInOwl:hasAlternativeId`.
            let alt = ctx.id(iri);
            if !frame.alt_ids.iter().any(|(stated, _)| *stated == alt) {
                frame.alt_ids.push((alt, BTreeSet::new()));
            }
        }
    }
}

/// What kind of stanza is being written (controls is_metadata_tag and which
/// property axioms apply).
#[derive(Clone, Copy, PartialEq)]
enum Stanza2 {
    Term,
    ObjectProperty,
    AnnotationProperty,
    Instance,
}

/// Whether a subject carries any OBO stanza content (so it warrants a stanza).
/// A bare reference (only declared, used as an axiom filler) has none.
fn has_content(sd: &SubjData) -> bool {
    sd.id.is_some()
        || sd.name.is_some()
        || !sd.namespace.is_empty()
        || !sd.defs.is_empty()
        || sd.deprecated
        || !sd.comments.is_empty()
        || !sd.synonyms.is_empty()
        || !sd.xrefs.is_empty()
        || !sd.subsets.is_empty()
        || !sd.alt_ids.is_empty()
        || !sd.replaced_by.is_empty()
        || !sd.consider.is_empty()
        || !sd.created_by.is_empty()
        || !sd.creation_date.is_empty()
        || !sd.property_values.is_empty()
        || !sd.is_a.is_empty()
        || !sd.relationships.is_empty()
        || !sd.intersection_of.is_empty()
        || !sd.union_of.is_empty()
        || !sd.equivalent_to.is_empty()
        || !sd.disjoint_from.is_empty()
        || !sd.sub_property_of.is_empty()
        || !sd.domain.is_empty()
        || !sd.range.is_empty()
        || !sd.inverse_of.is_empty()
        || !sd.chains.is_empty()
        || !sd.characteristics.is_empty()
        || sd.is_metadata_tag
        || sd.is_class_level
        || !sd.expand_expression_to.is_empty()
        || !sd.expand_assertion_to.is_empty()
}

/// Whether a named individual warrants an [Instance] frame: any of the content a
/// [Term] or [Typedef] frame could carry, or a class or property assertion of its
/// own. An individual that is only declared has none.
fn instance_has_content(sd: &SubjData) -> bool {
    has_content(sd) || !sd.instance_of.is_empty() || !sd.assertions.is_empty()
}

#[allow(clippy::too_many_arguments)]
fn record_ac(
    ac: &horned_owl::model::AnnotatedComponent<RcStr>,
    ctx: &Ctx,
    classes: &mut BTreeSet<String>,
    obj_props: &mut BTreeSet<String>,
    ann_props: &mut BTreeSet<String>,
    individuals: &mut BTreeSet<String>,
    data: &mut BTreeMap<String, SubjData>,
    property_axioms: &mut BTreeMap<String, SubjData>,
    ont_iri: &mut Option<String>,
    ont_version_iri: &mut Option<String>,
    header_anns: &mut Vec<(Annotation<RcStr>, BTreeSet<Annotation<RcStr>>)>,
    imports: &mut Vec<String>,
) {
    let comp = &ac.component;
    let axanns = &ac.ann;
    match comp {
        Component::OntologyID(id) => {
            if let Some(iri) = &id.iri {
                *ont_iri = Some(iri.as_ref().to_string());
            }
            if let Some(viri) = &id.viri {
                *ont_version_iri = Some(viri.as_ref().to_string());
            }
        }
        // An ontology annotation's own annotations are its clause's qualifiers.
        Component::OntologyAnnotation(oa) => {
            let quals: BTreeSet<Annotation<RcStr>> = oa.0.ann.iter().chain(axanns).cloned().collect();
            header_anns.push((oa.0.clone(), quals));
        }
        Component::Import(i) => {
            imports.push(i.0.as_ref().to_string());
        }
        Component::DeclareClass(dc) => {
            classes.insert(dc.0 .0.as_ref().to_string());
        }
        Component::DeclareObjectProperty(dp) => {
            obj_props.insert(dp.0 .0.as_ref().to_string());
        }
        Component::DeclareAnnotationProperty(ap) => {
            ann_props.insert(ap.0 .0.as_ref().to_string());
        }
        // Individuals are recorded only when the writer spells them as [Instance]
        // frames (see `INSTANCE_FRAMES`); otherwise these three fall through to the
        // arm that ignores them.
        Component::DeclareNamedIndividual(ni) if writes_instances() => {
            individuals.insert(ni.0 .0.as_ref().to_string());
        }
        // A named individual's class assertion is an `instance_of:` clause of its
        // [Instance] frame. `ClassAssertion(owl:Thing x)` is vacuous, as `is_a:
        // owl:Thing` is, and has no line.
        Component::ClassAssertion(ca) if writes_instances() => {
            if let (CE::Class(c), Individual::Named(i)) = (&ca.ce, &ca.i) {
                let subject = i.0.as_ref().to_string();
                individuals.insert(subject.clone());
                if c.0.as_ref() != OWL_THING {
                    data.entry(subject)
                        .or_default()
                        .instance_of
                        .push((ctx.id(c.0.as_ref()), axanns.clone()));
                }
            }
        }
        // An assertion between two named individuals is a `relationship:` clause of
        // the subject's [Instance] frame.
        Component::ObjectPropertyAssertion(opa) if writes_instances() => {
            if let (OPE::ObjectProperty(r), Individual::Named(from), Individual::Named(to)) =
                (&opa.ope, &opa.from, &opa.to)
            {
                let subject = from.0.as_ref().to_string();
                individuals.insert(subject.clone());
                data.entry(subject).or_default().assertions.push((
                    ctx.property_id(r.0.as_ref()),
                    ctx.individual_id(to.0.as_ref()),
                    axanns.clone(),
                ));
            }
        }
        Component::SubClassOf(sc) => {
            // Only a named subject produces a clause. A named subclass is a plain
            // `is_a:`/`relationship:`; a General Class Inclusion whose subclass is
            // `NamedClass ⊓ ∃gci_rel.gci_filler` is written on `NamedClass` with
            // `{gci_relation="…", gci_filler="…"}` qualifiers, in both the `is_a:`
            // and the `relationship:` form. That is the OBO spelling of a
            // subsumption holding only in a given taxon/context — CL:0000163 is an
            // enteroendocrine cell only as part of the stomach, and CL has 136 such
            // axioms; dropping them on write deletes them from an obo→owl→obo round
            // trip.
            let (subject, gci): (Option<String>, Vec<(String, String)>) = match &sc.sub {
                CE::Class(sub) => (Some(sub.0.as_ref().to_string()), Vec::new()),
                CE::ObjectIntersectionOf(parts) => {
                    let named = parts.iter().find_map(|p| match p {
                        CE::Class(c) => Some(c.0.as_ref().to_string()),
                        _ => None,
                    });
                    let restr = parts.iter().find_map(|p| match p {
                        CE::ObjectSomeValuesFrom { ope: OPE::ObjectProperty(r), bce } => {
                            match bce.as_ref() {
                                CE::Class(f) => {
                                    Some((ctx.property_id(r.0.as_ref()), ctx.id(f.0.as_ref())))
                                }
                                _ => None,
                            }
                        }
                        _ => None,
                    });
                    match (named, restr) {
                        (Some(n), Some((rel, fill))) => (
                            Some(n),
                            vec![
                                ("gci_relation".to_string(), rel),
                                ("gci_filler".to_string(), fill),
                            ],
                        ),
                        _ => (None, Vec::new()),
                    }
                }
                _ => (None, Vec::new()),
            };
            if let Some(s) = subject {
                classes.insert(s.clone());
                let framed = !ce_is_top_or_bottom(&sc.sub) && !ce_is_top_or_bottom(&sc.sup);
                // The whole SubClassOf axiom's hash fixes its position in the
                // per-type axiom table — hence the tie-order of same-value
                // is_a/relationship clauses. Computed once here (full IRIs in hand); a
                // superclass conjunction that splits into several clauses shares it.
                let sc_hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                let e = data.entry(s).or_default();
                e.framed |= framed;
                // The GCI context rides along as extra qualifiers on the line.
                let gci_quals = gci;
                // A conjunction in superclass position is not one clause but
                // several: `C ⊑ (∃has_part.X ⊓ ∃has_part.Y)` is two
                // `relationship:` lines, exactly as if it had been written as two
                // SubClassOf axioms. OBO has no way to say "and" on the right-hand
                // side, so the axiom splits. Dropping it whole would cost CL's
                // `cl.obo` 821 `relationship:` lines, all of CLM's multi-gene
                // NS-forest marker sets.
                // Each queued expression carries whether it was reached by
                // descending into a superclass CONJUNCTION, which decides the
                // `{all_only="true"}` qualifier below.
                let mut queue: std::collections::VecDeque<(&CE<RcStr>, bool)> =
                    std::collections::VecDeque::new();
                // An all-restriction superclass intersection splits
                // (`C ⊑ (∃R.X ⊓ ∃R.Y)` → two `relationship:` lines), but only when
                // EVERY conjunct is translatable. If any operand is untranslatable —
                // a mixed intersection with a *named-class* conjunct (EFO's BTO cell
                // lines, `BTO ⊑ (CL:0000010 ⊓ ∃RO_0000053.MONDO)`), or a restriction
                // with a non-named filler (`HP:0001891 ⊑ (∃RO_0000056.(…complex…) ⊓
                // ∃RO_0000057.CHEBI_18248)`) — the WHOLE axiom goes to the
                // `owl-axioms:` bag and NEITHER conjunct is emitted. Partially
                // splitting it (emitting only the simple operand) would put a
                // spurious `relationship:` line in the frame. `subclassof_
                // untranslatable` is the reachability test.
                if !subclassof_untranslatable(&sc.sub, &sc.sup) {
                    queue.push_back((&sc.sup, false));
                }
                // Clauses this ONE axiom contributes; deduped before they join the
                // frame (see the note on the conjunction branch below).
                let rel_start = e.relationships.len();
                while let Some((sup, in_inter)) = queue.pop_front() {
                    match sup {
                        CE::Class(sup) => {
                            // `C ⊑ owl:Thing` is vacuous, so `is_a: owl:Thing` is
                            // never written.
                            if sup.0.as_ref() != format!("{OWL_NS}Thing") {
                                e.is_a.push((
                                    ctx.id(sup.0.as_ref()),
                                    axanns.clone(),
                                    gci_quals.clone(),
                                    sc_hash,
                                ));
                            }
                        }
                        CE::ObjectSomeValuesFrom { ope, bce } => {
                            if let (OPE::ObjectProperty(r), CE::Class(t)) = (ope, bce.as_ref()) {
                                e.relationships.push((
                                    ctx.property_id(r.0.as_ref()),
                                    ctx.id(t.0.as_ref()),
                                    axanns.clone(),
                                    gci_quals.clone(),
                                    sc_hash,
                                ));
                            }
                        }
                        // A universal restriction is the same `REL FILLER` clause
                        // flagged `all_only` — BFO's `part_of only continuant`
                        // reads `relationship: BFO:0000050 BFO:0000002
                        // {all_only="true"}`. Cardinality bounds ride along the
                        // same way as in an `intersection_of:` clause.
                        CE::ObjectAllValuesFrom { ope, bce } => {
                            if let (OPE::ObjectProperty(r), CE::Class(t)) = (ope, bce.as_ref()) {
                                let mut q = gci_quals.clone();
                                // …but ONLY when the universal is the whole
                                // superclass. Inside a conjunction every conjunct
                                // is a PLAIN `relationship:` clause:
                                //   C ⊑ (∃R.Y ⊓ ∀R.Z)  →  `R Y` and `R Z`, unqualified,
                                // where the run reproduces that.
                                let plain = ctx.owlapi_456 && Behaviour::OnlyIsWrittenAsSome.is_reproduced();
                                let lost = in_inter && Behaviour::OboOnlyInAnAndIsSome.is_reproduced();
                                if !lost && !plain {
                                    q.push(("all_only".to_string(), "true".to_string()));
                                }
                                e.relationships.push((
                                    ctx.property_id(r.0.as_ref()),
                                    ctx.id(t.0.as_ref()),
                                    axanns.clone(),
                                    q,
                                    sc_hash,
                                ));
                            }
                        }
                        CE::ObjectExactCardinality { .. }
                        | CE::ObjectMinCardinality { .. }
                        | CE::ObjectMaxCardinality { .. } => {
                            if let Some((toks, q)) = ce_to_inter_tokens(ctx, sup) {
                                if toks.len() == 2 {
                                    let mut quals = gci_quals.clone();
                                    quals.extend(q);
                                    e.relationships.push((
                                        toks[0].clone(),
                                        toks[1].clone(),
                                        axanns.clone(),
                                        quals,
                                        sc_hash,
                                    ));
                                }
                            }
                        }
                        CE::ObjectIntersectionOf(parts) => {
                            queue.extend(parts.iter().map(|p| (p, true)))
                        }
                        _ => {}
                    }
                }
                // The conjuncts over one relation and filler are one clause: the
                // first in the conjunction's order (an existential or a universal,
                // then a minimum, an exact and a maximum cardinality) stands, and
                // the others' qualifiers follow its own. MONDO's FOODON_03400229,
                // `⊑ (∃has_member.X ⊓ ∀has_member.X)`, is the single
                // `relationship: RO:0002351 FOODON:03301977`. A separate
                // `SubClassOf(C, ∃R.Y)` axiom still adds its own clause.
                let mut conjuncts = e.relationships.split_off(rel_start);
                conjuncts.sort_by_key(|(_, _, _, q, _)| {
                    q.iter()
                        .find_map(|(k, _)| match k.as_str() {
                            "minCardinality" => Some(1),
                            "cardinality" => Some(2),
                            "maxCardinality" => Some(3),
                            _ => None,
                        })
                        .unwrap_or(0)
                });
                let one_clause = Behaviour::OboOnlyInAnAndIsSome.is_reproduced();
                for (r, t, anns, q, hash) in conjuncts {
                    if one_clause && e.relationships[rel_start..].iter().any(|(r2, t2, ..)| *r2 == r && *t2 == t) {
                        e.absorbed.entry((r, t, hash)).or_default().push((anns, q));
                    } else {
                        e.relationships.push((r, t, anns, q, hash));
                    }
                }
            }
        }
        Component::EquivalentClasses(eq) => {
            // Named class C ≡ expr → intersection_of / union_of / equivalent_to.
            // Only an equivalence of two members has an OBO spelling, and one
            // naming owl:Thing or owl:Nothing has none; either goes whole to the
            // header's `owl-axioms`.
            let named: Vec<&str> = eq.0.iter().filter_map(|m| match m {
                CE::Class(c) => Some(c.0.as_ref()),
                _ => None,
            }).collect();
            let spellable = eq.0.len() == 2 && !eq.0.iter().any(ce_is_top_or_bottom);
            if let Some(subj) = named.first().filter(|_| spellable).map(|s| s.to_string()) {
                classes.insert(subj.clone());
                let e = data.entry(subj).or_default();
                e.framed = true;
                let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                let lines = Behaviour::OboGivesAnotherDefinitionsGenus.is_reproduced() || !ec_untranslatable(&eq.0, ctx.order);
                for m in eq.0.iter().filter(|_| lines) {
                    match m {
                        CE::Class(_) => {} // handled as subject / equivalent_to below
                        CE::ObjectIntersectionOf(parts) => {
                            // All-or-nothing, but only for the FIRST definition on a
                            // frame. An operand OBO cannot spell (a nested anonymous
                            // filler such as CL:0000041's `has_part some (nucleus and
                            // bearer_of some polymorphic)`) is fatal to the *whole*
                            // equivalence — none of its clauses are added — EXCEPT
                            // when the frame already carries `intersection_of:`
                            // clauses from an earlier axiom. Then the unspellable
                            // operand is merely skipped, so the rest of this axiom
                            // still lands. Eight EFO classes have a second definition
                            // whose filler is a union, and its genus line comes out
                            // as a second `intersection_of: EFO:0000408`.
                            let had_inter = !e.intersection_of.is_empty();
                            let mut untranslatable = false;
                            let mut lines: Vec<(Vec<String>, Vec<(String, String)>)> = Vec::new();
                            let mut parts: Vec<&CE<_>> = parts.iter().collect();
                            parts.sort_by(|a, b| crate::io::owlfunc::cmp_ce(a, b));
                            for p in parts {
                                match ce_to_inter_tokens(ctx, p) {
                                    Some(toks) => lines.push(toks),
                                    None => {
                                        if !had_inter {
                                            untranslatable = true;
                                        }
                                    }
                                }
                            }
                            if !untranslatable {
                                // The axiom annotations belong to every line —
                                // `{xref="PMID:27565351"}` repeats on each
                                // `intersection_of:` of CL:0000754.
                                e.intersection_of.extend(
                                    lines.into_iter().map(|(toks, q)| (toks, q, axanns.clone(), hash)),
                                );
                            }
                        }
                        // A union with an operand that names no class has no
                        // `union_of:` clause at all.
                        CE::ObjectUnionOf(parts) => {
                            let named: Option<Vec<&str>> = parts
                                .iter()
                                .map(|p| match p {
                                    CE::Class(c) => Some(c.0.as_ref()),
                                    _ => None,
                                })
                                .collect();
                            for class in named.unwrap_or_default() {
                                e.union_of.push((ctx.id(class), axanns.clone(), hash));
                            }
                        }
                        _ => {}
                    }
                }
                // Pairwise named equivalences (C ≡ D) → equivalent_to.
                for other in &named[1..] {
                    let e = data.entry(named[0].to_string()).or_default();
                    e.equivalent_to.push((ctx.id(other), axanns.clone(), hash));
                }
            }
        }
        Component::DisjointClasses(dj) => {
            let named: Vec<&str> = dj.0.iter().filter_map(|m| match m {
                CE::Class(c) => Some(c.0.as_ref()),
                _ => None,
            }).collect();
            let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
            if named.len() == 2 {
                classes.insert(named[0].to_string());
                let e = data.entry(named[0].to_string()).or_default();
                e.disjoint_from.push((ctx.id(named[1]), axanns.clone(), hash));
            } else if named.len() >= 3 && Behaviour::OboKeepsTwoOfSeveralRelations.is_reproduced() {
                // OBO has no nary disjoint form, and the axiom is in `owl-axioms`. It
                // has a `disjoint_from:` clause as well where the run reproduces that,
                // on the first two members in IRI order (namespace, then local name):
                // `DisjointClasses(A B C)` in any input order is `A disjoint_from B`.
                let mut sorted = named.clone();
                sorted.sort_unstable_by(|a, b| crate::owlapi_hash::iri_cmp(a, b));
                classes.insert(sorted[0].to_string());
                let e = data.entry(sorted[0].to_string()).or_default();
                e.disjoint_from.push((ctx.id(sorted[1]), axanns.clone(), hash));
            }
        }
        Component::AnnotationAssertion(aa) => {
            if let AnnotationSubject::IRI(subj) = &aa.subject {
                record_annotation(ctx, subj.as_ref(), &aa.ann, axanns, data);
            }
        }
        // --- Object-property axioms → Typedef clauses. ---
        // A clause starts the [Typedef] of the property it is written on, declared
        // or not, and carries its axiom's annotations as qualifiers.
        Component::SubObjectPropertyOf(sp) => {
            use horned_owl::model::SubObjectPropertyExpression as SOPE;
            match (&sp.sub, &sp.sup) {
                // `R ⊑ S` is `is_a: S` on R. A side that is owl:topObjectProperty or
                // owl:bottomObjectProperty, or a super-property in the OWL
                // namespace, has no clause (RO_0015001 in CL's import closure is `⊑
                // owl:topObjectProperty`).
                (SOPE::ObjectPropertyExpression(OPE::ObjectProperty(sub)), OPE::ObjectProperty(sup)) => {
                    let silent = is_top_or_bottom_property(sub.0.as_ref())
                        || is_top_or_bottom_property(sup.0.as_ref())
                        || sup.0.as_ref().starts_with(OWL_NS);
                    if !silent {
                        let e = typedef_frame(obj_props, property_axioms, sub.0.as_ref());
                        let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                        e.sub_property_of.push((ctx.property_id(sup.0.as_ref()), axanns.clone(), hash));
                    }
                }
                // R1∘R2 ⊑ sup → `holds_over_chain`/`transitive_over` on `sup`.
                (SOPE::ObjectPropertyChain(chain), OPE::ObjectProperty(sup)) if !sop_untranslatable(sp) => {
                    let toks: Vec<String> = chain.iter().filter_map(|o| match o {
                        OPE::ObjectProperty(p) => Some(ctx.property_id(p.0.as_ref())),
                        _ => None,
                    }).collect();
                    let e = typedef_frame(obj_props, property_axioms, sup.0.as_ref());
                    let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                    e.chains.push((toks, axanns.clone(), hash));
                }
                // Under the 4.5.6 profile a property has a frame for each chain
                // that implies it, also for one of no spelling.
                (SOPE::ObjectPropertyChain(_), OPE::ObjectProperty(sup)) if ctx.owlapi_456 => {
                    typedef_frame(obj_props, property_axioms, sup.0.as_ref());
                }
                _ => {}
            }
        }
        Component::SubAnnotationPropertyOf(sp) => {
            // Only a sub-property of oboInOwl:SubsetProperty or
            // SynonymTypeProperty has a spelling (a header `subsetdef:` or
            // `synonymtypedef:` line); any other goes to `owl-axioms`.
            let sup = sp.sup.0.as_ref();
            let e = data.entry(sp.sub.0.as_ref().to_string()).or_default();
            if sup == format!("{OIO}SubsetProperty") {
                e.subset_property = true;
                e.header_def_anns = axanns.clone();
            } else if sup == format!("{OIO}SynonymTypeProperty") {
                e.synonymtype_property = true;
                e.header_def_anns = axanns.clone();
            } else if ctx.is_a_metadata_tag(sp.sub.0.as_ref()) {
                let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                e.sub_property_of.push((ctx.property_id(sup), axanns.clone(), hash));
            }
        }
        Component::TransitiveObjectProperty(p) => characteristic(obj_props, property_axioms, &p.0, "is_transitive", ac, ctx),
        Component::SymmetricObjectProperty(p) => characteristic(obj_props, property_axioms, &p.0, "is_symmetric", ac, ctx),
        Component::ReflexiveObjectProperty(p) => characteristic(obj_props, property_axioms, &p.0, "is_reflexive", ac, ctx),
        Component::AsymmetricObjectProperty(p) => characteristic(obj_props, property_axioms, &p.0, "is_asymmetric", ac, ctx),
        Component::FunctionalObjectProperty(p) => characteristic(obj_props, property_axioms, &p.0, "is_functional", ac, ctx),
        Component::InverseFunctionalObjectProperty(p) => {
            characteristic(obj_props, property_axioms, &p.0, "is_inverse_functional", ac, ctx)
        }
        // A domain or range that is a named class is that clause. One that is
        // owl:Thing or owl:Nothing still starts the property's frame, while the
        // axiom itself goes to `owl-axioms`, as one that is a class expression does.
        Component::ObjectPropertyDomain(pd) => {
            if let (OPE::ObjectProperty(p), CE::Class(c)) = (&pd.ope, &pd.ce) {
                let e = typedef_frame(obj_props, property_axioms, p.0.as_ref());
                if !ce_is_top_or_bottom(&pd.ce) {
                    let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                    e.domain.push((ctx.id(c.0.as_ref()), axanns.clone(), hash));
                }
            }
        }
        Component::ObjectPropertyRange(pr) => {
            if let (OPE::ObjectProperty(p), CE::Class(c)) = (&pr.ope, &pr.ce) {
                let e = typedef_frame(obj_props, property_axioms, p.0.as_ref());
                if !ce_is_top_or_bottom(&pr.ce) {
                    let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                    e.range.push((ctx.id(c.0.as_ref()), axanns.clone(), hash));
                }
            }
        }
        Component::InverseObjectProperties(inv) => {
            if let (OPE::ObjectProperty(a), OPE::ObjectProperty(b)) = (&inv.0, &inv.1) {
                let e = typedef_frame(obj_props, property_axioms, a.0.as_ref());
                let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                e.inverse_of.push((ctx.property_id(b.0.as_ref()), axanns.clone(), hash));
            }
        }
        // An equivalence or disjointness of object properties is one clause of
        // its first member's [Typedef], naming its last member. One of three or
        // more, or with an inverse member, goes to `owl-axioms:` instead (see
        // `property_ends`).
        Component::EquivalentObjectProperties(eq) => {
            if let Some((first, last)) = property_ends(&eq.0) {
                let e = typedef_frame(obj_props, property_axioms, &first);
                let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                e.equivalent_to.push((ctx.property_id(&last), axanns.clone(), hash));
            }
        }
        Component::DisjointObjectProperties(dj) => {
            if let Some((first, last)) = property_ends(&dj.0) {
                let e = typedef_frame(obj_props, property_axioms, &first);
                let hash = crate::owlapi_hash::axiom_hash(comp, axanns, ctx.order).unwrap_or_default();
                e.disjoint_from.push((ctx.property_id(&last), axanns.clone(), hash));
            }
        }
        _ => {}
    }
}

/// What the axioms about the object property `iri` say of it, which start its [Typedef].
fn typedef_frame<'a>(
    obj_props: &mut BTreeSet<String>,
    property_axioms: &'a mut BTreeMap<String, SubjData>,
    iri: &str,
) -> &'a mut SubjData {
    obj_props.insert(iri.to_string());
    let e = property_axioms.entry(iri.to_string()).or_default();
    e.framed = true;
    e
}

/// A characteristic axiom on a named property: one `TAG: true` clause of its
/// frame. On an inverse property it goes to `owl-axioms`.
fn characteristic(
    obj_props: &mut BTreeSet<String>,
    property_axioms: &mut BTreeMap<String, SubjData>,
    ope: &OPE<RcStr>,
    tag: &'static str,
    ac: &horned_owl::model::AnnotatedComponent<RcStr>,
    ctx: &Ctx,
) {
    if let OPE::ObjectProperty(p) = ope {
        let e = typedef_frame(obj_props, property_axioms, p.0.as_ref());
        let hash = crate::owlapi_hash::axiom_hash(&ac.component, &ac.ann, ctx.order).unwrap_or_default();
        e.characteristics.entry(tag).or_default().push((ac.ann.clone(), hash));
    }
}

/// The sets of axioms a [Term]'s `equivalent_to:` and `disjoint_from:` clauses are
/// made of, by [`clause_kind`].
const EQUIVALENT_CLASSES: &str = "EquivalentClasses";
const DISJOINT_CLASSES: &str = "DisjointClasses";

/// The tag of the [Typedef] clause an axiom of this kind is written as, for
/// the kinds whose clauses of one value are ordered by their axioms' set, and the
/// kind itself for two that a [Term] is written of.
fn clause_kind(c: &Component<RcStr>) -> Option<&'static str> {
    Some(match c {
        Component::ObjectPropertyDomain(_) => "domain",
        Component::ObjectPropertyRange(_) => "range",
        Component::TransitiveObjectProperty(_) => "is_transitive",
        Component::SymmetricObjectProperty(_) => "is_symmetric",
        Component::ReflexiveObjectProperty(_) => "is_reflexive",
        Component::AsymmetricObjectProperty(_) => "is_asymmetric",
        Component::FunctionalObjectProperty(_) => "is_functional",
        Component::InverseFunctionalObjectProperty(_) => "is_inverse_functional",
        Component::SubObjectPropertyOf(sp)
            if matches!(sp.sub, horned_owl::model::SubObjectPropertyExpression::ObjectPropertyChain(_)) =>
        {
            "holds_over_chain"
        }
        Component::SubObjectPropertyOf(_) => "is_a",
        Component::EquivalentObjectProperties(_) => "equivalent_to",
        Component::DisjointObjectProperties(_) => "disjoint_from",
        Component::InverseObjectProperties(_) => "inverse_of",
        Component::EquivalentClasses(_) => EQUIVALENT_CLASSES,
        Component::DisjointClasses(_) => DISJOINT_CLASSES,
        _ => return None,
    })
}

/// owl:topObjectProperty or owl:bottomObjectProperty.
fn is_top_or_bottom_property(iri: &str) -> bool {
    iri == "http://www.w3.org/2002/07/owl#topObjectProperty"
        || iri == "http://www.w3.org/2002/07/owl#bottomObjectProperty"
}

/// One operand of a class's intersection definition as an `intersection_of:`
/// clause: the relation it names, when it names one, its filler class, and the
/// qualifiers the clause carries of its own, in the order they are added.
struct DefinitionOperand<'a> {
    relation: Option<&'a OPE<RcStr>>,
    filler: &'a str,
    quals: Vec<(&'static str, String)>,
}

/// One operand of `EquivalentClasses(C, ObjectIntersectionOf(…))` as an
/// `intersection_of:` clause, or `None` when it has no spelling, which leaves
/// the whole axiom untranslatable.
///
/// - A named class is the genus.
/// - An existential and a cardinality name their relation and filler, and a
///   cardinality adds its bound: UBERON's `zygapophysis ≡ skeletal joint and
///   connects exactly 2 vertebral centrum` is `intersection_of: RO:0002176
///   UBERON:0001075 {cardinality="2"}`. A universal over a named class adds
///   `all_only`, and a universal over the complement of a named class is that
///   class with `cardinality="0"`.
/// - A conjunction of exactly two members takes them in canonical order. Each
///   existential, universal, minimum and maximum names the relation and the
///   filler in turn, so the last of them names both, and each adds its own
///   qualifier: `all_some`, `all_only` or its bound. A member of any other
///   kind, an exact cardinality among them, is passed over. MBA:10688's
///   `(paraflocculus and part_of some Mus musculus)` is `part_of Mus musculus
///   {all_some="true"}`; OBI:0000182's `(has_specified_input some (device and
///   …)) and has_specified_input some NMR instrument` keeps the second, whose
///   relation sorts last; two named classes give nothing.
///
/// A filler that is not a named class in the end gives `None`. The clause's
/// qualifiers come in one order: `cardinality`, `minCardinality`,
/// `maxCardinality`, `all_some`, `all_only`.
fn definition_operand(ce: &CE<RcStr>, order: NaturalOrder) -> Option<DefinitionOperand<'_>> {
    fn named(ce: &CE<RcStr>) -> Option<&str> {
        match ce {
            CE::Class(c) => Some(c.0.as_ref()),
            _ => None,
        }
    }
    let mut relation = None;
    let mut filler = named(ce);
    let (mut exact, mut min, mut max) = (None, None, None);
    let (mut all_some, mut all_only) = (false, false);
    match ce {
        CE::ObjectSomeValuesFrom { ope, bce } => {
            relation = Some(ope);
            filler = named(bce);
        }
        CE::ObjectExactCardinality { n, ope, bce } => {
            relation = Some(ope);
            filler = named(bce);
            exact = Some(*n);
        }
        CE::ObjectMinCardinality { n, ope, bce } => {
            relation = Some(ope);
            filler = named(bce);
            min = Some(*n);
        }
        CE::ObjectMaxCardinality { n, ope, bce } => {
            relation = Some(ope);
            filler = named(bce);
            max = Some(*n);
        }
        CE::ObjectAllValuesFrom { ope, bce } => match bce.as_ref() {
            CE::Class(c) => {
                relation = Some(ope);
                filler = Some(c.0.as_ref());
                all_only = true;
            }
            CE::ObjectComplementOf(inner) => {
                relation = Some(ope);
                filler = named(inner);
                exact = Some(0);
            }
            _ => {}
        },
        CE::ObjectIntersectionOf(members) => {
            let members = crate::io::natural_order::sorted_set(members, |a, b| order.ce(a, b));
            if members.len() == 2 {
                for member in members {
                    match member {
                        CE::ObjectMinCardinality { n, ope, bce } => {
                            relation = Some(ope);
                            filler = named(bce);
                            min = Some(*n);
                        }
                        CE::ObjectMaxCardinality { n, ope, bce } => {
                            relation = Some(ope);
                            filler = named(bce);
                            max = Some(*n);
                        }
                        CE::ObjectAllValuesFrom { ope, bce } => {
                            relation = Some(ope);
                            filler = named(bce);
                            all_only = true;
                        }
                        CE::ObjectSomeValuesFrom { ope, bce } => {
                            relation = Some(ope);
                            filler = named(bce);
                            all_some = true;
                        }
                        _ => {}
                    }
                }
            }
        }
        _ => {}
    }
    let filler = filler?;
    let mut quals = Vec::new();
    if let Some(n) = exact {
        quals.push(("cardinality", n.to_string()));
    }
    if let Some(n) = min {
        quals.push(("minCardinality", n.to_string()));
    }
    if let Some(n) = max {
        quals.push(("maxCardinality", n.to_string()));
    }
    if all_some {
        quals.push(("all_some", "true".to_string()));
    }
    if all_only {
        quals.push(("all_only", "true".to_string()));
    }
    Some(DefinitionOperand { relation, filler, quals })
}

/// An `intersection_of` operand as its OBO tokens (`[genus]` or `[rel
/// filler]`) and its own qualifiers; see [`definition_operand`].
fn ce_to_inter_tokens(ctx: &Ctx, ce: &CE<RcStr>) -> Option<(Vec<String>, Vec<(String, String)>)> {
    let op = definition_operand(ce, ctx.order)?;
    let toks = match op.relation {
        Some(ope) => relation_and(ctx, ope, op.filler),
        None => vec![ctx.id(op.filler)],
    };
    Some((toks, op.quals.into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
}

/// A restriction's clause tokens: its relation and then its filler. An inverse
/// property has no id of its own, so its restriction is the filler alone —
/// `intersection_of: X` for `inverse(p) some X`, and the clause no longer says
/// how X is reached.
fn relation_and(ctx: &Ctx, ope: &OPE<RcStr>, filler: &str) -> Vec<String> {
    match ope {
        OPE::ObjectProperty(r) => vec![ctx.property_id(r.0.as_ref()), ctx.id(filler)],
        OPE::InverseObjectProperty(_) => vec![ctx.id(filler)],
    }
}

/// Sort one `AnnotationAssertion` into the right OBO tag of its subject.
fn record_annotation(
    ctx: &Ctx,
    subj: &str,
    ann: &Annotation<RcStr>,
    axanns: &BTreeSet<Annotation<RcStr>>,
    data: &mut BTreeMap<String, SubjData>,
) {
    // A property whose tag a frame clause spells is that tag's property,
    // whatever IRI names it.
    let canonical;
    let prop = match frame_tag(ctx, ann.ap.0.as_ref()) {
        Some(tag) => {
            canonical = tag_iri(tag);
            canonical.as_str()
        }
        None => ann.ap.0.as_ref(),
    };
    let e = data.entry(subj.to_string()).or_default();
    e.ann_count += 1;
    // A blank value of a tag, and a value no `property_value:` can spell, go to
    // `owl-axioms` instead (see `collect_untranslatable`).
    let blank = matches!(&ann.av, AnnotationValue::Literal(l)
        if l.literal().trim().is_empty() && !is_boolean_literal(l));
    if (blank && annotation_tag(prop).is_some()) || unspellable_property_value(ann) {
        return;
    }
    // An anonymous individual is a `property_value:` with no value, which is
    // never written.
    if matches!(ann.av, AnnotationValue::AnonymousIndividual(_)) && annotation_tag(prop).is_none() {
        return;
    }
    let oio = prop.strip_prefix(OIO);
    let (val, is_iri, dt) = ann_value_ctx(ctx, &ann.av);
    // `IAO_id` with the id the frame has says what its `id:` line does.
    if oio.is_none() && annotation_tag(prop) == Some("id") && val == ctx.frame_id(subj) {
        return;
    }
    let hash = || {
        crate::owlapi_hash::annotation_assertion_hash(subj, ann.ap.0.as_ref(), &ann.av, axanns, ctx.order)
    };
    if let Some(tag) = annotation_tag(prop).filter(|tag| TAGS_OF_A_PROPERTY.contains(tag)) {
        e.tag_hashes.push((tag.to_string(), hash()));
    }
    if let Some(tag) = last_tag(ann) {
        if tag == "scope" && synonym_scope(&ann.av).is_some() {
            e.synonym_scope = synonym_scope(&ann.av);
        }
        e.tag_hashes.push((tag.to_string(), hash()));
        e.tag_values.push((tag.to_string(), val, axanns.clone()));
        return;
    }
    match prop {
        RDFS_LABEL => {
            // Track language-neutral labels for the `! <label>` comment resolution.
            let lang = match &ann.av {
                horned_owl::model::AnnotationValue::Literal(
                    horned_owl::model::Literal::Language { lang, .. },
                ) => Some(lang.clone()),
                _ => None,
            };
            if lang.is_none() {
                e.label_no_lang.insert(val.clone());
            }
            e.label_axioms.push((val.clone(), lang, axanns.clone()));
            if let Some(old) = e.name.replace((val, axanns.clone())) {
                e.extra_names.push(old);
            }
        }
        IAO_DEF => e.defs.push((val, axanns.clone(), hash())),
        RDFS_COMMENT => e.comments.push((val, axanns.clone(), hash())),
        OWL_DEPRECATED_W => {
            if val == "true" {
                e.deprecated = true;
                e.deprecated_anns = axanns.clone();
            } else if val == "false" && !Behaviour::OboDropsValues.is_reproduced() {
                e.not_deprecated = Some(axanns.clone());
            }
        }
        IAO_REPLACED_BY_W => e.replaced_by.push((val, axanns.clone())),
        _ => match oio {
            Some("id") => e.id = Some(val),
            Some("hasExactSynonym") => e.synonyms.push(("EXACT".into(), val, axanns.clone(), hash())),
            Some("hasNarrowSynonym") => e.synonyms.push(("NARROW".into(), val, axanns.clone(), hash())),
            Some("hasBroadSynonym") => e.synonyms.push(("BROAD".into(), val, axanns.clone(), hash())),
            Some("hasRelatedSynonym") => e.synonyms.push(("RELATED".into(), val, axanns.clone(), hash())),
            Some("hasDbXref") => e.xrefs.push((val, axanns.clone(), hash())),
            Some("hasOBONamespace") => {
                // A term/typedef may carry several `hasOBONamespace` values — e.g.
                // BSPO's `ventral_to` keeps both "spatial" and the base-merge
                // default "uberon", or CHEBI's carbon monoxide "chebi_ontology" and
                // "protein". Every value that differs from the header default is
                // emitted (see the emit site), so keep them all.
                if !e.namespace.iter().any(|(ns, anns)| *ns == val && anns == axanns) {
                    e.namespace.push((val, axanns.clone()));
                }
            }
            Some("inSubset") => e.subsets.push((val, axanns.clone(), hash())),
            Some("hasAlternativeId") => e.alt_ids.push((val, axanns.clone())),
            Some("consider") => e.consider.push((val, axanns.clone())),
            Some("created_by") => e.created_by.push((val, axanns.clone(), hash())),
            Some("creation_date") => e.creation_date.push((val, axanns.clone(), hash())),
            Some("disjoint_over") => e.disjoint_over.push((val, axanns.clone())),
            Some("shorthand") => e.shorthand = Some(val),
            Some("is_metadata_tag") => {
                e.is_metadata_tag = val == "true";
                if val == "false" {
                    e.bool_tags.insert("is_metadata_tag", false);
                }
            }
            Some("is_class_level") => {
                e.is_class_level = val == "true";
                if val == "false" {
                    e.bool_tags.insert("is_class_level", false);
                }
            }
            Some("is_transitive") => e.transitive_anno = Some(val == "true"),
            Some("hasScope") if synonym_scope(&ann.av).is_some() => e.synonym_scope = synonym_scope(&ann.av),
            Some(local) if (val == "true" || val == "false") && boolean_tag(local).is_some() => {
                if let Some(tag) = boolean_tag(local) {
                    e.bool_tags.insert(tag, val == "true");
                }
            }
            Some(tag) if RELATION_TAGS.contains(&tag) => {
                let value = match &ann.av {
                    AnnotationValue::IRI(i) => ctx.id(i.as_ref()),
                    _ => val,
                };
                e.tag_hashes.push((tag.to_string(), hash()));
                e.tag_values.push((tag.to_string(), value, axanns.clone()));
            }
            _ => match prop {
                // `IAO:0000231` on a deprecated class records the obsolescence
                // reason so `alt_id:` folding can recognise the "terms merged"
                // stubs — but the tag is NOT otherwise special-cased: it is still
                // emitted as a plain `property_value:` (627 of them in EFO, on
                // deprecated MONDO/EFO terms). A term whose reason makes it a
                // merged stub has its whole stanza dropped later, so emitting the
                // clause here is harmless there and correct everywhere else.
                IAO_OBSOLESCENCE_REASON => {
                    e.obsolescence_reason = Some(val.clone());
                    let val = match &ann.av {
                        AnnotationValue::IRI(i) => ctx.id(i.as_ref()),
                        _ => val,
                    };
                    e.property_values.push((ctx.property_id(prop), val, is_iri, dt, axanns.clone(), hash()));
                }
                IAO_ANTISYMMETRIC if val == "true" || val == "false" => {
                    e.bool_tags.insert("is_anti_symmetric", val == "true");
                }
                // The OBO macro tags are Typedef-only; on anything else they stay
                // ordinary property_values.
                IAO_EXPAND_EXPRESSION_TO => e.expand_expression_to.push((val, axanns.clone())),
                IAO_EXPAND_ASSERTION_TO => e.expand_assertion_to.push((val, axanns.clone())),
                _ if is_iri && ctx.metadata_tags.contains(prop) => {
                    let val = match &ann.av {
                        AnnotationValue::IRI(i) => ctx.id(i.as_ref()),
                        _ => val,
                    };
                    // An annotation assertion with an IRI value on a [Term] is a
                    // `relationship:` iff the property is a metadata tag (it
                    // carries `oboInOwl:is_metadata_tag`), else a
                    // `property_value:`. In a [Typedef] it is always a
                    // `property_value:`. The subject's stanza type is only known at
                    // write time, so defer the routing. Note: a shorthand alone does
                    // NOT qualify — `rdfs:seeAlso` has a `seeAlso` shorthand but no
                    // `is_metadata_tag`, so it stays a `property_value:`.
                    e.rel_or_pv.push((ctx.property_id(prop), val, axanns.clone(), hash()));
                }
                _ => {
                    // Everything else is an OBO `property_value:`. An IRI value is a
                    // plain CURIE, never a shorthand (`seeAlso UBPROP:0000113`, not
                    // `seeAlso dental_formula`).
                    let val = match &ann.av {
                        AnnotationValue::IRI(i) => ctx.id(i.as_ref()),
                        _ => val,
                    };
                    e.property_values.push((ctx.property_id(prop), val, is_iri, dt, axanns.clone(), hash()));
                }
            },
        },
    }
}

/// An IRI as the value of a `{key="…"}` qualifier or as a synonym's type: a
/// CURIE in a prefix the document declares, for an IRI outside the obo PURL
/// space (`vocab:ManualMappingCuration` where the header binds `vocab:` to
/// `https://w3id.org/semapv/vocab/`), and otherwise the identifier
/// [`iri_identifier`] gives it.
fn qualifier_iri_value(ctx: &Ctx, iri: &str) -> String {
    if !iri.starts_with(OBO_BASE) {
        if let Some(curie) = ctx.declared_curie(iri) {
            return curie;
        }
    }
    let id = iri_identifier(iri);
    if Behaviour::OboIdsLoseTheAddress.is_reproduced() || ctx.address(&id).as_deref() == Some(iri) {
        id
    } else {
        iri.to_string()
    }
}

/// The OBO identifier of an IRI by the rows of OBO 1.4's table 5.9.2, with no
/// declared prefix: an `{xref="…"}` qualifier's ECTO `Properties` for
/// `…/wiki/Clay#Properties`, ENVO's `Arete:(landform)` for
/// `…/wiki/Arete_%28landform%29`, an ORCID IRI whole.
///
/// The id is the text after the IRI's last `/`. Parts are split as Java's
/// `String.split` splits, dropping empty trailing parts.
///
/// - With `#_` in it, the first two parts around `#_`, joined by `:`
///   (`…/ubprop#_upper` → `ubprop:upper`).
/// - Else with `#`, the second part around `#`, after `owl:`, `rdf:` or
///   `rdfs:` when the first part is that name (`…/x#y_z` → `y_z`).
/// - Else in two parts around `_`, the first, `:` and the second URL-decoded
///   (`A_b+c` → `A:b c`). A second part that is not a URL encoding is kept as
///   it is.
/// - Else in more than two parts around `_` with the last all digits, the
///   parts joined by `_`, the last by `:` (`NCBITaxon_Union_0000030` →
///   `NCBITaxon_Union:0000030`).
/// - Else the IRI itself.
pub(crate) fn iri_identifier(iri: &str) -> String {
    let id = match iri.rfind('/') {
        Some(i) => &iri[i + 1..],
        None => iri,
    };
    let parts = java_split(id, "#_");
    if parts.len() > 1 {
        return format!("{}:{}", parts[0], parts[1]);
    }
    let parts = java_split(id, "#");
    if parts.len() > 1 {
        let prefix = if matches!(parts[0], "owl" | "rdf" | "rdfs") { format!("{}:", parts[0]) } else { String::new() };
        return format!("{prefix}{}", parts[1]);
    }
    let parts = java_split(id, "_");
    if parts.len() == 2 && !id.contains('#') {
        let local = java_url_decode(parts[1]).unwrap_or_else(|| parts[1].to_string());
        return format!("{}:{local}", parts[0]);
    }
    if parts.len() > 2 && !id.contains('#') && parts[parts.len() - 1].bytes().all(|b| b.is_ascii_digit()) {
        let (last, rest) = parts.split_last().expect("more than two parts");
        return format!("{}:{last}", rest.join("_"));
    }
    iri.to_string()
}

/// `s` split around `sep` as Java's `String.split` splits it: a text with no
/// `sep` is one part, and empty parts at the end are dropped.
fn java_split<'a>(s: &'a str, sep: &str) -> Vec<&'a str> {
    let mut parts: Vec<&str> = s.split(sep).collect();
    if parts.len() > 1 {
        while parts.last() == Some(&"") {
            parts.pop();
        }
    }
    parts
}

/// `s` URL-decoded as Java's `URLDecoder` decodes UTF-8: `+` is a space, and
/// each run of `%XY` escapes is a run of bytes read as UTF-8, a malformed
/// sequence as U+FFFD. `None` for a `%` not followed by two characters that
/// read as a byte, which `URLDecoder` refuses.
fn java_url_decode(s: &str) -> Option<String> {
    if !s.contains(['+', '%']) {
        return Some(s.to_string());
    }
    // `Integer.parseInt(two chars, 16)`: two hex digits, or a sign and one,
    // and not below zero.
    let byte = |a: char, b: char| -> Option<u8> {
        let digit = |c: char| c.to_digit(16);
        match a {
            '+' => digit(b).map(|d| d as u8),
            '-' => (digit(b)? == 0).then_some(0),
            _ => Some((digit(a)? * 16 + digit(b)?) as u8),
        }
    };
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '+' => {
                out.push(' ');
                i += 1;
            }
            '%' => {
                let mut bytes = Vec::new();
                while i < chars.len() && chars[i] == '%' {
                    let (a, b) = (chars.get(i + 1)?, chars.get(i + 2)?);
                    bytes.push(byte(*a, *b)?);
                    i += 3;
                }
                out.push_str(&String::from_utf8_lossy(&bytes));
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    Some(out)
}

/// The part of an `xref:` clause's axiom annotations that distinguishes it from
/// another clause on the same value.
///
/// A literal `rdfs:label` on the axiom is the xref's own description: it is
/// consumed into the xref rather than becoming one of the clause's qualifiers, and
/// two xrefs are equal when their ids are, descriptions notwithstanding. So the
/// description is invisible to the redundancy check while every other qualifier is
/// not.
fn xref_dedup_anns(anns: &BTreeSet<Annotation<RcStr>>) -> BTreeSet<Annotation<RcStr>> {
    anns.iter()
        .filter(|a| {
            !(a.ap.0.as_ref() == "http://www.w3.org/2000/01/rdf-schema#label"
                && matches!(a.av, AnnotationValue::Literal(_)))
        })
        .cloned()
        .collect()
}

/// Render an annotation value: (obo-text, is_iri, datatype-curie).
fn ann_value_ctx(ctx: &Ctx, av: &AnnotationValue<RcStr>) -> (String, bool, Option<String>) {
    match av {
        AnnotationValue::Literal(lit) => match lit {
            Literal::Simple { literal } => (literal.clone(), false, None),
            Literal::Language { literal, .. } => (literal.clone(), false, None),
            Literal::Datatype { literal, datatype_iri } => {
                let dt = datatype_iri.as_ref();
                // xsd:string is the OBO default, and rdf:PlainLiteral reads as it;
                // omit both. Other XSD datatypes render as `xsd:NAME`, and any other
                // datatype as its full IRI.
                let dt = if dt == "http://www.w3.org/2001/XMLSchema#string"
                    || dt == "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral"
                {
                    None
                } else if let Some(local) = dt.strip_prefix("http://www.w3.org/2001/XMLSchema#") {
                    Some(format!("xsd:{local}"))
                } else {
                    Some(dt.to_string())
                };
                (literal.clone(), false, dt)
            }
        },
        AnnotationValue::IRI(i) => (ctx.id(i.as_ref()), true, None),
        AnnotationValue::AnonymousIndividual(a) => (anon_node_id(a.0.as_ref()), false, None),
    }
}

/// An anonymous individual as a clause value: its node id, `_:genid2147483648`.
fn anon_node_id(label: &str) -> String {
    if label.starts_with("_:") {
        label.to_string()
    } else {
        format!("_:{label}")
    }
}

/// The canonical OBO tag for an annotation property used as a qualifier key.
/// `None` means the property has no canonical tag and falls back to its bare
/// `oboInOwl#` local name or a CURIE. Entries whose tag equals the `oboInOwl#`
/// local name (`consider`, `created_by`, `id`, `shorthand`, `treat-xrefs-*` …) are
/// omitted: the local-name fallback already yields them.
fn qualifier_key_tag(p: &str) -> Option<&'static str> {
    match p {
        "http://purl.obolibrary.org/obo/IAO_0000115" => Some("def"),
        "http://purl.obolibrary.org/obo/IAO_0000424" => Some("expand_expression_to"),
        "http://purl.obolibrary.org/obo/IAO_0000425" => Some("expand_assertion_to"),
        "http://purl.obolibrary.org/obo/IAO_0000427" => Some("is_anti_symmetric"),
        "http://purl.obolibrary.org/obo/IAO_0100001" => Some("replaced_by"),
        "http://www.w3.org/2000/01/rdf-schema#comment" => Some("comment"),
        "http://www.w3.org/2000/01/rdf-schema#label" => Some("name"),
        "http://www.w3.org/2002/07/owl#deprecated" => Some("is_obsolete"),
        _ => p.strip_prefix(OIO).and_then(|l| match l {
            "NamespaceIdRule" => Some("namespace-id-rule"),
            "SubsetProperty" => Some("subsetdef"),
            "SynonymTypeProperty" => Some("synonymtypedef"),
            "hasAlternativeId" => Some("alt_id"),
            "hasBroadSynonym" => Some("BROAD"),
            "hasDbXref" => Some("xref"),
            "hasExactSynonym" => Some("EXACT"),
            "hasNarrowSynonym" => Some("NARROW"),
            "hasOBOFormatVersion" => Some("format-version"),
            "hasOBONamespace" => Some("namespace"),
            "hasRelatedSynonym" => Some("RELATED"),
            "hasScope" => Some("scope"),
            "hasSynonymType" => Some("has_synonym_type"),
            "inSubset" => Some("subset"),
            _ => None,
        }),
    }
}

/// Decompose an axiom-annotation set into the OBO pieces a stanza line carries:
/// the `[dbxref…]` list and the `{key=value}` qualifiers. An
/// `oboInOwl:hasSynonymType` is a qualifier like any other
/// (`{has_synonym_type="…"}`); only a `synonym:` clause has a place of its own
/// for it ([`synonym_ann_pieces`]).
fn ax_ann_pieces(ctx: &Ctx, anns: &BTreeSet<Annotation<RcStr>>) -> (Vec<DbXref>, Vec<Qual>) {
    let (dbxrefs, _, quals) = ann_pieces(ctx, anns, false);
    (dbxrefs, quals)
}

/// [`ax_ann_pieces`] for a `synonym:` clause: the `[dbxref…]` list, the synonym
/// type, and the other qualifiers. The type is the id of the last
/// `oboInOwl:hasSynonymType` in the natural order. One given as a literal is the
/// id of nothing: the clause has no type, whatever other type it is given.
fn synonym_ann_pieces(
    ctx: &Ctx,
    anns: &BTreeSet<Annotation<RcStr>>,
) -> (Vec<DbXref>, Option<String>, Vec<Qual>) {
    ann_pieces(ctx, anns, true)
}

/// The pieces of [`ax_ann_pieces`] and [`synonym_ann_pieces`]: `synonym` says
/// whether a synonym type is a token of the clause or a qualifier.
fn ann_pieces(
    ctx: &Ctx,
    anns: &BTreeSet<Annotation<RcStr>>,
    synonym: bool,
) -> (Vec<DbXref>, Option<String>, Vec<Qual>) {
    // Each dbxref keeps its value-is-IRI flag: a `hasDbXref` whose value is an IRI
    // (`<https://doi.org/…>`) hashes as an IRI in the `{xref=…}` block order, a
    // literal (`"PMID:…"`) as a literal — CL:4033035's mixed pair depends on it.
    let mut dbxrefs: Vec<DbXref> = Vec::new();
    let mut syn_type = None;
    // (annotation property IRI, rendered qualifier name, value, value-is-IRI).
    // The IRI and is-IRI flag feed the hash used to reorder the block.
    let mut quals: Vec<Qual> = Vec::new();
    // The annotations in the natural order, which is the order they are added
    // to a clause or to the hash set some clauses pass them through.
    let mut ordered: Vec<&Annotation<RcStr>> = anns.iter().collect();
    ordered.sort_by(|a, b| ctx.order.annotation(a, b));
    for (rank, a) in ordered.into_iter().enumerate() {
        let p = a.ap.0.as_ref();
        let (val, is_iri, _dt) = match &a.av {
            AnnotationValue::IRI(i) => (qualifier_iri_value(ctx, i.as_ref()), true, None),
            _ => ann_value_ctx(ctx, &a.av),
        };
        match p {
            _ if p == format!("{OIO}hasDbXref") => {
                // A `def:`/`synonym:` bracket keeps an IRI whole (ECTO's `def: "…"
                // [https://en.wikipedia.org/wiki/Drop_%28liquid%29]`); an
                // `{xref="…"}` qualifier spells it as any qualifier does.
                let raw = match &a.av {
                    AnnotationValue::IRI(i) => i.as_ref().to_string(),
                    _ => val.clone(),
                };
                let description = a.ann.iter().filter(|_| !Behaviour::OboReadingLosesDescriptions.is_reproduced()).find_map(|a| match &a.av {
                    AnnotationValue::Literal(l) if a.ap.0.as_ref() == RDFS_LABEL => Some(l.literal().clone()),
                    _ => None,
                });
                dbxrefs.push((raw, is_iri, val, rank, description));
            }
            _ if synonym && p == format!("{OIO}hasSynonymType") => syn_type = is_iri.then_some(val),
            // `oboInOwl:all_only` is an internal marker for an all-some
            // (`∀R.F ⊓ ∃R.F`) translation, not an OBO qualifier — it is never
            // written out as `{all_only="true"}`, so skip it.
            _ if p == format!("{OIO}all_only") => {}
            _ => {
                // The remaining annotation properties become `{key="value"}`
                // qualifiers under the canonical OBO tag for them. `rdfs:label`
                // is `name` (CL's CELLxGENE `seeAlso` links all carry one) and
                // `oboInOwl:SynonymTypeProperty` — the *other* spelling of a
                // synonym type, used by CL's `hasRelatedSynonym` axioms — is
                // `synonymtypedef`, not its bare local name.
                // The qualifier key is a canonical
                // OBO tag when the property has one (`def`, `xref`, `scope`,
                // the synonym scopes …), else the bare `oboInOwl#` local name
                // (`source`, `notes`, `created_by` …), else a plain CURIE — never an
                // `oboInOwl:shorthand` (so `editor_note` → `IAO:0000116`,
                // `dc-contributor` → `terms:contributor`).
                // Under the OWL API 4.5.6 profile a property with neither is
                // named by its whole IRI.
                let key = if let Some(tag) = qualifier_key_tag(p) {
                    tag.to_string()
                } else if ctx.owlapi_456 && !p.starts_with(OIO) {
                    let vocabulary = vocabulary_id(p).filter(|_| reads_vocabulary_ids());
                    vocabulary.unwrap_or_else(|| p.to_string())
                } else if p == RDFS_SEEALSO {
                    "seeAlso".to_string()
                } else if let Some(local) = p.strip_prefix(OIO) {
                    local.to_string()
                } else {
                    ctx.id(p)
                };
                let (raw, dtf, langf, _) = av_lit_parts(&a.av);
                let key = if Behaviour::OboIdsLoseTheAddress.is_reproduced() || ctx.is_the_key_of(&key, p) {
                    key
                } else {
                    vocabulary_id(p).unwrap_or_else(|| p.to_string())
                };
                quals.push((p.to_string(), key, val, is_iri, dtf, langf, raw, rank));
            }
        }
    }
    dbxrefs.sort_by(|a, b| fold(&a.0).cmp(&fold(&b.0)));
    // Default (`property_value`, `relationship`, `is_a`, `intersection_of`) order:
    // these qualifiers come straight from the axiom's sorted annotations, as
    // `quals` holds them. The xref/comment/def/synonym/subset tags override this
    // with `owlapi_hashset_order`, because their qualifiers pass through a hash
    // set on the way out.
    (dbxrefs, syn_type, quals)
}

/// The dbxrefs of an annotation set rendered as `{xref="…"}` qualifiers. Only
/// `def:` and `synonym:` have the bracket-list syntax; every other tag
/// (comment, relationship, property_value, …) carries its provenance as an
/// `xref` qualifier, as in CL's `comment: … {xref="PMID:26106328"}`.
/// One `{name="value"}` qualifier: (annotation property IRI, rendered qualifier
/// name, value, value-is-IRI). The IRI and is-IRI flag exist only to reconstruct
/// the annotation hash; [`plain`] drops them just before rendering.
/// One `{key="value"}` qualifier. The trailing fields exist only to rebuild the
/// annotation hash that decides the block's order; [`plain`] drops
/// them just before rendering. The RAW value is kept alongside the rendered one
/// because the hash is over the full IRI, not the CURIE the qualifier prints
/// (`https://w3id.org/semapv/vocab/LexicalMatching`, not `vocab:LexicalMatching`).
/// The last field is the annotation's place among the axiom's annotations in
/// the natural order.
type Qual = (String, String, String, bool, Option<String>, Option<String>, String, usize);

/// One `hasDbXref` of an axiom: its value as written (an IRI whole), whether
/// that is an IRI, the value as an `{xref="…"}` qualifier spells it, and the
/// annotation's place among the axiom's annotations in the natural order, and the
/// description the annotation is labelled with, which a bracket list has a place for.
type DbXref = (String, bool, String, usize, Option<String>);

/// Drop the hash-only fields, leaving what `render_quals` prints.
fn plain(quals: &[Qual]) -> Vec<(String, String)> {
    quals.iter().map(|(_, k, v, ..)| (k.clone(), v.clone())).collect()
}

// --- Qualifier block ordering --------------------------------------------------
//
// A `{…}` qualifier block comes out of a hash set with no sort applied, so its
// order is hash-bucket order — a pure function of each annotation's hash. The OBO
// spec does not define that order, but released files such as CL's `cl.obo` carry
// it, and a `.obo` whose blocks come out in any other order rewrites lines whose
// content never changed. Reproducing it means reproducing the hash and the bucket
// walk:
//
//   IRI hash               = jhash(namespace) + jhash(remainder)     (NCName split)
//   annotation property    = IRI hash + 188077
//   literal(xsd:string)    = 3231644899 + jhash(value) * 65536
//   annotation             = 31*property hash + value hash + 6064871
//
// where jhash is the 31-multiplier string hash over UTF-16 units. Every seed here
// is part of the on-disk order, so changing one changes every release diff.

/// The 31-multiplier string hash: `s[0]*31^(n-1) + … + s[n-1]`, over UTF-16 code
/// units, wrapping in `i32`.
pub(crate) fn java_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for u in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(u as i32);
    }
    h
}

fn is_xml_name_start(c: u32) -> bool {
    c == b':' as u32
        || (b'A' as u32..=b'Z' as u32).contains(&c)
        || c == b'_' as u32
        || (b'a' as u32..=b'z' as u32).contains(&c)
        || (0xC0..=0xD6).contains(&c)
        || (0xD8..=0xF6).contains(&c)
        || (0xF8..=0x2FF).contains(&c)
        || (0x370..=0x37D).contains(&c)
        || (0x37F..=0x1FFF).contains(&c)
        || (0x200C..=0x200D).contains(&c)
        || (0x2070..=0x218F).contains(&c)
        || (0x2C00..=0x2FEF).contains(&c)
        || (0x3001..=0xD7FF).contains(&c)
        || (0xF900..=0xFDCF).contains(&c)
        || (0xFDF0..=0xFFFD).contains(&c)
        || (0x10000..=0xEFFFF).contains(&c)
}

fn is_xml_name_char(c: u32) -> bool {
    is_xml_name_start(c)
        || c == b'-' as u32
        || c == b'.' as u32
        || (b'0' as u32..=b'9' as u32).contains(&c)
        || c == 0xB7
        || (0x0300..=0x036F).contains(&c)
        || (0x203F..=0x2040).contains(&c)
}

/// The byte index where the local part
/// (NCName suffix) begins, or `None` when the string has no such suffix (the
/// whole string is then the namespace). `:` is not an NCName char.
pub(crate) fn ncname_suffix_index(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() > 1 && b[0] == b'_' && b[1] == b':' {
        return None;
    }
    if s.is_ascii() {
        return crate::owlapi_hash::ascii_ncname_suffix_index(b);
    }
    let mut index = None;
    for (i, ch) in s.char_indices().rev() {
        let cp = ch as u32;
        if cp != ':' as u32 && is_xml_name_start(cp) {
            index = Some(i);
        }
        if !(cp != ':' as u32 && is_xml_name_char(cp)) {
            break;
        }
    }
    index
}

/// The IRI hash: `hash(namespace) + hash(remainder)`, split at the NCName suffix.
pub(crate) fn owlapi_iri_hash(iri: &str) -> i32 {
    match ncname_suffix_index(iri) {
        Some(i) => java_hash(&iri[..i]).wrapping_add(java_hash(&iri[i..])),
        None => java_hash(iri),
    }
}

/// The literal hash for a plain `xsd:string` literal (no language tag) — the only
/// literal kind CL puts in a qualifier.
fn owlapi_literal_hash(value: &str) -> i32 {
    (3231644899u32 as i32).wrapping_add(java_hash(value).wrapping_mul(65536))
}

const XSD_STRING_IRI: &str = "http://www.w3.org/2001/XMLSchema#string";
const RDF_PLAIN_LITERAL_IRI: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#PlainLiteral";

/// The literal hash for any literal. `xsd:string` and `rdf:langString` normalize to
/// `rdf:PlainLiteral` before hashing, so a plain or language literal keeps the
/// `owlapi_literal_hash` base; a typed literal shifts the base by its datatype's
/// IRI-hash difference from `rdf:PlainLiteral`; a language tag then folds in as
/// `base*37 + hash(lang)`.
fn owlapi_lit_hash(value: &str, datatype: Option<&str>, lang: Option<&str>) -> i32 {
    // The datatype the literal hashes UNDER, which also decides how the value
    // itself contributes: a typed number contributes the number, so
    // `"20"^^xsd:integer` and `"20"^^xsd:string` do not hash alike.
    let dt = match datatype {
        Some(d) if d != XSD_STRING_IRI => d,
        _ => RDF_PLAIN_LITERAL_IRI,
    };
    let jv = crate::owlapi_hash::literal_payload_hash(value, dt);
    let d = owlapi_iri_hash(dt)
        .wrapping_sub(owlapi_iri_hash(RDF_PLAIN_LITERAL_IRI))
        .wrapping_mul(37);
    let base = (3231644899u32 as i32).wrapping_add(d).wrapping_add(jv);
    match lang {
        Some(l) => base.wrapping_mul(37).wrapping_add(java_hash(l)),
        None => base,
    }
}

/// The `(value, datatype, language)` the literal hash needs from an annotation
/// value; an IRI value returns its IRI in `value` with `is_iri` true.
pub(crate) fn av_lit_parts(av: &AnnotationValue<RcStr>) -> (String, Option<String>, Option<String>, bool) {
    match av {
        AnnotationValue::IRI(i) => (i.as_ref().to_string(), None, None, true),
        AnnotationValue::Literal(Literal::Simple { literal }) => (literal.clone(), None, None, false),
        AnnotationValue::Literal(Literal::Language { literal, lang }) => {
            (literal.clone(), None, Some(lang.clone()), false)
        }
        AnnotationValue::Literal(Literal::Datatype { literal, datatype_iri }) => {
            (literal.clone(), Some(datatype_iri.as_ref().to_string()), None, false)
        }
        _ => (String::new(), None, None, false),
    }
}

/// The hash of an annotation of `prop_iri` whose value is an IRI (`is_iri`) or a
/// literal with the given datatype and language.
pub(crate) fn owlapi_annotation_hash_full(
    prop_iri: &str,
    value: &str,
    datatype: Option<&str>,
    lang: Option<&str>,
    is_iri: bool,
) -> i32 {
    let prop = owlapi_iri_hash(prop_iri).wrapping_add(188077);
    let val = if is_iri {
        owlapi_iri_hash(value)
    } else {
        owlapi_lit_hash(value, datatype, lang)
    };
    31i32.wrapping_mul(prop).wrapping_add(val).wrapping_add(6064871)
}

/// The hash bucket of one `rdfs:label` annotation-assertion axiom, for a
/// table of `cap` — the axiom hash (subject IRI, `rdfs:label`, the literal
/// value hash for its plain/language kind, then its annotation-collection hash)
/// spread into `cap` buckets.
fn owlapi_label_bucket(subj: &str, value: &str, lang: Option<&str>, coll: i32, cap: usize) -> usize {
    owlapi_aa_bucket(owlapi_label_axiom_hash(subj, value, lang, coll), cap)
}

/// The raw hash of an `rdfs:label` annotation-assertion axiom, before
/// it is spread into a bucket. Split out of [`owlapi_label_bucket`] so a tie inside
/// one bucket can be broken on the finer value.
fn owlapi_label_axiom_hash(subj: &str, value: &str, lang: Option<&str>, coll: i32) -> i32 {
    let mut h: i32 = 739;
    h = h.wrapping_mul(31).wrapping_add(owlapi_iri_hash(subj));
    h = h
        .wrapping_mul(31)
        .wrapping_add(owlapi_iri_hash(RDFS_LABEL).wrapping_add(188077));
    let vh = match lang {
        None => owlapi_literal_hash(value),
        Some(l) => owlapi_literal_hash(value).wrapping_mul(37).wrapping_add(java_hash(l)),
    };
    h = h.wrapping_mul(31).wrapping_add(vh);
    h = h.wrapping_mul(31).wrapping_add(coll);
    h
}

/// The display name for a subject's `! label` comments: the `rdfs:label` whose
/// axiom lands in the minimum bucket of the hash table holding all of the
/// subject's annotation-assertion axioms.
///
/// The bucket pick is applied only when it is unambiguous — every label axiom has
/// no annotations AND the labels fall in distinct buckets (a within-bucket tie is decided by
/// insertion order, which an unordered model cannot recover). That settles the
/// clean multi-label cases (OBI:0000295, PR:000003918, part_of). Otherwise — the
/// multilingual terms with `{source}`-annotated labels (GSSO) whose buckets collide
/// — the tie falls to the un-annotated label, and failing that to the
/// fold-maximum.
fn pick_comment_name(ctx: &Ctx, subj_iri: &str, sd: &SubjData) -> Option<String> {
    if sd.label_axioms.is_empty() {
        return None;
    }
    {
        let cap = owlapi_set_cap(sd.ann_count.max(1));
        let buckets: Vec<usize> = sd
            .label_axioms
            .iter()
            .map(|(v, lang, anns)| {
                owlapi_label_bucket(subj_iri, v, lang.as_deref(), axiom_annotations_hash(anns, ctx.order), cap)
            })
            .collect();
        if std::env::var("OM_LABEL_DEBUG").is_ok() {
            let rows: Vec<String> = sd
                .label_axioms
                .iter()
                .zip(buckets.iter())
                .map(|((v, lang, anns), b)| {
                    let h = owlapi_label_axiom_hash(
                        subj_iri,
                        v,
                        lang.as_deref(),
                        axiom_annotations_hash(anns, ctx.order),
                    );
                    format!(
                        "{b}\u{1}{h}\u{1}{}\u{1}{}\u{1}{}",
                        lang.clone().unwrap_or_default(),
                        anns.len(),
                        v
                    )
                })
                .collect();
            eprintln!(
                "[label]\t{subj_iri}\t{}\t{cap}\t{}",
                sd.ann_count,
                rows.join("\u{2}")
            );
        }
        // The subject's set is filled from the document-wide set of every
        // annotation assertion, so two labels in one bucket of the subject's
        // table stand in that larger table's order.
        let all = AA_ALL_CAP.with(|c| c.get()).max(16);
        let keys: Vec<(usize, usize)> = sd
            .label_axioms
            .iter()
            .zip(buckets.iter())
            .map(|((v, lang, anns), b)| {
                let h = owlapi_label_axiom_hash(subj_iri, v, lang.as_deref(), axiom_annotations_hash(anns, ctx.order));
                (*b, owlapi_aa_bucket(h, all))
            })
            .collect();
        if let Some(min) = keys.iter().min() {
            if keys.iter().filter(|k| *k == min).count() == 1 {
                let i = keys.iter().position(|k| k == min).unwrap();
                return Some(sd.label_axioms[i].0.clone());
            }
        }
        let mut sorted = buckets.clone();
        sorted.sort_unstable();
        sorted.dedup();
        // Unambiguous only: distinct buckets (a same-bucket tie would need the
        // unrecoverable parse-insertion order).
        if sorted.len() == buckets.len() {
            let (i, _) = buckets.iter().enumerate().min_by_key(|(_, b)| **b).unwrap();
            return Some(sd.label_axioms[i].0.clone());
        }
        // Two labels in the SAME bucket. Colliding entries chain in insertion order,
        // and in RDF/XML the plain assertion is parsed inside the class element while an
        // ANNOTATED one is only created once its `owl:Axiom` block is read — so the
        // un-annotated label heads the chain and wins.
        //
        // That is the mechanically justified choice, and it is NOT reliable: over
        // 300 real translated MONDO classes (782 `! …` comments) every non-tied case
        // is correct and only the 13 ties err — 6 of them under this rule, and the
        // OPPOSITE rule ("prefer annotated") gets those 6 right and the other 6
        // wrong, with zero overlap. So neither is the rule; a tie is decided by the
        // true insertion order of ALL the subject's assertions into the chain, which
        // an unordered model cannot reconstruct. Closing the last ~1,286 lines of
        // `mondo-international.obo` means recording per-subject label order at read
        // time, the way `owl_label_order` already records label order.
        // `OM_LABEL_DEBUG=1` prints ann_count / cap / buckets per subject.
        let lo = *sorted.first().unwrap();
        let tied: Vec<usize> = (0..buckets.len()).filter(|&i| buckets[i] == lo).collect();
        if tied.len() > 1 {
            // Colliding assertions chain in the order they were read, and the
            // display name is overwritten as the chain is walked. The source
            // document's order is the record of that; `RO_0002314`'s two labels
            // collide in bucket 14 of a 16-slot table and EFO 3.93's comments take
            // "inheres in part of", written second, over "characteristic of part
            // of".
            if let Some(order) = ctx.label_order.get(subj_iri) {
                let first = tied
                    .iter()
                    .copied()
                    .max_by_key(|&i| {
                        order
                            .iter()
                            .position(|v| *v == sd.label_axioms[i].0)
                            .unwrap_or(usize::MAX)
                    })
                    .unwrap();
                if order.iter().any(|v| *v == sd.label_axioms[first].0) {
                    return Some(sd.label_axioms[first].0.clone());
                }
            }
            let bare: Vec<usize> = tied
                .iter()
                .copied()
                .filter(|&i| sd.label_axioms[i].2.is_empty())
                .collect();
            let cands = if bare.is_empty() { tied } else { bare };
            if cands.len() == 1 {
                return Some(sd.label_axioms[cands[0]].0.clone());
            }
            // A model built in memory carries no document to have read an order
            // from. See the fold-maximum note below.
            return cands
                .iter()
                .map(|&i| &sd.label_axioms[i].0)
                .max_by(|a, b| fold(a).cmp(&fold(b)))
                .cloned();
        }
    }
    // Within-bucket tie: the LAST one wins. `RO_0004024` carries "disease causes
    // disruption of" and "disease disrupts", both landing in bucket 3 of a 16-slot
    // table, and the comment takes whichever is written SECOND — swapping the two
    // `AnnotationAssertion` lines in the input flips the answer. Colliding keys
    // chain in insertion order and the display name is overwritten as the chain is
    // walked, so the last one through wins.
    //
    // owlmake's model is an unordered set, so document order is not recoverable
    // here; the fold-MAXIMUM stands in for it, which is what both observed cases
    // resolve to — "disease disrupts" over "disease causes disruption of" for
    // `mondo.obo`, and the Japanese label over the English one for the ~1,288
    // `! …` comments in `mondo-international.obo` (CJK sorts above ASCII).
    // Preferring a language-NEUTRAL label instead is exactly backwards for the
    // translated MONDO products.
    sd.label_axioms
        .iter()
        .max_by(|a, b| fold(&a.0).cmp(&fold(&b.0)))
        .map(|(v, _, _)| v.clone())
}

/// The bucket an axiom hash falls in, for a table of `cap`
/// (a power of two): `spread(h) & (cap - 1)` with the spreader
/// `h ^ (h >>> 16)`. This is the position in the per-subject assertion-set
/// walk, so clauses left tied by the value comparison (same value,
/// differing only in qualifiers) come out in ascending bucket order.
fn owlapi_aa_bucket(hash: i32, cap: usize) -> usize {
    let h = hash as u32;
    let spread = h ^ (h >> 16);
    (spread as usize) & (cap - 1)
}

thread_local! {
    /// The table size of the set holding EVERY annotation assertion of the
    /// document being written; a subject's own set is filled from it.
    static AA_ALL_CAP: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Where an annotation assertion stands among its subject's: its bucket in
/// the subject's set, and within that bucket its place in the document-wide
/// set the subject's was filled from.
fn aa_set_key(hash: i32, cap: usize) -> u64 {
    let all = AA_ALL_CAP.with(|c| c.get()).max(16);
    ((owlapi_aa_bucket(hash, cap) as u64) << 32) | owlapi_aa_bucket(hash, all) as u64
}

/// Table size of the hash set after `n` incremental adds: start
/// at 16, double whenever the size exceeds 0.75·capacity.
pub(crate) fn owlapi_set_cap(n: usize) -> usize {
    let mut cap = 16usize;
    while n * 4 > cap * 3 {
        cap <<= 1;
    }
    cap
}

/// Reorder a qualifier list into hash-set iteration order for the annotations'
/// hashes. A synthetic qualifier (a writer-invented
/// `gci_*`/`all_some`/`cardinality`, marked by a `\u{FFFF}` sentinel in its IRI
/// slot) is not a real annotation; those are appended after, in name
/// order, since a clause never carries more than one and their order is moot. The set was
/// made to hold `held` annotations.
fn owlapi_hashset_order(held: usize, quals: Vec<Qual>) -> Vec<Qual> {
    let (mut synthetic, real): (Vec<Qual>, Vec<Qual>) =
        quals.into_iter().partition(|q| q.0.starts_with('\u{FFFF}'));
    synthetic.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.cmp(&b.2)));

    // Insertion order into the set is the axiom's annotations in the natural
    // order: property, then value, an IRI value by the IRI it is rather than by
    // its spelling.
    let mut items: Vec<Qual> = real;
    items.sort_by_key(|q| q.7);

    let cap = crate::owlapi_hash::copy_capacity(held);
    let mut buckets: Vec<Vec<Qual>> = vec![Vec::new(); cap];
    for q in items {
        let h = owlapi_annotation_hash_full(&q.0, &q.6, q.4.as_deref(), q.5.as_deref(), q.3) as u32;
        let spread = h ^ (h >> 16);
        buckets[(spread as usize) & (cap - 1)].push(q);
    }
    let mut out: Vec<Qual> = buckets.into_iter().flatten().collect();
    out.append(&mut synthetic);
    out
}

/// Merge the leftover `hasDbXref` annotations in as `xref="…"` qualifiers. They
/// take their place by that property's IRI like any other, rather than being
/// appended and the whole block re-sorted by rendered name.
fn quals_with_xrefs(dbxrefs: &[DbXref], quals: &[Qual]) -> Vec<(String, String)> {
    let mut out: Vec<Qual> = quals.to_vec();
    for (raw, is_iri, spelled, rank, _) in dbxrefs {
        out.push((format!("{OIO}hasDbXref"), "xref".to_string(), spelled.clone(), *is_iri, None, None, raw.clone(), *rank));
    }
    out.sort_by_key(|q| q.7);
    plain(&out)
}

/// Like [`quals_with_xrefs`], but ordering the `{…}` block by hash bucket rather
/// than by name. Used by the tags whose qualifiers pass through a hash set on the
/// way out: `xref`, `comment`, `def`, `synonym`, `subset`, and the tags of a
/// property chain. The set is made of all the `held` annotations the axiom has: those the
/// clause has another place for are taken out of it afterwards.
fn quals_with_xrefs_hashset(held: usize, dbxrefs: &[DbXref], quals: &[Qual]) -> Vec<(String, String)> {
    let mut out: Vec<Qual> = quals.to_vec();
    for (raw, is_iri, spelled, rank, _) in dbxrefs {
        out.push((format!("{OIO}hasDbXref"), "xref".to_string(), spelled.clone(), *is_iri, None, None, raw.clone(), *rank));
    }
    plain(&owlapi_hashset_order(held, out))
}

/// Order a `relationship:`/`is_a:`/`intersection_of:` clause's `{…}` qualifiers
/// by hash bucket, keyed on the qualifier itself:
/// `hash = 31*(31 + hash(key)) + hash(value)`.
/// This is distinct from the annotation ordering used for def/synonym/xref
/// blocks: on a relationship the axiom annotations (e.g. `source`) and the
/// synthesised `gci_relation`/`gci_filler`/`cardinality` qualifiers share one
/// set keyed by that qualifier hash, which is what puts UBERON's
/// `{gci_relation=…, gci_filler=…, source=…}` in the order it has.
fn qualifier_value_hashset_order(pairs: &[(String, String)]) -> Vec<(String, String)> {
    // Within a bucket, *insertion* order is kept (new nodes append to the tail), and
    // `gci_relation` is inserted before `gci_filler`, so a
    // same-bucket collision resolves relation-first — UBERON's
    // `{gci_relation="part_of", gci_filler="NCBITaxon:9443"}` (both bucket 6). Keep
    // `pairs` in caller order; do NOT sort.
    let items: Vec<(String, String)> = pairs.to_vec();
    let cap = crate::owlapi_hash::copy_capacity(items.len());
    let mut buckets: Vec<Vec<(String, String)>> = vec![Vec::new(); cap];
    for (k, v) in items {
        let hc = 31i32
            .wrapping_mul(31i32.wrapping_add(java_hash(&k)))
            .wrapping_add(java_hash(&v)) as u32;
        let spread = hc ^ (hc >> 16);
        buckets[(spread as usize) & (cap - 1)].push((k, v));
    }
    buckets.into_iter().flatten().collect()
}

/// Assemble a relationship-style clause's qualifiers — axiom-annotation quals
/// (`quals`), leftover `hasDbXref` (`xref="…"`), and synthesised clause quals
/// (`extra`: `gci_relation`/`gci_filler`/`cardinality`/`all_only`) — and order
/// them with [`qualifier_value_hashset_order`].
fn quals_relationship(dbxrefs: &[DbXref], quals: &[Qual], extra: &[(String, String)]) -> Vec<(String, String)> {
    if extra.is_empty() {
        // No synthesised qualifier: the plain relationship/is_a path sorts
        // the axiom-annotation qualifiers (by property IRI, then value).
        return quals_with_xrefs(dbxrefs, quals);
    }
    // A synthesised qualifier (gci_relation/gci_filler, cardinality, all_only)
    // routes the clause through the General-Class-Inclusion path: the
    // synthetic qualifiers come first, ordered among themselves by the qualifier
    // hash, and the axiom-annotation qualifiers (source, xref,
    // …) follow in the plain sorted order.
    let mut out = qualifier_value_hashset_order(extra);
    out.extend(quals_with_xrefs(dbxrefs, quals));
    out
}

/// Append another clause's qualifiers `more` to `quals`, as a clause absorbs
/// the conjuncts it stands for: a minimum or maximum cardinality `quals`
/// already states keeps the lesser minimum and the greater maximum, and every
/// other qualifier is appended, repeats included.
fn absorb_quals(quals: &mut Vec<(String, String)>, more: Vec<(String, String)>) {
    for (k, v) in more {
        let bound = matches!(k.as_str(), "minCardinality" | "maxCardinality");
        match quals.iter_mut().find(|(q, _)| *q == k) {
            Some((_, have)) if bound => {
                if let (Ok(a), Ok(b)) = (have.parse::<i64>(), v.parse::<i64>()) {
                    *have = if k == "minCardinality" { a.min(b) } else { a.max(b) }.to_string();
                }
            }
            _ => quals.push((k, v)),
        }
    }
}

fn render_quals(quals: &[(String, String)]) -> String {
    if quals.is_empty() {
        return String::new();
    }
    let inner: Vec<String> = quals.iter().map(|(k, v)| format!("{k}=\"{}\"", escape(v))).collect();
    format!(" {{{}}}", inner.join(", "))
}

fn render_bracket(dbxrefs: &[DbXref]) -> String {
    // Within a `[id, id, …]` list `,` separates ids, `]` ends the list and `:`
    // splits idspace from local id, so a literal one inside an id must be
    // escaped — e.g. a URL `…/cerebral_aneurysm_85\,P08772/` and the DOI
    // `doi:10.1023/a\:1018564904170`. Otherwise the round-trip re-parse would
    // split the id on the comma.
    let described = |(x, .., description): &DbXref| match description {
        Some(description) => format!("{} \"{}\"", escape_xref(x, true), escape(description)),
        None => escape_xref(x, true),
    };
    let escaped: Vec<String> = dbxrefs.iter().map(described).collect();
    format!("[{}]", escaped.join(", "))
}

/// A reference is annotated with the referent's label as a trailing
/// `! comment` — `is_a: CL:0000393 ! electrically responsive cell`. Every token of
/// the clause that has a label contributes (so a `relationship:` carries both the
/// relation's and the filler's, space-joined); tokens whose referent is unlabelled
/// or external contribute nothing, and if none is labelled there is no comment at
/// all. Only the *reference* tags get one: `xref:`, `subset:`, `alt_id:`,
/// `replaced_by:`, `consider:` and `holds_over_chain:` never do, as CL's `cl.obo`
/// shows.
/// [`label_comment`] for a clause written as `RELATION FILLER`. A relation given
/// by its OBO shorthand is already spelled as its own name, so it is not
/// repeated — `relationship: filtered_through UBERON:0000042 ! serous membrane`,
/// not `… ! filtered through serous membrane`. A relation given as a CURIE
/// (`BFO:0000050`) is labelled like anything else, and a shorthand in *value*
/// position still is (a [Typedef]'s `is_a: transitively_anteriorly_connected_to
/// ! transitively anteriorly connected to`), so this only applies to the head.
fn label_comment_pred(
    labels: &HashMap<String, String>,
    declared: &std::collections::HashSet<&str>,
    toks: &[&str],
) -> String {
    // The relation head contributes its own label to the `! comment` only when the
    // head's name resolves. It never does for a bare
    // shorthand (`part_of`, already spelled as its name), and for a CURIE it does
    // ONLY when the id is a mechanical OBO PURL (`RO:0000087` ⇐ obo/RO_0000087) —
    // NOT one shortened with a *declared* idspace prefix (`obo1:has_role` ⇐
    // obo#has_role, `efo:EFO_0000784` ⇐ .../efo/EFO_0000784), whose label is
    // omitted. `id_impl` only emits a declared-idspace prefix for a non-OBO-PURL
    // namespace, so "prefix is a declared idspace" is exactly "not an OBO PURL id".
    match toks.split_first() {
        // A single token is a value, not a relation head (an `intersection_of:`
        // genus, `efo:EFO_0000324 ! cell type`); label it like any reference.
        Some((_, [])) => label_comment(labels, toks),
        Some((rel, rest)) => {
            // ...and ALSO only when the relation's OBO id is CANONICAL: a mechanical
            // OBO PURL with an all-numeric local part (`BFO:0000050`, `RO:0000087`).
            // A letter-bearing local (`NCIT:R81`, `NCIT:C99999`) is not resolved as a
            // relation head even though it carries an rdfs:label:
            // `relationship: NCIT:R81 T:0000002 ! continuant` labels the target only.
            // (The filler is always name-resolved; this restriction is head-only.)
            let head_labelled = match rel.split_once(':') {
                None => false,
                Some((_p, local)) => {
                    // The all-numeric local part is the whole test. Every case the
                    // note above cites already fails on it — `obo1:has_role`,
                    // `efo:EFO_0000784`, `NCIT:R81` — so the extra "prefix is not a
                    // declared idspace" condition never decided any of them, and it
                    // is wrong where a declared idspace IS the entity's canonical OBO
                    // id: EFO declares `idspace: EFO http://www.ebi.ac.uk/efo/EFO_`,
                    // and `relationship: EFO:0000784 UBERON:0001004` must carry
                    // `! has_disease_location respiratory system`.
                    !local.is_empty() && local.bytes().all(|b| b.is_ascii_digit())
                }
            };
            if head_labelled {
                label_comment(labels, toks)
            } else {
                label_comment(labels, rest)
            }
        }
        None => String::new(),
    }
}

/// Shorten every `<http…>` inside an OBO macro template to what follows its
/// last `/`, as an `expand_expression_to:` is written: the stored literal
/// holds full IRIs (`<…/obo/BFO_0000051> some (…)`, `<…/2002/07/owl#Nothing>`)
/// but the OBO clause reads `BFO_0000051 some (…)`, `owl#Nothing`. (An
/// `expand_assertion_to:` is written as it is stored.) Blanks may stand before the `http`. An IRI of another scheme,
/// a token already written bare (`part_of`) and all white space, embedded
/// newlines included, are left exactly as they are.
fn shorten_macro_iris(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut rest = v;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let iri = after
            .find('>')
            .map(|close| &after[..close])
            .filter(|iri| iri.trim_start().starts_with("http") && !iri.trim_start().contains(['\n', '\r']));
        match iri {
            Some(iri) => {
                out.push_str(&iri[iri.rfind('/').map_or(0, |slash| slash + 1)..].replace('<', ""));
                rest = &after[iri.len() + 1..];
            }
            None => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn label_comment(labels: &HashMap<String, String>, toks: &[&str]) -> String {
    // A `! label` is appended for any referenced entity that has
    // one, keyed by its rendered id — including a full-IRI target such as
    // `http://identifiers.org/ncbigene/26468` (an `owl:Class` labelled "LHX6"). A
    // target with no label (an ORCID individual) simply isn't in `labels` and so
    // contributes nothing.
    let names: Vec<&str> = toks
        .iter()
        .filter_map(|t| labels.get(*t).map(|s| s.as_str()))
        .collect();
    if names.is_empty() {
        return String::new();
    }
    // The joined names are trimmed before the `" ! "` is prepended, so
    // leading/trailing whitespace in a LABEL never reaches the file. HPO's French
    // translations carry several — `"Mouvements involontaires "`,
    // `" Retard développemental…"` — and emitting them raw puts a stray space on 72
    // `is_a:` lines of `hp-fr.obo`. The trim strips code points <= U+0020, not
    // Unicode whitespace.
    let joined = names.join(" ");
    let trimmed = joined.trim_matches(|c: char| c <= '\u{20}');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!(" ! {trimmed}")
    }
}

/// Emit the lines of one repeated tag, sorted the way OBO orders clauses:
/// case-insensitively on the clause *value*, before the `{qualifier}` block and
/// the `! label` comment are appended. The sort is stable, so equal keys keep the
/// (deterministic) axiom order they were collected in.
/// Like [`write_sorted`], but collapses clauses that render to the SAME line: a frame
/// holds a clause once, and two axioms that differ only by a language tag or a datatype
/// (`"X"` and `"X"@en`) make one. A `property_value:` is the exception, one for each.
fn write_sorted_dedup<W: Write>(writer: &mut W, tag: &str, mut lines: Vec<(String, String)>) -> Result<()> {
    lines.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut seen = std::collections::HashSet::new();
    for (_, line) in lines {
        if seen.insert(line.clone()) {
            writeln!(writer, "{tag}: {line}")?;
        }
    }
    Ok(())
}

fn write_sorted<W: Write>(writer: &mut W, tag: &str, mut lines: Vec<(String, String)>) -> Result<()> {
    // A tag's clauses sort case-INSENSITIVELY (the `a.0` key is case-folded), then
    // break ties case-SENSITIVELY via the rendered line, which leads with the clause
    // value — `"Acetylcholine"` before `"acetylcholine"`. A residue of
    // same-value/different-qualifier clauses (e.g. three
    // `xref: CAS:64-19-7 {source=…}`) is left in the order it arrived in; the tags
    // where that order is load-bearing fold the axiom-set bucket into `a.0`
    // themselves.
    lines.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, line) in lines {
        writeln!(writer, "{tag}: {line}")?;
    }
    Ok(())
}

/// The id a relation's shorthand `id` stands for by the `xref:` clauses of its
/// frame: the first that is not the shorthand itself, or the last `RO` or `BFO`
/// one after it.
fn expanded_shorthand<'a>(id: &str, sd: &'a SubjData) -> Option<&'a str> {
    let mut xrefs: Vec<&str> = sd.xrefs.iter().map(|(x, ..)| xref_id_desc(x.trim()).0).filter(|x| *x != id).collect();
    xrefs.sort_unstable();
    let preferred = xrefs.iter().skip(1).rfind(|x| x.starts_with("RO") || x.starts_with("BFO"));
    preferred.or(xrefs.first()).copied()
}

fn write_stanza<W: Write>(
    out: &mut W,
    ctx: &Ctx,
    labels: &HashMap<String, String>,
    id: &str,
    iri: &str,
    sd: &SubjData,
    kind: Stanza2,
    aa_cap: usize,
    subclass_cap: usize,
    property_caps: &HashMap<&'static str, usize>,
) -> Result<()> {
    let mut frame: Vec<u8> = Vec::new();
    let writer = &mut frame;
    let typedef = matches!(kind, Stanza2::ObjectProperty | Stanza2::AnnotationProperty);
    // The document's declared idspace prefixes — a relation head shortened with
    // one of these is a non-OBO-PURL CURIE whose label is omitted from a
    // `relationship:`/`intersection_of:` `! comment` (see `label_comment_pred`).
    let declared_prefixes: std::collections::HashSet<&str> =
        ctx.idspaces.iter().map(|(p, _)| p.as_str()).collect();
    // The clauses of a relational tag come from the entity's axioms and from
    // annotations of a property with that tag (`tag_value_clauses`).
    let relating = |tag: &str, clauses, kind: &str| {
        let mut lines = relating_lines(ctx, labels, clauses, kind, property_caps);
        lines.extend(tag_value_clauses(ctx, labels, sd, tag));
        lines
    };
    // The stanza id is derived from the IRI (plus any relation shorthand) — an
    // `oboInOwl:id` annotation is *not* authoritative and is ignored. CL's
    // cl-base.owl carries five stale `oboInOwl:id "CL:99xxxxx"` from temporary-id
    // terms whose IRIs were long since renumbered; honouring them renames those
    // five stanzas.

    // --- The tags shared by [Term], [Typedef] and [Instance], in OBO's tag order. ---
    // A stanza with no `name:` is commented with the label its entity has in the
    // ontology's imports, the name its references are commented with.
    let named = sd.name.is_some() || !sd.extra_names.is_empty();
    match labels.get(id).filter(|_| !named) {
        Some(label) => writeln!(writer, "id: {id} ! {label}")?,
        None => writeln!(writer, "id: {id}")?,
    }
    if let Some(v) = sd.bool_tags.get("is_anonymous") {
        writeln!(writer, "is_anonymous: {v}")?;
    }
    // One `name:` clause per distinct `rdfs:label`, ordered by case-folded value,
    // then case-sensitive value, then the axiom-set bucket for value-ties. A
    // single-label entity yields one line; a multi-label one (OBI:0000295's
    // `is_input_of` / `is specified input of`) yields one each, with any qualifiers.
    if sd.name.is_some() || !sd.extra_names.is_empty() {
        // Collect the distinct labels to emit as `name:` clauses — one per distinct
        // `rdfs:label`. A relation carrying both a readable label and its underscore
        // form (`part of` + `part_of`, `results in fission of` +
        // `results_in_fission_of`) yields both `name:` lines: a label equal to the
        // entity's shorthand is NOT suppressed. Labels that render to the same
        // clause (BFO:0000050's `"part of"` and `"part of"@en`) collapse to one via
        // the value+annotation dedup, while OBI:0000295's two genuinely distinct
        // labels stay two.
        let mut items: Vec<(&String, &BTreeSet<Annotation<RcStr>>)> = Vec::new();
        for (t, a) in sd.name.iter().chain(sd.extra_names.iter()) {
            if t.is_empty() {
                continue;
            }
            if items.iter().any(|(t2, a2)| *t2 == t && *a2 == a) {
                continue;
            }
            items.push((t, a));
        }
        // Every distinct label is a `name:` clause. `name:` is single-valued in the
        // OBO *structure*, but that is a cardinality rule the structure check
        // enforces by REFUSING the document, not by silently keeping one clause —
        // so an entity with two genuinely different labels writes two lines, and
        // GSSO:000413's three write three.
        write_sorted(writer, "name", items.into_iter().map(|(text, anns)| {
            let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
            let coll = axiom_annotations_hash(anns, ctx.order);
            // The literal's LANGUAGE TAG is part of the axiom hash, so it has to be
            // recovered here — `sd.name`/`sd.extra_names` carry only the text.
            // Without it a `"X"@ja` label hashes as if it were plain, which lands it
            // in the wrong bucket and reverses the two `name:` lines whenever the
            // English and Japanese labels are the SAME STRING and the value
            // comparison therefore ties (MONDO:0019020 "PANDAS", MONDO:0018276
            // "CADDS", …).
            let lang = sd
                .label_axioms
                .iter()
                .find(|(v, _, a)| v == text && a == anns)
                .and_then(|(_, l, _)| l.clone());
            let bucket = aa_set_key(
                owlapi_label_axiom_hash(iri, text, lang.as_deref(), coll), aa_cap);
            let quals = quals_with_xrefs_hashset(anns.len(), &dbxrefs, &quals);
            (
                format!("{}\u{0}{}\u{1}{bucket:020}", fold(text), text),
                format!("{}{}", escape_name(text), render_quals(&quals)),
            )
        }).collect())?;
    }
    // A `namespace:` equal to the header `default-namespace` is suppressed (it is
    // implied); every other value is emitted, sorted by the clause comparison
    // (fold-min).
    let mut nss: Vec<&(String, BTreeSet<Annotation<RcStr>>)> = sd
        .namespace
        .iter()
        .filter(|(ns, _)| ctx.default_namespace.as_deref() != Some(ns.as_str()))
        .collect();
    nss.sort_by(|(a, _), (b, _)| fold(a).cmp(&fold(b)).then_with(|| a.cmp(b)));
    for (ns, anns) in nss {
        writeln!(writer, "namespace: {}{}", escape_name(ns), clause_quals(ctx, anns))?;
    }
    write_sorted_dedup(writer, "alt_id", sd.alt_ids.iter().map(|(a, anns)| (fold(a), format!("{}{}", escape_name(a), clause_quals(ctx, anns)))).collect())?;
    // One `def:` clause per distinct IAO:0000115 definition. A term
    // with several (e.g. EFO_0004253's two MeSH-sourced defs, or AfPO defs that share
    // text but differ in `def=` source) yields one line each, ordered by
    // case-folded value, then case-sensitive value, then the
    // axiom-set bucket order for value-tied clauses. An OBO structure
    // check rejects >1 def, but the EFO release converts with checking off, so
    // every distinct definition survives.
    write_sorted_dedup(writer, "def", sd.defs.iter().filter(|(text, ..)| !text.is_empty()).map(|(text, anns, hash)| {
        let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
        let bucket = aa_set_key(*hash, aa_cap);
        (
            format!("{}\u{0}{text}\u{1}{bucket:020}", fold(text)),
            format!("\"{}\" {}{}", escape(text), render_bracket(&dbxrefs), render_quals(&plain(&owlapi_hashset_order(anns.len(), quals)))),
        )
    }).collect())?;
    // One `comment:` line per `rdfs:comment` axiom, each carrying its
    // own `{xref=…}`, sorted case-insensitively — CL:4033035's three NS-forest notes
    // and CL:0000055's "define using PATO…" / "Redundant grouping term" come out as
    // separate lines, not one space-joined clause. Those of one text are in the order
    // of their axioms' set, by bucket, and identical lines collapse.
    let mut comments: Vec<(String, String)> = sd
        .comments
        .iter()
        .filter(|(text, ..)| !text.is_empty())
        .map(|(text, anns, hash)| {
            let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
            let quals = quals_with_xrefs_hashset(anns.len(), &dbxrefs, &quals);
            let bucket = aa_set_key(*hash, aa_cap);
            (
                format!("{}\u{0}{text}\u{1}{bucket:020}", fold(text)),
                format!("{}{}", escape_unquoted(text), render_quals(&quals)),
            )
        })
        .collect();
    comments.sort();
    let mut written = std::collections::HashSet::new();
    comments.retain(|(_, line)| written.insert(line.clone()));
    write_sorted(writer, "comment", comments)?;
    write_sorted_dedup(writer, "subset", sd.subsets.iter().map(|(s, anns, hash)| {
        let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
        // Two `subset:` clauses naming the same subset tie on (tag, value), so
        // their order is the order the assertions were consumed — the
        // annotation-assertion bucket order `name:` and `xref:`
        // already use. EFO:0000218 carries `gard_rare` twice, with different
        // `{source=…}` qualifiers, and sorting on the name alone reverses them.
        let bucket = aa_set_key(*hash, aa_cap);
        (
            format!("{}\u{1}{bucket:020}", fold(s)),
            format!("{}{}", escape_name(s), render_quals(&quals_with_xrefs_hashset(anns.len(), &dbxrefs, &quals))),
        )
    }).collect())?;
    write_sorted_dedup(writer, "synonym", sd.synonyms.iter().filter(|(_, t, _, _)| !t.is_empty()).map(|(scope, text, anns, hash)| {
        let (dbxrefs, syn_type, quals) = synonym_ann_pieces(ctx, anns);
        let type_tok = syn_type.map(|t| format!("{t} ")).unwrap_or_default();
        // The sort key is the *unquoted* text: `"interstitial cell"` comes
        // before `"interstitial cell of Leydig"`, which comparing the rendered
        // (quoted) lines would reverse. Same-text/same-scope synonyms that differ
        // only in qualifiers tie; break the tie in the axiom-set bucket order
        // (see `owlapi_aa_bucket`).
        //
        // The bucket is the finest position a subject's assertion set records, so
        // two synonyms that share text, scope AND bucket have no order of their
        // own. `write_sorted_dedup` settles those on the rendered line, which
        // costs nothing in fidelity and keeps the file reproducible.
        let bucket = aa_set_key(*hash, aa_cap);
        (
            format!("{}\u{0}{}\u{0}{}\u{1}{bucket:020}", fold(text), text, scope),
            format!("\"{}\" {} {}{}{}", escape(text), scope, type_tok, render_bracket(&dbxrefs), render_quals(&plain(&owlapi_hashset_order(anns.len(), quals)))),
        )
    }).collect())?;
    // `xref:` clauses that share a value merge, unioning their axiom annotations: a
    // plain `hasDbXref` (from the edit) and an annotated one (a mapping's
    // `{sssom:mapping_justification=…}`) for the same target collapse to one
    // qualified line rather than a bare plus a qualified line.
    //
    // Which of two duplicates survives is decided by the order the subject's
    // annotation assertions are walked in — bucket order, the same order the clause
    // sort keys below already use as a tie-break.
    let mut in_owlapi_order: Vec<&(String, BTreeSet<Annotation<RcStr>>, i32)> = sd.xrefs.iter().collect();
    in_owlapi_order.sort_by_key(|(_, _, hash)| aa_set_key(*hash, aa_cap));
    let mut merged_xrefs: Vec<(String, BTreeSet<Annotation<RcStr>>, i32)> = Vec::new();
    for (x, anns, hash) in in_owlapi_order {
        // Surrounding whitespace is trimmed off an xref value, so EFO's
        // ` CLO:0001200` (a stray leading space in the source hasDbXref) collapses
        // onto the clean `CLO:0001200` rather than emitting a second `xref:  …` line.
        let x = x.trim();
        // Two `hasDbXref` axioms with the SAME value but DIFFERENT axiom annotations
        // are two distinct `xref:` clauses — EFO's MedDRA:10002449 carries
        // {source="DOID:0111147"} on one and {source="ORDO:86886/e",
        // source="Orphanet:86886"} on another, and both are kept.
        //
        // The one qualifier that does NOT distinguish them is the xref's own
        // description. An `rdfs:label` on the xref axiom folds into the xref itself
        // rather than staying one of the clause's qualifiers, and two xrefs are
        // equal when their idrefs are — the description does not enter it. So the
        // redundancy check sees two equal clauses and drops the later one:
        // GO:0055085's two
        // `Reactome:R-HSA-382556` xrefs, described "ABC-family protein mediated
        // transport" and "ABC-family proteins mediated transport", write one line.
        // The survivor is the first in axiom order, keeping its own description.
        let key = xref_dedup_anns(anns);
        if !merged_xrefs.iter().any(|(v, a, _)| v == x && xref_dedup_anns(a) == key) {
            merged_xrefs.push((x.to_string(), anns.clone(), *hash));
        }
    }
    write_sorted(writer, "xref", merged_xrefs.iter().map(|(x, anns, hash)| {
        let bucket = aa_set_key(*hash, aa_cap);
        let (dbxrefs, mut quals) = ax_ann_pieces(ctx, anns);
        // An xref value may carry a trailing quoted description in the OBO
        // `IDSPACE:LOCAL "description"` form — CHEBI stores the whole thing in one
        // `hasDbXref` literal (`Beilstein:147610 "Beilstein Registry Number"`). Split
        // it so the id is escaped as an id and the description spelled as the
        // trailing quoted string, not `\"…\"` inside the id.
        let (xid, embedded_desc) = xref_id_desc(x);
        // An `rdfs:label` on the xref axiom is likewise the xref's *description*,
        // spelled the same way (`xref: BAMS:1028 "MB"`), not a `{name="…"}` qualifier.
        let label_raw = quals
            .iter()
            .position(|(_, k, ..)| k == "name")
            .map(|i| quals.remove(i).2)
            // An EMPTY description is no description: `xref: WB:rynl`, not
            // `xref: WB:rynl ""`. The qualifier is still consumed above, so it
            // does not fall through to the trailing `{…}` block either.
            .filter(|v| !v.is_empty());
        let label_tok = match &label_raw {
            Some(v) => format!(" \"{}\"", escape(v)),
            None => String::new(),
        };
        let desc_tok = match embedded_desc {
            Some(d) => format!(" \"{}\"", escape(d)),
            None => label_tok,
        };
        let quals = quals_with_xrefs_hashset(anns.len(), &dbxrefs, &quals);
        // An xref sorts on `idref + ' ' + description`, compared case-INsensitively
        // with a case-sensitive tie-break. The two ways an xref carries a
        // description end up on opposite sides of that space:
        //   * embedded in the `hasDbXref` literal (CHEBI's
        //     `Patent:DE2250327 "Patent"`) it is part of the IDREF, quotes and all,
        //     and the description slot is empty → `Patent:DE2250327 "Patent" null`;
        //   * from an `rdfs:label` on the xref axiom (HP's MedDRA pair) it IS the
        //     description → `MEDDRA:10038077 Rectal prolapse`.
        // So the described CHEBI clause sorts first ('"' < 'n') while the described
        // HP clause sorts second ('n' < 'r') — one rule, opposite outcomes. Keying on
        // the id alone with described-first gets CHEBI right and HP backwards.
        let id_part = match embedded_desc {
            Some(d) => format!("{xid} \"{d}\""),
            None => xid.to_string(),
        };
        let cmp = format!("{id_part} {}", label_raw.as_deref().unwrap_or("null"));
        (
            format!("{}\u{0}{}\u{1}{bucket:020}", fold(&cmp), cmp),
            format!("{}{desc_tok}{}", escape_xref(xid, false), render_quals(&quals)),
        )
    }).collect())?;
    // `builtin:` follows `xref:` in a [Term], and `holds_over_chain:` follows
    // it; a [Typedef] writes both after `range:`.
    if kind == Stanza2::Term {
        if let Some(v) = sd.bool_tags.get("builtin") {
            writeln!(writer, "builtin: {v}")?;
        }
        write_sorted(writer, "holds_over_chain", tag_value_clauses(ctx, labels, sd, "holds_over_chain"))?;
    }

    // `property_value:` sits after `xref:` in a [Typedef] but after
    // `relationship:` in a [Term] — the two frame types have different tag orders,
    // and CL's `cl.obo` shows both.
    // One `property_value:` clause, keyed and rendered. Both routes into the tag go
    // through this: the assertions that are always a `property_value:`, and — in a
    // [Typedef] — the metadata-tag IRI assertions that a [Term] would have made a
    // `relationship:`. A clause sorts against its neighbours by predicate then value,
    // so the two routes must produce the SAME key shape; a shorter one compares its
    // value against the other's predicate and orders the tag by neither.
    let pv_entry = |pred: &String,
                    val: &String,
                    is_iri: bool,
                    dt: &Option<String>,
                    anns: &BTreeSet<Annotation<RcStr>>,
                    hash: i32| {
        let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
        let quals = quals_with_xrefs(&dbxrefs, &quals);
        let line = if is_iri {
            format!("{pred} {}{}", pv_id_token(val, ctx.owlapi_456), render_quals(&quals))
        } else {
            let dt_tok = dt.clone().unwrap_or_else(|| "xsd:string".into());
            format!(
                "{pred} {} {dt_tok}{}",
                pv_literal_token(val, ctx.owlapi_456),
                render_quals(&quals)
            )
        };
        // Key on predicate + raw (unquoted) value, so a literal and an IRI value
        // of the same property interleave in value order. Two clauses with the
        // same predicate AND value tie there — UBERON carries `oboInOwl:status
        // "Verified"` twice, once sourced to a ROR id and once to an ORCID — and
        // the tie goes to the axiom-set bucket order, not to whichever qualifier
        // sorts first.
        let bucket = aa_set_key(hash, aa_cap);
        if std::env::var_os("OM_PV_DEBUG").is_some() {
            eprintln!("[pv]\t{iri}\tcap={aa_cap}\tbucket={bucket}\thash={hash}\t{line}");
        }
        // Each of predicate and value compares case-INSENSITIVELY first and, when
        // that ties, case-SENSITIVELY — so `"Olof"` precedes `"olof"`. Only clauses
        // that tie on BOTH fall through to the axiom-set bucket.
        (
            format!(
                "{}\u{0}{pred}\u{0}{}\u{0}{val}\u{1}{bucket:020}",
                fold(pred),
                fold(val)
            ),
            line,
        )
    };
    let mut property_values: Vec<(String, String)> = sd
        .property_values
        .iter()
        .map(|(pred, val, is_iri, dt, anns, hash)| pv_entry(pred, val, *is_iri, dt, anns, *hash))
        .collect();

    if kind == Stanza2::Term {
        // One `is_a` clause per SubClassOf AXIOM — there is no
        // folding on (parent, GCI). Only the annotations of a *single* axiom combine,
        // into that one clause's qualifier list. The four same-parent shapes:
        //
        //   plain + `{source="A"}`          -> two clauses (`{source="A"}`, then bare)
        //   `{source="A"}` + `{source="B"}` -> two clauses
        //   plain + `{is_inferred="true"}`  -> two clauses (is_inferred DOES print)
        //   one axiom, two `source` anns    -> ONE clause `{source="A", source="B"}`
        //
        // Folding these costs MONDO dearly: `remove` re-asserts the hierarchy as
        // plain axioms (see `span_gaps`), so every annotated `is_a:` legitimately
        // has an unannotated twin, and collapsing the pair drops 44,774 lines from
        // `filtered.obo`. If a *reduced* release shows a duplicate parent it should
        // not, the fault is `reduce` leaving a redundant axiom behind — fix it
        // there, not by rewriting the writer's rule.
        let is_a = &sd.is_a;
        write_sorted(writer, "is_a", is_a.iter().map(|(p, anns, gci, hash)| {
            let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
            let quals = quals_relationship(&dbxrefs, &quals, gci);
            // The clause comparison keys only on the value (the parent id); the
            // `{gci_*}` qualifiers do not enter it, so same-parent clauses — plain and
            // GCI alike — tie and fall to the SubClassOf axiom-set bucket order.
            let bucket = owlapi_aa_bucket(*hash, subclass_cap);
            let key = format!("{}\u{0}{}\u{1}{bucket:020}", fold(p), p);
            (key, format!("{}{}{}", escape_name(p), render_quals(&quals), label_comment(labels, &[p])))
        }).chain(tag_value_clauses(ctx, labels, sd, "is_a")).collect())?;
        // A genus line (one token) always precedes the differentiae, which are then
        // sorted among themselves — the clause key leads with its argument count.
        // No dedup: clauses append unconditionally, so two DIFFERENT equivalence
        // axioms that share a genus really do write `intersection_of: EFO:0000408`
        // twice (eight EFO classes do). What prevents a spurious repeat is that the
        // axioms themselves live in a set, so one axiom can only ever contribute its
        // operands once.
        // The clauses of two axioms that state one operand come in the order of the
        // axioms' set, by bucket, and those of one axiom that differ in their
        // qualifiers alone in the order of its operands.
        let cap = property_caps.get(EQUIVALENT_CLASSES).copied().unwrap_or(16);
        let mut stated: HashMap<i32, usize> = HashMap::new();
        write_sorted(writer, "intersection_of", sd.intersection_of.iter().map(|(toks, extra, anns, hash)| {
            let place = stated.entry(*hash).or_default();
            *place += 1;
            let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
            // The clause's own qualifiers in the order they were added, then the
            // axiom's annotations.
            let mut extra = extra.clone();
            extra.extend(quals_with_xrefs(&dbxrefs, &quals));
            let quals = extra;
            let refs: Vec<&str> = toks.iter().map(|s| s.as_str()).collect();
            let value = toks.join(" ");
            (
                format!("{}\u{0}{}\u{0}{value}\u{1}{:020}\u{1}{place:06}", toks.len(), fold(&value), owlapi_aa_bucket(*hash, cap)),
                format!("{}{}{}", escape_name(&value), render_quals(&quals), label_comment_pred(labels, &declared_prefixes, &refs)),
            )
        }).chain(tag_value_clauses(ctx, labels, sd, "intersection_of").into_iter().map(|(key, line)| (format!("1\u{0}{key}"), line))).collect())?;
        let union_of = if sd.union_of.len() >= 2 { &sd.union_of[..] } else { &[] };
        let union_of = relating("union_of", union_of, EQUIVALENT_CLASSES);
        write_sorted(writer, "union_of", union_of)?;
        write_sorted(writer, "equivalent_to", relating("equivalent_to", &sd.equivalent_to, EQUIVALENT_CLASSES))?;
        write_sorted(writer, "disjoint_from", relating("disjoint_from", &sd.disjoint_from, DISJOINT_CLASSES))?;
        // In a [Term], the deferred shorthand-IRI annotations are `relationship:`s.
        let mut all_rels: Vec<(String, String, BTreeSet<Annotation<RcStr>>, Vec<(String, String)>, i32)> =
            sd.relationships.clone();
        // These come from annotation assertions, not `SubClassOf`, so they carry no
        // subclass-axiom bucket; 0 is a stable placeholder (they do not tie on value).
        for (pred, val, anns, _) in &sd.rel_or_pv {
            all_rels.push((pred.clone(), val.clone(), anns.clone(), Vec::new(), 0));
        }
        // As with `is_a`, there is one `relationship:` clause per axiom — an
        // asserted `SubClassOf(X, R some Y)` and an annotated one over the same
        // (rel, target) are two clauses, not one folded clause: a plain and a
        // `{source="A"}` existential on the same rel+target render as two lines
        // (plain first here, the order falling out of the SubClassOf axiom-set
        // bucket). The pair only merges when the ontology goes through RDF/XML — see
        // the note on `is_a` above; the OBO writer is the wrong place for it. Folding
        // here costs MONDO's `filtered.obo` 13,763 `relationship:` lines, the
        // anonymous-superclass twins `span_gaps` adds.
        //
        // A cardinality/all_only restriction still keeps its own synthetic qualifier
        // and is its own clause anyway (`has_member Y` vs `has_member Y
        // {cardinality="1"}`, UBERON:0000170).
        let rels = &all_rels;
        write_sorted(writer, "relationship", rels.iter().map(|(r, t, anns, gci, hash)| {
            let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
            let mut quals = quals_relationship(&dbxrefs, &quals, gci);
            for (anns, extra) in sd.absorbed.get(&(r.clone(), t.clone(), *hash)).into_iter().flatten() {
                let (dbxrefs, more) = ax_ann_pieces(ctx, anns);
                absorb_quals(&mut quals, quals_relationship(&dbxrefs, &more, extra));
            }
            // The clause comparison keys only on the value (`rel target`); the
            // `{gci_*}`/`{all_only}` qualifiers do not enter it, so same rel+target
            // clauses tie and break in the SubClassOf axiom-set bucket order.
            let bucket = owlapi_aa_bucket(*hash, subclass_cap);
            let key = format!("{}\u{0}{r} {t}\u{1}{bucket:020}", fold(&format!("{r} {t}")));
            (key, format!("{} {}{}{}", escape_name(r), escape_name(t), render_quals(&quals), label_comment_pred(labels, &declared_prefixes, &[r, t])))
        }).chain(tag_value_clauses(ctx, labels, sd, "relationship")).collect())?;
        write_sorted(writer, "property_value", property_values)?;
    } else if typedef {
        // In a [Typedef], the deferred shorthand-IRI annotations are `property_value:`s
        // — the same clause as any other, so they take the same key.
        for (pred, val, anns, hash) in &sd.rel_or_pv {
            property_values.push(pv_entry(pred, val, true, &None, anns, *hash));
        }
        write_sorted(writer, "property_value", property_values)?;
        write_sorted(writer, "domain", relating("domain", &sd.domain, "domain"))?;
        write_sorted(writer, "range", relating("range", &sd.range, "range"))?;
        if let Some(v) = sd.bool_tags.get("builtin") {
            writeln!(writer, "builtin: {v}")?;
        }
        // A two-link chain headed by the property itself is `transitive_over:`;
        // any other two-link chain is `holds_over_chain:`, or `equivalent_to_chain:`
        // where it is annotated as holding both ways. Chains of three or more
        // links have no OBO tag at all and belong in `owl-axioms:`; emitting one as
        // `holds_over_chain:` would invent a tag the format does not have and change
        // the axiom's meaning on re-read.
        // Each axiom is a clause, qualified by its annotations; axioms that differ
        // in those alone come in the order of their axioms' set, by bucket.
        let chain_cap = property_caps.get("holds_over_chain").copied().unwrap_or(16);
        let mut chains: Vec<(String, String)> = Vec::new();
        let mut transitive_over: Vec<(String, String)> = Vec::new();
        let mut equivalent_to_chain = tag_value_clauses(ctx, labels, sd, "equivalent_to_chain");
        for (chain, anns, hash) in &sd.chains {
            let [first, second] = chain.as_slice() else { continue };
            let transitive = *first == id;
            // The annotation that says a chain holds both ways is the clause's tag.
            let held = anns.len();
            let mut anns = anns.clone();
            let reversible =
                anns.iter().find(|a| !transitive && a.ap.0.as_ref() == REVERSIBLE_CHAIN).cloned();
            if let Some(reversible) = &reversible {
                anns.remove(reversible);
            }
            let (dbxrefs, quals) = ax_ann_pieces(ctx, &anns);
            let quals = render_quals(&quals_with_xrefs_hashset(held, &dbxrefs, &quals));
            let bucket = owlapi_aa_bucket(*hash, chain_cap);
            if transitive {
                transitive_over.push((
                    format!("{}\u{0}{second}\u{1}{bucket:020}", fold(second)),
                    format!("{}{quals}{}", escape_name(second), label_comment(labels, &[second])),
                ));
            } else {
                let value = format!("{first} {second}");
                // Of the two, a chain that holds both ways names its properties in a comment.
                let (clauses, comment) = match reversible {
                    Some(_) => (&mut equivalent_to_chain, label_comment_pred(labels, &declared_prefixes, &[first, second])),
                    None => (&mut chains, String::new()),
                };
                clauses.push((
                    format!("{}\u{0}{value}\u{1}{bucket:020}", fold(&value)),
                    format!("{}{quals}{comment}", escape_name(&value)),
                ));
            }
        }
        chains.extend(tag_value_clauses(ctx, labels, sd, "holds_over_chain"));
        write_sorted(writer, "holds_over_chain", chains)?;
        for tag in ["is_anti_symmetric", "is_cyclic"] {
            if let Some(v) = sd.bool_tags.get(tag) {
                writeln!(writer, "{tag}: {v}")?;
            }
        }
        write_sorted(writer, "is_reflexive", characteristic_lines(ctx, sd, "is_reflexive", property_caps))?;
        write_sorted(writer, "is_symmetric", characteristic_lines(ctx, sd, "is_symmetric", property_caps))?;
        write_sorted(writer, "is_transitive", characteristic_lines(ctx, sd, "is_transitive", property_caps))?;
        write_sorted(writer, "is_functional", characteristic_lines(ctx, sd, "is_functional", property_caps))?;
        write_sorted(writer, "is_inverse_functional", characteristic_lines(ctx, sd, "is_inverse_functional", property_caps))?;
        write_sorted(writer, "is_a", relating("is_a", &sd.sub_property_of, "is_a"))?;
        write_sorted(writer, "intersection_of", tag_value_clauses(ctx, labels, sd, "intersection_of"))?;
        write_sorted(writer, "union_of", tag_value_clauses(ctx, labels, sd, "union_of"))?;
        // `equivalent_to:` and `disjoint_from:` follow `is_a:` in a [Typedef], from
        // EquivalentObjectProperties and DisjointObjectProperties.
        write_sorted(writer, "equivalent_to", relating("equivalent_to", &sd.equivalent_to, "equivalent_to"))?;
        write_sorted(writer, "disjoint_from", relating("disjoint_from", &sd.disjoint_from, "disjoint_from"))?;
        write_sorted(writer, "inverse_of", relating("inverse_of", &sd.inverse_of, "inverse_of"))?;
        transitive_over.extend(tag_value_clauses(ctx, labels, sd, "transitive_over"));
        write_sorted(writer, "transitive_over", transitive_over)?;
        write_sorted(writer, "equivalent_to_chain", equivalent_to_chain)?;
        write_sorted(writer, "disjoint_over", disjoint_over_clauses(ctx, labels, sd))?;
        write_sorted(writer, "relationship", tag_value_clauses(ctx, labels, sd, "relationship"))?;
    } else {
        // An [Instance] frame follows the [Term] layout: `instance_of:` where a
        // [Term] writes `is_a:`, then the individual's object property assertions
        // as `relationship:`, then `property_value:`. Each assertion is one clause,
        // its axiom annotations its qualifiers.
        write_sorted(writer, "instance_of", sd.instance_of.iter().map(|(class, anns)| {
            let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
            let quals = quals_relationship(&dbxrefs, &quals, &[]);
            (
                format!("{}\u{0}{class}", fold(class)),
                format!("{}{}{}", escape_name(class), render_quals(&quals), label_comment(labels, &[class])),
            )
        }).collect())?;
        write_sorted(writer, "relationship", sd.assertions.iter().map(|(r, t, anns)| {
            let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
            let quals = quals_relationship(&dbxrefs, &quals, &[]);
            let value = format!("{r} {t}");
            (
                format!("{}\u{0}{value}", fold(&value)),
                format!("{}{}{}", escape_name(&value), render_quals(&quals), label_comment_pred(labels, &declared_prefixes, &[r, t])),
            )
        }).collect())?;
        // `relationship:` in an [Instance] is an object property assertion, so the
        // IRI-valued metadata-tag annotations a [Term] writes there are
        // `property_value:`s here, as in a [Typedef].
        for (pred, val, anns, hash) in &sd.rel_or_pv {
            property_values.push(pv_entry(pred, val, true, &None, anns, *hash));
        }
        write_sorted(writer, "property_value", property_values)?;
    }

    if let Some(anns) = if sd.deprecated { Some(&sd.deprecated_anns) } else { sd.not_deprecated.as_ref() } {
        let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
        let quals = quals_with_xrefs(&dbxrefs, &quals);
        writeln!(writer, "is_obsolete: {}{}", sd.deprecated, render_quals(&quals))?;
    }
    for (tag, values) in [("replaced_by", &sd.replaced_by), ("consider", &sd.consider)] {
        write_sorted_dedup(writer, tag, values.iter().map(|(v, anns)| {
            let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
            // The `{source=…}` qualifiers of the two route through the annotation hash
            // set like xref/def/synonym (not the ascending property/value sort), so
            // their block order is hash-bucket order, not alphabetical.
            let quals = quals_with_xrefs_hashset(anns.len(), &dbxrefs, &quals);
            (fold(v), format!("{}{}", escape_name(v), render_quals(&quals)))
        }).collect())?;
    }
    // The clauses of a repeated tag sort by value, case-insensitively and then
    // case-sensitively, and clauses of one value are in the order of the subject's
    // assertions: a term with several `created_by:` annotations (EFO_0000001 has
    // three editors; EFO_0004017 two) emits them in string order, and ENVO's
    // ENVO:01001538 its two `creation_date:`s in time order.
    for (tag, values) in [("created_by", &sd.created_by), ("creation_date", &sd.creation_date)] {
        write_sorted_dedup(writer, tag, values.iter().map(|(value, anns, hash)| (
            format!("{}\u{0}{value}\u{1}{:020}", fold(value), aa_set_key(*hash, aa_cap)),
            format!("{}{}", escape_name(value), clause_quals(ctx, anns)),
        )).collect())?;
    }
    if let Some(sh) = &sd.shorthand {
        let _ = sh; // shorthand is reconstructed from the id+xref; not re-emitted
    }
    // The bracket list of an expansion is always empty: an xref is a qualifier.
    let expansion = |v: &str, anns: &BTreeSet<Annotation<RcStr>>| {
        let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
        format!("\"{}\" []{}", escape(v), render_quals(&quals_with_xrefs_hashset(anns.len(), &dbxrefs, &quals)))
    };
    if typedef {
        for (v, anns) in &sd.expand_assertion_to {
            writeln!(writer, "expand_assertion_to: {}", expansion(v, anns))?;
        }
        for (v, anns) in &sd.expand_expression_to {
            writeln!(writer, "expand_expression_to: {}", expansion(&shorten_macro_iris(v), anns))?;
        }
    }
    // An annotation property has a [Typedef] only through its
    // `is_metadata_tag` assertion, which is how the reader tells it from an
    // object property.
    if typedef && sd.is_metadata_tag {
        writeln!(writer, "is_metadata_tag: true")?;
    } else if typedef && sd.bool_tags.get("is_metadata_tag") == Some(&false) {
        writeln!(writer, "is_metadata_tag: false")?;
    }
    if typedef && sd.is_class_level {
        writeln!(writer, "is_class_level: true")?;
    } else if typedef && sd.bool_tags.get("is_class_level") == Some(&false) {
        writeln!(writer, "is_class_level: false")?;
    }
    // A tag with no place in the frame's tag order comes last, after even
    // `expand_expression_to`: those of [`LAST_TAGS`], `is_asymmetric` in a [Typedef], and in
    // a [Term] the typedef tags. They come in the order a hash set of the frame's tag names
    // iterates them.
    let mut last: Vec<(&str, Vec<(String, String)>)> = Vec::new();
    if typedef {
        last.push(("is_asymmetric", characteristic_lines(ctx, sd, "is_asymmetric", property_caps)));
    } else {
        for tag in TAGS_OF_A_PROPERTY {
            let clauses = match *tag {
                "disjoint_over" => disjoint_over_clauses(ctx, labels, sd),
                "is_metadata_tag" if sd.is_metadata_tag => vec![("true".into(), "true".into())],
                "is_class_level" if sd.is_class_level => vec![("true".into(), "true".into())],
                "expand_assertion_to" => sd.expand_assertion_to.iter().map(|(v, anns)| (fold(v), expansion(v, anns))).collect(),
                "expand_expression_to" => sd
                    .expand_expression_to
                    .iter()
                    .map(|(v, anns)| (fold(v), expansion(&shorten_macro_iris(v), anns)))
                    .collect(),
                tag => characteristic_lines(ctx, sd, tag, property_caps),
            };
            last.push((tag, clauses));
        }
        for tag in ["domain", "range", "inverse_of", "transitive_over", "equivalent_to_chain"] {
            last.push((tag, tag_value_clauses(ctx, labels, sd, tag)));
        }
    }
    if !sd.tag_values.is_empty() {
        last.extend(LAST_TAGS.iter().map(|tag| (*tag, tag_value_clauses(ctx, labels, sd, tag))));
    }
    last.retain(|(_, clauses)| !clauses.is_empty());
    // The set holds two tags of one bucket in the order the frame came by them: by the first
    // annotation of each, and one that only an axiom gives after those. Two annotations of one
    // bucket have no order, and the tags have that of the lists here.
    last.sort_by_cached_key(|(tag, _)| {
        let of_tag = sd.tag_hashes.iter().filter(|(t, _)| t == tag);
        of_tag.map(|(_, hash)| owlapi_aa_bucket(*hash, aa_cap)).min().unwrap_or(usize::MAX)
    });
    let hashes: Vec<i32> = last.iter().map(|(tag, _)| crate::owlapi_hash::java_string_hash(tag)).collect();
    let order = crate::owlapi_hash::hashset_order_of(&hashes, frame_tag_count(writer) + last.len());
    for i in order {
        let clauses = std::mem::take(&mut last[i].1);
        write_sorted_dedup(writer, last[i].0, clauses)?;
    }
    out.write_all(&frame)?;
    Ok(())
}

/// The place of a tag in a frame of its kind. One with none comes after every tag that
/// has one.
fn frame_rank(kind: Stanza2, tag: &str) -> usize {
    const TERM: &[&str] = &[
        "id", "is_anonymous", "name", "namespace", "alt_id", "def", "comment", "subset", "synonym", "xref",
        "builtin", "holds_over_chain", "is_a", "intersection_of", "union_of", "equivalent_to", "disjoint_from",
        "relationship", "property_value", "is_obsolete", "replaced_by", "consider", "created_by", "creation_date",
    ];
    const TYPEDEF: &[&str] = &[
        "id", "is_anonymous", "name", "namespace", "alt_id", "def", "comment", "subset", "synonym", "xref",
        "property_value", "domain", "range", "builtin", "holds_over_chain", "is_anti_symmetric", "is_cyclic",
        "is_reflexive", "is_symmetric", "is_transitive", "is_functional", "is_inverse_functional", "is_a",
        "intersection_of", "union_of", "equivalent_to", "disjoint_from", "inverse_of", "transitive_over",
        "equivalent_to_chain", "disjoint_over", "relationship", "is_obsolete", "replaced_by", "consider",
        "created_by", "creation_date", "expand_assertion_to", "expand_expression_to", "is_metadata_tag",
        "is_class_level",
    ];
    let places = if kind == Stanza2::Term { TERM } else { TYPEDEF };
    places.iter().position(|t| *t == tag).unwrap_or(places.len())
}

/// What one entity gives a frame: the frame's id, the entity's IRI, the kind of frame, and
/// what it is written of.
type FrameOf<'a> = (String, &'a str, Stanza2, &'a SubjData);

/// The frame of the entities that have one id: `stanza` writes the clauses of each. An id
/// says which frame it is, whatever the IRIs are, so classes that have one are one [Term]
/// (`http://purl.obolibrary.org/PORO_1` and `http://purl.obolibrary.org/obo/PORO_1` are
/// `PORO:1`), and so are properties: the life-stage ontologies each define an `end_dpb`.
///
/// The clauses of a tag that several have are pooled and sorted, each once but for
/// `property_value:`, which keeps one for each entity.
fn write_frame(
    out: &mut Vec<u8>,
    entities: &[FrameOf],
    stanza: &dyn Fn(&mut Vec<u8>, &str, &str, Stanza2, &SubjData) -> Result<()>,
) -> Result<()> {
    if let [(id, iri, kind, sd)] = entities {
        return stanza(out, id, iri, *kind, sd);
    }
    // The tags as they were met, each with the clauses each entity has of it.
    let mut tags: Vec<(String, Vec<Vec<String>>)> = Vec::new();
    for (id, iri, kind, sd) in entities {
        let mut clauses: Vec<u8> = Vec::new();
        stanza(&mut clauses, id, iri, *kind, sd)?;
        let mut met: Vec<(String, Vec<String>)> = Vec::new();
        for line in String::from_utf8_lossy(&clauses).lines() {
            let tag = line.split_once(':').map(|(t, _)| t).unwrap_or_default();
            match met.last_mut() {
                Some((last, lines)) if last == tag => lines.push(line.to_string()),
                _ => met.push((tag.to_string(), vec![line.to_string()])),
            }
        }
        for (tag, lines) in met {
            match tags.iter_mut().find(|(t, _)| *t == tag) {
                Some((_, held)) => held.push(lines),
                None => tags.push((tag, vec![lines])),
            }
        }
    }
    let kind = entities[0].2;
    let hashes: Vec<i32> = tags.iter().map(|(tag, _)| crate::owlapi_hash::java_string_hash(tag)).collect();
    let mut order = crate::owlapi_hash::hashset_order(&hashes);
    order.sort_by_key(|&i| frame_rank(kind, &tags[i].0));
    for i in order {
        let (tag, held) = &tags[i];
        if let [lines] = &held[..] {
            for line in lines {
                writeln!(out, "{line}")?;
            }
            continue;
        }
        let mut lines: Vec<&String> = held.iter().flatten().collect();
        // The id is commented with a name where the frame has no `name:`.
        if tag == "id" {
            lines.sort_by_key(|line| line.len());
            writeln!(out, "{}", lines[0])?;
            continue;
        }
        // Without regard to case, and then with it, as the clauses of one entity are; an
        // `intersection_of:` of one value comes before those of two.
        let values = |line: &str| match tag.as_str() {
            "intersection_of" => line.split(" ! ").next().unwrap_or(line).split(" {").next().unwrap_or(line).split(' ').count(),
            _ => 0,
        };
        lines.sort_by(|a, b| {
            values(a).cmp(&values(b)).then_with(|| fold(a).cmp(&fold(b))).then_with(|| a.cmp(b))
        });
        if tag != "property_value" {
            lines.dedup();
        }
        for line in lines {
            writeln!(out, "{line}")?;
        }
    }
    Ok(())
}

/// The number of distinct tags among a frame's written clauses.
fn frame_tag_count(frame: &[u8]) -> usize {
    String::from_utf8_lossy(frame)
        .lines()
        .filter_map(|line| line.split_once(':').map(|(tag, _)| tag.to_string()))
        .collect::<HashSet<_>>()
        .len()
}

/// The clauses of `tag` a subject has from annotations of a property with that
/// tag (see [`SubjData::tag_values`]), keyed by value as the tag's other clauses
/// are. Each carries the label of the id it names, as the tag's other clauses
/// do, except a `holds_over_chain:` and those of [`LAST_TAGS`], whose value is a text.
fn tag_value_clauses(ctx: &Ctx, labels: &HashMap<String, String>, sd: &SubjData, tag: &str) -> Vec<(String, String)> {
    sd.tag_values
        .iter()
        .filter(|(t, _, _)| *t == tag)
        .map(|(_, v, anns)| {
            let names_an_id = tag != "holds_over_chain" && !LAST_TAGS.contains(&tag);
            let comment = if names_an_id { label_comment(labels, &[v]) } else { String::new() };
            (format!("{}\u{0}{v}", fold(v)), format!("{}{}{comment}", escape_name(v), clause_quals(ctx, anns)))
        })
        .collect()
}

/// A subject's `oboInOwl:disjoint_over` assertions, one `disjoint_over:` clause
/// each, keyed by value and carrying the label of the id it names.
fn disjoint_over_clauses(ctx: &Ctx, labels: &HashMap<String, String>, sd: &SubjData) -> Vec<(String, String)> {
    sd.disjoint_over
        .iter()
        .map(|(v, anns)| (fold(v), format!("{}{}{}", escape_name(v), clause_quals(ctx, anns), label_comment(labels, &[v]))))
        .collect()
}

/// The clauses that relate an entity to another, each naming it, qualified by the
/// annotations of its axiom. Clauses of one value, from axioms that differ in their
/// annotations, come in the order of their axioms' set: by bucket, `kind` being the
/// kind of axiom ([`clause_kind`]).
fn relating_lines(
    ctx: &Ctx,
    labels: &HashMap<String, String>,
    clauses: &[(String, BTreeSet<Annotation<RcStr>>, i32)],
    kind: &str,
    property_caps: &HashMap<&'static str, usize>,
) -> Vec<(String, String)> {
    let cap = property_caps.get(kind).copied().unwrap_or(16);
    clauses
        .iter()
        .map(|(value, anns, hash)| {
            let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
            let quals = quals_with_xrefs(&dbxrefs, &quals);
            let bucket = owlapi_aa_bucket(*hash, cap);
            (
                format!("{}\u{0}{value}\u{1}{bucket:020}", fold(value)),
                format!("{}{}{}", escape_name(value), render_quals(&quals), label_comment(labels, &[value])),
            )
        })
        .collect()
}

/// The `TAG:` clauses of a characteristic: `true` for each axiom stating it,
/// qualified by that axiom's annotations, in the order of the axioms' set (by
/// bucket), or else the value an annotation states.
fn characteristic_lines(
    ctx: &Ctx,
    sd: &SubjData,
    tag: &'static str,
    property_caps: &HashMap<&'static str, usize>,
) -> Vec<(String, String)> {
    let cap = property_caps.get(tag).copied().unwrap_or(16);
    match sd.characteristics.get(tag) {
        Some(axioms) => axioms
            .iter()
            .map(|(anns, hash)| {
                let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
                let quals = quals_with_xrefs(&dbxrefs, &quals);
                let bucket = owlapi_aa_bucket(*hash, cap);
                (format!("true\u{1}{bucket:020}"), format!("true{}", render_quals(&quals)))
            })
            .collect(),
        None => {
            let stated = if tag == "is_transitive" { sd.transitive_anno } else { sd.bool_tags.get(tag).copied() };
            stated.map(|v| (v.to_string(), v.to_string())).into_iter().collect()
        }
    }
}

/// Percent-decode a URI fragment to the string the OBO id is built from —
/// `R%C3%A9union` → `Réunion`. Only complete `%HH` pairs decode; a
/// stray `%` or invalid UTF-8 result is left verbatim. A fragment with no `%` is
/// returned as-is (the common case), so ordinary obo ids pay nothing.
fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let hex = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    };
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn escape(s: &str) -> String {
    // OBO escaping (reverse of `unescape_obo`) for a *quoted* value — a `def:`
    // text, a `synonym:` text, a literal `property_value:` or a `{key="…"}`
    // qualifier: backslash, quote, newline. An unescaped newline in a value breaks
    // the OBO parser (the continuation is read as a new tag), so it must escape.
    // A literal TAB, though, stays as-is even inside a quoted value — AfPO's
    // coordinate `property_value`s and three EFO `def`s carry real tabs, written
    // verbatim. Braces are *not* escaped here; they only need escaping where they
    // are not already inside quotes.
    one_line_break(s)
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// `s` with the line break OBO has in the place of a carriage return, which ends the line it
/// stands in and which no escape stands for.
fn one_line_break(s: &str) -> std::borrow::Cow<'_, str> {
    match Behaviour::OboLinesBreak.is_reproduced() {
        true => s.into(),
        false => crate::strings::line_breaks(s),
    }
}

/// Escaping for an unquoted `comment:` value. The qualifier braces escape (they
/// would otherwise start a `{…}` block) but a double quote deliberately does not —
/// CL's `comment: The term "neuroepithelial cell" is used …` is written verbatim,
/// and escaping it makes the round-trip text differ.
fn escape_unquoted(s: &str) -> String {
    // A literal TAB is left as-is: it is only a field delimiter in the `[Term]`
    // header line, never inside a clause value — RO:0002120's macro-expansion
    // comment carries an indented multi-line body with real tabs. Newlines still
    // escape, since a bare one would end the clause.
    let mut s = one_line_break(s).replace('\\', "\\\\").replace('{', "\\{").replace('\n', "\\n");
    if !Behaviour::OboTextEndsAtAnExclamationMark.is_reproduced() {
        s = s.replace('!', "\\!");
    }
    if FEWER_ESCAPES.get() {
        s
    } else {
        s.replace('}', "\\}")
    }
}

/// Escaping for an unquoted value other than a `comment:` (`name:`,
/// `namespace:`, `created_by:`, `owl-axioms:`, the ids of `is_a:` and
/// `relationship:` …): as `escape_unquoted`, plus the double quote. The id of a
/// frame, and the ids and IRIs of a `property_value:`, are not escaped by it.
fn escape_name(s: &str) -> String {
    escape_unquoted(s).replace('"', "\\\"")
}

/// The `{…}` qualifier block of a clause written from an annotation assertion
/// with axiom annotations `anns`.
fn clause_quals(ctx: &Ctx, anns: &BTreeSet<Annotation<RcStr>>) -> String {
    let (dbxrefs, quals) = ax_ann_pieces(ctx, anns);
    render_quals(&quals_with_xrefs_hashset(anns.len(), &dbxrefs, &quals))
}

/// Escaping for an xref id, in an `xref:` tag or inside a `[…]` list. `:`
/// separates idspace from local id, `,` separates list entries and `]` ends
/// the list, so every one of those after the leading idspace colon must be
/// escaped — as in CL's `doi:10.1023/a\:1018564904170`.
/// Split an OBO xref value into its id and optional trailing quoted description:
/// `Beilstein:147610 "Beilstein Registry Number"` → (`Beilstein:147610`, `Beilstein
/// Registry Number`). CHEBI stores the description inside the `hasDbXref` literal, so
/// the writer must recover the two parts (the description is spelled as an
/// unescaped trailing quoted string). A value with no ` "…"` suffix is all id.
fn xref_id_desc(x: &str) -> (&str, Option<&str>) {
    if let Some(body) = x.strip_suffix('"') {
        if let Some(pos) = body.find(" \"") {
            return (&x[..pos], Some(&body[pos + 2..]));
        }
    }
    (x, None)
}

/// An xref is split at its FIRST colon and the two halves are escaped separately,
/// so that separator colon comes out bare:
///
/// ```text
/// colonPos = index of first ':'
/// colonPos > 0  =>  escape(prefix) + ':' + escape(local)
/// otherwise     =>  escape(idref)          // whole string, colon included
/// ```
///
/// The guard is `> 0`, not `>= 0`: an xref that BEGINS with a colon has no prefix
/// to split off, so the whole value is escaped and the colon becomes `\:`. HPO's
/// `hp-full.obo` has one such xref — a bare `:` — which must come out as `[\:]`,
/// not `[:]`.
///
/// Each half escapes a backslash, a newline, `,` and `:`. In a bracket list
/// (`in_list`), which `]` ends, `[` and `]` are escaped too: ENVO's
/// `[DOI:10.1641/0006-3568(2001)051\[0933\:TEOTWA\]2.0.CO;2]`. What else ends an id is
/// escaped too: a quote, a `{`, a `]` and a `!`.
fn escape_xref(s: &str, in_list: bool) -> String {
    let mut out = String::with_capacity(s.len());
    // The separator is the first colon at a position > 0. A value that BEGINS with
    // a colon has no prefix, so no colon in it is a separator and all are escaped.
    let mut separator_taken = s.starts_with(':');
    let s = one_line_break(s);
    for c in s.chars() {
        match c {
            ':' if !separator_taken => {
                separator_taken = true;
                out.push(':');
            }
            '!' if Behaviour::OboTextEndsAtAnExclamationMark.is_reproduced() => out.push(c),
            '\\' | ':' | ',' | '!' => {
                out.push('\\');
                out.push(c);
            }
            '"' | '{' | ']' if !Behaviour::OboLinesBreak.is_reproduced() => {
                out.push('\\');
                out.push(c);
            }
            '[' if in_list && FEWER_ESCAPES.get() => out.push(c),
            '[' | ']' if in_list => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}
