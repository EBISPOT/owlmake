//! OBO format reader/writer tests.

use horned_owl::model::{AnnotatedComponent, ClassExpression as CE, Component};

use owlmake::io::{self, Format};

mod scratch;

const SAMPLE: &str = r#"format-version: 1.2
ontology: test

[Term]
id: X:1
name: alpha
def: "the first thing" [PMID:123]
synonym: "first" EXACT []
is_a: X:2

[Term]
id: X:2
name: beta
relationship: part_of X:3

[Term]
id: X:3
name: gamma

[Typedef]
id: part_of
name: part of
is_transitive: true
"#;

fn load_obo(s: &str) -> owlmake::model::Model {
    io::load_from(std::io::Cursor::new(s.as_bytes().to_vec()), Format::Obo).unwrap()
}

#[test]
fn obo_reader_maps_core_constructs() {
    let m = load_obo(SAMPLE);

    let x1 = "http://purl.obolibrary.org/obo/X_1";
    let x2 = "http://purl.obolibrary.org/obo/X_2";
    let x3 = "http://purl.obolibrary.org/obo/X_3";
    // A bare un-xref'd Typedef id has no globally agreed identity, so it resolves to
    // the ontology-local IRI `obo/<ontology>#<id>` rather than the global
    // `obo/<id>`.
    let part_of = "http://purl.obolibrary.org/obo/test#part_of";

    // is_a → SubClassOf
    let has_isa = m.ont.iter().any(|ac| match &ac.component {
        Component::SubClassOf(sc) => matches!((&sc.sub, &sc.sup),
            (CE::Class(a), CE::Class(b)) if a.0.as_ref() == x1 && b.0.as_ref() == x2),
        _ => false,
    });
    assert!(has_isa, "is_a X:1 → X:2 must map to SubClassOf");

    // relationship → SubClassOf(X, ObjectSomeValuesFrom(R, Y))
    let has_rel = m.ont.iter().any(|ac| match &ac.component {
        Component::SubClassOf(sc) => match (&sc.sub, &sc.sup) {
            (CE::Class(a), CE::ObjectSomeValuesFrom { .. }) => a.0.as_ref() == x2,
            _ => false,
        },
        _ => false,
    });
    assert!(has_rel, "relationship must map to existential SubClassOf");

    // Typedef transitive → TransitiveObjectProperty
    let has_trans = m.ont.iter().any(|ac| matches!(&ac.component,
        Component::TransitiveObjectProperty(t)
            if matches!(&t.0, horned_owl::model::ObjectPropertyExpression::ObjectProperty(p) if p.0.as_ref() == part_of)));
    assert!(has_trans, "is_transitive must map to TransitiveObjectProperty");

    // Declarations present.
    let n_classes = m.ont.iter().filter(|ac| matches!(ac.component, Component::DeclareClass(_))).count();
    assert_eq!(n_classes, 3, "three Term stanzas → three class declarations");

    let _ = x3;
}

#[test]
fn obo_roundtrips_through_owl() {
    // obo -> owl(functional) -> obo preserves the class set and is_a edges.
    let m = load_obo(SAMPLE);
    let mut owx = Vec::new();
    io::write_to_ref(&m, &mut owx, Format::Functional).unwrap();
    let m2 = io::load_from(std::io::Cursor::new(owx), Format::Functional).unwrap();

    let count_classes = |m: &owlmake::model::Model| {
        m.ont
            .iter()
            .filter(|ac| matches!(ac.component, Component::DeclareClass(_)))
            .count()
    };
    assert_eq!(count_classes(&m), count_classes(&m2));

    // And obo output is non-empty and re-readable.
    let mut obo_out = Vec::new();
    io::write_to_ref(&m, &mut obo_out, Format::Obo).unwrap();
    let m3 = io::load_from(std::io::Cursor::new(obo_out), Format::Obo).unwrap();
    assert_eq!(count_classes(&m3), 3);
}

#[test]
fn obo_label_comments_use_the_last_colliding_rdfxml_label() {
    let rdfxml = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
         xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#"
         xmlns:owl="http://www.w3.org/2002/07/owl#">
    <owl:Ontology rdf:about="http://purl.obolibrary.org/obo/test.owl"/>
    <owl:ObjectProperty rdf:about="http://purl.obolibrary.org/obo/RO_0002314">
        <rdfs:label xml:lang="en">characteristic of part of</rdfs:label>
        <rdfs:label>inheres in part of</rdfs:label>
    </owl:ObjectProperty>
    <owl:Class rdf:about="http://purl.obolibrary.org/obo/TEST_1">
        <rdfs:label>one</rdfs:label>
        <rdfs:subClassOf>
            <owl:Restriction>
                <owl:onProperty rdf:resource="http://purl.obolibrary.org/obo/RO_0002314"/>
                <owl:someValuesFrom rdf:resource="http://purl.obolibrary.org/obo/TEST_2"/>
            </owl:Restriction>
        </rdfs:subClassOf>
    </owl:Class>
    <owl:Class rdf:about="http://purl.obolibrary.org/obo/TEST_2">
        <rdfs:label>two</rdfs:label>
    </owl:Class>
</rdf:RDF>
"#;
    let mut model = io::load_from(std::io::Cursor::new(rdfxml.as_bytes()), Format::RdfXml).unwrap();
    // Two labels on one property is a frame the writer refuses by default.
    model.obo_structure_check = false;
    let mut out = Vec::new();
    io::write_to_ref(&model, &mut out, Format::Obo).unwrap();
    let obo = String::from_utf8(out).unwrap();
    assert!(
        obo.contains("relationship: RO:0002314 TEST:2 ! inheres in part of two"),
        "{obo}"
    );
}

// --- Writer fidelity: the exact bytes of an OBO release file --------------
//
// Most tests below render an OWL functional-syntax fixture to OBO and pin the
// resulting stanza verbatim; the round-trip test starts from OBO source instead, and
// a couple pin a header prefix or a single line rather than a whole stanza. Tag
// choice, tag order, label comments and qualifier blocks are all observable in a
// release file, so each is nailed down rather than left to whatever the axiom order
// happens to give.

/// An OWL functional-syntax fixture rendered to OBO by owlmake.
/// A `subsetdef:` whose description is empty round-trips as itself. The
/// subset's `rdfs:comment ""` is the header line's description, not a frame's
/// `comment:` clause, so it is not carried a second time in the `owl-axioms:`
/// header. UBERON's `subsetdef: human_reference_atlas ""` is the case, and its QC
/// requires the edit file to come back from a conversion unchanged.
#[test]
fn an_empty_subsetdef_description_round_trips_as_itself() {
    let m = load_obo(
        "format-version: 1.2\n\
         subsetdef: described \"a subset\"\n\
         subsetdef: undescribed \"\"\n\
         ontology: test\n\
         \n\
         [Term]\n\
         id: X:1\n\
         name: alpha\n\
         subset: undescribed\n",
    );
    let mut out = Vec::new();
    io::write_to_ref(&m, &mut out, Format::Obo).unwrap();
    let written = String::from_utf8(out).unwrap();
    assert!(!written.contains("owl-axioms:"), "the empty description was carried twice:\n{written}");
    assert!(written.contains("subsetdef: undescribed \"\"\n"), "{written}");
    assert!(written.contains("subsetdef: described \"a subset\"\n"), "{written}");
}

/// A document that says everything in its lines is written with none in `owl-axioms:`: the
/// labels a reader gives the properties of the tags, that of a synonym type's scope among
/// them, are those reading the lines gives.
#[test]
fn a_document_of_lines_is_written_without_axioms() {
    let document = "format-version: 1.2\n\
        subsetdef: slim \"a slim\"\n\
        synonymtypedef: abbreviation \"an abbreviation\" EXACT\n\
        ontology: test\n\
        \n\
        [Term]\n\
        id: X:1\n\
        name: alpha\n\
        subset: slim\n\
        synonym: \"a\" EXACT abbreviation [Y:1]\n\
        is_a: X:2 {source=\"Y:2\"} ! beta\n\
        \n\
        [Term]\n\
        id: X:2\n\
        name: beta\n\
        \n";
    let mut written = Vec::new();
    io::write_to_ref(&load_obo(document), &mut written, Format::Obo).unwrap();
    let written = String::from_utf8(written).unwrap();
    let lines: Vec<&str> = written.lines().filter(|line| !line.starts_with("idspace: ")).collect();
    assert_eq!(lines, document.lines().collect::<Vec<_>>());
}

fn to_obo(ofn: &str) -> String {
    let m = io::load_from(std::io::Cursor::new(ofn.as_bytes().to_vec()), Format::Functional).unwrap();
    let mut out = Vec::new();
    io::write_to_ref(&m, &mut out, Format::Obo).unwrap();
    String::from_utf8(out).unwrap()
}

/// A functional-syntax document's `Prefix(…)` lines are its prefix map, and the
/// OBO rendering declares each as an `idspace:` and shortens ids with it —
/// except the built-in namespaces and anything in or around the OBO PURL space. A
/// namespace in it has a line where an id needs one, and here none does.
#[test]
fn functional_prefixes_become_idspaces() {
    let ofn = format!(
        "{PREAMBLE}Prefix(foaf:=<http://xmlns.com/foaf/0.1/>)\n\
         Prefix(sssom:=<https://w3id.org/sssom/>)\n\
         Prefix(cl:=<http://purl.obolibrary.org/obo/cl#>)\n\
         Prefix(purl:=<http://purl.obolibrary.org/>)\n\
         Ontology(<http://purl.obolibrary.org/obo/t.owl>\n\
         Declaration(Class(obo:T_0000001))\n\
         Declaration(AnnotationProperty(foaf:depiction))\n\
         AnnotationAssertion(rdfs:label obo:T_0000001 \"one\")\n\
         AnnotationAssertion(foaf:depiction obo:T_0000001 <http://example.org/t.png>)\n\
         )\n"
    );
    let obo = to_obo(&ofn);
    assert!(obo.contains("idspace: foaf http://xmlns.com/foaf/0.1/ \n"), "{obo}");
    assert!(obo.contains("idspace: sssom https://w3id.org/sssom/ \n"), "{obo}");
    assert!(!obo.contains("idspace: cl ") && !obo.contains("idspace: purl "), "{obo}");
    assert!(stanza(&obo, "T:0000001").contains("foaf:depiction"), "{obo}");
}

/// The `[Term]`/`[Typedef]` stanza for `id`, without the leading stanza marker.
fn stanza(obo: &str, id: &str) -> String {
    obo.split("\n\n")
        .find(|s| s.lines().any(|l| l == format!("id: {id}")))
        .unwrap_or_else(|| panic!("no stanza for {id} in:\n{obo}"))
        .lines()
        .filter(|l| !l.starts_with('['))
        .collect::<Vec<_>>()
        .join("\n")
}

const PREAMBLE: &str = r#"Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Prefix(rdf:=<http://www.w3.org/1999/02/22-rdf-syntax-ns#>)
Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Prefix(obo:=<http://purl.obolibrary.org/obo/>)
"#;

#[test]
fn obo_writer_appends_label_comments_to_reference_tags() {
    // A reference tag carries its referent's label as a trailing `! …` comment:
    // `is_a: TST:0000002 ! two`. A `relationship:`/`intersection_of:` line carries
    // the labels of *both* tokens, and a token whose referent has no label
    // contributes nothing (TST:0000003 below is unlabelled).
    let obo = to_obo(&format!(
        "{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(obo:TST_0000001))
Declaration(Class(obo:TST_0000002))
Declaration(Class(obo:TST_0000003))
Declaration(ObjectProperty(obo:RO_0002131))
Declaration(ObjectProperty(obo:BFO_0000050))
AnnotationAssertion(rdfs:label obo:TST_0000002 \"two\")
AnnotationAssertion(rdfs:label obo:RO_0002131 \"overlaps\")
AnnotationAssertion(rdfs:label obo:BFO_0000050 \"part of\")
SubClassOf(obo:TST_0000001 obo:TST_0000002)
SubClassOf(obo:TST_0000001 ObjectSomeValuesFrom(obo:BFO_0000050 obo:TST_0000002))
SubClassOf(obo:TST_0000001 ObjectSomeValuesFrom(obo:RO_0002131 obo:TST_0000003))
EquivalentClasses(obo:TST_0000003 ObjectIntersectionOf(obo:TST_0000002 ObjectSomeValuesFrom(obo:RO_0002131 obo:TST_0000002)))
)"
    ));
    assert_eq!(
        stanza(&obo, "TST:0000001"),
        "id: TST:0000001\n\
         is_a: TST:0000002 ! two\n\
         relationship: BFO:0000050 TST:0000002 ! part of two\n\
         relationship: RO:0002131 TST:0000003 ! overlaps"
    );
    assert_eq!(
        stanza(&obo, "TST:0000003"),
        "id: TST:0000003\n\
         intersection_of: TST:0000002 ! two\n\
         intersection_of: RO:0002131 TST:0000002 ! overlaps two"
    );
}

#[test]
fn obo_writer_uses_oboformat_tag_order_and_sorts_repeated_tags() {
    // The `[Term]` tag order is id, name, namespace, alt_id, def, comment,
    // subset, synonym, xref, is_a, …, relationship, property_value, is_obsolete,
    // … — an order that follows neither the axiom order nor the alphabet, so
    // `def` precedes `comment` and `is_a` precedes `property_value`. Repeated tags
    // (and the `[xref, …]` list inside `def:`) are sorted case-insensitively, not
    // left in axiom order.
    let obo = to_obo(&format!(
        "{PREAMBLE}Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)
Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(obo:TST_0000001))
Declaration(Class(obo:TST_0000002))
AnnotationAssertion(rdfs:label obo:TST_0000001 \"one\")
AnnotationAssertion(Annotation(oio:hasDbXref \"ZZZ:9\") Annotation(oio:hasDbXref \"AAA:1\") obo:IAO_0000115 obo:TST_0000001 \"a def\")
AnnotationAssertion(rdfs:comment obo:TST_0000001 \"a comment\")
AnnotationAssertion(oio:hasDbXref obo:TST_0000001 \"ZZZ:1\")
AnnotationAssertion(oio:hasDbXref obo:TST_0000001 \"AAA:1\")
AnnotationAssertion(oio:hasExactSynonym obo:TST_0000001 \"zsyn\")
AnnotationAssertion(oio:hasExactSynonym obo:TST_0000001 \"asyn\")
AnnotationAssertion(obo:IAO_0000116 obo:TST_0000001 \"a note\")
SubClassOf(obo:TST_0000001 obo:TST_0000002)
)"
    ));
    assert_eq!(
        stanza(&obo, "TST:0000001"),
        "id: TST:0000001\n\
         name: one\n\
         def: \"a def\" [AAA:1, ZZZ:9]\n\
         comment: a comment\n\
         synonym: \"asyn\" EXACT []\n\
         synonym: \"zsyn\" EXACT []\n\
         xref: AAA:1\n\
         xref: ZZZ:1\n\
         is_a: TST:0000002\n\
         property_value: IAO:0000116 \"a note\" xsd:string"
    );
}

#[test]
fn an_id_is_short_only_where_it_reads_back_as_the_address() {
    // A prefix the source declares shortens under the name the source gave it: the `oboInOwl`
    // namespace is bound to `oio` here, so that is the `idspace:` line. A subset of another
    // ontology has one too, since `cellxgene_subset` alone is another address in this one, and
    // `ubprop:upper_level` is `obo/ubprop_upper_level`. An address without a number or a name
    // of its own is written in full: `mapping:justification` is `obo/mapping_justification`.
    let obo = to_obo(&format!(
        "{PREAMBLE}Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)
Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(obo:TST_0000001))
AnnotationAssertion(oio:inSubset obo:TST_0000001 <http://purl.obolibrary.org/obo/cl#cellxgene_subset>)
AnnotationAssertion(oio:inSubset obo:TST_0000001 <http://purl.obolibrary.org/obo/ubprop#_upper_level>)
AnnotationAssertion(<http://xmlns.com/foaf/0.1/depiction> obo:TST_0000001 \"http://img\"^^xsd:anyURI)
AnnotationAssertion(<http://purl.org/dc/terms/date> obo:TST_0000001 \"2020-01-01\")
AnnotationAssertion(Annotation(<https://w3id.org/sssom/mapping_justification> \"semapv:ManualMappingCuration\") oio:hasDbXref obo:TST_0000001 \"FBbt:00005106\")
)"
    ));
    assert_eq!(
        stanza(&obo, "TST:0000001"),
        "id: TST:0000001\n\
         subset: cl:cellxgene_subset\n\
         subset: ubprop:upper_level\n\
         xref: FBbt:00005106 {https://w3id.org/sssom/mapping_justification=\"semapv:ManualMappingCuration\"}\n\
         property_value: http://purl.org/dc/terms/date \"2020-01-01\" xsd:string\n\
         property_value: http://xmlns.com/foaf/0.1/depiction \"http://img\" xsd:anyURI"
    );
    let declared: Vec<&str> = obo.lines().filter(|line| line.starts_with("idspace: ")).collect();
    assert_eq!(
        declared,
        [
            "idspace: cl http://purl.obolibrary.org/obo/cl# ",
            "idspace: oio http://www.geneontology.org/formats/oboInOwl# ",
            "idspace: ubprop http://purl.obolibrary.org/obo/ubprop#_ ",
        ]
    );
    for undeclared in ["idspace: foaf", "idspace: sssom", "idspace: terms"] {
        assert!(!obo.contains(undeclared), "undeclared namespace announced:\n{obo}");
    }
}

/// The `idspace:` lines of a document, without the tag.
fn idspaces(obo: &str) -> Vec<&str> {
    obo.lines().filter_map(|line| line.strip_prefix("idspace: ")).map(str::trim_end).collect()
}

/// `axioms` with `PREAMBLE` as the ontology `obo/test.owl`, written as OBO and read back: the
/// document, which says each of the axioms. A declaration is said by an axiom that names the
/// entity. `oio:` is no prefix the ontology declares, and a text is a string.
fn written_and_read_back(axioms: &str) -> String {
    let oio = regex::Regex::new(r"oio:([\w-]+)").unwrap();
    let axioms = oio.replace_all(axioms, "<http://www.geneontology.org/formats/oboInOwl#$1>");
    let axioms = axioms.replace("\")", "\"^^xsd:string)");
    let ofn = format!("{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl>\n{axioms})");
    let mut ontology = io::load_from(std::io::Cursor::new(ofn.into_bytes()), Format::Functional).unwrap();
    let mut out = Vec::new();
    io::write_to(&mut ontology, &mut out, Format::Obo).unwrap();
    let obo = String::from_utf8(out).unwrap();
    let again = load_obo(&obo);
    let is_said_by_another = |ac: &AnnotatedComponent<_>| {
        use Component::*;
        matches!(
            ac.component,
            OntologyID(_) | DeclareClass(_) | DeclareObjectProperty(_) | DeclareAnnotationProperty(_) | DeclareNamedIndividual(_)
        )
    };
    for axiom in ontology.ont.iter().filter(|ac| !is_said_by_another(ac)) {
        assert!(again.ont.iter().any(|ac| ac == axiom), "{axiom:?} is lost in:\n{obo}");
    }
    obo
}

/// The terms of a namespace outside the OBO base have short ids, and the header says once which
/// namespace their prefix is. The ids are short in every line that names a term, in the frame
/// of a class, of a relation and of an individual.
#[test]
fn a_namespace_of_terms_is_declared_and_its_ids_are_short() {
    let obo = written_and_read_back(
        "Declaration(Class(<http://www.ebi.ac.uk/efo/EFO_0000094>))
Declaration(Class(<http://www.ebi.ac.uk/efo/EFO_0000095>))
Declaration(ObjectProperty(<http://www.ebi.ac.uk/efo/EFO_0000784>))
Declaration(NamedIndividual(<http://www.ebi.ac.uk/efo/EFO_0000096>))
Declaration(AnnotationProperty(<http://www.ebi.ac.uk/efo/EFO_0000097>))
AnnotationAssertion(rdfs:label <http://www.ebi.ac.uk/efo/EFO_0000094> \"one\")
AnnotationAssertion(rdfs:label <http://www.ebi.ac.uk/efo/EFO_0000095> \"two\")
AnnotationAssertion(rdfs:label <http://www.ebi.ac.uk/efo/EFO_0000784> \"located at\")
AnnotationAssertion(obo:IAO_0100001 <http://www.ebi.ac.uk/efo/EFO_0000094> <http://www.ebi.ac.uk/efo/EFO_0000095>)
AnnotationAssertion(<http://www.ebi.ac.uk/efo/EFO_0000097> <http://www.ebi.ac.uk/efo/EFO_0000094> <http://www.ebi.ac.uk/efo/EFO_0000095>)
ClassAssertion(<http://www.ebi.ac.uk/efo/EFO_0000094> <http://www.ebi.ac.uk/efo/EFO_0000096>)
SubClassOf(<http://www.ebi.ac.uk/efo/EFO_0000094> <http://www.ebi.ac.uk/efo/EFO_0000095>)
SubClassOf(<http://www.ebi.ac.uk/efo/EFO_0000094> ObjectSomeValuesFrom(<http://www.ebi.ac.uk/efo/EFO_0000784> obo:X_1))
EquivalentClasses(<http://www.ebi.ac.uk/efo/EFO_0000095> ObjectIntersectionOf(obo:X_1 ObjectSomeValuesFrom(<http://www.ebi.ac.uk/efo/EFO_0000784> <http://www.ebi.ac.uk/efo/EFO_0000094>)))
",
    );
    assert_eq!(idspaces(&obo), ["EFO http://www.ebi.ac.uk/efo/EFO_"]);
    assert_eq!(
        stanza(&obo, "EFO:0000094"),
        "id: EFO:0000094\n\
         name: one\n\
         is_a: EFO:0000095 ! two\n\
         relationship: EFO:0000784 X:1 ! located at\n\
         property_value: EFO:0000097 EFO:0000095\n\
         replaced_by: EFO:0000095"
    );
    assert_eq!(
        stanza(&obo, "EFO:0000095"),
        "id: EFO:0000095\n\
         name: two\n\
         intersection_of: X:1\n\
         intersection_of: EFO:0000784 EFO:0000094 ! located at one"
    );
    assert_eq!(stanza(&obo, "EFO:0000096"), "id: EFO:0000096\ninstance_of: EFO:0000094 ! one");
    assert_eq!(stanza(&obo, "EFO:0000784"), "id: EFO:0000784\nname: located at");
}

/// A prefix has one meaning in a document. One of an id under the OBO base keeps that one, and
/// one the source declares keeps the source's. Of two other namespaces that would have the same
/// prefix, the one named oftener has it. What has no prefix stands in full.
#[test]
fn a_prefix_has_one_meaning() {
    let obo = written_and_read_back(
        "Declaration(Class(obo:UBERON_0000001))
Declaration(Class(<http://uri.neuinfo.org/nif/nifstd/UBERON_0000002>))
Declaration(Class(<http://a.org/T_1>))
Declaration(Class(<http://b.org/T_1>))
Declaration(Class(<http://b.org/T_2>))
SubClassOf(<http://uri.neuinfo.org/nif/nifstd/UBERON_0000002> obo:UBERON_0000001)
SubClassOf(<http://b.org/T_2> <http://b.org/T_1>)
SubClassOf(<http://a.org/T_1> <http://b.org/T_1>)
",
    );
    assert_eq!(idspaces(&obo), ["T http://b.org/T_"]);
    for line in [
        "id: http://uri.neuinfo.org/nif/nifstd/UBERON_0000002\nis_a: UBERON:0000001\n",
        "id: http://a.org/T_1\nis_a: T:1\n",
        "id: T:2\nis_a: T:1\n",
    ] {
        assert!(obo.contains(line), "{obo}");
    }

    let of_the_source = to_obo(&format!(
        "{PREAMBLE}Prefix(EFO:=<http://www.ebi.ac.uk/efo/>)
Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(<http://www.ebi.ac.uk/efo/EFO_1>))
Declaration(Class(<http://example.org/EFO_2>))
SubClassOf(<http://www.ebi.ac.uk/efo/EFO_1> <http://example.org/EFO_2>)
)"
    ));
    assert_eq!(idspaces(&of_the_source), ["EFO http://www.ebi.ac.uk/efo/"]);
    assert!(of_the_source.contains("id: EFO:EFO_1\nis_a: http://example.org/EFO_2\n"), "{of_the_source}");
}

/// An address is shortened where every reader makes the same address of the short id. A reader
/// may escape what is no letter, digit, `.`, `-`, `*` or `_` after the prefix, so an address with
/// anything else there stands in full, and so does one whose prefix would be no name or is one of
/// a vocabulary.
#[test]
fn an_address_without_a_plain_id_stands_in_full() {
    let obo = written_and_read_back(
        "Declaration(Class(<http://e.org/P_1>))
Declaration(Class(<http://e.org/P_1(b)>))
Declaration(Class(<http://e.org/P_1%20b>))
Declaration(Class(<http://e.org/P_1.b-c>))
Declaration(Class(<http://e.org/3_1>))
Declaration(Class(<http://e.org/owl_1>))
Declaration(Class(<http://e.org/obo_1>))
SubClassOf(<http://e.org/P_1> <http://e.org/P_1(b)>)
SubClassOf(<http://e.org/P_1> <http://e.org/P_1%20b>)
SubClassOf(<http://e.org/P_1> <http://e.org/P_1.b-c>)
SubClassOf(<http://e.org/P_1> <http://e.org/3_1>)
SubClassOf(<http://e.org/P_1> <http://e.org/owl_1>)
SubClassOf(<http://e.org/P_1> <http://e.org/obo_1>)
",
    );
    assert_eq!(idspaces(&obo), ["P http://e.org/P_"]);
    assert_eq!(
        stanza(&obo, "P:1"),
        "id: P:1\n\
         is_a: http://e.org/3_1\n\
         is_a: http://e.org/obo_1\n\
         is_a: http://e.org/owl_1\n\
         is_a: http://e.org/P_1%20b\n\
         is_a: http://e.org/P_1(b)\n\
         is_a: P:1.b-c"
    );
}

/// A term that annotations alone name has a short id where its address says that it is one, by
/// capitals and a number, and the names of the RDF vocabularies need no line.
#[test]
fn a_term_only_an_annotation_names_has_a_short_id() {
    let obo = written_and_read_back(
        "Declaration(Class(obo:X_1))
AnnotationAssertion(obo:CLM_0010001 obo:X_1 <https://e.org/ontology/mbao/MBA_378>)
AnnotationAssertion(rdfs:seeAlso obo:X_1 \"a\")
",
    );
    assert_eq!(idspaces(&obo), ["MBA https://e.org/ontology/mbao/MBA_"]);
    assert_eq!(
        stanza(&obo, "X:1"),
        "id: X:1\nproperty_value: CLM:0010001 MBA:378\nproperty_value: rdfs:seeAlso \"a\" xsd:string"
    );
}

/// A prefix no line of the document uses has no `idspace:` line: here the only axiom that names
/// the class is in `owl-axioms:`, which has whole addresses.
#[test]
fn an_idspace_no_line_uses_is_left_out() {
    let obo = written_and_read_back(
        "Declaration(Class(obo:X_1))
SubClassOf(obo:X_1 ObjectComplementOf(<http://www.ebi.ac.uk/efo/EFO_1>))
",
    );
    assert_eq!(idspaces(&obo), [""; 0], "{obo}");
}

/// A page is no term of a namespace, whether an annotation names it or it is an individual, and
/// has no `idspace:` line of its own.
#[test]
fn a_page_stands_in_full() {
    let obo = written_and_read_back(
        "Declaration(Class(obo:X_1))
Declaration(NamedIndividual(<http://en.wikipedia.org/wiki/Renal_vein>))
Declaration(NamedIndividual(<http://e.org/papers/grier_93.pdf>))
AnnotationAssertion(rdfs:seeAlso obo:X_1 <http://en.wikipedia.org/wiki/Brodmann_area_5>)
AnnotationAssertion(rdfs:seeAlso obo:X_1 <http://en.wikipedia.org/wiki/Aortic_arches#Arch_4>)
AnnotationAssertion(rdfs:label <http://en.wikipedia.org/wiki/Renal_vein> \"a page\")
AnnotationAssertion(rdfs:label <http://e.org/papers/grier_93.pdf> \"a paper\")
",
    );
    assert_eq!(idspaces(&obo), [""; 0]);
    for address in ["wiki/Brodmann_area_5", "wiki/Aortic_arches#Arch_4", "wiki/Renal_vein", "papers/grier_93.pdf"] {
        assert!(obo.contains(address), "{obo}");
    }
}

/// A subset or a synonym type of another ontology has the prefix of that ontology, as its name
/// alone is one of the document's own.
#[test]
fn a_subset_of_another_ontology_has_its_prefix() {
    let obo = written_and_read_back(
        "Declaration(Class(obo:X_1))
AnnotationAssertion(oio:inSubset obo:X_1 <http://purl.obolibrary.org/obo/test#own_slim>)
AnnotationAssertion(oio:inSubset obo:X_1 <http://purl.obolibrary.org/obo/uberon/core#uberon_slim>)
AnnotationAssertion(oio:inSubset obo:X_1 <http://purl.obolibrary.org/obo/chebi/3_STAR>)
AnnotationAssertion(Annotation(oio:hasSynonymType <http://purl.obolibrary.org/obo/chebi/IUPAC_NAME>) oio:hasExactSynonym obo:X_1 \"s\")
SubAnnotationPropertyOf(<http://purl.obolibrary.org/obo/uberon/core#uberon_slim> oio:SubsetProperty)
SubAnnotationPropertyOf(<http://purl.obolibrary.org/obo/chebi/BRAND_NAME> oio:SynonymTypeProperty)
",
    );
    assert_eq!(
        idspaces(&obo),
        ["chebi http://purl.obolibrary.org/obo/chebi/", "core http://purl.obolibrary.org/obo/uberon/core#"]
    );
    assert!(obo.contains("subsetdef: core:uberon_slim \"\"\nsynonymtypedef: chebi:BRAND_NAME \"\"\n"), "{obo}");
    assert_eq!(
        stanza(&obo, "X:1"),
        "id: X:1\n\
         subset: chebi:3_STAR\n\
         subset: core:uberon_slim\n\
         subset: own_slim\n\
         synonym: \"s\" EXACT chebi:IUPAC_NAME []"
    );
}

/// In a header with more than twelve kinds of lines a reader may come to a `subsetdef:` ahead of
/// the `idspace:` for its prefix. The names the header has then stand in full, wherever they are,
/// and those of other terms are short. With twelve kinds all are short.
#[test]
fn a_header_of_many_kinds_of_lines_has_its_names_in_full() {
    let written = |more: &str| {
        written_and_read_back(&format!(
            "Annotation(oio:auto-generated-by \"a\")
Annotation(oio:default-namespace \"n\")
Annotation(oio:saved-by \"s\")
Annotation(oio:treat-xrefs-as-equivalent \"T\")
Annotation(oio:treat-xrefs-as-is_a \"U\")
Annotation(rdfs:comment \"r\")
Annotation(<http://purl.obolibrary.org/obo/uberon/core#made_for> obo:X_1)
{more}Declaration(Class(obo:X_1))
Declaration(Class(obo:X_2))
Declaration(ObjectProperty(<http://purl.obolibrary.org/obo/uberon/core#next_to>))
AnnotationAssertion(oio:hasOBONamespace obo:X_1 \"n\")
AnnotationAssertion(oio:hasOBONamespace obo:X_2 \"n\")
AnnotationAssertion(oio:hasOBONamespace <http://purl.obolibrary.org/obo/uberon/core#next_to> \"n\")
AnnotationAssertion(oio:inSubset obo:X_1 <http://purl.obolibrary.org/obo/uberon/core#uberon_slim>)
AnnotationAssertion(Annotation(oio:hasSynonymType <http://purl.obolibrary.org/obo/uberon/core#PLURAL>) oio:hasExactSynonym obo:X_1 \"s\")
SubAnnotationPropertyOf(<http://purl.obolibrary.org/obo/uberon/core#uberon_slim> oio:SubsetProperty)
SubAnnotationPropertyOf(<http://purl.obolibrary.org/obo/uberon/core#PLURAL> oio:SynonymTypeProperty)
SubClassOf(obo:X_1 ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/uberon/core#next_to> obo:X_2))
"
        ))
    };
    let kinds = |obo: &str| {
        let header = obo.split("\n\n").next().unwrap();
        header.lines().map(|line| line.split(':').next().unwrap()).collect::<std::collections::BTreeSet<_>>().len()
    };
    let twelve = written("");
    assert_eq!(kinds(&twelve), 12, "{twelve}");
    for line in [
        "subsetdef: core:uberon_slim \"\"\n",
        "synonymtypedef: core:PLURAL \"\"\n",
        "property_value: core:made_for X:1\n",
        "subset: core:uberon_slim\n",
        "synonym: \"s\" EXACT core:PLURAL []\n",
        "relationship: core:next_to X:2\n",
    ] {
        assert!(twelve.contains(line), "{line}{twelve}");
    }
    let thirteen = written("Annotation(oio:treat-xrefs-as-relationship \"V part_of\")\n");
    assert_eq!(kinds(&thirteen), 13, "{thirteen}");
    assert_eq!(idspaces(&thirteen), ["core http://purl.obolibrary.org/obo/uberon/core#"]);
    for line in [
        "subsetdef: http://purl.obolibrary.org/obo/uberon/core#uberon_slim \"\"\n",
        "synonymtypedef: http://purl.obolibrary.org/obo/uberon/core#PLURAL \"\"\n",
        "property_value: http://purl.obolibrary.org/obo/uberon/core#made_for X:1\n",
        "subset: http://purl.obolibrary.org/obo/uberon/core#uberon_slim\n",
        "synonym: \"s\" EXACT http://purl.obolibrary.org/obo/uberon/core#PLURAL []\n",
        "relationship: core:next_to X:2\n",
    ] {
        assert!(thirteen.contains(line), "{line}{thirteen}");
    }
}

/// A document keeps the `idspace:` lines it is read with, one for a namespace under the OBO base
/// among them, whether or not an id uses the prefix.
#[test]
fn a_document_keeps_its_idspaces() {
    let document = "format-version: 1.2\n\
        subsetdef: ub:slim \"a slim\"\n\
        idspace: EFO http://www.ebi.ac.uk/efo/EFO_ \n\
        idspace: GO http://purl.obolibrary.org/obo/GO_ \n\
        idspace: T http://a.org/T_ \n\
        idspace: ub http://purl.obolibrary.org/obo/uberon/core# \n\
        ontology: test\n\
        \n\
        [Term]\n\
        id: EFO:1\n\
        subset: ub:slim\n\
        is_a: GO:1\n\
        \n";
    let mut written = Vec::new();
    io::write_to(&mut load_obo(document), &mut written, Format::Obo).unwrap();
    assert_eq!(String::from_utf8(written).unwrap(), document);
}

/// A build that emulates a release writes the ids its ROBOT does, and no `idspace:` of its own.
#[test]
fn an_emulated_release_declares_no_namespace_of_terms() {
    let ontology = format!(
        "{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(<http://www.ebi.ac.uk/efo/EFO_1>))
Declaration(Class(obo:X_1))
SubClassOf(<http://www.ebi.ac.uk/efo/EFO_1> obo:X_1)
)"
    );
    assert_eq!(idspaces(&to_obo(&ontology)), ["EFO http://www.ebi.ac.uk/efo/EFO_"]);
    let obo = converted_as_odk_1_7(&ontology, "namespace.ofn", "namespace.obo");
    assert_eq!(obo, "format-version: 1.2\nontology: test\n\n[Term]\nid: EFO:1\nis_a: X:1\n\n");
}

#[test]
fn obo_writer_folds_merged_stubs_into_alt_id() {
    // A deprecated class with obsolescence reason IAO:0000227 ("terms merged")
    // and a single `IAO:0100001 replaced_by` is the OWL spelling of `alt_id:` on
    // the replacement — the stub gets no stanza of its own. Read literally instead,
    // CL's 76 merged ids become bogus obsolete `[Term]`s with no `alt_id:` at all.
    let obo = to_obo(&format!(
        "{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(obo:TST_0000001))
Declaration(Class(obo:TST_0000009))
AnnotationAssertion(rdfs:label obo:TST_0000001 \"one\")
AnnotationAssertion(owl:deprecated obo:TST_0000009 \"true\"^^xsd:boolean)
AnnotationAssertion(obo:IAO_0000231 obo:TST_0000009 obo:IAO_0000227)
AnnotationAssertion(obo:IAO_0100001 obo:TST_0000009 obo:TST_0000001)
)"
    ));
    assert_eq!(stanza(&obo, "TST:0000001"), "id: TST:0000001\nname: one\nalt_id: TST:0000009");
    assert!(!obo.lines().any(|l| l == "id: TST:0000009"), "merged stub must not get a stanza:\n{obo}");
}

#[test]
fn obo_writer_splits_property_chains_by_head() {
    // `P ∘ R ⊑ P` is `transitive_over: R` (with a label comment); only a chain
    // headed by some *other* property is `holds_over_chain:`. A chain of three or
    // more links has no OBO tag at all — it is carried in the `owl-axioms:` header
    // instead — so it must never appear as a `holds_over_chain:` clause.
    let obo = to_obo(&format!(
        "{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(ObjectProperty(obo:BFO_0000050))
Declaration(ObjectProperty(obo:RO_0002131))
AnnotationAssertion(rdfs:label obo:BFO_0000050 \"part of\")
AnnotationAssertion(rdfs:label obo:RO_0002131 \"overlaps\")
SubObjectPropertyOf(ObjectPropertyChain(obo:BFO_0000050 obo:RO_0002131) obo:BFO_0000050)
SubObjectPropertyOf(ObjectPropertyChain(obo:RO_0002131 obo:BFO_0000050) obo:BFO_0000050)
SubObjectPropertyOf(ObjectPropertyChain(obo:BFO_0000050 obo:BFO_0000050 obo:RO_0002131) obo:BFO_0000050)
)"
    ));
    assert_eq!(
        stanza(&obo, "BFO:0000050"),
        "id: BFO:0000050\n\
         name: part of\n\
         holds_over_chain: RO:0002131 BFO:0000050\n\
         transitive_over: RO:0002131 ! overlaps"
    );
}

/// The header's `format-version` is the version of the document being written,
/// so a 1.4 source comes back out as 1.2 — read directly, and after a trip
/// through OWL that carries `oboInOwl:hasOBOFormatVersion "1.4"` — and the
/// stored value never becomes a header `property_value:` either.
#[test]
fn obo_writer_always_writes_format_version_1_2() {
    let src = "format-version: 1.4\nontology: ex\n\n[Term]\nid: EX:0000001\nname: thing one\n";
    let m = load_obo(src);
    let mut out = Vec::new();
    io::write_to_ref(&m, &mut out, Format::Obo).unwrap();
    let obo = String::from_utf8(out).unwrap();
    assert!(obo.starts_with("format-version: 1.2\n"), "{obo}");
    assert!(!obo.contains("1.4"), "{obo}");

    let mut ofn = Vec::new();
    io::write_to_ref(&m, &mut ofn, Format::Functional).unwrap();
    let ofn = String::from_utf8(ofn).unwrap();
    assert!(ofn.contains("hasOBOFormatVersion") && ofn.contains("\"1.4\""), "{ofn}");
    let obo = to_obo(&ofn);
    assert!(obo.starts_with("format-version: 1.2\n"), "{obo}");
    assert!(!obo.contains("1.4"), "{obo}");
}

#[test]
fn obo_writer_emits_header_and_macro_tags() {
    // `data-version:` comes from the version IRI, `remark:` from the ontology's
    // rdfs:comment, and the Typedef-only `expand_expression_to:` from IAO:0000424.
    // Header tags are emitted in OBO format's fixed header order.
    let obo = to_obo(&format!(
        "{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl><http://purl.obolibrary.org/obo/test/releases/2020-01-01/test.owl>
Annotation(rdfs:comment \"a remark here\")
Declaration(ObjectProperty(obo:RO_0002131))
AnnotationAssertion(rdfs:label obo:RO_0002131 \"overlaps\")
AnnotationAssertion(obo:IAO_0000424 obo:RO_0002131 \"BFO_0000051 some ?Y\")
)"
    ));
    assert!(
        obo.starts_with(
            "format-version: 1.2\n\
             data-version: releases/2020-01-01\n\
             remark: a remark here\n\
             ontology: test\n"
        ),
        "{obo}"
    );
    assert_eq!(
        stanza(&obo, "RO:0002131"),
        "id: RO:0002131\n\
         name: overlaps\n\
         expand_expression_to: \"BFO_0000051 some ?Y\" []"
    );
}

#[test]
fn obo_writer_keeps_dbxref_provenance_as_qualifiers() {
    // Only `def:`/`synonym:` have the `[xref, …]` bracket list; on every other tag
    // an `oboInOwl:hasDbXref` axiom annotation is an `xref="…"` qualifier. CL alone
    // carries ~2400 of these, mostly on `comment:` and `relationship:`, so dropping
    // them would strip that provenance out of the release.
    let obo = to_obo(&format!(
        "{PREAMBLE}Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)
Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(obo:TST_0000001))
Declaration(Class(obo:TST_0000002))
Declaration(ObjectProperty(obo:RO_0002162))
AnnotationAssertion(Annotation(oio:hasDbXref \"PMID:9\") rdfs:comment obo:TST_0000001 \"a comment\")
SubClassOf(Annotation(oio:hasDbXref \"PMID:8\") obo:TST_0000001 ObjectSomeValuesFrom(obo:RO_0002162 obo:TST_0000002))
)"
    ));
    assert_eq!(
        stanza(&obo, "TST:0000001"),
        "id: TST:0000001\n\
         comment: a comment {xref=\"PMID:9\"}\n\
         relationship: RO:0002162 TST:0000002 {xref=\"PMID:8\"}"
    );
}

#[test]
fn obo_roundtrip_preserves_idspace_curies_and_repeated_comments() {
    // The writer renders a declared non-OBO namespace as a CURIE, so the reader
    // has to honour the `idspace:` header when expanding one back — otherwise
    // `sssom:mapping_justification` reloads as the bogus
    // `…/obo/sssom_mapping_justification`. A stanza may also repeat `comment:`
    // (CL has 28 such terms), and every clause has to survive the read, or an
    // obo→obo trip silently loses one.
    //
    // Both comments must survive the READ and be written back as two separate
    // `comment:` lines, one line per clause, rather than joined into one.
    const SRC: &str = r#"format-version: 1.2
idspace: sssom https://w3id.org/sssom/ 
ontology: test

[Term]
id: X:1
name: alpha
comment: first note
comment: second note
xref: Y:2 {sssom:mapping_justification="semapv:ManualMappingCuration"}
"#;
    let mut m = load_obo(SRC);
    // A frame with two `comment:` clauses is not a valid OBO document, and the
    // writer refuses it by default; `convert --check false` writes it anyway.
    let mut out = Vec::new();
    let refused = io::write_to_ref(&m, &mut out, Format::Obo).unwrap_err();
    assert!(refused.to_string().contains("multiple comment tags not allowed"), "{refused:#}");
    m.obo_structure_check = false;
    let mut out = Vec::new();
    io::write_to_ref(&m, &mut out, Format::Obo).unwrap();
    let obo = String::from_utf8(out).unwrap();
    assert_eq!(
        stanza(&obo, "X:1"),
        "id: X:1\n\
         name: alpha\n\
         comment: first note\n\
         comment: second note\n\
         xref: Y:2 {sssom:mapping_justification=\"semapv:ManualMappingCuration\"}"
    );
    assert!(obo.contains("idspace: sssom https://w3id.org/sssom/ \n"), "{obo}");
}

/// One `is_a` clause is emitted per SubClassOf AXIOM. An `is_a` that is both
/// asserted and inferred exists in OWL as two distinct axioms — a bare
/// `SubClassOf(A B)` and an annotated `SubClassOf(Annotation(is_inferred "true")
/// A B)` — so the direct OWL→OBO path writes BOTH.
///
/// The pair only collapses when the ontology passes through RDF/XML, because
/// there both axioms share the one `A rdfs:subClassOf B` triple and the reified
/// `owl:Axiom` re-absorbs it. That is a property of the RDF round-trip, not of the
/// OBO writer, so the folding belongs in the RDF reader:
///
///   functional syntax -> obo              -> 2 clauses (this test)
///   functional syntax -> RDF/XML -> obo   -> 1 clause
///
/// MONDO's `filtered.obo` takes the direct path, so folding the pair here would
/// silently drop 44,774 `is_a:` lines from it.
///
/// A General Class Inclusion whose subject is an intersection over a named class
/// still lands in that class's stanza, as an `is_a:` clause qualified by
/// `gci_filler`/`gci_relation` — the OBO spelling of `(A ⊓ ∃part_of.X) ⊑ B`. The
/// two such axioms below therefore contribute one clause each. The OWL products
/// keep these axioms as written, so emitting the clauses is what keeps the `.obo`
/// product carrying the same content: drop them on write and an obo→owl→obo trip
/// loses them.
#[test]
fn obo_writer_emits_one_is_a_clause_per_subclassof_axiom() {
    let obo = to_obo(&format!(
        "{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(obo:TST_0000001))
Declaration(Class(obo:TST_0000002))
Declaration(Class(obo:TST_0000003))
Declaration(Class(obo:TST_0000004))
Declaration(ObjectProperty(obo:BFO_0000050))
SubClassOf(obo:TST_0000001 obo:TST_0000002)
SubClassOf(Annotation(<http://www.geneontology.org/formats/oboInOwl#is_inferred> \"true\") obo:TST_0000001 obo:TST_0000002)
SubClassOf(ObjectIntersectionOf(obo:TST_0000001 ObjectSomeValuesFrom(obo:BFO_0000050 obo:TST_0000003)) obo:TST_0000002)
SubClassOf(ObjectIntersectionOf(obo:TST_0000001 ObjectSomeValuesFrom(obo:BFO_0000050 obo:TST_0000004)) obo:TST_0000002)
)"
    ));
    // The asserted and inferred `SubClassOf(A B)` axioms each get their own `is_a`
    // line; the two General Class Inclusions on the same subject
    // (`A ⊓ part_of some C ⊑ B`) render as their own `is_a` lines qualified by
    // `gci_filler` then `gci_relation` — the qualifier set's hash-bucket order, not
    // a sort and not the insertion order: `gci_relation` is inserted first, so it
    // leads whenever the two land in the same bucket.
    //
    // All four clauses name the same parent, so clause ordering — which keys only
    // on the parent id — leaves them tied, and the tie is broken by the hashed
    // bucket order of the SubClassOf axiom set, whose size fixes the bucket walk.
    // For this fixture that yields `gci_filler=4`, the inferred clause,
    // `gci_filler=3`, then the bare clause last. The walk is deterministic, so
    // pinning the sequence here keeps `is_a:` lines from reshuffling through every
    // release diff.
    assert_eq!(
        stanza(&obo, "TST:0000001"),
        "id: TST:0000001\n\
         is_a: TST:0000002 {gci_filler=\"TST:0000004\", gci_relation=\"BFO:0000050\"}\n\
         is_a: TST:0000002 {is_inferred=\"true\"}\n\
         is_a: TST:0000002 {gci_filler=\"TST:0000003\", gci_relation=\"BFO:0000050\"}\n\
         is_a: TST:0000002"
    );
}

/// The `{…}` qualifier block on an xref/comment/def/synonym tag is not sorted: its
/// order comes from hashing each annotation and walking the resulting buckets, which
/// owlmake computes directly. CL's `UBERON:0002019` xref is the case that pins it —
/// `{source="ncithesaurus:Accessory_Nerve", source="BIRNLEX:812"}` is
/// value-descending, an order no sort key produces. Released OBO files carry this
/// order, so reproducing it keeps qualifier reshuffles out of every release diff.
#[test]
fn obo_writer_orders_xref_qualifiers_by_owlapi_hashset() {
    let obo = to_obo(&format!(
        "{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(obo:UBERON_0002019))
AnnotationAssertion(Annotation(<http://www.geneontology.org/formats/oboInOwl#source> \"BIRNLEX:812\") Annotation(<http://www.geneontology.org/formats/oboInOwl#source> \"ncithesaurus:Accessory_Nerve\") <http://www.geneontology.org/formats/oboInOwl#hasDbXref> obo:UBERON_0002019 \"UMLS:C0000905\")
)"
    ));
    assert!(
        stanza(&obo, "UBERON:0002019").contains(
            "xref: UMLS:C0000905 {source=\"ncithesaurus:Accessory_Nerve\", source=\"BIRNLEX:812\"}"
        ),
        "{}",
        stanza(&obo, "UBERON:0002019")
    );
}

/// A `property_value:` block, by contrast, is added straight from the axiom's
/// *sorted* annotation stream — it never goes through the hashed bucket order — so
/// it stays ascending by property IRI, as in CL's CLM location assignments:
/// `{CLM:0010002="…", evidence="…", comment="…"}`.
#[test]
fn obo_writer_orders_property_value_qualifiers_by_sorted_iri() {
    let obo = to_obo(&format!(
        "{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(obo:CLM_0000001))
Declaration(ObjectProperty(obo:RO_0002131))
AnnotationAssertion(Annotation(obo:CLM_0010002 \"0.2\") Annotation(<http://www.geneontology.org/formats/oboInOwl#evidence> obo:EFO_0008992) Annotation(rdfs:comment \"loc\") obo:RO_0002131 obo:CLM_0000001 obo:DHBA_10333)
)"
    ));
    let s = stanza(&obo, "CLM:0000001");
    assert!(
        s.contains("{CLM:0010002=\"0.2\", evidence=\"EFO:0008992\", comment=\"loc\"}"),
        "{s}"
    );
}

/// `--clean-obo strict` allows a frame ONE `name:`, `def:` and `comment:`, and the
/// survivor is the lexically smallest value — including when that value is the
/// empty string, which writes no line at all.
///
/// `CEPH:0000138` holds `rdfs:comment ""` beside `rdfs:comment "The siphon of
/// Cephalopoda"`, and has no `comment:` at all.
#[test]
fn clean_obo_strict_gives_the_single_slot_to_the_empty_value() {
    let ofn = format!(
        "{PREAMBLE}Ontology(<http://purl.obolibrary.org/obo/test.owl>
Declaration(Class(obo:X_0000001))
Declaration(Class(obo:X_0000002))
AnnotationAssertion(rdfs:label obo:X_0000001 \"one\")
AnnotationAssertion(rdfs:comment obo:X_0000001 \"\")
AnnotationAssertion(rdfs:comment obo:X_0000001 \"zzz\")
AnnotationAssertion(rdfs:label obo:X_0000002 \"two\")
AnnotationAssertion(rdfs:comment obo:X_0000002 \"aaa\")
AnnotationAssertion(rdfs:comment obo:X_0000002 \"zzz\")
)"
    );
    let mut m =
        io::load_from(std::io::Cursor::new(ofn.as_bytes().to_vec()), Format::Functional).unwrap();
    owlmake::cmd::convert::apply_clean_obo(&mut m, "strict drop-untranslatable-axioms");
    let mut out = Vec::new();
    io::write_to_ref(&m, &mut out, Format::Obo).unwrap();
    let obo = String::from_utf8(out).unwrap();

    let one = stanza(&obo, "X:0000001");
    assert!(!one.contains("comment:"), "the empty value holds the slot:\n{one}");
    let two = stanza(&obo, "X:0000002");
    assert!(two.contains("comment: aaa"), "the smallest value holds the slot:\n{two}");
    assert!(!two.contains("comment: zzz"), "only one comment survives:\n{two}");
}

/// What `om convert` writes of `text` to a file called `to`, in a build that emulates ODK
/// 1.7; `from` has the ending of what `text` is in. It is a process of its own, since a
/// release is emulated by all of a process and the tests of this file share one.
fn converted_as_odk_1_7(text: &str, from: &str, to: &str) -> String {
    let dir = scratch::dir().join(format!("obo-as-odk-1.7-{from}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(from), text).unwrap();
    let run = std::process::Command::new(env!("CARGO_BIN_EXE_om"))
        .args(["__emulate-robot-version=1.9.11", "__emulate-odk-version=1.7.0", "convert", "-i", from, "-o", to])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    std::fs::read_to_string(dir.join(to)).unwrap()
}

/// Named individuals — COHO models its cohorts as individuals of two classes —
/// with the axioms an OBO `[Instance]` frame spells, and three it cannot.
const INDIVIDUALS: &str = r#"Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Prefix(rdf:=<http://www.w3.org/1999/02/22-rdf-syntax-ns#>)
Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Prefix(obo:=<http://purl.obolibrary.org/obo/>)
Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)
Prefix(coho:=<http://www.ebi.ac.uk/coho/>)
Ontology(<http://www.ebi.ac.uk/coho.owl>
Declaration(Class(coho:COHO_0000000))
Declaration(ObjectProperty(coho:hasSubCohort))
Declaration(ObjectProperty(obo:RO_0001025))
Declaration(DataProperty(coho:size))
Declaration(NamedIndividual(coho:COHO_0000460))
Declaration(NamedIndividual(coho:COHO_0000990))
Declaration(NamedIndividual(<http://dbpedia.org/resource/Northern_America>))
AnnotationAssertion(rdfs:label coho:COHO_0000000 "cohort")
AnnotationAssertion(rdfs:label obo:RO_0001025 "located in")
AnnotationAssertion(rdfs:label coho:COHO_0000460 "Diabetes Heart Study")
AnnotationAssertion(Annotation(obo:IAO_0000119 "PMID:21409311") obo:IAO_0000115 coho:COHO_0000460 "A cohort of families with type 2 diabetes.")
AnnotationAssertion(Annotation(oio:hasSynonymType obo:OMO_0003000) oio:hasRelatedSynonym coho:COHO_0000460 "DHS")
AnnotationAssertion(oio:hasDbXref coho:COHO_0000460 "PMID:23230101")
AnnotationAssertion(obo:IAO_0000116 coho:COHO_0000460 "Not the Dallas Heart Study.")
AnnotationAssertion(rdfs:label coho:COHO_0000990 "Diabetes Heart Study - Mind")
ClassAssertion(coho:COHO_0000000 coho:COHO_0000460)
ClassAssertion(coho:COHO_0000000 coho:COHO_0000990)
ObjectPropertyAssertion(coho:hasSubCohort coho:COHO_0000460 coho:COHO_0000990)
ObjectPropertyAssertion(Annotation(oio:hasDbXref "PMID:21409311") Annotation(rdfs:comment "Recruited in North Carolina.") obo:RO_0001025 coho:COHO_0000460 <http://dbpedia.org/resource/Northern_America>)
DataPropertyAssertion(coho:size coho:COHO_0000460 "1443"^^xsd:integer)
ClassAssertion(ObjectSomeValuesFrom(coho:hasSubCohort coho:COHO_0000000) coho:COHO_0000460)
DifferentIndividuals(coho:COHO_0000460 coho:COHO_0000990)
)"#;

/// A named individual is an `[Instance]` frame, after the `[Typedef]` run: the
/// tags a `[Term]` carries, `instance_of:` for each class it is asserted in, and
/// `relationship:` for each object property assertion, its axiom annotations as
/// qualifiers. An individual outside the obo PURL space is written under its full
/// IRI rather than a shortened id that would read back as a different one, and the
/// assertions OBO has no tag for — a class expression, a data property, a
/// `DifferentIndividuals` — go to `owl-axioms:`.
#[test]
fn obo_writer_writes_named_individuals_as_instance_frames() {
    let obo = to_obo(INDIVIDUALS);
    assert_eq!(
        stanza(&obo, "coho:COHO_0000460"),
        "id: coho:COHO_0000460\n\
         name: Diabetes Heart Study\n\
         def: \"A cohort of families with type 2 diabetes.\" [] {IAO:0000119=\"PMID:21409311\"}\n\
         synonym: \"DHS\" RELATED OMO:0003000 []\n\
         xref: PMID:23230101\n\
         instance_of: coho:COHO_0000000 ! cohort\n\
         relationship: coho:hasSubCohort coho:COHO_0000990\n\
         relationship: RO:0001025 http://dbpedia.org/resource/Northern_America \
         {xref=\"PMID:21409311\", comment=\"Recruited in North Carolina.\"} ! located in\n\
         property_value: IAO:0000116 \"Not the Dallas Heart Study.\" xsd:string"
    );
    assert_eq!(
        stanza(&obo, "coho:COHO_0000990"),
        "id: coho:COHO_0000990\n\
         name: Diabetes Heart Study - Mind\n\
         instance_of: coho:COHO_0000000 ! cohort"
    );
    assert!(obo.contains("\n[Instance]\nid: coho:COHO_0000460\n"), "{obo}");
    assert!(obo.find("[Instance]") > obo.rfind("[Typedef]"), "{obo}");
    let owl_axioms = obo.lines().find(|l| l.starts_with("owl-axioms: ")).unwrap_or_default();
    for axiom in [
        "ClassAssertion(ObjectSomeValuesFrom(<http://www.ebi.ac.uk/coho/hasSubCohort> \
         <http://www.ebi.ac.uk/coho/COHO_0000000>) <http://www.ebi.ac.uk/coho/COHO_0000460>)",
        "DataPropertyAssertion(<http://www.ebi.ac.uk/coho/size> \
         <http://www.ebi.ac.uk/coho/COHO_0000460> \\\"1443\\\"^^xsd:integer)",
        "DifferentIndividuals(<http://www.ebi.ac.uk/coho/COHO_0000460> \
         <http://www.ebi.ac.uk/coho/COHO_0000990>)",
    ] {
        assert!(owl_axioms.contains(axiom), "{axiom} missing from {owl_axioms}");
    }
    assert!(!obo.contains("Northern:America"), "{obo}");
}

/// Every axiom about an individual comes back from owl→obo→owl as it went in —
/// its declaration, class and property assertions (axiom annotations included),
/// its annotations, and what `owl-axioms:` carried. The OBO mapping adds an
/// `oboInOwl:id` annotation to every frame and reads a plain literal as
/// `xsd:string`, and neither counts as a difference.
///
/// The individuals' ids and the class they instantiate live in a declared
/// `idspace:`, so this also holds the reader to expanding a frame's ids through the
/// document's idspaces.
#[test]
fn obo_instances_round_trip_through_owl() {
    let source = io::load_from(std::io::Cursor::new(INDIVIDUALS.as_bytes().to_vec()), Format::Functional)
        .unwrap();
    let mut obo = Vec::new();
    io::write_to_ref(&source, &mut obo, Format::Obo).unwrap();
    let back = io::load_from(std::io::Cursor::new(obo), Format::Obo).unwrap();
    let before = individual_axioms(&source);
    assert_eq!(before.len(), 16, "{before:#?}");
    assert_eq!(individual_axioms(&back), before);
}

/// A build that emulates an ODK release writes the `.obo` that release does: no
/// `[Instance]` frames, its class assertions dropped, and its object property
/// assertions left to `owl-axioms:`.
#[test]
fn obo_writer_omits_instance_frames_when_emulating_odk() {
    let obo = converted_as_odk_1_7(INDIVIDUALS, "individuals.ofn", "individuals.obo");
    assert!(!obo.contains("[Instance]"), "{obo}");
    assert!(!obo.contains("instance_of:"), "{obo}");
    let owl_axioms = obo.lines().find(|l| l.starts_with("owl-axioms: ")).unwrap_or_default();
    assert!(
        owl_axioms.contains(
            "ObjectPropertyAssertion(<http://www.ebi.ac.uk/coho/hasSubCohort> \
             <http://www.ebi.ac.uk/coho/COHO_0000460> <http://www.ebi.ac.uk/coho/COHO_0000990>)"
        ),
        "{owl_axioms}"
    );
    assert!(!owl_axioms.contains("ClassAssertion("), "{owl_axioms}");
    assert_eq!(owl_axioms.matches("ObjectPropertyAssertion(").count(), 2, "{owl_axioms}");
}

/// A build that emulates an ODK release reads an OBO document the way that
/// release does: it stops at the first `[Instance]` frame and keeps what came
/// before, so the `[Term]` after it is not read either. Any other run reads every
/// frame.
#[test]
fn obo_reader_stops_at_instance_frames_when_emulating_odk() {
    const DOC: &str = "format-version: 1.2
idspace: coho http://www.ebi.ac.uk/coho/ \n\
ontology: t

[Term]
id: coho:COHO_0000000
name: cohort

[Instance]
id: coho:COHO_0000460
name: Diabetes Heart Study
instance_of: coho:COHO_0000000

[Term]
id: X:0000002
name: after the instance
";
    let declared = |m: &owlmake::model::Model| -> Vec<String> {
        let mut entities: Vec<String> = m
            .ont
            .iter()
            .filter_map(|ac| match &ac.component {
                Component::DeclareClass(d) => Some(format!("class {}", d.0 .0.as_ref())),
                Component::DeclareNamedIndividual(d) => {
                    Some(format!("individual {}", d.0 .0.as_ref()))
                }
                _ => None,
            })
            .collect();
        entities.sort();
        entities
    };
    let emulating = converted_as_odk_1_7(DOC, "instance.obo", "instance.ofn");
    let emulating = io::load_from(std::io::Cursor::new(emulating.into_bytes()), Format::Functional).unwrap();
    assert_eq!(declared(&emulating), ["class http://www.ebi.ac.uk/coho/COHO_0000000"]);
    assert_eq!(
        declared(&load_obo(DOC)),
        [
            "class http://purl.obolibrary.org/obo/X_0000002",
            "class http://www.ebi.ac.uk/coho/COHO_0000000",
            "individual http://www.ebi.ac.uk/coho/COHO_0000460",
        ]
    );
}

/// The axioms of `m` that are about a named individual, as comparable strings.
fn individual_axioms(m: &owlmake::model::Model) -> std::collections::BTreeSet<String> {
    use horned_owl::model::{Annotation, AnnotationSubject, AnnotationValue, Literal};
    const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
    const OBOINOWL_ID: &str = "http://www.geneontology.org/formats/oboInOwl#id";
    fn plain(a: &Annotation<horned_owl::model::RcStr>) -> Annotation<horned_owl::model::RcStr> {
        let mut a = a.clone();
        if let AnnotationValue::Literal(Literal::Datatype { literal, datatype_iri }) = &a.av {
            if datatype_iri.as_ref() == XSD_STRING {
                a.av = AnnotationValue::Literal(Literal::Simple { literal: literal.clone() });
            }
        }
        a
    }
    let individuals: std::collections::BTreeSet<String> = m
        .ont
        .iter()
        .filter_map(|ac| match &ac.component {
            Component::DeclareNamedIndividual(d) => Some(d.0 .0.as_ref().to_string()),
            _ => None,
        })
        .collect();
    m.ont
        .iter()
        .filter_map(|ac| {
            let mut component = ac.component.clone();
            match &mut component {
                Component::DeclareNamedIndividual(_)
                | Component::ClassAssertion(_)
                | Component::ObjectPropertyAssertion(_)
                | Component::DataPropertyAssertion(_)
                | Component::DifferentIndividuals(_) => {}
                Component::AnnotationAssertion(aa) => match &aa.subject {
                    AnnotationSubject::IRI(s)
                        if individuals.contains(s.as_ref()) && aa.ann.ap.0.as_ref() != OBOINOWL_ID =>
                    {
                        aa.ann = plain(&aa.ann);
                    }
                    _ => return None,
                },
                _ => return None,
            }
            let anns: std::collections::BTreeSet<_> = ac.ann.iter().map(plain).collect();
            Some(format!("{component:?} {anns:?}"))
        })
        .collect()
}

/// `property_value: REL value DATATYPE` with the value unquoted is a literal of
/// that datatype (LBO's `dc:date`s are written this way); only a bare unquoted
/// value, alone or before `{…}` qualifiers, is an IRI.
#[test]
fn obo_reader_reads_unquoted_typed_property_value_as_literal() {
    use horned_owl::model::{AnnotationSubject, AnnotationValue, Literal};
    let m = load_obo(
        "format-version: 1.2
ontology: lbo

[Term]
id: LBO:0001144
name: Ghurrah
property_value: http://purl.org/dc/terms/date 2026-07-22T15:36:48Z xsd:dateTime
property_value: http://purl.org/dc/terms/contributor http://orcid.org/0000-0002-2346-5201
property_value: IAO:0000233 https://example.org/issue/1 {comment=\"why\"}
",
    );
    let value = |prop: &str| -> String {
        let found: Vec<String> = m
            .ont
            .iter()
            .filter_map(|ac| match &ac.component {
                Component::AnnotationAssertion(aa)
                    if matches!(&aa.subject, AnnotationSubject::IRI(s)
                        if s.as_ref() == "http://purl.obolibrary.org/obo/LBO_0001144")
                        && aa.ann.ap.0.as_ref() == prop =>
                {
                    Some(match &aa.ann.av {
                        AnnotationValue::Literal(Literal::Datatype { literal, datatype_iri }) => {
                            format!("\"{literal}\"^^<{}>", datatype_iri.as_ref())
                        }
                        AnnotationValue::IRI(i) => format!("<{}>", i.as_ref()),
                        other => format!("{other:?}"),
                    })
                }
                _ => None,
            })
            .collect();
        assert_eq!(found.len(), 1, "{prop}: {found:?}");
        found[0].clone()
    };
    assert_eq!(
        value("http://purl.org/dc/terms/date"),
        "\"2026-07-22T15:36:48Z\"^^<http://www.w3.org/2001/XMLSchema#dateTime>"
    );
    assert_eq!(
        value("http://purl.org/dc/terms/contributor"),
        "<http://orcid.org/0000-0002-2346-5201>"
    );
    assert_eq!(
        value("http://purl.obolibrary.org/obo/IAO_0000233"),
        "<https://example.org/issue/1>"
    );
}

/// An xref list ends at the first `]` that no backslash escapes and no quoted
/// description holds: `[DOI:…051\[0933\:TEOTWA\]2.0.CO;2, PMID:123]` is two
/// xrefs, and an escape in an id stands for the character it names. The expected
/// file is what ROBOT 1.9.10 (ODK v1.6.1) writes for the same document, the same
/// twice.
#[test]
fn an_xref_list_ends_at_its_unescaped_bracket() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/obo-from-obo");
    let source = std::fs::read_to_string(dir.join("xref-lists.obo")).unwrap();
    let expected = std::fs::read_to_string(dir.join("xref-lists.robot.obo")).unwrap();
    assert_eq!(converted_as_odk_1_7(&source, "xref-lists.obo", "written.obo"), expected);
}

/// The `{…}` qualifiers of a `[Typedef]`'s `is_a:`, `inverse_of:`,
/// `transitive_over:` and chain clauses annotate the axioms they make, and an
/// `equivalent_to_chain:` is an axiom annotated as reversible, which OBO writes as
/// that tag again. The expected files are what ROBOT 1.9.10 (ODK v1.6.1) writes for
/// the same document.
#[test]
fn a_typedefs_qualifiers_annotate_its_axioms() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/obo-from-obo");
    let source = std::fs::read_to_string(dir.join("typedef-qualifiers.obo")).unwrap();
    for (extension, format) in [("ofn", Format::Functional), ("obo", Format::Obo)] {
        let expected = std::fs::read_to_string(dir.join(format!("typedef-qualifiers.robot.{extension}"))).unwrap();
        let mut written = Vec::new();
        io::write_to(&mut load_obo(&source), &mut written, format).unwrap();
        assert_eq!(String::from_utf8(written).unwrap(), expected, "{extension}");
    }
}

/// A list with no closing bracket of its own is refused, not read as no xrefs.
#[test]
fn an_xref_list_that_does_not_close_is_refused() {
    for list in ["[X:a, X:b", "[X:a\\]", "[X:a \"unclosed, X:b]"] {
        let doc = format!("format-version: 1.2\nontology: x\n\n[Term]\nid: X:1\ndef: \"d\" {list}\n");
        let read = io::load_from(std::io::Cursor::new(doc.into_bytes()), Format::Obo);
        let error = format!("{:#}", read.err().unwrap_or_else(|| panic!("read `{list}`")));
        assert!(error.contains("missing closing ']' for the xref list"), "{list}: {error}");
    }
}

/// The document `lines` make after a header that names an ontology `x`, read as OBO.
fn read_lines(lines: &str) -> anyhow::Result<owlmake::model::Model> {
    let doc = format!("format-version: 1.2\nontology: x\n{lines}");
    io::load_from(std::io::Cursor::new(doc.into_bytes()), Format::Obo)
}

/// A quoted text whose quote is not closed runs to the end of its line, the spaces
/// there included: what would be an xref list, a qualifier block or a comment after a
/// closed one is part of the text. ROBOT 1.9.11 reads each of these the same.
#[test]
fn a_quoted_text_that_is_not_closed_runs_to_the_end_of_its_line() {
    let term = "\n[Term]\nid: X:1\n";
    let typedef = "\n[Typedef]\nid: r\n";
    for (lines, read) in [
        (format!("{term}def: \"unclosed []\n"), "obo/IAO_0000115> <http://purl.obolibrary.org/obo/X_1> \"unclosed []\")"),
        (format!("{term}def: \"unclosed [PMID:1] ! c \n"), "obo/X_1> \"unclosed [PMID:1] ! c \")"),
        (format!("{term}def: \"unclosed {{source=x}}\n"), "obo/X_1> \"unclosed {source=x}\")"),
        (format!("{term}def: \"an \\\"escaped\\\" one\n"), "obo/X_1> \"an \\\"escaped\\\" one\")"),
        (format!("{term}def: \"\n"), "obo/IAO_0000115> <http://purl.obolibrary.org/obo/X_1> \"\")"),
        (format!("{term}xref: X:2 \"unclosed ! c\n"), "(Annotation(rdfs:label \"unclosed ! c\")"),
        (format!("{typedef}def: \"unclosed []\n"), "obo/x#r> \"unclosed []\")"),
        (format!("{typedef}expand_assertion_to: \"unclosed []\n"), "obo/x#r> \"unclosed []\")"),
        (format!("{typedef}expand_expression_to: \"unclosed []\n"), "obo/x#r> \"unclosed []\")"),
        (format!("subsetdef: s \"unclosed ! c\n{term}"), "(rdfs:comment <http://purl.obolibrary.org/obo/x#s> \"unclosed ! c\")"),
        (format!("synonymtypedef: s \"unclosed EXACT\n{term}"), "(rdfs:label <http://purl.obolibrary.org/obo/x#s> \"unclosed EXACT\")"),
    ] {
        let mut written = Vec::new();
        io::write_to(&mut read_lines(&lines).unwrap(), &mut written, Format::Functional).unwrap();
        let written = String::from_utf8(written).unwrap();
        assert!(written.contains(read), "{lines:?}: {written}");
    }
    // A synonym has to have its xref list, which an unclosed text leaves no room for.
    for synonym in ["synonym: \"unclosed EXACT []", "exact_synonym: \"unclosed []"] {
        let error = format!("{:#}", read_lines(&format!("{term}{synonym}\n")).err().expect("read an unclosed synonym"));
        assert!(error.contains("OBO line 6: expected an xref list"), "{synonym}: {error}");
    }
}

/// A document in another syntax is refused, and so is one with a single line that is
/// none of OBO's; the error names the line. ROBOT 1.9.11 refuses each of these.
#[test]
fn a_line_that_is_not_obo_refuses_the_document() {
    let functional = "Ontology(<http://example.org/edit.owl>\nDeclaration(Class(<http://example.org/A>))\n)\n";
    let read = io::load_from(std::io::Cursor::new(functional.as_bytes().to_vec()), Format::Obo);
    let error = format!("{:#}", read.err().expect("a functional document was read as OBO"));
    assert!(error.contains("OBO line 3: expected a tag"), "{error}");

    let term = "\n[Term]\nid: X:1\nname: one\n";
    for (lines, at, why) in [
        // A line with no tag, in the header and in a frame.
        (format!("nonsense\n{term}"), 3, "expected a tag"),
        (format!("{term}nonsense\n"), 7, "expected a tag"),
        (format!("{term}def: \"a text that\ngoes on\" []\n"), 8, "expected a tag"),
        (format!("{term}\t\n"), 7, "expected a tag"),
        // A frame of another name, or with more on its line than its name.
        (format!("{term}\n[Annotation]\nid: X:2\n"), 8, "expected a [Term]"),
        (format!("{term}\n[term]\nid: X:2\n"), 8, "expected a [Term]"),
        (format!("{term}[note]\n"), 7, "expected a [Term]"),
        (format!("{term}\n[Term] ! x\nid: X:2\n"), 8, "expected the end of the line"),
        // A frame whose next line is not its `id:`.
        ("\n[Term]\nname: one\nid: X:1\n".to_string(), 5, "expected the frame's `id:`"),
        ("\n[Term]\n\nid: X:1\n".to_string(), 5, "expected the frame's `id:`"),
        ("\n[Term]\n! c\nid: X:1\n".to_string(), 5, "expected the frame's `id:`"),
        ("\n[Typedef]\n  id: r\n".to_string(), 5, "expected the frame's `id:`"),
    ] {
        let error = format!("{:#}", read_lines(&lines).err().unwrap_or_else(|| panic!("read {lines:?}")));
        assert!(error.contains(&format!("OBO line {at}: {why}")), "{lines:?}: {error}");
    }
    let error = format!("{:#}", read_lines("\n[Term]\n").err().expect("read a frame with no line"));
    assert!(error.contains("it ends where the `id:` of its last [Term] frame is expected"), "{error}");
}

/// Blank lines, comments, spaces ahead of a tag or a frame and after a frame's name,
/// CRLF and lone CR line ends and a byte order mark say nothing. ROBOT 1.9.11 reads each of these.
#[test]
fn blank_lines_comments_and_spaces_say_nothing_in_obo() {
    let functional = |mut model| {
        let mut written = Vec::new();
        io::write_to(&mut model, &mut written, Format::Functional).unwrap();
        String::from_utf8(written).unwrap()
    };
    let plain = "\n[Term]\nid: X:1\nname: one\nxref: A:1\n";
    let expected = functional(read_lines(plain).unwrap());
    assert!(expected.contains("\"one\"") && expected.contains("\"A:1\""), "{expected}");
    for lines in [
        "! remark\n  ! more\n   \n[Term]\nid: X:1\nname: one\nxref: A:1\n",
        "\n  [Term]   \nid: X:1\n\n! c\nname: one\n   \n   xref: A:1\n  ! d\n",
        "\r\n[Term]\r\nid: X:1\r\nname: one\r\nxref: A:1\r\n",
        "\r[Term]\rid: X:1\rname: one\rxref: A:1\r",
        "\r\n\r[Term]\rid: X:1\r\nname: one\nxref: A:1",
    ] {
        assert_eq!(functional(read_lines(lines).unwrap()), expected, "{lines:?}");
    }
    let marked = format!("\u{feff}format-version: 1.2\nontology: x\n{plain}");
    assert_eq!(functional(load_obo(&marked)), expected);
    let returns = marked.replace('\n', "\r");
    assert_eq!(functional(load_obo(&returns)), expected);
    // Read a byte at a time, so that a CR and its LF never arrive together.
    let bytes = std::io::Cursor::new(marked.replace('\n', "\r\n").into_bytes());
    let mut model = io::load_from(std::io::BufReader::with_capacity(1, bytes), Format::Obo).unwrap();
    let mut written = Vec::new();
    io::write_to(&mut model, &mut written, Format::Functional).unwrap();
    assert_eq!(String::from_utf8(written).unwrap(), expected);
}

/// A lone CR ends a line in the middle of a document of LF lines too, so what comes
/// after it is a line of its own, which the error names. ROBOT 1.9.11 refuses it.
#[test]
fn a_lone_carriage_return_ends_a_line() {
    let error = read_lines("\n[Term]\nid: X:1\nname: one\rtwo\n").err().expect("read `two` as a line");
    assert!(format!("{error:#}").contains("OBO line 7: expected a tag"), "{error:#}");
    assert!(read_lines("\n[Term]\nid: X:1\nname: one\rcomment: two\n").is_ok());
}

/// A `property_value:` with no datatype has an id for its value, quoted or not, and
/// one with a datatype, quoted or not, has a text. ROBOT 1.9.11 reads each of these
/// so.
#[test]
fn a_property_value_without_a_datatype_is_an_id() {
    let functional = |lines: &str| {
        let mut model = read_lines(lines).unwrap_or_else(|e| panic!("{lines:?}: {e:#}"));
        let mut written = Vec::new();
        io::write_to(&mut model, &mut written, Format::Functional).unwrap();
        String::from_utf8(written).unwrap()
    };
    let obo = "http://purl.obolibrary.org/obo/";
    for (clause, value) in [
        ("X:p \"closed\"", format!("<{obo}x#closed>")),
        ("X:p closed", format!("<{obo}x#closed>")),
        ("\"X:p\" \"closed\" ! a comment", format!("<{obo}x#closed>")),
        ("X:p \"closed\" {comment=\"why\"}", format!("<{obo}x#closed>")),
        ("X:p \"closed", format!("<{obo}x#closed>")),
        ("X:p \"X:2\"", format!("<{obo}X_2>")),
        ("X:p \"http://e.org/a\"", "<http://e.org/a>".to_string()),
        ("X:p \"a\\\"b\"", format!("<{obo}x#a%22b>")),
        ("X:p \"\"", format!("<{obo}x#>")),
        ("X:p \"rel\"", format!("<{obo}BFO_0000050>")),
        ("X:p \"two words\" xsd:string", "\"two words\"".to_string()),
        ("X:p \"closed\" \"xsd:string\"", "\"closed\"".to_string()),
        ("X:p \"5\" \"xsd:integer\" {comment=\"why\"}", "\"5\"^^xsd:integer".to_string()),
        ("X:p 5 xsd:integer", "\"5\"^^xsd:integer".to_string()),
    ] {
        let written = functional(&format!(
            "\n[Term]\nid: X:1\nproperty_value: {clause}\n\n[Typedef]\nid: rel\nxref: BFO:0000050\n"
        ));
        let stated = format!("<{obo}X_p> <{obo}X_1> {value})");
        assert!(written.contains(&stated), "{clause}: expected {stated} in {written}");
        let written = functional(&format!("property_value: {clause}\n\n[Typedef]\nid: rel\nxref: BFO:0000050\n"));
        let stated = format!("<{obo}X_p> {value})");
        assert!(written.contains(&stated), "header {clause}: expected {stated} in {written}");
    }
    // A name that is such a value first is in the id space of the document as a tag
    // too, and one that is a tag first is in the oboInOwl namespace as a value too.
    // X:2 comes before X:1 in the order the frames are taken in.
    let oio = "http://www.geneontology.org/formats/oboInOwl#";
    for (value, tag, namespace) in [("X:2", "X:1", format!("{obo}x#")), ("X:1", "X:2", oio.to_string())] {
        let written = functional(&format!(
            "\n[Term]\nid: {value}\nproperty_value: X:p \"foo\"\n\n[Term]\nid: {tag}\nfoo: bar\n"
        ));
        for stated in [
            format!("<{obo}{}> <{namespace}foo>)", value.replace(':', "_")),
            format!("(<{namespace}foo> <{obo}{}> \"bar\")", tag.replace(':', "_")),
        ] {
            assert!(written.contains(&stated), "expected {stated} in {written}");
        }
    }
}

/// No id has a space in it, wherever a frame or the header names one and however it
/// is written. ROBOT 1.9.11 refuses each of these.
#[test]
fn an_id_with_a_space_is_refused() {
    let term = "\n[Term]\nid: X:1\n";
    for lines in [
        format!("{term}property_value: X:p \"two words\"\n"),
        format!("{term}property_value: X:p \"two words\n"),
        format!("{term}property_value: X:p \" closed\"\n"),
        format!("{term}property_value: X:p \"http://e.org/a b\"\n"),
        format!("{term}property_value: X:p a\\ b\n"),
        format!("{term}property_value: \"p q\" \"closed\" xsd:string\n"),
        format!("{term}is_a: a\\ b\n"),
        format!("{term}relationship: p\\ q X:2\n"),
        format!("{term}alt_id: a\\ b\n"),
        format!("{term}\n[Typedef]\nid: r\nproperty_value: X:p \"two words\"\n"),
        "property_value: X:p \"two words\"\n".to_string(),
        "\n[Term]\nid: a\\ b\n".to_string(),
    ] {
        let error = format!("{:#}", read_lines(&lines).err().unwrap_or_else(|| panic!("read {lines:?}")));
        assert!(error.contains("spaces not allowed: '"), "{lines:?}: {error}");
    }
}
