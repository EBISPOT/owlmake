//! Round-trip tests for the OBO Graphs JSON, Manchester and Turtle bridges.

use horned_owl::model::{
    AnnotationAssertion, AnnotationSubject, AnnotationValue, Build, ClassExpression as CE, Component,
    DeclareClass, Literal, MutableOntology, SubClassOf,
};
use horned_owl::ontology::set::SetOntology;

use owlmake::io::{self, Format};
use owlmake::model::Model;

const NS: &str = "http://purl.obolibrary.org/obo/";

fn sample() -> Model {
    let b = Build::new();
    let mut ont = SetOntology::new();
    let a = b.class(format!("{NS}X_1"));
    let c = b.class(format!("{NS}X_2"));
    ont.insert(Component::DeclareClass(DeclareClass(a.clone())));
    ont.insert(Component::DeclareClass(DeclareClass(c.clone())));
    ont.insert(Component::SubClassOf(SubClassOf {
        sub: CE::Class(a.clone()),
        sup: CE::Class(c.clone()),
    }));
    ont.insert(Component::AnnotationAssertion(AnnotationAssertion {
        subject: AnnotationSubject::IRI(b.iri(format!("{NS}X_1"))),
        ann: horned_owl::model::Annotation {
            ap: b.annotation_property("http://www.w3.org/2000/01/rdf-schema#label"),
            av: AnnotationValue::Literal(Literal::Simple {
                literal: "alpha".to_string(),
            }),
            ann: Default::default(),
        },
    }));
    Model::from_parts(ont, owlmake::model::default_prefixes())
}

fn classes(m: &Model) -> usize {
    m.ont
        .iter()
        .filter(|ac| matches!(ac.component, Component::DeclareClass(_)))
        .count()
}

fn subclass_edges(m: &Model) -> usize {
    m.ont
        .iter()
        .filter(|ac| matches!(ac.component, Component::SubClassOf(_)))
        .count()
}

/// The tests below all parse documents, and every parse draws blank-node ids
/// from one process-global counter (`io::reset_anon_counter` /
/// `ANON_COUNTER`). Run in parallel, a round trip in one test can take an id
/// between another test's reset and its read, so the id assertions race — rarely,
/// but a full `cargo test` did lose it once. The counter is process state by
/// design (one run, one sequence), so the tests take turns instead.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn obograph_json_roundtrip() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let m = sample();
    let mut json = Vec::new();
    io::write_to_ref(&m, &mut json, Format::OboGraph).unwrap();
    let text = String::from_utf8(json.clone()).unwrap();
    assert!(text.contains("\"nodes\""));
    assert!(text.contains("alpha"));

    let m2 = io::load_from(std::io::Cursor::new(json), Format::OboGraph).unwrap();
    assert_eq!(classes(&m2), 2);
    assert_eq!(subclass_edges(&m2), 1);
}

/// The sample with one individual, asserted to be `r some X_2`.
fn individual_under_an_existential() -> Model {
    let b = Build::new();
    let mut m = sample();
    let r = b.object_property(format!("{NS}r"));
    let i = b.named_individual(format!("{NS}i_1"));
    m.ont.insert(Component::DeclareObjectProperty(horned_owl::model::DeclareObjectProperty(r.clone())));
    m.ont.insert(Component::DeclareNamedIndividual(horned_owl::model::DeclareNamedIndividual(i.clone())));
    m.ont.insert(Component::ClassAssertion(horned_owl::model::ClassAssertion {
        ce: CE::ObjectSomeValuesFrom {
            ope: horned_owl::model::ObjectPropertyExpression::ObjectProperty(r),
            bce: Box::new(CE::Class(b.class(format!("{NS}X_2")))),
        },
        i: horned_owl::model::Individual::Named(i),
    }));
    m
}

fn edges_of(json: &[u8]) -> Vec<serde_json::Value> {
    let doc: serde_json::Value = serde_json::from_slice(json).unwrap();
    doc["graphs"][0]["edges"].as_array().unwrap().clone()
}

#[test]
fn obograph_json_writes_an_individuals_existential_as_an_edge() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut json = Vec::new();
    io::write_to_ref(&individual_under_an_existential(), &mut json, Format::OboGraph).unwrap();
    let edges = edges_of(&json);
    // The individual is linked to the filler by the property, as a class
    // under the same existential would be.
    assert!(
        edges.iter().any(|e| e["sub"] == format!("{NS}i_1") && e["pred"] == format!("{NS}r") && e["obj"] == format!("{NS}X_2")),
        "{edges:?}"
    );
}

/// Turns the switch off as a build emulating an ODK release does, and back on
/// when dropped, so the tests after it see the default whatever it asserts.
struct EmulatingOdk;

impl EmulatingOdk {
    fn start() -> EmulatingOdk {
        owlmake::io::obograph::set_individual_restrictions(false);
        EmulatingOdk
    }
}

impl Drop for EmulatingOdk {
    fn drop(&mut self) {
        owlmake::io::obograph::set_individual_restrictions(true);
    }
}

/// obographs leaves a class assertion of an expression untranslated, so a build
/// that emulates an ODK release writes the JSON ROBOT writes: no edge for it.
#[test]
fn obograph_json_omits_an_individuals_existential_when_emulating_odk() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let json = {
        let _odk = EmulatingOdk::start();
        let mut json = Vec::new();
        io::write_to_ref(&individual_under_an_existential(), &mut json, Format::OboGraph).unwrap();
        json
    };
    let edges = edges_of(&json);
    assert!(!edges.iter().any(|e| e["pred"] == format!("{NS}r")), "{edges:?}");
}

/// The values of a property are ordered in a JSON graph by what the document
/// itself types its untyped literals: `xsd:string` in Turtle, after an
/// `xsd:anyURI`, and `rdf:PlainLiteral` in functional syntax, before it. A
/// Turtle document written as RDF/XML by the same process leaves the order of a
/// functional one as it was. ROBOT 1.9.10 orders each document's so.
#[test]
fn obograph_json_orders_literals_by_the_documents_own_untyped_datatype() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let comments = |m: &Model| -> serde_json::Value {
        let mut json = Vec::new();
        io::write_to_ref(m, &mut json, Format::OboGraph).unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&json).unwrap();
        doc["graphs"][0]["nodes"][0]["meta"]["comments"].clone()
    };
    let read = |text: &str, format: Format| io::load_from(std::io::Cursor::new(text.as_bytes().to_vec()), format).unwrap();
    let mut turtle = read(
        "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         @prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n\
         @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         <http://x/o> a owl:Ontology .\n\
         <http://x/A> a owl:Class ; rdfs:comment \"m\" , \"z\"^^xsd:anyURI .\n",
        Format::Turtle,
    );
    let functional = read(
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
         Ontology(<http://x/o>\n\
         Declaration(Class(<http://x/A>))\n\
         AnnotationAssertion(rdfs:comment <http://x/A> \"m\")\n\
         AnnotationAssertion(rdfs:comment <http://x/A> \"z\"^^xsd:anyURI)\n)\n",
        Format::Functional,
    );
    assert_eq!(comments(&turtle), serde_json::json!(["z", "m"]));
    assert_eq!(comments(&functional), serde_json::json!(["m", "z"]));
    let out = std::env::temp_dir().join(format!("owlmake_formats_{}_untyped.owl", std::process::id()));
    io::save(&mut turtle, &out).unwrap();
    let _ = std::fs::remove_file(&out);
    assert_eq!(comments(&functional), serde_json::json!(["m", "z"]));
}

#[test]
fn manchester_roundtrip() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // Add an existential so the Manchester `some` parser is exercised.
    let b = Build::new();
    let mut m = sample();
    m.ont.insert(Component::DeclareObjectProperty(
        horned_owl::model::DeclareObjectProperty(b.object_property(format!("{NS}r"))),
    ));
    m.ont.insert(Component::SubClassOf(SubClassOf {
        sub: CE::Class(b.class(format!("{NS}X_1"))),
        sup: CE::ObjectSomeValuesFrom {
            ope: horned_owl::model::ObjectPropertyExpression::ObjectProperty(
                b.object_property(format!("{NS}r")),
            ),
            bce: Box::new(CE::Class(b.class(format!("{NS}X_2")))),
        },
    }));

    let mut omn = Vec::new();
    io::write_to_ref(&m, &mut omn, Format::Manchester).unwrap();
    let text = String::from_utf8(omn.clone()).unwrap();
    assert!(text.contains("Class:"));
    assert!(text.contains("some"));

    let m2 = io::load_from(std::io::Cursor::new(omn), Format::Manchester).unwrap();
    assert_eq!(classes(&m2), 2);
    // both the named is_a and the existential subclass survive
    assert!(subclass_edges(&m2) >= 2, "expected the is_a and existential edges");
}

#[test]
fn turtle_roundtrip() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let m = sample();
    let mut ttl = Vec::new();
    io::write_to_ref(&m, &mut ttl, Format::Turtle).unwrap();
    let m2 = io::load_from(std::io::Cursor::new(ttl), Format::Turtle).unwrap();
    assert_eq!(classes(&m2), 2);
    assert_eq!(subclass_edges(&m2), 1);
}

/// Blank-node ids are local to the document that states them, and every parse
/// re-mints them from 2^31 in first-mention order.
///
/// Two documents that both say `_:x` name two individuals, not one, so a merge of
/// an ontology with a copy of one of its own imports has to keep both copies of
/// every anonymous axiom. The label a document carried is never the label it is
/// read back under: `_:zzz` mentioned first becomes `_:genid2147483648` however it
/// sorts, and a `_:` inside a string literal is text, not a node id.
#[test]
fn a_functional_documents_node_ids_are_reminted_in_first_mention_order() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    const DOC: &str = concat!(
        "Prefix(:=<http://ex.org/>)\n",
        "Ontology(<http://ex.org/anon.owl>\n",
        "Declaration(Class(:A))\n",
        "Declaration(AnnotationProperty(:p))\n",
        "AnnotationAssertion(:p :A _:zzz)\n",
        "AnnotationAssertion(rdfs:label _:zzz \"second mentioned first\")\n",
        "AnnotationAssertion(:p :A _:aaa)\n",
        "AnnotationAssertion(rdfs:label _:aaa \"quoted _:notalabel here\")\n",
        ")\n"
    );

    let read = || {
        io::reset_anon_counter();
        io::load_from(std::io::Cursor::new(DOC.as_bytes().to_vec()), Format::Functional).unwrap()
    };
    let mut m = read();
    let mut out = Vec::new();
    io::write_to_ref(&m, &mut out, Format::Functional).unwrap();
    let text = String::from_utf8(out).unwrap();

    assert!(
        text.contains("_:genid2147483648)") && text.contains("_:genid2147483648 \"second mentioned first\""),
        "the first label mentioned takes the first id:\n{text}"
    );
    assert!(
        text.contains("_:genid2147483649)") && text.contains("_:genid2147483649 \"quoted"),
        "the second label mentioned takes the second id:\n{text}"
    );
    assert!(
        text.contains("\"quoted _:notalabel here\""),
        "a `_:` inside a string literal is text, not a node id:\n{text}"
    );
    assert!(!text.contains("_:zzz") && !text.contains("_:aaa"), "source labels survived:\n{text}");

    // A second read in the same process continues the counter — one run, one
    // sequence — which is what makes a merge of two documents keep them apart.
    let m2 = io::load_from(std::io::Cursor::new(DOC.as_bytes().to_vec()), Format::Functional)
        .unwrap();
    let mut out2 = Vec::new();
    io::write_to_ref(&m2, &mut out2, Format::Functional).unwrap();
    let text2 = String::from_utf8(out2).unwrap();
    assert!(
        text2.contains("_:genid2147483650)") && text2.contains("_:genid2147483651)"),
        "a second parse takes the next ids, not the same ones:\n{text2}"
    );

    // …and the counter reset makes the read reproducible.
    m = read();
    let mut out3 = Vec::new();
    io::write_to_ref(&m, &mut out3, Format::Functional).unwrap();
    assert_eq!(text, String::from_utf8(out3).unwrap());
}

/// An equivalence between two INVERSE properties has no named subject to hang
/// off, so it is written as its own anonymous block, right after the block of
/// the property the first inverse names. Dropped instead, `mirror/stato.owl`
/// loses `EquivalentObjectProperties(inverse(IAO_0000235)
/// inverse(STATO_0000205))` — and so does every mirror merged from it.
#[test]
fn an_equivalence_between_two_inverses_survives_rdfxml() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    use horned_owl::model::{
        EquivalentObjectProperties, ObjectPropertyExpression as OPE,
    };
    let b = Build::new();
    let mut ont = SetOntology::new();
    let p = b.object_property(format!("{NS}P_1"));
    let q = b.object_property(format!("{NS}P_2"));
    ont.insert(Component::DeclareObjectProperty(horned_owl::model::DeclareObjectProperty(
        p.clone(),
    )));
    ont.insert(Component::DeclareObjectProperty(horned_owl::model::DeclareObjectProperty(
        q.clone(),
    )));
    ont.insert(Component::EquivalentObjectProperties(EquivalentObjectProperties(vec![
        OPE::InverseObjectProperty(p.clone()),
        OPE::InverseObjectProperty(q.clone()),
    ])));
    let mut model = Model::from_parts(ont, owlmake::model::default_prefixes());

    let dir = std::env::temp_dir().join(format!("om-inveq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.owl");
    io::save_as(&mut model, &path, Format::RdfXml).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    // The element is unprefixed here: an ontology with no IRI of its own leaves
    // OWL as the document's default namespace.
    assert!(
        text.contains("<equivalentProperty>"),
        "the anonymous equivalence block is missing:\n{text}"
    );

    let back = io::load(&path).unwrap();
    let kept = back.ont.iter().any(|ac| {
        matches!(&ac.component, Component::EquivalentObjectProperties(e)
            if e.0.len() == 2
                && matches!(&e.0[0], OPE::InverseObjectProperty(_))
                && matches!(&e.0[1], OPE::InverseObjectProperty(_)))
    });
    assert!(kept, "the axiom did not survive the round trip:\n{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An annotated property assertion on an individual is reified as an
/// `<owl:Axiom>` after the individual's block, like an annotated `rdf:type`.
/// Written bare instead, COHO's `has_data_collection_location` assertions lose
/// the recruitment quote and its source URL in every RDF/XML release.
#[test]
fn an_annotated_property_assertion_survives_rdfxml() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    use horned_owl::model::{
        Annotation, AnnotationValue, DeclareNamedIndividual, DeclareObjectProperty, Individual,
        Literal, ObjectPropertyAssertion, ObjectPropertyExpression as OPE,
    };
    let b = Build::new();
    let mut ont = SetOntology::new();
    let p = b.object_property(format!("{NS}located_in"));
    let s = b.named_individual(format!("{NS}I_1"));
    let o = b.named_individual(format!("{NS}I_2"));
    ont.insert(Component::DeclareObjectProperty(DeclareObjectProperty(p.clone())));
    ont.insert(Component::DeclareNamedIndividual(DeclareNamedIndividual(s.clone())));
    ont.insert(Component::DeclareNamedIndividual(DeclareNamedIndividual(o.clone())));
    let mut ac = horned_owl::model::AnnotatedComponent::from(Component::ObjectPropertyAssertion(
        ObjectPropertyAssertion {
            ope: OPE::ObjectProperty(p.clone()),
            from: Individual::Named(s.clone()),
            to: Individual::Named(o.clone()),
        },
    ));
    ac.ann.insert(Annotation {
        ann: Default::default(),
        ap: b.annotation_property("http://www.w3.org/2000/01/rdf-schema#comment"),
        av: AnnotationValue::Literal(Literal::Simple { literal: "recruited in Kuopio".into() }),
    });
    ont.insert(ac);
    let mut model = Model::from_parts(ont, owlmake::model::default_prefixes());

    let dir = std::env::temp_dir().join(format!("om-annopa-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.owl");
    io::save_as(&mut model, &path, Format::RdfXml).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains(&format!("<annotatedProperty rdf:resource=\"{NS}located_in\"/>"))
            || text.contains(&format!("<owl:annotatedProperty rdf:resource=\"{NS}located_in\"/>")),
        "the assertion is not reified:\n{text}"
    );

    let back = io::load(&path).unwrap();
    let kept = back.ont.iter().any(|ac| {
        matches!(&ac.component, Component::ObjectPropertyAssertion(_))
            && ac.ann.iter().any(|a| matches!(&a.av, AnnotationValue::Literal(l) if l.literal() == "recruited in Kuopio"))
    });
    assert!(kept, "the axiom annotation did not survive the round trip:\n{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An `owl:versionIRI` statement about the ontology is its version IRI wherever
/// the document makes it, even ahead of the `rdf:type owl:Ontology` that says
/// what the subject is — never an ontology annotation.
#[test]
fn a_version_iri_stated_before_the_ontology_type_is_the_version_iri() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    const DOC: &str = concat!(
        "<?xml version=\"1.0\"?>\n",
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" ",
        "xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n",
        "  <rdf:Description rdf:about=\"http://example.org/o\">\n",
        "    <owl:versionIRI rdf:resource=\"http://example.org/o/v1\"/>\n",
        "    <rdf:type rdf:resource=\"http://www.w3.org/2002/07/owl#Ontology\"/>\n",
        "  </rdf:Description>\n",
        "  <owl:Class rdf:about=\"http://example.org/A\"/>\n",
        "</rdf:RDF>\n",
    );
    io::reset_anon_counter();
    let m = io::load_from(std::io::Cursor::new(DOC.as_bytes()), Format::RdfXml).unwrap();
    assert_eq!(
        owlmake::diff::ontology_id(&m),
        (Some("http://example.org/o".to_string()), Some("http://example.org/o/v1".to_string()))
    );
    let mut ofn = Vec::new();
    io::write_to_ref(&m, &mut ofn, Format::Functional).unwrap();
    let text = String::from_utf8(ofn).unwrap();
    assert!(!text.contains("owl:versionIRI"), "{text}");
}

/// An anonymous individual is numbered after the blank nodes an RDF/XML
/// document holds — `swrl_individual` has six, so its one individual is
/// `_:genid2147483654` — however many nodes the read tries as individuals and
/// rejects (here the rule and its atoms). A Turtle document's blank nodes take
/// no ids, so the same individual read from Turtle is `_:genid2147483648`.
#[test]
fn anonymous_individuals_are_numbered_after_the_documents_own_blank_nodes() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for (path, label) in [
        ("tests/corpus/owl-rdf/swrl_individual.owl", "_:genid2147483654"),
        ("tests/corpus/owl-ttl/swrl_individual.ttl", "_:genid2147483648"),
    ] {
        io::reset_anon_counter();
        let m = io::load(std::path::Path::new(path)).unwrap();
        let mut ofn = Vec::new();
        io::write_to_ref(&m, &mut ofn, Format::Functional).unwrap();
        let text = String::from_utf8(ofn).unwrap();
        assert!(text.contains(label), "{path}:\n{text}");
        assert_eq!(text.matches("_:genid").count(), text.matches(label).count(), "{path}:\n{text}");
    }
}
