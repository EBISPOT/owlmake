//! SPARQL query/verify over an ontology via the embedded oxigraph engine.

use horned_owl::model::{Build, ClassExpression as CE, Component, MutableOntology, SubClassOf};
use horned_owl::ontology::set::SetOntology;

use owlmake::model::Model;
use owlmake::sparql::Queryable;

const NS: &str = "http://example.org/";

fn model() -> Model {
    let b = Build::new_rc();
    let c = |n: &str| CE::Class(b.class(format!("{NS}{n}")));
    let mut ont = SetOntology::new();
    ont.insert(Component::SubClassOf(SubClassOf { sub: c("A"), sup: c("B") }));
    ont.insert(Component::SubClassOf(SubClassOf { sub: c("B"), sup: c("C") }));
    Model::from_parts(ont, owlmake::model::default_prefixes())
}

#[test]
fn select_subclass_edges() {
    let q = Queryable::from_model(&model()).unwrap();
    let table = q
        .query_table(
            "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
             SELECT ?a ?b WHERE { ?a rdfs:subClassOf ?b }",
        )
        .unwrap();
    assert_eq!(table.rows.len(), 2, "two asserted subClassOf edges");
    assert!(table.columns.contains(&"a".to_string()));
}

#[test]
fn ask_and_count() {
    let q = Queryable::from_model(&model()).unwrap();
    let ask = q
        .query_table(
            "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
             ASK { <http://example.org/A> rdfs:subClassOf <http://example.org/B> }",
        )
        .unwrap();
    assert_eq!(ask.rows[0][0], "true");

    let n = q
        .count("PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
                SELECT ?a WHERE { ?a rdfs:subClassOf ?b }")
        .unwrap();
    assert_eq!(n, 2);
}

/// Five classes labelled with the texts the `REPLACE` cases below rewrite.
fn labelled() -> Model {
    let ofn = r#"Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://example.org/labelled>
AnnotationAssertion(rdfs:label <http://example.org/A> "amount of X in Y")
AnnotationAssertion(rdfs:label <http://example.org/B> "X amount")
AnnotationAssertion(rdfs:label <http://example.org/C> "abcdefghijklm")
AnnotationAssertion(rdfs:label <http://example.org/D> "a")
AnnotationAssertion(rdfs:label <http://example.org/E> "amount of X"@en)
)"#;
    owlmake::io::load_from(std::io::Cursor::new(ofn), owlmake::io::Format::Functional).unwrap()
}

/// What `BIND(<expr> AS ?r)` binds for the class `class`, whose label is
/// `?l`, as a SPARQL-TSV cell: empty when it leaves `?r` unbound.
fn bound(q: &Queryable, class: &str, expr: &str) -> String {
    let table = q
        .query_table(&format!(
            "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
             SELECT ?r WHERE {{ <{NS}{class}> rdfs:label ?l . BIND({expr} AS ?r) }}"
        ))
        .unwrap();
    assert_eq!(table.tsv_rows.len(), 1, "{expr}");
    table.tsv_rows[0][0].clone()
}

/// `REPLACE`'s replacement: `$` and digits is the group they number, taking
/// each further digit only while the number is still a group, so `"$1level$2"`
/// is group 1, `level`, group 2. `\` takes the next character as it is. A text
/// the pattern does not match comes back unchanged, keeping its language, with
/// its replacement never read; one group past the last leaves the variable
/// unbound. Any argument may be language-tagged, and only the text's language
/// carries over. Each value is what ROBOT 1.9.8 (Jena ARQ 3.17.0) binds.
#[test]
fn replace_reads_a_group_number_as_far_as_it_numbers_a_group() {
    let q = Queryable::from_model(&labelled()).unwrap();
    let level = r#"REPLACE(STR(?l), "(^| )amount( |$)", "$1level$2")"#;
    assert_eq!(bound(&q, "A", level), r#""level of X in Y""#);
    assert_eq!(bound(&q, "B", level), r#""X level""#);
    assert_eq!(bound(&q, "D", r#"REPLACE(?l, "(a)", "$12")"#), r#""a2""#);
    let twelve = r#"REPLACE(?l, "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)(l)", "[$12|$13]")"#;
    assert_eq!(bound(&q, "C", twelve), r#""[l|a3]m""#);
    assert_eq!(bound(&q, "D", r#"REPLACE(?l, "(?<name>a)", "[$0|${name}]")"#), r#""[a|a]""#);
    assert_eq!(bound(&q, "D", r#"REPLACE(?l, "(a)", "\\$1\\\\")"#), r#""$1\\""#);
    assert_eq!(bound(&q, "D", r#"REPLACE(?l, "(a)", "$2")"#), "");
    assert_eq!(bound(&q, "D", r#"REPLACE(?l, "(z)", "$x")"#), r#""a""#);
    assert_eq!(bound(&q, "D", r#"REPLACE(?l, "x*", "-")"#), r#""-a""#);
    assert_eq!(bound(&q, "E", r#"REPLACE(?l, "amount", "level")"#), r#""level of X"@en"#);
    assert_eq!(bound(&q, "D", r#"REPLACE(?l, "(a)", "[$1]"@en)"#), r#""[a]""#);
    assert_eq!(bound(&q, "D", r#"REPLACE(?l, "(A)"@en, "[$1]", "i"@en)"#), r#""[a]""#);
    let table = q
        .query_table(
            r#"PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
               SELECT ?r WHERE { <http://example.org/D> rdfs:label ?l .
                 BIND("[$1|$12]" AS ?with) BIND(REPLACE(?l, "(a)", ?with) AS ?r) }"#,
        )
        .unwrap();
    assert_eq!(table.tsv_rows, [[r#""[a|a2]""#]]);
}

/// The same reading in every form of query: a `FILTER`, an `ASK` and a
/// `CONSTRUCT` see `"$1level"` as group 1 and `level`.
#[test]
fn replace_reads_its_replacement_alike_in_every_query_form() {
    let q = Queryable::from_model(&labelled()).unwrap();
    let filtered = q
        .query_table(
            r#"PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
               SELECT ?c WHERE { ?c rdfs:label ?l FILTER(REPLACE(?l, "(a)", "$1level") = "alevel") }"#,
        )
        .unwrap();
    assert_eq!(filtered.tsv_rows, [["<http://example.org/D>"]]);
    let ask = q
        .query_table(
            r#"PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
               ASK { <http://example.org/D> rdfs:label ?l FILTER(REPLACE(?l, "(a)", "$1level") = "alevel") }"#,
        )
        .unwrap();
    assert_eq!(ask.rows, [["true"]]);
    let constructed = q
        .construct(
            r#"PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
               CONSTRUCT { <http://example.org/D> rdfs:comment ?r }
               WHERE { <http://example.org/D> rdfs:label ?l BIND(REPLACE(?l, "(a)", "$1level") AS ?r) }"#,
            oxigraph::io::RdfFormat::NTriples,
        )
        .unwrap();
    assert_eq!(
        String::from_utf8(constructed).unwrap(),
        "<http://example.org/D> <http://www.w3.org/2000/01/rdf-schema#comment> \"alevel\" .\n"
    );
}

/// A malformed replacement — here a `$` before a letter — is an error in the
/// query, which fails, wherever it is met outside a `FILTER`; under a `FILTER`
/// it rejects the row. A text the pattern does not match never reads it. As
/// ROBOT 1.9.8 (Jena ARQ 3.17.0) evaluates them.
#[test]
fn a_malformed_replacement_fails_the_query_and_a_filter_drops_its_row() {
    let q = Queryable::from_model(&labelled()).unwrap();
    let select = |body: &str| {
        q.query_table(&format!("PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nSELECT ?c ?r WHERE {{ {body} }}"))
    };
    let Err(failed) = select(r#"?c rdfs:label ?l BIND(REPLACE(?l, "(a)", "$x") AS ?r)"#) else {
        panic!("a malformed replacement in a BIND evaluated");
    };
    let failed = failed.to_string();
    assert!(failed.contains("REPLACE") && failed.contains("`$x`"), "{failed}");
    let dropped = select(r#"?c rdfs:label ?l FILTER(REPLACE(?l, "(a)", "$x") != "")"#).unwrap();
    assert_eq!(dropped.tsv_rows.len(), 0);
    let unread = select(
        r#"<http://example.org/D> rdfs:label ?l BIND(<http://example.org/D> AS ?c)
           BIND(REPLACE(?l, "(z)", "$x") AS ?r)"#,
    )
    .unwrap();
    assert_eq!(unread.tsv_rows, [["<http://example.org/D>", r#""a""#]]);
}
