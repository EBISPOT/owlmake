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
    assert_eq!(table.rows().len(), 2, "two asserted subClassOf edges");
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
    assert_eq!(ask.rows()[0][0], "true");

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
    assert_eq!(table.tsv_rows().len(), 1, "{expr}");
    table.tsv_rows()[0][0].to_string()
}

/// `GROUP_CONCAT` joins the text of whatever its argument yields: an IRI as
/// itself, and a literal of any datatype by its lexical form, a language-tagged
/// one without its tag. The result is a plain string. `DISTINCT` drops a term
/// met twice, not two terms that are written alike. An error in one value
/// leaves the aggregate unbound, and no value at all makes it empty. Each value
/// is what ROBOT 1.9.10 (ODK v1.6.1) gives, the order inside a cell aside.
#[test]
fn group_concat_joins_the_text_of_any_argument() {
    let ofn = r#"Prefix(:=<http://example.org/>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
Ontology(<http://example.org/concat>
Declaration(AnnotationProperty(:p))
AnnotationAssertion(rdfs:label :A "chat"@fr)
AnnotationAssertion(rdfs:label :A "chien"@fr)
AnnotationAssertion(:p :A "3"^^xsd:integer)
AnnotationAssertion(:p :A "3")
AnnotationAssertion(:p :A "x"@en)
AnnotationAssertion(:p :A "true"^^xsd:boolean)
AnnotationAssertion(:p :A "http://x.org/u"^^xsd:anyURI)
AnnotationAssertion(:p :A :B)
)"#;
    let model = owlmake::io::load_from(std::io::Cursor::new(ofn), owlmake::io::Format::Functional).unwrap();
    let q = Queryable::from_model(&model).unwrap();
    let every = ["3", "3", "http://example.org/B", "http://x.org/u", "true", "x"];
    for (argument, pattern, want) in [
        ("?v", ":A :p ?v", &every[..]),
        ("DISTINCT ?v", ":A :p ?v", &every),
        ("IF(true, ?v, ?v)", ":A :p ?v", &every),
        ("DISTINCT COALESCE(?v, 0)", ":A :p ?v", &every),
        ("DISTINCT STR(?v)", ":A :p ?v", &every[1..]),
        ("?v + 1", ":A :p ?v FILTER(isNumeric(?v))", &["4"]),
        ("isIRI(?v)", ":A :p ?v FILTER(isIRI(?v))", &["true"]),
        ("UCASE(?v)", ":A rdfs:label ?v", &["CHAT", "CHIEN"]),
    ] {
        let table = q
            .query_table(&format!(
                "PREFIX : <{NS}> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
                 SELECT (GROUP_CONCAT({argument}; separator=\"|\") AS ?g) WHERE {{ {pattern} }}"
            ))
            .unwrap();
        let cell = table.tsv_rows()[0][0];
        let text = cell.strip_prefix('"').and_then(|c| c.strip_suffix('"')).unwrap_or_else(|| panic!("{argument}: {cell}"));
        let mut values: Vec<&str> = text.split('|').collect();
        values.sort_unstable();
        assert_eq!(values, want, "{argument}");
    }
    for (argument, pattern, want) in [("?v + 1", ":A :p ?v", ""), ("IF(true, ?v, ?v)", ":B :p ?v", r#""""#)] {
        let table = q
            .query_table(&format!(
                "PREFIX : <{NS}> SELECT (GROUP_CONCAT({argument}) AS ?g) WHERE {{ {pattern} }}"
            ))
            .unwrap();
        assert_eq!(table.tsv_rows(), [[want]], "{argument}");
    }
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
    assert_eq!(table.tsv_rows(), [[r#""[a|a2]""#]]);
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
    assert_eq!(filtered.tsv_rows(), [["<http://example.org/D>"]]);
    let ask = q
        .query_table(
            r#"PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
               ASK { <http://example.org/D> rdfs:label ?l FILTER(REPLACE(?l, "(a)", "$1level") = "alevel") }"#,
        )
        .unwrap();
    assert_eq!(ask.rows(), [["true"]]);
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
    assert_eq!(dropped.tsv_rows().len(), 0);
    let unread = select(
        r#"<http://example.org/D> rdfs:label ?l BIND(<http://example.org/D> AS ?c)
           BIND(REPLACE(?l, "(z)", "$x") AS ?r)"#,
    )
    .unwrap();
    assert_eq!(unread.tsv_rows(), [["<http://example.org/D>", r#""a""#]]);
}

/// Classes labelled with the texts the `REGEX` cases below match: one over two
/// lines, one with an accented capital, and one ending in a NO-BREAK SPACE.
fn texts() -> Model {
    let ofn = "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://example.org/texts>
AnnotationAssertion(rdfs:label <http://example.org/A> \"amount of X in Y\")
AnnotationAssertion(rdfs:label <http://example.org/B> \"X amount\")
AnnotationAssertion(rdfs:label <http://example.org/C> \"abcdefghijklm\")
AnnotationAssertion(rdfs:label <http://example.org/D> \"a\")
AnnotationAssertion(rdfs:label <http://example.org/E> \"b\")
AnnotationAssertion(rdfs:label <http://example.org/F> \"Amount\nsecond line\")
AnnotationAssertion(rdfs:label <http://example.org/G> \"a.c\")
AnnotationAssertion(rdfs:label <http://example.org/H> \"École\")
AnnotationAssertion(rdfs:label <http://example.org/I> \"trailing\u{a0}\")
AnnotationAssertion(rdfs:label <http://example.org/J> \"abab\")
AnnotationAssertion(rdfs:label <http://example.org/L> \"tab here \")
)";
    owlmake::io::load_from(std::io::Cursor::new(ofn), owlmake::io::Format::Functional).unwrap()
}

/// The classes, by the last letter of their IRIs, whose label `?l` passes
/// `FILTER(<expr>)`, after `given` (a `VALUES` block, say).
fn passing(q: &Queryable, given: &str, expr: &str) -> String {
    let table = q
        .query_table(&format!(
            "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
             SELECT ?c WHERE {{ {given} ?c rdfs:label ?l . FILTER({expr}) }} ORDER BY ?c"
        ))
        .unwrap_or_else(|e| panic!("{expr}: {e}"));
    table.tsv_rows().iter().map(|row| row[0].trim_end_matches('>').chars().last().unwrap()).collect()
}

/// `REGEX` and `REPLACE` read a pattern with lookahead, lookbehind,
/// back-references, possessive quantifiers and inline flags, wherever in a
/// query the call stands. `\s` and `\w` are ASCII, so a NO-BREAK SPACE is
/// neither. Each result is what ROBOT 1.9.8 (Jena ARQ 3.17.0) gives.
#[test]
fn regex_and_replace_read_lookaround_and_back_references() {
    let q = Queryable::from_model(&texts()).unwrap();
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^(?!a)")"#), "BEFHIL");
    assert_eq!(passing(&q, "", r#"!REGEX(?l, "^(?!a)")"#), "ACDGJ");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "(?<=X )amount")"#), "B");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "(?<!X )amount")"#), "A");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^(ab)\\1$")"#), "J");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "(?<n>a)\\k<n>") || REGEX(?l, "^(a)(?:b)\\1b$")"#), "J");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^a++$")"#), "D");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "(?i)^AMOUNT")"#), "AF");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "(?x)a m o")"#), "AB");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "\\s$")"#), "L");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "\\w\\W$")"#), "IL");
    assert_eq!(passing(&q, "", r#"REGEX(?l, CONCAT("^", "(?!a)"))"#), "BEFHIL");
    assert_eq!(passing(&q, r#"VALUES ?p { "(?<=X )am" }"#, "REGEX(?l, ?p)"), "B");
    assert_eq!(bound(&q, "C", r#"REPLACE(STR(?l), "(?=c)", "-")"#), r#""ab-cdefghijklm""#);
    assert_eq!(bound(&q, "J", r#"REPLACE(?l, "(a)(b)\\1", "[$2]")"#), r#""[b]b""#);
    assert_eq!(bound(&q, "J", r#"REPLACE(?l, "(?<=a)", "-")"#), r#""a-bab""#);
    assert_eq!(bound(&q, "J", r#"REPLACE(?l, "(?<w>a)(?=b)", "${w}${w}")"#), r#""aabaab""#);
    let ordered = q
        .query_table(
            r#"PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
               SELECT ?c (REGEX(?l, "^(?!a)") AS ?m) WHERE { ?c rdfs:label ?l . FILTER(REGEX(STR(?c), "(?<=/)[ABE]$")) }
               ORDER BY REGEX(?l, "(?=a)") ?c"#,
        )
        .unwrap();
    assert_eq!(
        ordered.tsv_rows(),
        [["<http://example.org/E>", "true"], ["<http://example.org/A>", "false"], ["<http://example.org/B>", "true"]]
    );
}

/// The flags are `i`, `m`, `s`, `q` and `x`, in any order and number: `i` folds
/// case as Unicode does where an inline `(?i)` folds ASCII letters alone, `q`
/// makes the pattern plain text, and `x` leaves its blanks out. Each result
/// without an `x` is what ROBOT 1.9.8 (Jena ARQ 3.17.0) gives, which has no `x`.
#[test]
fn regex_and_replace_take_the_flags_i_m_s_q_and_x() {
    let q = Queryable::from_model(&texts()).unwrap();
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^A", "i")"#), "ACDFGJ");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^a", "ii")"#), "ACDFGJ");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^a", "")"#), "ACDGJ");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^école", "i")"#), "H");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "(?i)^é")"#), "");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^second")"#), "");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^second", "m")"#), "F");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "Amount.second")"#), "");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "Amount.second", "s")"#), "F");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "AMOUNT.SECOND LINE$", "ism")"#), "F");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "a.c", "q")"#), "G");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "A.C", "qi")"#), "G");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "é", "iq")"#), "H");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^(?!a)", "q")"#), "");
    assert_eq!(passing(&q, "", r#"REGEX("a\\E.c", "a\\E.c", "q") && REGEX(?l, "^.$")"#), "DE");
    assert_eq!(bound(&q, "B", r#"REPLACE(?l, "A", "-", "i")"#), r#""X -mount""#);
    assert_eq!(bound(&q, "H", r#"REPLACE(?l, "é", "-", "i")"#), r#""-cole""#);
    assert_eq!(bound(&q, "H", r#"REPLACE(?l, "(?i)é", "-")"#), r#""École""#);
    assert_eq!(bound(&q, "F", r#"REPLACE(?l, "t.s", "-", "s")"#), r#""Amoun-econd line""#);
    assert_eq!(bound(&q, "F", r#"REPLACE(?l, "$", "!", "m")"#), r#""Amount!\nsecond line""#);
    assert_eq!(bound(&q, "G", r#"REPLACE(?l, ".", "-", "q")"#), r#""a-c""#);
    assert_eq!(bound(&q, "D", r#"REPLACE(?l, "a", "$0$0", "q")"#), r#""aa""#);
    assert_eq!(bound(&q, "B", r#"REPLACE(?l, "A", "-", "i"@en)"#), r#""X -mount""#);
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^ A mount", "ix")"#), "AF");
    assert_eq!(bound(&q, "B", r#"REPLACE(?l, "X [ ] a", "-", "x")"#), r#""-mount""#);
}

/// A pattern that is not one, or a flag that is not one, fails the query when the query itself gives it, as a literal or computed
/// from literals, even with no row to evaluate it for. `REGEX` takes a
/// language-tagged flags argument the same way. As ROBOT 1.9.8 (Jena ARQ
/// 3.17.0) fails them.
#[test]
fn a_pattern_or_flag_the_query_gives_and_is_refused_fails_the_query() {
    let q = Queryable::from_model(&texts()).unwrap();
    let failure = |body: &str| {
        let query = format!("PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nSELECT ?c WHERE {{ {body} }}");
        match q.query_table(&query) {
            Ok(table) => panic!("{body} evaluated to {} rows", table.tsv_rows().len()),
            Err(e) => e.to_string(),
        }
    };
    for (body, names) in [
        (r#"?c rdfs:label ?l FILTER(REGEX(?l, "a", "y") || true)"#, "`y`"),
        (r#"?c rdfs:label ?l OPTIONAL { ?c rdfs:comment ?p FILTER(REGEX(?l, "a", "y")) }"#, "`y`"),
        (r#"?c rdfs:label ?l FILTER(REGEX(?l, "^a", "z"))"#, "`z`"),
        (r#"?c rdfs:label ?l FILTER(REGEX(?l, "^a", "I"))"#, "`I`"),
        (r#"?c rdfs:label ?l BIND(REPLACE(?l, "a", "-", "z") AS ?r)"#, "`z`"),
        (r#"?c rdfs:label ?l FILTER(REGEX(?l, "^A", "i"@en))"#, "\"i\"@en"),
        (r#"?c rdfs:label ?l FILTER(REGEX(?l, "^a", 5))"#, "5"),
        (r#"?c rdfs:label ?l FILTER(REGEX(?l, "("))"#, "`(`"),
        (r#"?c rdfs:label ?l BIND(REPLACE(?l, "(", "-") AS ?r)"#, "`(`"),
        (r#"?c rdfs:label ?l FILTER(REGEX(?l, "a{2,1}"))"#, "`a{2,1}`"),
        (r#"?c rdfs:comment ?l FILTER(REGEX(?l, "("))"#, "`(`"),
        (r#"?c rdfs:comment ?l FILTER(REGEX(?l, "a", "y"))"#, "`y`"),
        (r#"?c rdfs:comment ?l BIND(REPLACE(?l, "a", "-", "y") AS ?r)"#, "`y`"),
        (r#"?c rdfs:comment ?l FILTER(REGEX(?l, "a", CONCAT("y", "")))"#, "`y`"),
        (r#"?c rdfs:comment ?l FILTER(REGEX(?l, CONCAT("(", "")))"#, "`(`"),
        (r#"?c rdfs:label ?l FILTER(REGEX(?l, "a", UCASE("i")))"#, "`I`"),
    ] {
        let why = failure(body);
        assert!(why.contains(names) && (why.contains("REGEX") || why.contains("REPLACE")), "{body}: {why}");
    }
}

/// A pattern or flags that come from the data and are refused are the error of
/// that row alone: a `FILTER` drops it and a `BIND` leaves its variable
/// unbound. `REGEX` given a pattern or flags that are no plain string fails
/// the query outside a `FILTER`, where `REPLACE` takes a language-tagged one.
/// As ROBOT 1.9.8 (Jena ARQ 3.17.0) evaluates them.
#[test]
fn a_pattern_or_flag_from_the_data_and_refused_is_that_rows_error() {
    let q = Queryable::from_model(&texts()).unwrap();
    let flags = r#"VALUES ?f { "i" "y" "iz" "i"@en 5 }"#;
    let patterns = r#"VALUES ?p { "^a$" "(" "^A$"@en 5 }"#;
    assert_eq!(passing(&q, flags, r#"REGEX(?l, "^A$", ?f)"#), "D");
    assert_eq!(passing(&q, patterns, "REGEX(?l, ?p)"), "D");
    assert_eq!(passing(&q, flags, r#"REPLACE(?l, "^A$", "-", ?f) = "-""#), "DD");
    assert_eq!(passing(&q, patterns, r#"REPLACE(?l, ?p, "-") = "-""#), "D");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "^a"@en)"#), "");
    assert_eq!(passing(&q, "", r#"REGEX(?l, ?unbound)"#), "");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "(", ?unbound)"#), "");
    assert_eq!(passing(&q, "", r#"REGEX(?l, "a", IF(true, "y", "i"))"#), "");
    let select = |given: &str, expr: &str| {
        q.query_table(&format!(
            "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
             SELECT ?r WHERE {{ {given} <{NS}D> rdfs:label ?l . BIND({expr} AS ?r) }}"
        ))
    };
    for (given, expr) in [
        (r#"VALUES ?f { "y" }"#, r#"REGEX(?l, "a", ?f)"#),
        (r#"VALUES ?f { "y" }"#, r#"REPLACE(?l, "a", "-", ?f)"#),
        (r#"VALUES ?p { "(" }"#, "REGEX(?l, ?p)"),
        (r#"VALUES ?p { "(" }"#, r#"REPLACE(?l, ?p, "-")"#),
        (r#"VALUES ?p { 5 }"#, r#"REPLACE(?l, ?p, "-")"#),
        ("", r#"REGEX(STRLEN(?l), "1")"#),
    ] {
        assert_eq!(select(given, expr).unwrap().tsv_rows(), [[""]], "{expr}");
    }
    for (given, expr, names) in [
        (r#"VALUES ?f { "i"@en }"#, r#"REGEX(?l, "a", ?f)"#, "\"i\"@en"),
        (r#"VALUES ?p { "a"@en }"#, "REGEX(?l, ?p)", "\"a\"@en"),
        (r#"VALUES ?p { 5 }"#, "REGEX(?l, ?p)", "5"),
        ("", r#"REGEX(?l, "^a"@en)"#, "\"^a\"@en"),
    ] {
        let Err(failed) = select(given, expr) else { panic!("{expr} evaluated") };
        let failed = failed.to_string();
        assert!(failed.contains("REGEX") && failed.contains(names), "{expr}: {failed}");
    }
}

/// A whole number of any size is a number: it is computed with, compared, summed and
/// found as it is written. One its datatype has no room for is none.
/// The cells are ROBOT 1.9.11's.
#[test]
fn an_integer_past_64_bits_is_a_number() {
    let ofn = r#"Prefix(:=<http://example.org/>)
Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
Ontology(<http://example.org/numbers>
AnnotationAssertion(:n :A "123456789012345678901234567890"^^xsd:integer)
AnnotationAssertion(:n :B "9223372036854775807"^^xsd:integer)
AnnotationAssertion(:n :C "9223372036854775808"^^xsd:integer)
AnnotationAssertion(:n :D "5"^^xsd:integer)
AnnotationAssertion(:n :D "18446744073709551615"^^xsd:unsignedLong)
AnnotationAssertion(:n :D "123456789012345678901234567890.5"^^xsd:decimal)
)"#;
    let model =
        owlmake::io::load_from(std::io::Cursor::new(ofn), owlmake::io::Format::Functional).unwrap();
    let q = Queryable::from_model(&model).unwrap();
    let cells = |query: &str| -> String {
        let table = q
            .query_table(&format!(
                "PREFIX : <http://example.org/> PREFIX xsd: <http://www.w3.org/2001/XMLSchema#> {query}"
            ))
            .unwrap();
        let rows: Vec<String> = table.tsv_rows().iter().map(|row| row.join(" ")).collect();
        rows.join(" | ").replace("http://example.org/", ":")
    };
    for (expression, value) in [
        ("9223372036854775807 + 1", "9223372036854775808"),
        ("-9223372036854775808 - 1", "-9223372036854775809"),
        ("99999999999999999999 * 99999999999999999999", "9999999999999999999800000000000000000001"),
        // Back within 64 bits.
        ("99999999999999999999 - 99999999999999999998", "1"),
        ("99999999999999999999 / 3", "33333333333333333333.0"),
        ("99999999999999999999 + 1.5", "100000000000000000000.5"),
        ("99999999999999999999 + 1e0", "1.0E20"),
        ("ABS(-9223372036854775808)", "9223372036854775808"),
        ("- 99999999999999999999", "-99999999999999999999"),
        ("99999999999999999999 > 1", "true"),
        ("-99999999999999999999 < 1", "true"),
        ("99999999999999999999 = 1e20", "true"),
        ("isNumeric(99999999999999999999)", "true"),
        ("IF(99999999999999999999, 1, 2)", "1"),
        ("\"127\"^^xsd:byte + 1", "128"),
        ("\"128\"^^xsd:byte + 1", ""),
        ("\"9223372036854775808\"^^xsd:long + 1", ""),
        ("\"-1\"^^xsd:unsignedInt + 1", ""),
        ("isNumeric(\"5\"^^xsd:negativeInteger)", "false"),
    ] {
        assert_eq!(cells(&format!("SELECT ({expression} AS ?y) WHERE {{}}")), value, "{expression}");
    }
    for (query, rows) in [
        ("SELECT (SUM(?x) AS ?y) (MAX(?x) AS ?z) WHERE { ?s :n ?x }",
         "246913578061584845949888239015.5 123456789012345678901234567890.5"),
        ("SELECT ?s WHERE { ?s :n ?x FILTER(?x > 10) } ORDER BY ?x", "<:B> | <:C> | <:D> | <:A> | <:D>"),
        ("SELECT ?s WHERE { ?s :n 123456789012345678901234567890 }", "<:A>"),
        ("SELECT ?s WHERE { ?s :n 0123456789012345678901234567890 }", ""),
        ("SELECT ?s WHERE { ?s :n ?x FILTER(?x = 0123456789012345678901234567890) }", "<:A>"),
        ("SELECT ?s WHERE { ?s :n ?x FILTER(?x = 9223372036854775808.0) }", "<:C>"),
        ("SELECT ?s WHERE { ?s :n ?x FILTER(?x = 18446744073709551615) }", "<:D>"),
        ("SELECT ?s WHERE { ?s :n ?x FILTER(?x = 123456789012345678901234567890.50) }", "<:D>"),
        ("SELECT ?s WHERE { ?s :n \"9223372036854775808\"^^xsd:long }", ""),
    ] {
        assert_eq!(cells(query), rows, "{query}");
    }
}

/// The rows of a query nothing sorts come in the same order each time it is run, a join by
/// two variables among them, one of which a branch of a `UNION` leaves unbound.
#[test]
fn a_query_gives_its_rows_in_the_same_order_each_time() {
    let mut document = "@prefix : <http://ex/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n".to_string();
    for i in 0..8 {
        document += &format!(":c{i} a owl:Class ; :n {}, {} .\n", i % 3, i % 2);
    }
    for i in 0..24 {
        document += &format!(
            "[ a owl:Axiom ; owl:annotatedSource :c{} ; owl:annotatedProperty :p ; owl:annotatedTarget \"{i}\" ; \
             :s :{} ] .\n",
            i * i % 8,
            if i % 3 == 0 { "a" } else { "b" }
        );
    }
    let model = owlmake::io::load_from(std::io::Cursor::new(document), owlmake::io::Format::Turtle).unwrap();
    let rows = || {
        let query = "PREFIX : <http://ex/> PREFIX owl: <http://www.w3.org/2002/07/owl#>
                     SELECT ?a ?c { ?a owl:annotatedSource ?c . { ?c :n ?n } UNION { ?a :s :b } }";
        Queryable::from_model(&model).unwrap().query_table(query).unwrap().render(false)
    };
    let first = rows();
    assert_eq!(first.lines().count(), 47);
    for _ in 0..20 {
        assert_eq!(rows(), first);
    }
}

/// The rows of a query that puts the solutions of two patterns together by a filter for two
/// values to be equal are those that the filter lets through of all the pairs there are,
/// whichever kinds of terms the values are and wherever the query has them from.
#[test]
fn a_filter_for_equal_values_gives_the_pairs_that_have_them() {
    let values = [
        "\"one\"", "\"One\"", "\"one\"@en", "\"ONE\"@EN", "\"one\"@fr", "1", "1.0", "\"01\"^^xsd:integer", "1.0E0",
        "\"1\"", "true", "\"true\"", "\"1\"^^xsd:boolean", "\"one\"^^:kind", "\"One\"^^:kind", "\"x\"^^xsd:integer",
        "\"2020-01-01T00:00:00Z\"^^xsd:dateTime", "\"2020-01-01T01:00:00+01:00\"^^xsd:dateTime", ":C0", ":C1",
        "[ :n 1 ]", "\"\"", "\"NaN\"^^xsd:double", "2",
    ];
    let mut document = String::from(
        "@prefix : <http://ex/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         @prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n<http://ex/o> a owl:Ontology .\n\
         :p a owl:AnnotationProperty . :q a owl:AnnotationProperty . :r a owl:AnnotationProperty .\n",
    );
    for (at, value) in values.iter().enumerate() {
        document += &format!(":C{at} a owl:Class ; :p {value} .\n");
        if at % 2 == 0 {
            document += &format!(":C{at} :q {} ; :r \"{}\" .\n", values[(at * 5 + 1) % values.len()], at % 3);
        }
        document += &format!(":D{at} a owl:Class ; :q {} ; :r \"{}\" .\n", values[(at + 3) % values.len()], at % 4);
    }
    let model = owlmake::io::load_from(std::io::Cursor::new(document), owlmake::io::Format::Turtle).unwrap();
    let q = Queryable::from_model(&model).unwrap();
    let rows = |pattern: &str| {
        let query = format!("PREFIX : <http://ex/> PREFIX owl: <http://www.w3.org/2002/07/owl#>\nSELECT * WHERE {{ {pattern} }}");
        let table = q.query_table(&query).unwrap_or_else(|e| panic!("{pattern}: {e:#}"));
        let mut rows: Vec<String> = table.tsv_rows().iter().map(|row| row.join("\t")).collect();
        rows.sort_unstable();
        rows
    };
    for (pattern, a, b) in [
        ("?x :p ?v . ?y :q ?w", "?v", "?w"),
        ("?x :p ?v . ?y :q ?w", "UCASE(?w)", "UCASE(?v)"),
        ("?x :p ?v . ?y :q ?w", "STR(?v)", "LCASE(STR(?w))"),
        ("?x :p ?v . ?y :q ?w", "COALESCE(UCASE(?v), \"none\")", "COALESCE(UCASE(?w), \"none\")"),
        ("?x :p ?v . ?x :r ?r . ?y :r ?r . ?y :q ?w", "?v", "?w"),
        ("?x :p ?v . ?y ?q ?w", "?v", "?w"),
        ("?x :p ?v . ?y :q ?w . BIND(UCASE(?v) AS ?a) BIND(UCASE(?w) AS ?b)", "?a", "?b"),
        ("?x :p ?v . ?y :q ?w . BIND(IF(BOUND(?v), ?v, 1) AS ?a)", "?a", "?w"),
        ("?x :p ?v . OPTIONAL { ?x :r ?r } ?y :q ?w", "?v", "?w"),
        ("?x :p ?v . OPTIONAL { ?x :r ?r } ?y :q ?w . ?y ?s ?r", "?v", "?w"),
        ("?x :p ?v . OPTIONAL { ?y :q ?w }", "?v", "?w"),
        ("?x :p ?v . { ?y :q ?w } UNION { ?y :r ?w }", "?v", "?w"),
        ("?x :p ?v . ?y :q ?w . ?z :r ?r", "STR(?w)", "?r"),
        ("{ SELECT ?v (COUNT(?x) AS ?n) { ?x :p ?v } GROUP BY ?v } ?y ?q ?w", "?v", "?w"),
        ("{ SELECT ?q ?u (COUNT(?x) AS ?n) { ?x ?q ?v } GROUP BY ?q (UCASE(?v) AS ?u) } ?y ?q ?w", "?u", "UCASE(?w)"),
        ("?x :p ?v . ?y :q ?w", "?w + 1", "?v + 1"),
    ] {
        // A condition that is no equality is looked at for each pair.
        let each = rows(&format!("{pattern} FILTER(IF({a} = {b}, true, false))"));
        assert!(!each.is_empty(), "{pattern} {a} {b}");
        assert_eq!(rows(&format!("{pattern} FILTER({a} = {b})")), each, "{pattern} {a} = {b}");
        let each = rows(&format!("{pattern} FILTER(BOUND(?y) && IF({a} = {b}, true, false))"));
        assert_eq!(rows(&format!("{pattern} FILTER(BOUND(?y) && {a} = {b})")), each, "{pattern} {a} = {b}, of two");
    }
}

/// A filter for equal values does not look at every pair of the values: over the labels and
/// the synonyms of 30,000 classes those are 900 million, and a report asks for them.
#[test]
fn a_filter_for_equal_values_does_not_look_at_every_pair() {
    const CLASSES: usize = 30_000;
    let mut document = String::from(
        "@prefix : <http://ex/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://ex/o> a owl:Ontology .\n\
         :label a owl:AnnotationProperty . :synonym a owl:AnnotationProperty .\n",
    );
    for c in 0..CLASSES {
        document += &format!(":C{c} a owl:Class ; :label \"The class {c}\" ; :synonym \"the CLASS {}\" .\n", c + 10);
    }
    let model = owlmake::io::load_from(std::io::Cursor::new(document), owlmake::io::Format::Turtle).unwrap();
    let q = Queryable::from_model(&model).unwrap();
    let start = std::time::Instant::now();
    for pattern in [
        "?x :label ?l . ?y :synonym ?s FILTER(LCASE(?l) = LCASE(?s))",
        "{ SELECT ?p ?l (COUNT(DISTINCT ?x) AS ?n) { VALUES ?p { :label :synonym } ?x ?p ?v } GROUP BY ?p (LCASE(?v) AS ?l) }
         ?y ?p ?s FILTER(LCASE(?s) = ?l)",
    ] {
        let query = format!("PREFIX : <http://ex/> SELECT (COUNT(*) AS ?n) WHERE {{ {pattern} }}");
        let found: usize = q.query_table(&query).unwrap().rows()[0][0].parse().unwrap();
        assert_eq!(found, if pattern.starts_with('{') { 2 * CLASSES } else { CLASSES - 10 }, "{pattern}");
    }
    assert!(start.elapsed() < std::time::Duration::from_secs(60), "took {:?}", start.elapsed());
}
