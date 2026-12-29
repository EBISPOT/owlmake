//! End-to-end CLI tests driving the built `owlmake` binary.

mod scratch;

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_om"))
}

fn tmp(name: &str) -> std::path::PathBuf {
    scratch::dir().join(name)
}

/// `--select` entity selectors: `remove --select "<pat>" --select classes` drops
/// only matching classes; `filter --select "self parents object-properties"`
/// keeps the seed and its parents, and the object properties among them, which
/// are none. As ROBOT 1.9.11 does.
#[test]
fn select_entity_selectors() {
    let inp = tmp("sel.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(<http://x.org/A>))\n\
         Declaration(Class(<http://x.org/B>))\n\
         Declaration(Class(<http://x.org/BFO_1>))\n\
         Declaration(ObjectProperty(<http://x.org/r>))\n\
         SubClassOf(<http://x.org/A> <http://x.org/B>)\n\
         SubClassOf(<http://x.org/A> ObjectSomeValuesFrom(<http://x.org/r> <http://x.org/B>))\n\
         )\n",
    )
    .unwrap();

    // remove the BFO_* classes only.
    let ro = tmp("sel-r.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&inp)
        .args(["--select", "<http://x.org/BFO_*>", "--select", "classes", "-o"]).arg(&ro)
        .status().unwrap().success());
    let r = std::fs::read_to_string(&ro).unwrap();
    assert!(!r.contains("BFO_1"), "BFO class should be removed:\n{r}");
    // `saveOntology` overwrites the input's `:` with the OUTPUT format's, and the
    // functional renderer then binds it to ontologyIRI + `#` — so `http://x.org/A`
    // no longer abbreviates. Measured on `robot convert -i named.ofn --format ofn`.
    assert!(r.contains("Prefix(:=<http://x.org/o#>)"), "default prefix is the ontology IRI:\n{r}");
    assert!(r.contains("Declaration(Class(<http://x.org/A>))"), "A should survive:\n{r}");

    // filter A keeping its parents and all object properties.
    let fo = tmp("sel-f.ofn");
    assert!(bin().args(["filter", "-i"]).arg(&inp)
        .args(["--term", "http://x.org/A", "--select", "self parents object-properties", "--signature", "true", "-o"]).arg(&fo)
        .status().unwrap().success());
    let f = std::fs::read_to_string(&fo).unwrap();
    // `filter` builds a new ontology, whose document format carries no prefixes —
    // so the OFN it writes declares only the standard owl/rdfs/rdf/xsd/xml bindings
    // plus the default `:`, and every other IRI is written out in full.
    assert!(
        f.contains("SubClassOf(<http://x.org/A> <http://x.org/B>)"),
        "parent B not kept:\n{f}"
    );
    assert!(
        !f.contains("<http://x.org/r>"),
        "object-properties selects among the seed and its parents, not the ontology:\n{f}"
    );

    for p in [&inp, &ro, &fo] {
        let _ = std::fs::remove_file(p);
    }
}

/// `normalize` injects subset / synonym-type subproperty declarations for the
/// in-namespace properties an ontology uses.
#[test]
fn normalize_injects_subproperty_declarations() {
    let inp = tmp("norm.ofn");
    let out = tmp("norm-out.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://purl.obolibrary.org/obo/X_>)\n\
         Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)\n\
         Ontology(<http://purl.obolibrary.org/obo/x.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/X_1>))\n\
         AnnotationAssertion(oio:inSubset <http://purl.obolibrary.org/obo/X_1> <http://purl.obolibrary.org/obo/x#myslim>)\n\
         AnnotationAssertion(Annotation(oio:hasSynonymType <http://purl.obolibrary.org/obo/x#ABBREV>) oio:hasExactSynonym <http://purl.obolibrary.org/obo/X_1> \"X1\")\n\
         )\n",
    )
    .unwrap();
    let st = bin()
        .args(["normalize", "-i"])
        .arg(&inp)
        .args(["--base-iri", "http://purl.obolibrary.org/obo", "--subset-decls", "true", "--synonym-decls", "true", "-o"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(st.success());
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(
        text.contains("SubAnnotationPropertyOf(<http://purl.obolibrary.org/obo/x#myslim>")
            && text.contains("SubsetProperty"),
        "missing subset declaration:\n{text}"
    );
    assert!(
        text.contains("SubAnnotationPropertyOf(<http://purl.obolibrary.org/obo/x#ABBREV>")
            && text.contains("SynonymTypeProperty"),
        "missing synonym-type declaration:\n{text}"
    );
    let _ = std::fs::remove_file(&inp);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn template_then_query_roundtrip() {
    let tmpl = tmp("t.tsv");
    std::fs::write(
        &tmpl,
        "Class\tLabel\tParent\nID\tLABEL\tSC %\nEX:1\talpha\tEX:2\nEX:2\tbeta\t\n",
    )
    .unwrap();

    let owl = tmp("t.ofn");
    let status = bin()
        .args(["template", "--prefix", "EX: http://purl.obolibrary.org/obo/EX_", "--template"])
        .arg(&tmpl)
        .arg("-o")
        .arg(&owl)
        .args(["--format", "ofn"])
        .status()
        .unwrap();
    assert!(status.success(), "template command failed");

    let text = std::fs::read_to_string(&owl).unwrap();
    assert!(text.contains("SubClassOf"), "expected a SubClassOf axiom:\n{text}");
    assert!(text.contains("alpha"), "expected the alpha label");

    // export it back to TSV and check the rows.
    let tsv = tmp("t_export.tsv");
    let status = bin()
        .args(["export", "-i"])
        .arg(&owl)
        .args(["--header", "ID|LABEL|SubClass Of", "--export"])
        .arg(&tsv)
        .status()
        .unwrap();
    assert!(status.success());
    let exported = std::fs::read_to_string(&tsv).unwrap();
    assert!(exported.contains("alpha"));
    assert!(exported.lines().count() >= 3, "header + 2 classes");

    let _ = std::fs::remove_file(&tmpl);
    let _ = std::fs::remove_file(&owl);
    let _ = std::fs::remove_file(&tsv);
}

/// The `query --query <FILE> <OUTPUT>` form (two positional-style values, the form
/// existing invocations use when a build writes a term list) must write the result
/// table to OUTPUT. A lone `--query <FILE> -o <OUT>` (single value) must still
/// write to --output and NOT swallow the following `-o` flag — this pins both the
/// clap arity and the chain-splitter's ranged-flag handling.
#[test]
fn query_two_arg_form_and_single_form() {
    let ont = tmp("q.ofn");
    std::fs::write(
        &ont,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(:A))\n\
         AnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#label> :A \"alpha\")\n\
         )\n",
    )
    .unwrap();
    let rq = tmp("q.rq");
    std::fs::write(&rq, "SELECT ?s WHERE { ?s <http://www.w3.org/2000/01/rdf-schema#label> ?l }\n")
        .unwrap();

    // Two-arg form: `--query <FILE> <OUTPUT>`.
    let out = tmp("q_pair.csv");
    let status = bin()
        .args(["query", "-i"])
        .arg(&ont)
        .args(["-f", "csv", "--query"])
        .arg(&rq)
        .arg(&out)
        .status()
        .unwrap();
    assert!(status.success(), "two-arg --query failed");
    let pair = std::fs::read_to_string(&out).unwrap();
    assert!(pair.contains("http://x.org/A"), "pair OUTPUT missing result:\n{pair}");

    // Single form: `--query <FILE> -o <OUT>` — `-o` must not be eaten as OUTPUT.
    let single = tmp("q_single.tsv");
    let status = bin()
        .args(["query", "-i"])
        .arg(&ont)
        .args(["-f", "tsv", "--query"])
        .arg(&rq)
        .arg("-o")
        .arg(&single)
        .status()
        .unwrap();
    assert!(status.success(), "single --query -o failed");
    let one = std::fs::read_to_string(&single).unwrap();
    assert!(one.contains("http://x.org/A"), "single --output missing result:\n{one}");

    let _ = std::fs::remove_file(&ont);
    let _ = std::fs::remove_file(&rq);
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&single);
}

/// Exercises the richer template DSL: TYPE handling, Manchester cells that
/// reference entities by rdfs:label across rows, an axiom annotation (`>A`), a
/// property characteristic, and a SPLIT column. A template string the language
/// does not have — `SC` with no expression — refuses the table.
#[test]
fn template_manchester_and_dsl() {
    let tmpl = tmp("dsl.tsv");
    // row1 = human headers, row2 = template strings, row3+ = data.
    let table = |parent: &str| {
        format!(
            "Class\tLabel\tType\tParent\tDef\tSource\tChar\tSyn\n\
             ID\tLABEL\tTYPE\t{parent}\tA obo:IAO_0000115\t>A dc:source\tCHARACTERISTIC\tA oboInOwl:hasExactSynonym SPLIT=|\n\
             EX:partof\tpart of\tobject property\t\t\t\ttransitive\t\n\
             EX:ns\tnervous system\tclass\t\t\t\t\t\n\
             EX:neuron\tneuron\tclass\t'part of' some 'nervous system'\ta neuron\tPMID:1\t\tnerve cell|neurocyte\n"
        )
    };
    std::fs::write(&tmpl, table("SC")).unwrap();
    let owl = tmp("dsl.ofn");
    let run = bin()
        .args(["template", "--prefix", "EX: http://purl.obolibrary.org/obo/EX_", "--template"])
        .arg(&tmpl)
        .arg("-o")
        .arg(&owl)
        .args(["--format", "ofn"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&run.stderr);
    assert!(
        !run.status.success()
            && said.contains("UNKNOWN TEMPLATE ERROR could not interpret template string \"SC\" for column 3 (\"Parent\")"),
        "{said}"
    );

    std::fs::write(&tmpl, table("SC %")).unwrap();
    let status = bin()
        .args(["template", "--prefix", "EX: http://purl.obolibrary.org/obo/EX_", "--template"])
        .arg(&tmpl)
        .arg("-o")
        .arg(&owl)
        .args(["--format", "ofn"])
        .status()
        .unwrap();
    assert!(status.success(), "template command failed");
    let text = std::fs::read_to_string(&owl).unwrap();

    // TYPE handling: part-of is an object property, not a class.
    assert!(
        text.contains("Declaration(ObjectProperty(<http://purl.obolibrary.org/obo/EX_partof>))"),
        "expected object-property declaration:\n{text}"
    );
    // Manchester cell with cross-row label references resolved to IRIs.
    assert!(
        text.contains("SubClassOf(<http://purl.obolibrary.org/obo/EX_neuron> ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/EX_partof> <http://purl.obolibrary.org/obo/EX_ns>))"),
        "expected resolved some-restriction:\n{text}"
    );
    // Property characteristic.
    assert!(
        text.contains("TransitiveObjectProperty(<http://purl.obolibrary.org/obo/EX_partof>)"),
        "expected transitive characteristic:\n{text}"
    );
    // Axiom annotation attached to the definition assertion.
    assert!(
        text.contains("Annotation(<http://purl.org/dc/terms/source> \"PMID:1\")"),
        "expected axiom annotation on definition:\n{text}"
    );
    // SPLIT produced two synonym assertions.
    assert!(text.contains("\"nerve cell\"") && text.contains("\"neurocyte\""), "{text}");

    // Every annotation property referenced in an annotation column (A/AT/AL/AI
    // and `>` axiom annotations) is declared unless it is a built-in. Here
    // IAO_0000115, oboInOwl:hasExactSynonym and dc:source are custom.
    assert!(
        text.contains("Declaration(AnnotationProperty(<http://purl.obolibrary.org/obo/IAO_0000115>))"),
        "expected definition property declared:\n{text}"
    );
    assert!(
        text.contains("Declaration(AnnotationProperty(<http://www.geneontology.org/formats/oboInOwl#hasExactSynonym>))"),
        "expected synonym property declared:\n{text}"
    );
    assert!(
        text.contains("Declaration(AnnotationProperty(<http://purl.org/dc/terms/source>))"),
        "expected axiom-annotation property declared:\n{text}"
    );
    // Built-in vocabulary used via LABEL (rdfs:label) is never re-declared.
    assert!(
        !text.contains("Declaration(AnnotationProperty(<http://www.w3.org/2000/01/rdf-schema#label>))"),
        "rdfs:label must not be declared (built-in):\n{text}"
    );

    let _ = std::fs::remove_file(&tmpl);
    let _ = std::fs::remove_file(&owl);
}

/// Individuals: a `TYPE` cell naming a class makes the row a named individual of
/// that class (several with `TYPE SPLIT=`), and an `I <prop>` column asserts a
/// property — to another individual, or to a literal when a row types `<prop>` as
/// a data property.
#[test]
fn template_individual_types_and_property_assertions() {
    let tmpl = tmp("ind.tsv");
    std::fs::write(
        &tmpl,
        "ID\tLabel\tType\tLocated in\tPopulation\n\
         ID\tLABEL\tTYPE SPLIT=|\tI EX:located_in\tI 'population' SPLIT=|\n\
         EX:population\tpopulation\tdata property\t\t\n\
         EX:europe\tEurope\tEX:Region\t\t\n\
         EX:austria\tAustria\tEX:Country|EX:Place\tEurope\t9000000^^xsd:integer|about nine million\n",
    )
    .unwrap();

    let owl = tmp("ind.ofn");
    let status = bin()
        .args(["template", "--prefix", "EX: http://purl.obolibrary.org/obo/EX_", "--template"])
        .arg(&tmpl)
        .arg("-o")
        .arg(&owl)
        .args(["--format", "ofn"])
        .status()
        .unwrap();
    assert!(status.success(), "template command failed");
    let text = std::fs::read_to_string(&owl).unwrap();
    let ex = |local: &str| format!("<http://purl.obolibrary.org/obo/EX_{local}>");

    // The subject is an individual, never a class, and carries each TYPE value.
    assert!(
        text.contains(&format!("Declaration(NamedIndividual({}))", ex("austria"))),
        "expected an individual declaration:\n{text}"
    );
    assert!(
        !text.contains(&format!("Declaration(Class({}))", ex("austria"))),
        "a row typed by a class is not itself a class:\n{text}"
    );
    for class in ["Country", "Place"] {
        assert!(
            text.contains(&format!("ClassAssertion({} {})", ex(class), ex("austria"))),
            "expected a {class} class assertion:\n{text}"
        );
    }
    assert!(
        text.contains(&format!("ClassAssertion({} {})", ex("Region"), ex("europe"))),
        "expected a Region class assertion:\n{text}"
    );

    // `I <prop>` to an individual named by label; the property is never a class.
    assert!(
        text.contains(&format!(
            "ObjectPropertyAssertion({} {} {})",
            ex("located_in"),
            ex("austria"),
            ex("europe")
        )),
        "expected an object property assertion:\n{text}"
    );
    assert!(
        !text.contains(&format!("ClassAssertion({}", ex("located_in"))),
        "the property of an `I <prop>` column is not a type:\n{text}"
    );

    // `I <prop>` on a data property named by label: typed and plain literals.
    assert!(
        text.contains(&format!(
            "DataPropertyAssertion({} {} \"9000000\"^^xsd:integer)",
            ex("population"),
            ex("austria")
        )),
        "expected a typed data property assertion:\n{text}"
    );
    assert!(
        text.contains(&format!(
            "DataPropertyAssertion({} {} \"about nine million\")",
            ex("population"),
            ex("austria")
        )),
        "expected a plain data property assertion:\n{text}"
    );

    let _ = std::fs::remove_file(&tmpl);
    let _ = std::fs::remove_file(&owl);
}

/// A row typed `owl:DataProperty` makes a data property under its parent, a row
/// typed `owl:AnnotationProperty` an annotation property under its parent, a
/// data property named by its label makes a data restriction, and an `SP` cell
/// holding a bare IRI names the IRI before its `#`, which starts a comment. The
/// wide table covers every kind of row with every kind of column: class,
/// property and individual types, domains, ranges, characteristics, data ranges
/// and literals, annotation pairs, and annotations on axioms and on those
/// annotations. Each expected file is what ROBOT 1.9.11 writes over
/// `template-property-rows.ofn`; ROBOT 1.9.10 (ODK v1.6.1) and 1.9.8 (ODK v1.6)
/// write the same bytes.
#[test]
fn template_builds_property_rows_and_data_restrictions_as_robot_does() {
    let tables = [
        ("dp", "a row typed owl:DataProperty must make a data property under its parent"),
        ("ap", "a row typed owl:AnnotationProperty must make an annotation property under its parent"),
        ("label", "a data property named by its label must make a data restriction"),
        ("iri", "a bare IRI in an SP cell must name the IRI before its '#'"),
        ("more", "every kind of row and column must come out as ROBOT writes it"),
    ];
    for (table, rule) in tables {
        let out = tmp(&format!("template-property-rows-{table}.ofn"));
        let run = bin()
            .args(["template", "-i"])
            .arg(robot_fixture("template-property-rows.ofn"))
            .arg("-t")
            .arg(robot_fixture(&format!("template-property-rows-{table}.tsv")))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{rule} ({table}): {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            fixture_text(&format!("template-property-rows.{table}.robot.ofn")),
            "{rule} ({table})"
        );
        let _ = std::fs::remove_file(&out);
    }
}

/// A quote inside a name is part of the name: `o'neil` names the class labelled
/// so in a cell of its own, in an expression, in a `CI` cell and as an
/// individual's type; `pat o'neil` names its class in a cell of its own and as
/// a type; `r's` and `r\'s` name the object property labelled `r's`. A `*`
/// starts a comment as a `#` does, and a literal takes its datatype after white
/// space. The expected file is what ROBOT 1.9.10 (ODK v1.6.1) writes over
/// `template-quotes.ofn`, the same three times; ROBOT 1.9.8 (ODK v1.6) writes
/// the same bytes. Filled into an expression, a quoted name ends at its second
/// quote, so `pat o'neil` leaves `neil'` over, and a `$` in a cell names no
/// part of the template: both refuse the row, as they do in ROBOT.
#[test]
fn template_reads_quotes_inside_names_as_robot_does() {
    let rule = "a quote inside a name must be part of the name";
    let out = tmp("template-quotes.ofn");
    let run = bin()
        .args(["template", "-i"])
        .arg(robot_fixture("template-quotes.ofn"))
        .arg("-t")
        .arg(robot_fixture("template-quotes.tsv"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{rule}: {}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("template-quotes.robot.ofn"), "{rule}");
    let _ = std::fs::remove_file(&out);

    let refused = [
        ("pat o'neil", "the expression ('pee' some 'pat o'neil') cannot be parsed"),
        ("a$b", "the value (a$b) cannot fill the template"),
    ];
    for (value, why) in refused {
        let table = tmp("template-quotes-refused.tsv");
        std::fs::write(
            &table,
            format!(
                "ID\tLABEL\tSC 'pee' some %\nID\tLABEL\tSC 'pee' some %\nhttp://example.org/x#T9\tt nine\t{value}\n"
            ),
        )
        .unwrap();
        let run = bin()
            .args(["template", "-i"])
            .arg(robot_fixture("template-quotes.ofn"))
            .arg("-t")
            .arg(&table)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && said.contains(why), "{value} must refuse the row with \"{why}\":\n{said}");
        let _ = std::fs::remove_file(&table);
        let _ = std::fs::remove_file(&out);
    }
}

/// The table of a command — a template, the mappings of `rename`, the `--sources` of
/// `extract` — is read with its quotes and backslashes as
/// `table::read_instructions` has them, and a cell with a `<` right before a number
/// that no white space follows is refused. The documents are what ROBOT 1.9.11 writes
/// over `table-cells.ofn`, and it refuses the same cells.
#[test]
fn the_cells_of_a_table_are_read_as_robot_reads_them() {
    let run = |args: &[&str]| {
        let dir = robot_fixture("");
        let args: Vec<&str> = ["--prefix", "e: http://e.org/"].iter().chain(args).copied().collect();
        written_in(&dir, &args, &format!("table-cells-{}.ofn", args[2]))
    };
    let mappings = ["rename", "-i", "table-cells.ofn", "--mappings", "rename-table-cells.mappings.csv"];
    assert_eq!(run(&mappings).unwrap(), fixture_text("rename-table-cells.robot.ofn"));
    let sources = [
        "extract", "-i", "table-cells.ofn", "--method", "BOT", "--term", "e:A", "--term", "e:B",
        "--annotate-with-source", "true", "--sources", "extract-table-cells.sources.tsv",
    ];
    assert_eq!(run(&sources).unwrap(), fixture_text("extract-table-cells.robot.ofn"));
    let template = ["template", "-i", "table-cells.ofn", "-t", "template-table-cells.tsv"];
    assert_eq!(run(&template).unwrap(), fixture_text("template-table-cells.robot.ofn"));

    for cell in [
        "'dee' value \"x\"",
        "'dee' some xsd:integer[<5]",
        "'dee' some xsd:integer[<=5]",
        "'dee' some xsd:integer[>3,<5]",
        "\"alpha",
    ] {
        let table = tmp("table-cells-refused.tsv");
        std::fs::write(&table, format!("ID\tS\nID\tSC %\ne:X\t{cell}\n")).unwrap();
        let refused = run(&["template", "-i", "table-cells.ofn", "-t", table.to_str().unwrap()]);
        assert!(refused.is_err(), "{cell}: {refused:?}");
        let _ = std::fs::remove_file(&table);
    }
}

#[test]
fn explain_finds_justification() {
    // The canonical EL inference; explain must return a non-empty justification.
    let ont = tmp("endo.ofn");
    std::fs::write(
        &ont,
        "Prefix(:=<http://example.org/>)\n\
         Ontology(\n\
         SubClassOf(:Endocardium :Tissue)\n\
         SubClassOf(:Endocardium ObjectSomeValuesFrom(:part_of :HeartWall))\n\
         SubClassOf(:HeartWall ObjectSomeValuesFrom(:part_of :Heart))\n\
         SubObjectPropertyOf(ObjectPropertyChain(:part_of :part_of) :part_of)\n\
         SubClassOf(ObjectIntersectionOf(:Tissue ObjectSomeValuesFrom(:part_of :Heart)) :HeartTissue)\n\
         )\n",
    )
    .unwrap();

    let out = bin()
        .args(["explain", "-i"])
        .arg(&ont)
        .args([
            "--sub",
            "http://example.org/Endocardium",
            "--sup",
            "http://example.org/HeartTissue",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "explain failed: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Justification"));
    assert!(text.contains("HeartTissue"));
    let _ = std::fs::remove_file(&ont);
}

#[test]
fn one_disjointness_axiom_however_its_members_are_ordered() {
    // OWL makes DisjointClasses a SET: `DisjointClasses(A B)` in one source and
    // `DisjointClasses(B A)` in another are ONE axiom, and any serialization
    // must render it once. Keeping both rendered UBERON's
    // `DisjointClasses(UBERON_0000001 GO_0110165)` twice — once under each
    // member's RDF/XML frame.
    let ont = tmp("disjoint-orders.ofn");
    std::fs::write(
        &ont,
        "Prefix(:=<http://example.org/>)\n\
         Ontology(\n\
         Declaration(Class(:A))\n\
         Declaration(Class(:B))\n\
         DisjointClasses(:A :B)\n\
         DisjointClasses(:B :A)\n\
         )\n",
    )
    .unwrap();
    let out_owl = tmp("disjoint-orders.owl");
    let st = bin().args(["convert", "-i"]).arg(&ont).arg("-o").arg(&out_owl).status().unwrap();
    assert!(st.success());
    let text = std::fs::read_to_string(&out_owl).unwrap();
    assert_eq!(
        text.matches("disjointWith").count(),
        1,
        "one disjointness axiom must render exactly once:\n{text}"
    );
    let _ = std::fs::remove_file(&ont);
    let _ = std::fs::remove_file(&out_owl);
}

#[test]
fn explain_unsatisfiability_justification_is_minimal() {
    // :A is unsatisfiable through exactly three axioms. The rest of the ontology
    // is a decoy: a redundant second route to :C and axioms about unrelated
    // classes. A justification that carries any of them is not minimal, and a
    // search that cannot cut them away is the search that never terminates on a
    // real merge.
    let ont = tmp("unsat-minimal.ofn");
    std::fs::write(
        &ont,
        "Prefix(:=<http://example.org/>)\n\
         Ontology(\n\
         SubClassOf(:A :B)\n\
         SubClassOf(:A :D)\n\
         DisjointClasses(:B :D)\n\
         SubClassOf(:B :C)\n\
         SubClassOf(:A :C)\n\
         SubClassOf(:E :F)\n\
         SubClassOf(:F :G)\n\
         )\n",
    )
    .unwrap();

    let out = bin()
        .args(["explain", "-i"])
        .arg(&ont)
        .args(["-M", "unsatisfiability", "--unsatisfiable", "http://example.org/A"])
        .output()
        .unwrap();
    assert!(out.status.success(), "explain failed: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Justification 1 (3 axioms)"), "expected a minimal 3-axiom justification:\n{text}");
    assert!(!text.contains("example.org/E"), "unrelated axioms must not appear:\n{text}");
    let _ = std::fs::remove_file(&ont);
}

/// A small ontology exercised by the command-integration test below.
const PIPELINE_ONT: &str = "Prefix(:=<http://example.org/>)\n\
    Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
    Ontology(\n\
    Declaration(Class(:Animal))\n\
    Declaration(Class(:Mammal))\n\
    Declaration(Class(:Dog))\n\
    Declaration(Class(:Cat))\n\
    AnnotationAssertion(rdfs:label :Animal \"animal\")\n\
    AnnotationAssertion(rdfs:label :Mammal \"mammal\")\n\
    AnnotationAssertion(rdfs:label :Dog \"dog\")\n\
    SubClassOf(:Mammal :Animal)\n\
    SubClassOf(:Dog :Mammal)\n\
    SubClassOf(:Cat :Mammal)\n\
    SubClassOf(:Dog :Animal)\n\
    )\n";

#[test]
fn command_pipeline_smoke() {
    let ont = tmp("pipe.ofn");
    std::fs::write(&ont, PIPELINE_ONT).unwrap();
    let ont_s = ont.to_str().unwrap().to_string();
    let run = |args: &[&str]| {
        let out = bin().args(args).output().unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).to_string(),
        )
    };

    // reduce: Dog ⊑ Animal is redundant (via Mammal) and should be dropped.
    let reduced = tmp("reduced.ofn");
    let reduced_s = reduced.to_str().unwrap().to_string();
    let (ok, _) = run(&["reduce", "-i", &ont_s, "-o", &reduced_s, "--format", "ofn"]);
    assert!(ok);
    let red = std::fs::read_to_string(&reduced).unwrap();
    // A save replaces the input's default prefix with the OUTPUT format's, and an
    // anonymous ontology gives the output format none, so `:Dog` is written in
    // full.
    assert!(red.contains("SubClassOf(<http://example.org/Dog> <http://example.org/Mammal>)"), "{red}");
    assert!(
        !red.contains("<http://example.org/Dog> <http://example.org/Animal>"),
        "redundant Dog⊑Animal must be removed:\n{red}"
    );

    // measure: 4 classes.
    let (ok, out) = run(&["measure", "-i", &ont_s]);
    assert!(ok);
    assert!(out.contains("\nclass_count\t4\tsingle_value\n"), "expected 4 classes:\n{out}");

    // validate-profile EL: clean.
    let (ok, _) = run(&["validate-profile", "-i", &ont_s, "--profile", "EL"]);
    assert!(ok, "EL profile should be clean");

    // query: count subclass edges.
    let (ok, out) = run(&[
        "query",
        "-i",
        &ont_s,
        "--query-string",
        "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> SELECT ?a ?b WHERE { ?a rdfs:subClassOf ?b }",
    ]);
    assert!(ok);
    assert!(out.lines().count() >= 4, "header + >=3 edges:\n{out}");

    // filter to one term keeps only its axioms.
    let filtered = tmp("filtered.ofn");
    let filtered_s = filtered.to_str().unwrap().to_string();
    let (ok, _) = run(&[
        "filter", "-i", &ont_s, "-o", &filtered_s, "--term", "http://example.org/Dog", "--format", "ofn",
    ]);
    assert!(ok);
    let filt = std::fs::read_to_string(&filtered).unwrap();
    // Full IRIs — `filter`'s output format has no prefixes (see above).
    assert!(filt.contains("http://example.org/Dog"));
    assert!(
        !filt.contains("http://example.org/Cat"),
        "Cat axioms should be filtered out:\n{filt}"
    );

    for p in [&ont, &reduced, &filtered] {
        let _ = std::fs::remove_file(p);
    }
}

#[test]
fn make_merges_components_patterns_and_imports() {
    // A self-contained repository: an edit ontology plus a config wiring in a
    // local component, a DOSDP pattern, and a dynamic import — all offline.
    //
    // Driven through `om make`, so it exercises the PLAN-driven path: the config is
    // resolved once at plan time and every build step reads the plan. What this
    // covers: a component class, a DOSDP-generated class and an imported label all
    // reach the release.
    let root = tmp("rel");
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("src/ontology");
    std::fs::create_dir_all(&dir).unwrap();
    // The pattern layout `plan_dosdp` enumerates at plan time.
    std::fs::create_dir_all(root.join("src/patterns/dosdp-patterns")).unwrap();
    std::fs::create_dir_all(root.join("src/patterns/data/default")).unwrap();
    std::fs::create_dir_all(root.join("src/sparql")).unwrap();
    let p = |n: &str| dir.join(n);

    std::fs::write(
        p("cl-edit.ofn"),
        r#"Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://purl.obolibrary.org/obo/cl.owl>
  Import(<http://purl.obolibrary.org/obo/cl/imports/uberon_import.owl>)
  Declaration(Class(<http://purl.obolibrary.org/obo/CL_0000100>))
  AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/CL_0000100> "motor neuron")
  Declaration(Class(<http://purl.obolibrary.org/obo/UBERON_0000955>))
  SubClassOf(<http://purl.obolibrary.org/obo/CL_0000100> ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000050> <http://purl.obolibrary.org/obo/UBERON_0000955>))
)
"#,
    )
    .unwrap();

    std::fs::write(
        p("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n         <uri id=\"u1\" name=\"http://purl.obolibrary.org/obo/cl/imports/uberon_import.owl\" uri=\"imports/uberon_import.owl\"/>\n         </catalog>\n",
    )
    .unwrap();

    // A local component merged verbatim.
    std::fs::create_dir_all(dir.join("components")).unwrap();
    std::fs::write(
        p("components/component.ofn"),
        r#"Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(
  Declaration(Class(<http://purl.obolibrary.org/obo/CL_0000200>))
  AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/CL_0000200> "interneuron")
  SubClassOf(<http://purl.obolibrary.org/obo/CL_0000200> <http://purl.obolibrary.org/obo/CL_0000100>)
)
"#,
    )
    .unwrap();

    // An import source — only the referenced term should be pulled in.
    std::fs::create_dir_all(dir.join("imports")).unwrap();
    std::fs::write(
        p("imports/uberon_import.owl"),
        r#"Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(
  Declaration(Class(<http://purl.obolibrary.org/obo/UBERON_0000955>))
  Declaration(Class(<http://purl.obolibrary.org/obo/UBERON_0001062>))
  SubClassOf(<http://purl.obolibrary.org/obo/UBERON_0000955> <http://purl.obolibrary.org/obo/UBERON_0001062>)
  AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/UBERON_0000955> "brain")
)
"#,
    )
    .unwrap();

    std::fs::write(
        root.join("src/patterns/dosdp-patterns/part_of_x.yaml"),
        r#"pattern_name: part_of_x
pattern_iri: http://purl.obolibrary.org/obo/cl/patterns/part_of_x.yaml
classes:
  cell: CL:0000000
relations:
  part_of: BFO:0000050
vars:
  part: "'cell'"
name:
  text: "%s cell"
  vars: [part]
equivalentTo:
  text: "'cell' and ('part_of' some %s)"
  vars: [part]
"#,
    )
    .unwrap();
    std::fs::write(
        root.join("src/patterns/data/default/part_of_x.tsv"),
        "defined_class\tpart\nCL:1000001\tUBERON:0000955\n",
    )
    .unwrap();

    // `src/sparql/terms.sparql`, which the DOSDP pipeline runs over the pattern
    // prototype to collect `tmp/pattern_owl_seed.txt`. A repo that uses patterns
    // has it, and a missing declared input is an error rather than a silent skip —
    // so a fixture that asks for `use_dosdps: true` has to ship it.
    std::fs::write(
        root.join("src/sparql/terms.sparql"),
        "SELECT DISTINCT ?term\n\
         WHERE {\n\
         \x20 { ?s1 ?p1 ?term . }\n\
         \x20 UNION\n\
         \x20 { ?term ?p2 ?o2 . }\n\
         \x20 FILTER(isIRI(?term))\n\
         }\n",
    )
    .unwrap();

    // The config in the shape real repositories ship it in (`import_group.products`,
    // `components.products`), so ingest is exercised on the keys it has to resolve
    // in the field.
    std::fs::write(
        p("cl-odk.yaml"),
        &format!(r#"id: cl
reasoner: ELK
export_formats:
  - owl
  - obo
  - json
use_dosdps: true
import_group:
  products:
    - id: uberon
      mirror_from: MIRROR_URL
components:
  products:
    - filename: component.ofn
"#)
        .replace("MIRROR_URL", &format!("file://{}", p("imports/uberon_import.owl").display())),
    )
    .unwrap();

    let out = root.join("out");
    let status = bin()
        .args(["make", "-C"])
        .arg(&dir)
        // The import module is not committed in this fixture, so ask for it to be
        // built — `om make` defaults to reusing committed modules.
        .args(["--imports", "fresh", "--output-dir"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(status.success(), "plan-driven release failed");

    // The release this config yields: the conventional primary `<id>.owl` and
    // `<id>-base.owl`, plus one export per `export_formats` entry the repo
    // declared — the format set is the repo's, not a fixed product list.
    for f in ["cl.owl", "cl-base.owl", "cl.obo", "cl.json"] {
        assert!(out.join(f).exists(), "missing release artefact {f}");
    }

    // The three pipelines that must all reach the release product: a component
    // file, a DOSDP-generated class, and an imported label.
    let full = std::fs::read_to_string(out.join("cl.owl")).unwrap();
    assert!(full.contains("CL_0000200"), "component class not merged");
    assert!(full.contains("CL_1000001"), "DOSDP-generated class not merged");
    assert!(full.contains("brain"), "imported UBERON label not merged");

    // The OBO export carries the component term through the format conversion.
    let obo = std::fs::read_to_string(out.join("cl.obo")).unwrap();
    assert!(obo.contains("CL:0000200"), "cl.obo missing component term");

    let _ = std::fs::remove_dir_all(&root);
}

/// Command chaining: `merge … reason … reduce -o` threads one ontology in
/// memory and must produce exactly what running the three steps sequentially
/// (via temp files) produces.
#[test]
fn chain_equals_sequential() {
    let a = tmp("chain_a.ofn");
    let b = tmp("chain_b.ofn");
    std::fs::write(
        &a,
        "Prefix(:=<http://ex/>)\nOntology(\nDeclaration(Class(:Animal))\nDeclaration(Class(:Mammal))\nSubClassOf(:Mammal :Animal)\n)\n",
    )
    .unwrap();
    std::fs::write(
        &b,
        "Prefix(:=<http://ex/>)\nOntology(\nDeclaration(Class(:Dog))\nSubClassOf(:Dog :Mammal)\nSubClassOf(:Dog :Animal)\n)\n",
    )
    .unwrap();
    let (a_s, b_s) = (a.to_str().unwrap(), b.to_str().unwrap());

    // Outputs go in a directory of their own. A `.ofn` written INTO a directory
    // named `tmp` is an owlmake build cache and carries `#…` marker lines; the
    // system temp dir has exactly that name, so comparands written straight into
    // it are not comparable — the sequential run's intermediates would be caches
    // and the chained run's single output would not.
    let dir = tmp("chain_seq");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Chained, in one invocation.
    let chained = dir.join("chain_out.ofn");
    let ok = bin()
        .args(["merge", "-i", a_s, "-i", b_s, "reason", "--reasoner", "elk", "reduce", "-o"])
        .arg(&chained)
        .args(["--format", "ofn"])
        .status()
        .unwrap()
        .success();
    assert!(ok, "chained pipeline failed");

    // Sequential, three invocations through temp files.
    let m = dir.join("seq_merged.ofn");
    let r = dir.join("seq_reasoned.ofn");
    let seq = dir.join("seq_out.ofn");
    assert!(bin()
        .args(["merge", "-i", a_s, "-i", b_s, "-o"]).arg(&m).args(["--format", "ofn"])
        .status().unwrap().success());
    assert!(bin()
        .args(["reason", "--reasoner", "elk", "-i"]).arg(&m).arg("-o").arg(&r).args(["--format", "ofn"])
        .status().unwrap().success());
    assert!(bin()
        .args(["reduce", "-i"]).arg(&r).arg("-o").arg(&seq).args(["--format", "ofn"])
        .status().unwrap().success());

    let chained_txt = std::fs::read_to_string(&chained).unwrap();
    let seq_txt = std::fs::read_to_string(&seq).unwrap();
    assert_eq!(chained_txt, seq_txt, "chained output must equal sequential output");
    // And reduce really ran: the redundant Dog⊑Animal is gone.
    assert!(!chained_txt.contains("SubClassOf(:Dog :Animal)"), "redundant edge must be reduced:\n{chained_txt}");
}

/// A side-output command in the middle of a chain (here `measure`) must emit its
/// report yet pass the ontology through unchanged to the next step.
#[test]
fn side_output_command_midchain_passes_through() {
    let a = tmp("so_a.ofn");
    std::fs::write(
        &a,
        "Prefix(:=<http://ex/>)\nOntology(\nDeclaration(Class(:Animal))\nDeclaration(Class(:Mammal))\nSubClassOf(:Mammal :Animal)\n)\n",
    )
    .unwrap();
    let out = tmp("so_out.ofn");
    let res = bin()
        .args(["reason", "--reasoner", "elk", "-i"]).arg(&a)
        .arg("measure")
        .arg("reduce").arg("-o").arg(&out).args(["--format", "ofn"])
        .output()
        .unwrap();
    assert!(res.status.success(), "midchain side-output pipeline failed");
    // measure printed its metrics on stdout …
    let stdout = String::from_utf8_lossy(&res.stdout);
    assert!(stdout.contains("\nclass_count\t3\tsingle_value\n"), "the two classes and owl:Thing, which reasoning names:\n{stdout}");
    // … and the pipe continued: reduce wrote the final ontology.
    let txt = std::fs::read_to_string(&out).unwrap();
    // Anonymous ontology, so the output format is left with no default prefix at
    // all and the IRIs are written in full.
    assert!(
        txt.contains("SubClassOf(<http://ex/Mammal> <http://ex/Animal>)"),
        "ontology must pass through:\n{txt}"
    );
}

#[test]
fn convert_format_inference_and_help() {
    // --version works (binary is wired). clap prints "<bin> <version>", and the
    // binary is named `om`.
    let out = bin().arg("--version").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("om "));

    // Unknown format errors cleanly rather than panicking.
    let bad = bin()
        .args(["convert", "-i", "/nonexistent.owl", "-o", "/tmp/x.zzz"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
}

/// A repo that ships only an edit ontology, with no build config at all, falls back
/// to the canonical stock release: `<id>.owl` = merge→reason→relax→reduce→annotate,
/// plus `<id>-base.owl` and the obo/json exports — built end to end.
#[test]
fn odk_edit_only_default_release() {
    let root = tmp("odk_edit_only");
    let _ = std::fs::remove_dir_all(&root);
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();

    // Only an edit file — no build config of any kind, no imports.
    std::fs::write(
        ont.join("foo-edit.ofn"),
        "Prefix(:=<http://purl.obolibrary.org/obo/foo#>)\n\
         Ontology(<http://purl.obolibrary.org/obo/foo.owl>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/FOO_1>))\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/FOO_2>))\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/FOO_3>))\n\
         SubClassOf(<http://purl.obolibrary.org/obo/FOO_1> <http://purl.obolibrary.org/obo/FOO_2>)\n\
         SubClassOf(<http://purl.obolibrary.org/obo/FOO_2> <http://purl.obolibrary.org/obo/FOO_3>)\n\
         )\n",
    )
    .unwrap();

    let outdir = root.join("out");
    let out = bin()
        .arg("make")
        .arg("-C")
        .arg(&root)
        .arg("--output-dir")
        .arg(&outdir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "edit-only odk build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // The stock release artefacts are produced.
    for f in ["foo.owl", "foo-base.owl", "foo.obo", "foo.json"] {
        assert!(outdir.join(f).exists(), "missing artefact {f}");
    }
    // The primary release is non-empty. `FOO_1 ⊑ FOO_3` is not asserted in the edit
    // file: the reason step infers it and reduce drops it again, so the hierarchy the
    // release carries is the asserted one.
    let owl = std::fs::read_to_string(outdir.join("foo.owl")).unwrap();
    assert!(owl.contains("FOO_1"), "primary release looks empty:\n{owl}");

    let _ = std::fs::remove_dir_all(&root);
}

/// Bare `owlmake` (no subcommand) run from inside a repo defaults to the `make`
/// builder on the current directory, auto-detecting the repo root up the tree
/// (so `owlmake --regenerate` from `src/ontology` writes `owlmake.yaml` at the
/// root), and accepts positional target names.
#[test]
fn bare_owlmake_defaults_to_make() {
    let root = tmp("bare_make_default");
    let _ = std::fs::remove_dir_all(&root);
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();

    std::fs::write(
        ont.join("foo-odk.yaml"),
        "id: foo\nreasoner: ELK\nrelease_artefacts:\n  - full\n",
    )
    .unwrap();
    std::fs::write(
        ont.join("Makefile"),
        "VERSION = 2026-01-01\nONTBASE = http://example.org/foo\nROBOT = robot\n\n\
         foo-full.owl: foo-edit.ofn\n\trobot merge --input $< reason --reasoner ELK reduce -o $@\n",
    )
    .unwrap();
    std::fs::write(
        ont.join("foo-edit.ofn"),
        "Prefix(:=<http://example.org/foo#>)\nOntology(<http://example.org/foo.owl>\n\
         Declaration(Class(:A))\nDeclaration(Class(:B))\nSubClassOf(:A :B)\n)\n",
    )
    .unwrap();

    // No subcommand at all, run from *inside* `src/ontology`: it must route to
    // `make`, walk up to the repo root, and write the plan THERE — not in
    // the ontology dir it was launched from.
    let out = bin()
        .current_dir(&ont)
        .arg("--plan-only")
        .arg("--regenerate")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "bare `owlmake --plan-only` should default to make: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        root.join("owlmake.yaml").exists(),
        "bare invocation should have written owlmake.yaml at the repo root"
    );
    assert!(
        !ont.join("owlmake.yaml").exists(),
        "the plan should NOT be written in src/ontology"
    );

    // A positional target routes through too: `owlmake foo-full.owl` builds just
    // that target.
    let out = bin()
        .current_dir(&ont)
        .arg("foo-full.owl")
        .arg("--plan-only")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "positional target `owlmake foo-full.owl` should route to make: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("foo-full.owl"),
        "the plan should target foo-full.owl:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );

    // An unknown target fails with a "no rule to make target" error, not an empty plan.
    let out = bin()
        .current_dir(&ont)
        .arg("nope.owl")
        .arg("--plan-only")
        .output()
        .unwrap();
    assert!(!out.status.success(), "unknown target should fail");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("no rule to make target") && err.contains("nope.owl"),
        "expected a make-style unknown-target error, got:\n{err}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// `owlmake make --regenerate` writes the plan generated from the repo's build
/// config — YAML by default, JSON under `--plan-format json` — and nothing else
/// writes it: an ordinary run writes no plan file, and CHECKS one the repository
/// holds against that config instead of rewriting it.
///
/// A plan and the config it was generated from can only disagree because the
/// plan is stale, and a stale plan is invisible while the config is still there
/// to regenerate from, then becomes the entire build the moment the Makefile is
/// deleted. Silently overwriting it hides the same thing the other way round:
/// the plan in review would never be the plan that ran. So a disagreement fails
/// the build and `--regenerate` is the one way to write over it.
#[test]
fn odk_checks_the_plan_file_against_the_build_config() {
    let root = tmp("odk_json_repo");
    let _ = std::fs::remove_dir_all(&root);
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap(); // marks the repo root

    std::fs::write(
        ont.join("foo-odk.yaml"),
        "id: foo\nreasoner: ELK\nrelease_artefacts:\n  - full\n",
    )
    .unwrap();
    std::fs::write(
        ont.join("Makefile"),
        "VERSION = 2026-01-01\nONTBASE = http://example.org/foo\nROBOT = robot\n\n\
         foo-full.owl: foo-edit.ofn\n\trobot merge --input $< reason --reasoner ELK reduce -o $@\n",
    )
    .unwrap();
    std::fs::write(
        ont.join("foo-edit.ofn"),
        "Prefix(:=<http://example.org/foo#>)\nOntology(<http://example.org/foo.owl>\n\
         Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:C))\n\
         SubClassOf(:A :B)\nSubClassOf(:B :C)\n)\n",
    )
    .unwrap();

    let plan = root.join("owlmake.yaml");
    let json = root.join("owlmake.json");

    // A run that was not asked to write the plan writes nothing into the
    // repository, printing the plan or building from it.
    let out = bin().arg("make").arg("-C").arg(&root).arg("--plan-only").output().unwrap();
    assert!(out.status.success(), "odk plan-only failed: {}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("foo-full.owl"), "the plan was not printed");
    let out = bin().arg("make").arg("-C").arg(&root).arg("foo-full.owl").output().unwrap();
    assert!(out.status.success(), "odk build failed: {}", String::from_utf8_lossy(&out.stderr));
    assert!(!plan.exists() && !json.exists(), "a run nobody asked to write the plan wrote one");

    // `--regenerate` writes owlmake.yaml at the repo root — and nothing else. The
    // schema is the same for every plan, so it is not littered per repo.
    let out = bin()
        .arg("make").arg("-C").arg(&root).arg("--plan-only").arg("--regenerate")
        .output().unwrap();
    assert!(out.status.success(), "odk plan-only failed: {}", String::from_utf8_lossy(&out.stderr));
    assert!(plan.exists(), "owlmake.yaml was not generated");
    assert!(!json.exists(), "JSON should not be written unless asked for");
    assert!(!root.join("owlmake.schema.json").exists(), "schema should not be written per repo");
    let text = std::fs::read_to_string(&plan).unwrap();
    assert!(text.contains("op: reduce"), "plan should contain the mapped reduce step:\n{text}");

    // `--plan-format json` writes the JSON spelling instead.
    let out = bin()
        .arg("make").arg("-C").arg(&root).arg("--plan-only").arg("--regenerate")
        .arg("--plan-format").arg("json")
        .output().unwrap();
    assert!(out.status.success(), "json plan failed: {}", String::from_utf8_lossy(&out.stderr));
    let jtext = std::fs::read_to_string(&json).unwrap();
    assert!(jtext.contains("\"op\": \"reduce\""), "json plan should map reduce:\n{jtext}");
    let out = bin().arg("make").arg("-C").arg(&root).arg("--plan-only").output().unwrap();
    assert!(out.status.success(), "run with both present failed: {}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_file(&json).unwrap();

    // The canonical schema is available on demand and validates this plan.
    let out = bin().arg("schema").output().unwrap();
    assert!(out.status.success(), "schema command failed");
    let schema_text = String::from_utf8_lossy(&out.stdout);
    assert!(
        schema_text.contains("\"targets\"") && schema_text.contains("use_builtin_rules"),
        "schema output looks wrong:\n{schema_text}"
    );

    // An ordinary run: the plan file already says what the build config says, so
    // it is CHECKED and left exactly as it is. Rewriting it on every run would
    // mean the plan a reviewer reads is never the plan that ran.
    let before = std::fs::read(&plan).unwrap();
    let out = bin().arg("make").arg("-C").arg(&root).arg("--plan-only").output().unwrap();
    assert!(out.status.success(), "in-step plan should build: {}", String::from_utf8_lossy(&out.stderr));
    assert!(
        !String::from_utf8_lossy(&out.stderr).contains("regenerated"),
        "an in-step plan must not be rewritten: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(before, std::fs::read(&plan).unwrap(), "the plan file was rewritten");

    // A plan file that describes a DIFFERENT build than the build config is
    // a hard error naming what moved. It is stale, and it is the whole build the
    // moment the Makefile is deleted — so it cannot be quietly overwritten or
    // quietly ignored.
    let good = String::from_utf8(before.clone()).unwrap();
    let doctored: String = good
        .lines()
        .map(|l| if l.starts_with("version:") { "version: 2026-02-02" } else { l })
        .collect::<Vec<_>>()
        .join("\n");
    assert_ne!(doctored, good, "fixture plan has no `version:` line to doctor");
    std::fs::write(&plan, &doctored).unwrap();
    let out = bin().arg("make").arg("-C").arg(&root).arg("--plan-only").output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "a plan describing another build must fail:\n{err}");
    assert!(
        err.contains("2026-02-02") && err.contains("--regenerate"),
        "the error must name the field that moved and how to fix it:\n{err}"
    );
    assert!(!err.contains("committed"), "nothing says this file was committed:\n{err}");
    assert_eq!(
        doctored,
        std::fs::read_to_string(&plan).unwrap(),
        "a failing check must not rewrite the plan"
    );

    // A corrupt plan file is fatal for the same reason: it cannot be read,
    // so it cannot be shown to agree with the build config.
    std::fs::write(&plan, "{ totally not a valid plan }").unwrap();
    let out = bin().arg("make").arg("-C").arg(&root).arg("--plan-only").output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "a corrupt plan file must be fatal:\n{err}");
    assert!(err.contains("--regenerate"), "the error must say how to repair it:\n{err}");

    // `--regenerate` is that repair, and the only thing that writes a plan
    // file.
    let out = bin()
        .arg("make").arg("-C").arg(&root).arg("--plan-only").arg("--regenerate")
        .output().unwrap();
    assert!(
        out.status.success(),
        "--regenerate must repair a corrupt plan: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = std::fs::read_to_string(&plan).unwrap();
    assert!(
        text.contains("op: reduce"),
        "--regenerate should have rewritten the plan with the mapped reduce step:\n{text}"
    );
    // And having repaired it, the ordinary run is clean again.
    let out = bin().arg("make").arg("-C").arg(&root).arg("--plan-only").output().unwrap();
    assert!(out.status.success(), "repaired plan should build: {}", String::from_utf8_lossy(&out.stderr));

    let _ = std::fs::remove_dir_all(&root);
}

/// owlmake runs a project's `python3` recipe and builds a *generated*
/// prerequisite on demand (uPheno-style): a repo's own script is repo content and
/// runs through its interpreter, an ordinary environment dependency. Skipped where
/// no `python3` interpreter is installed.
#[test]
fn odk_runs_python_generated_prerequisite() {
    let have_python = std::process::Command::new("python3")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !have_python {
        eprintln!("python3 not found — skipping odk_runs_python_generated_prerequisite");
        return;
    }

    let root = tmp("odk_python_prereq");
    let _ = std::fs::remove_dir_all(&root);
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();

    // A Python script that emits a tiny OFN ontology with one class.
    std::fs::write(
        ont.join("gen.py"),
        "open('gen.ofn','w').write('Prefix(:=<http://example.org/foo#>)\\n\
Ontology(<http://example.org/foo.owl>\\n\
Declaration(Class(<http://purl.obolibrary.org/obo/GEN_1>))\\n)\\n')\n",
    )
    .unwrap();
    std::fs::write(
        ont.join("foo-odk.yaml"),
        "id: foo\nreasoner: ELK\nrelease_artefacts:\n  - full\n",
    )
    .unwrap();
    // `foo-full.owl` depends on `gen.ofn`, which is built by the Python rule.
    std::fs::write(
        ont.join("Makefile"),
        "VERSION = 2026-01-01\nONTBASE = http://example.org/foo\nROBOT = robot\nSRC = foo-edit.ofn\n\n\
         all: foo-full.owl\n\n\
         gen.ofn:\n\tpython3 gen.py\n\n\
         foo-full.owl: gen.ofn\n\t$(ROBOT) convert --input $< -o $@\n",
    )
    .unwrap();
    std::fs::write(
        ont.join("foo-edit.ofn"),
        "Prefix(:=<http://example.org/foo#>)\nOntology(<http://example.org/foo.owl>\n\
         Declaration(Class(:A))\n)\n",
    )
    .unwrap();

    let outdir = root.join("out");
    let out = bin().arg("make").arg("-C").arg(&root).arg("--output-dir").arg(&outdir).output().unwrap();
    assert!(
        out.status.success(),
        "odk python build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let full = outdir.join("foo-full.owl");
    assert!(full.exists(), "missing foo-full.owl");
    let owl = std::fs::read_to_string(&full).unwrap();
    assert!(owl.contains("GEN_1"), "python-generated class missing from output:\n{owl}");

    let _ = std::fs::remove_dir_all(&root);
}

/// `owlmake seed` scaffolds a buildable `owlmake.yaml`, and a repo defined solely
/// by that plan file — no other build file in the tree — builds straight from
/// it, without regenerating the plan (it is the source of truth, not an output).
#[test]
fn seed_then_spec_driven_build() {
    let root = tmp("seed_spec");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    // Scaffold the plan.
    let out = bin().current_dir(&root).args(["seed", "--id", "foo"]).output().unwrap();
    assert!(out.status.success(), "seed failed: {}", String::from_utf8_lossy(&out.stderr));
    let plan = root.join("owlmake.yaml");
    assert!(plan.exists(), "seed did not write owlmake.yaml");
    let before = std::fs::read_to_string(&plan).unwrap();
    // The seed asks for the standard build and states nothing it derives.
    assert!(
        before.contains("id: foo") && before.contains("edit_format: obo") && !before.contains("targets:"),
        "the seed should be the repository's options, not a plan spelled out:\n{before}"
    );

    // Provide the edit ontology the seeded plan references.
    std::fs::write(
        root.join("foo-edit.obo"),
        "[Term]\nid: FOO:0000001\nname: a\n\n[Term]\nid: FOO:0000002\nname: b\nis_a: FOO:0000001\n",
    )
    .unwrap();

    // A spec-driven build reads the plan as input and does NOT regenerate it.
    let out = bin().current_dir(&root).output().unwrap();
    assert!(out.status.success(), "spec-driven build failed: {}", String::from_utf8_lossy(&out.stderr));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("building from the plan file"),
        "expected a spec-driven build: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(before, std::fs::read_to_string(&plan).unwrap(), "the plan must not be regenerated");

    // Committing BOTH spellings is fine while they agree, and a hard error the
    // moment they describe different builds — owlmake will not silently pick one.
    let json = root.join("owlmake.json");
    let out = bin()
        .current_dir(&root)
        .args(["seed", "--id", "foo", "-o", "owlmake.json", "--force"])
        .output()
        .unwrap();
    assert!(out.status.success(), "json seed failed: {}", String::from_utf8_lossy(&out.stderr));
    let out = bin().current_dir(&root).output().unwrap();
    assert!(
        out.status.success(),
        "two identical plans should build: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let differing = std::fs::read_to_string(&json).unwrap().replace("\"foo\"", "\"bar\"");
    std::fs::write(&json, differing).unwrap();
    let out = bin().current_dir(&root).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && err.contains("describe different builds"),
        "conflicting plans should be a hard error: {err}");
    std::fs::remove_file(&json).unwrap();

    // The stock artefacts are produced.
    for f in ["foo.owl", "foo-base.owl", "foo.obo", "foo.json"] {
        assert!(root.join(f).exists(), "missing artefact {f}");
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// The standard build targets are usable as top-level owlmake commands: the
/// curated ones are discoverable in `--help`; a target that only manages build
/// infrastructure gives a clear error; an unknown target reports "no rule to make
/// target"; and any other target the repo defines dispatches through its recipe.
#[test]
fn odk_targets_as_commands() {
    // Curated commands are listed at the top level.
    let help = bin().arg("--help").output().unwrap();
    let help = String::from_utf8_lossy(&help.stdout);
    for c in ["prepare-release", "refresh-imports", "all-imports"] {
        assert!(help.contains(c), "`{c}` missing from --help:\n{help}");
    }

    let root = tmp("odk_targets");
    let _ = std::fs::remove_dir_all(&root);
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(ont.join("foo-odk.yaml"), "id: foo\nreasoner: ELK\nrelease_artefacts:\n  - full\n").unwrap();
    std::fs::write(
        ont.join("Makefile"),
        "VERSION = 2026-01-01\nONTBASE = http://example.org/foo\nROBOT = robot\n\n\
         foo-full.owl: foo-edit.ofn\n\trobot merge --input $< reason --reasoner ELK reduce -o $@\n\n\
         greet:\n\t@echo hello-from-custom-target\n",
    )
    .unwrap();
    std::fs::write(
        ont.join("foo-edit.ofn"),
        "Prefix(:=<http://example.org/foo#>)\nOntology(<http://example.org/foo.owl>\n\
         Declaration(Class(:A))\n)\n",
    )
    .unwrap();

    // `clean` runs from the repo's own recorded recipe; a repo that defines no
    // such rule gets the ordinary no-rule error, not a special case.
    let out = bin().current_dir(&ont).arg("clean").output().unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no rule to make target `clean`"),
        "a repo with no clean rule should say so: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Unknown target.
    let out = bin().current_dir(&ont).arg("bogus.owl").output().unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no rule to make target"),
        "unknown target error missing: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Any other target the repo defines dispatches by interpreting its recipe.
    let out = bin().current_dir(&ont).arg("greet").output().unwrap();
    assert!(out.status.success(), "custom target failed: {}", String::from_utf8_lossy(&out.stderr));
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("hello-from-custom-target"),
        "custom target recipe did not run:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// `om ubergraph` attributes every term to its source ontology via merge-time
/// `rdfs:isDefinedBy`, taking the target from the ontology the term came from — so
/// a non-OBO IRI (EFO's, say) is attributed as well, not just terms whose ID shape
/// happens to yield an OBO PURL.
#[test]
fn ubergraph_isdefinedby_covers_non_obo() {
    let root = tmp("ug_isdefinedby");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let inp = root.join("efo.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://www.ebi.ac.uk/efo/>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://www.ebi.ac.uk/efo/efo.owl>\n\
           Declaration(Class(:EFO_0000001))\n\
           Declaration(Class(:EFO_0000002))\n\
           AnnotationAssertion(rdfs:label :EFO_0000001 \"experimental factor\")\n\
           SubClassOf(:EFO_0000002 :EFO_0000001)\n\
         )\n",
    )
    .unwrap();
    let out = root.join("out");
    let status = bin()
        .args(["ubergraph", "-i"])
        .arg(&inp)
        .args(["--offline", "-o"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(status.success(), "om ubergraph failed");

    let nq = std::fs::read_to_string(out.join("ubergraph.nq")).unwrap();
    // Both EFO terms attributed to the source ontology IRI (not an OBO PURL).
    for t in ["EFO_0000001", "EFO_0000002"] {
        assert!(
            nq.contains(&format!(
                "<http://www.ebi.ac.uk/efo/{t}> <http://www.w3.org/2000/01/rdf-schema#isDefinedBy> <http://www.ebi.ac.uk/efo/efo.owl>"
            )),
            "{t} not attributed to its source ontology via isDefinedBy:\n{nq}"
        );
    }
    // And no obolibrary PURL is minted from the ID's shape: the attribution target
    // is the source ontology's own IRI.
    assert!(
        !nq.contains("purl.obolibrary.org/obo/efo.owl"),
        "unexpected OBO-PURL isDefinedBy target leaked from the heuristic:\n{nq}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// `ogrep` searches an ontology for a pattern: it finds the entity, and the
/// output carries every axiom that mentions it, including those belonging to
/// OTHER terms that refer to it. An OBO-style CURIE finds the underscore form of
/// the same ID, which is the papercut the command exists to remove.
#[test]
fn ogrep_finds_terms_and_their_referrers() {
    let inp = tmp("ogrep.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://purl.obolibrary.org/obo/>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/EFO_0000001>))\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/EFO_0000002>))\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/EFO_0000003>))\n\
         AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/EFO_0000001> \"chromatin assay\")\n\
         SubClassOf(<http://purl.obolibrary.org/obo/EFO_0000002> <http://purl.obolibrary.org/obo/EFO_0000001>)\n\
         )\n",
    )
    .unwrap();

    // By OBO-style CURIE: the term, plus the child that refers to it. EFO_0000003
    // mentions neither and must not appear.
    let out = bin().args(["ogrep", "EFO:0000001", "-i"]).arg(&inp).args(["-f", "ofn"]).output().unwrap();
    assert!(out.status.success(), "ogrep failed: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("EFO_0000001"), "the matched term is missing:\n{text}");
    assert!(text.contains("EFO_0000002"), "the referring term is missing:\n{text}");
    assert!(!text.contains("EFO_0000003"), "an unrelated term leaked in:\n{text}");

    // By label.
    let out = bin().args(["ogrep", "chromatin", "-i"]).arg(&inp).args(["-f", "ofn"]).output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("EFO_0000001"), "label search found nothing");

    // `--self-only` drops the referrers.
    let out = bin().args(["ogrep", "EFO:0000001", "--self-only", "-i"]).arg(&inp).args(["-f", "ofn"]).output().unwrap();
    assert!(out.status.success());
    assert!(!String::from_utf8_lossy(&out.stdout).contains("EFO_0000002"), "--self-only kept a referrer");

    // No match is an error, not an empty ontology written as if it were an answer.
    let out = bin().args(["ogrep", "no-such-term-anywhere", "-i"]).arg(&inp).output().unwrap();
    assert!(!out.status.success(), "a pattern matching nothing should fail");
}

/// A rule whose recipe merges its own `$<` must produce exactly what `om merge -i`
/// on that file produces.
#[test]
fn a_rule_merging_its_own_input_reads_it_once() {
    let root = tmp("merge_self");
    let _ = std::fs::remove_dir_all(&root);
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(&ont).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();

    // An import with anonymous restrictions exercises the blank-node accounting
    // around the edit file's own bare anonymous individuals.
    std::fs::write(
        ont.join("imp.owl"),
        r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
         xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#"
         xmlns:owl="http://www.w3.org/2002/07/owl#">
  <owl:Ontology rdf:about="http://example.org/imp.owl"/>
  <owl:ObjectProperty rdf:about="http://example.org/p"/>
  <owl:Class rdf:about="http://example.org/I1"/>
  <owl:Class rdf:about="http://example.org/I2">
    <rdfs:subClassOf>
      <owl:Restriction>
        <owl:onProperty rdf:resource="http://example.org/p"/>
        <owl:someValuesFrom rdf:resource="http://example.org/I1"/>
      </owl:Restriction>
    </rdfs:subClassOf>
  </owl:Class>
  <owl:Class rdf:about="http://example.org/I3">
    <rdfs:subClassOf>
      <owl:Restriction>
        <owl:onProperty rdf:resource="http://example.org/p"/>
        <owl:someValuesFrom rdf:resource="http://example.org/I2"/>
      </owl:Restriction>
    </rdfs:subClassOf>
  </owl:Class>
  <owl:Class rdf:about="http://example.org/I4">
    <rdfs:subClassOf>
      <owl:Restriction>
        <owl:onProperty rdf:resource="http://example.org/p"/>
        <owl:someValuesFrom rdf:resource="http://example.org/I3"/>
      </owl:Restriction>
    </rdfs:subClassOf>
  </owl:Class>
</rdf:RDF>
"#,
    )
    .unwrap();

    // Bare `<rdf:Description>` blocks: anonymous individuals with nothing to claim
    // them, which is the shape whose ORDER the counter decides.
    std::fs::write(
        ont.join("foo-edit.owl"),
        r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
         xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#"
         xmlns:owl="http://www.w3.org/2002/07/owl#">
  <owl:Ontology rdf:about="http://example.org/foo.owl">
    <owl:imports rdf:resource="http://example.org/imp.owl"/>
  </owl:Ontology>
  <owl:AnnotationProperty rdf:about="http://example.org/note"/>
  <owl:Class rdf:about="http://example.org/FOO_1"/>
  <owl:Class rdf:about="http://example.org/FOO_2"/>
    <rdf:Description>
        <ex:note xmlns:ex="http://example.org/">alpha</ex:note>
    </rdf:Description>
    <rdf:Description>
        <ex:note xmlns:ex="http://example.org/">beta</ex:note>
    </rdf:Description>
    <rdf:Description>
        <ex:note xmlns:ex="http://example.org/">gamma</ex:note>
    </rdf:Description>
    <rdf:Description>
        <ex:note xmlns:ex="http://example.org/">delta</ex:note>
    </rdf:Description>
</rdf:RDF>
"#,
    )
    .unwrap();

    std::fs::write(
        ont.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://example.org/imp.owl\" uri=\"imp.owl\"/>\n\
         </catalog>\n",
    )
    .unwrap();

    std::fs::write(
        ont.join("Makefile"),
        "ONT = foo\n\
         SRC = foo-edit.owl\n\
         ROBOT = robot\n\
         \n\
         all: release\n\
         .PHONY: all release\n\
         \n\
         release: foo.owl\n\
         \n\
         foo.owl: $(SRC)\n\
         \t$(ROBOT) merge -i $< -o $@\n",
    )
    .unwrap();

    let outdir = root.join("out");
    let out = bin().arg("make").arg("-C").arg(&root).arg("--output-dir").arg(&outdir).output().unwrap();
    assert!(out.status.success(), "build failed: {}", String::from_utf8_lossy(&out.stderr));

    let direct = root.join("direct.owl");
    let out = bin()
        .arg("merge")
        .arg("-i")
        .arg(ont.join("foo-edit.owl"))
        .arg("--catalog")
        .arg(ont.join("catalog-v001.xml"))
        .arg("-o")
        .arg(&direct)
        .output()
        .unwrap();
    assert!(out.status.success(), "om merge failed: {}", String::from_utf8_lossy(&out.stderr));

    let order = |text: &str| -> Vec<String> {
        text.split("<rdf:Description>")
            .skip(1)
            .map(|b| b[..b.find("</rdf:Description>").unwrap()].trim().to_string())
            .collect()
    };
    let built = order(&std::fs::read_to_string(outdir.join("foo.owl")).unwrap());
    let expected = order(&std::fs::read_to_string(&direct).unwrap());
    assert_eq!(built.len(), 4, "the anonymous individuals did not survive the build");
    assert_eq!(
        built, expected,
        "`merge -i $<` in a rule ordered the anonymous individuals differently from \
         `om merge -i` on the same file"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// `--exclude-term` subtracts from the REMOVAL SET; it does not make every axiom
/// that mentions the term immune. UBERON's `merged-partonomy.owl` is
/// `remove --exclude-term BFO:0000050 --select object-properties` — keep part_of,
/// drop the rest — and under an immunity reading the RBox axioms tying each
/// dropped property to the kept one survived, so the writer re-declared 82 object
/// properties where the reference has 1.
#[test]
fn exclude_term_shrinks_the_removal_set_it_does_not_shield_axioms() {
    let inp = tmp("excl.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(<http://x.org/A>))\n\
         Declaration(Class(<http://x.org/B>))\n\
         Declaration(ObjectProperty(<http://x.org/keep>))\n\
         Declaration(ObjectProperty(<http://x.org/dSub>))\n\
         Declaration(ObjectProperty(<http://x.org/dInv>))\n\
         Declaration(ObjectProperty(<http://x.org/dChain>))\n\
         SubObjectPropertyOf(<http://x.org/dSub> <http://x.org/keep>)\n\
         InverseObjectProperties(<http://x.org/dInv> <http://x.org/keep>)\n\
         SubObjectPropertyOf(ObjectPropertyChain(<http://x.org/dChain> <http://x.org/keep>) \
         <http://x.org/keep>)\n\
         SubClassOf(<http://x.org/A> ObjectSomeValuesFrom(<http://x.org/keep> <http://x.org/B>))\n\
         )\n",
    )
    .unwrap();
    let out = tmp("excl-o.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&inp)
        .args(["--exclude-term", "http://x.org/keep", "--select", "object-properties", "-o"])
        .arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();

    // The excluded property, and the axiom that uses only it, survive.
    assert!(r.contains("Declaration(ObjectProperty(<http://x.org/keep>"), "kept property:\n{r}");
    assert!(r.contains("ObjectSomeValuesFrom(<http://x.org/keep>"), "its restriction:\n{r}");
    // Every other property goes, and so does each axiom naming one — even though
    // all three also name the excluded property.
    for p in ["dSub", "dInv", "dChain"] {
        assert!(!r.contains(&format!("http://x.org/{p}")), "`{p}` survived exclusion:\n{r}");
    }
}

/// A `--header` cell may carry a per-column entity format in brackets, which
/// overrides `--entity-format` for that column and stays in the emitted header.
/// UBERON's seven subset `.tsv` exports are `--header "ID [IRI]|LABEL"`; unparsed,
/// the cell matched no column and every row's first field came out empty.
#[test]
fn export_header_cell_carries_its_own_entity_format() {
    let inp = tmp("exp.ofn");
    // An OBO IRI, so the default (compressed) rendering and the bracketed IRI
    // rendering actually differ — `UBERON:0000001` against the full IRI.
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(<http://purl.obolibrary.org/obo/UBERON_0000001>))\n\
         AnnotationAssertion(rdfs:label <http://purl.obolibrary.org/obo/UBERON_0000001> \
         \"a label\")\n\
         )\n",
    )
    .unwrap();
    let out = tmp("exp.tsv");
    assert!(bin().args(["export", "-i"]).arg(&inp)
        .args(["--header", "ID [IRI]|LABEL", "--format", "tsv", "--export"])
        .arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    assert!(r.starts_with("ID [IRI]\tLABEL\n"), "header is emitted verbatim:\n{r}");
    assert!(r.contains("http://purl.obolibrary.org/obo/UBERON_0000001\ta label"),
        "ID renders as a full IRI:\n{r}");

    // Without the suffix the same column is a CURIE, so the bracket is doing the work.
    let out2 = tmp("exp2.tsv");
    assert!(bin().args(["export", "-i"]).arg(&inp)
        .args(["--header", "ID|LABEL", "--format", "tsv", "--export"])
        .arg(&out2).status().unwrap().success());
    assert!(
        std::fs::read_to_string(&out2).unwrap().contains("UBERON:0000001\t"),
        "fixture is inert: the default format does not differ from the bracketed one"
    );
}

/// `--select 'PROP=VALUE'` selects the entities carrying that annotation. UBERON
/// builds its `cumbo` subset by exporting exactly this selection; unhandled, the
/// token left an empty seed, which then selected the WHOLE ontology — 16,417 term
/// IDs instead of 14.
#[test]
fn select_by_annotation_value() {
    let inp = tmp("annsel.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(<http://x.org/A>))\n\
         Declaration(Class(<http://x.org/B>))\n\
         Declaration(Class(<http://x.org/C>))\n\
         AnnotationAssertion(<http://www.geneontology.org/formats/oboInOwl#inSubset> \
         <http://x.org/A> <http://x.org/core#mine>)\n\
         AnnotationAssertion(<http://www.geneontology.org/formats/oboInOwl#inSubset> \
         <http://x.org/B> <http://x.org/core#other>)\n\
         )\n",
    )
    .unwrap();
    let out = tmp("annsel.txt");
    assert!(bin().args(["filter", "-i"]).arg(&inp)
        .args(["--prefix", "u: http://x.org/core#",
               "--select", "oboInOwl:inSubset=u:mine",
               "export", "--header", "ID", "--export"])
        .arg(&out).status().unwrap().success());
    let ids: Vec<&str> = std::fs::read_to_string(&out).unwrap()
        .lines().skip(1).filter(|l| !l.trim().is_empty()).map(|l| l.trim()).collect::<Vec<_>>()
        .iter().map(|s| Box::leak(s.to_string().into_boxed_str()) as &str).collect();
    assert!(ids.iter().any(|i| i.contains('A')), "the tagged class is selected: {ids:?}");
    assert!(!ids.iter().any(|i| i.contains('B') || i.contains('C')),
        "an untagged class must not be selected — an unhandled selector selects everything: {ids:?}");
}

/// The same selector with a LITERAL value, spelled the way a recipe spells it —
/// quoted and datatyped. UBERON's `composite-vertebrate-basic.owl` is
/// `remove --select owl:deprecated='true'^^xsd:boolean`, so the quotes and the
/// `^^` suffix have to come off before the lexical form is compared.
#[test]
fn select_by_annotation_value_matches_a_quoted_typed_literal() {
    let inp = tmp("annlit.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(<http://x.org/Dead>))\n\
         Declaration(Class(<http://x.org/Live>))\n\
         AnnotationAssertion(owl:deprecated <http://x.org/Dead> \"true\"^^xsd:boolean)\n\
         )\n",
    )
    .unwrap();
    let out = tmp("annlit-o.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&inp)
        .args(["--select", "owl:deprecated='true'^^xsd:boolean", "-o"])
        .arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    // A term removal takes the entity AND what is said about it. (This assertion
    // was briefly weakened to "the declaration goes, the annotations stay", on a
    // misreading of the `-basic` composites; see `term_match_with`.)
    assert!(!r.contains("http://x.org/Dead"), "the deprecated class is removed:\n{r}");
    assert!(r.contains("http://x.org/Live"), "the live class is kept:\n{r}");
}

/// The composite pipeline rewrites assertions onto merged classes, and each
/// rewritten assertion must keep the annotations ON it — a definition's or
/// synonym's `oboInOwl:hasDbXref` provenance. Both rewriters dropped them,
/// keeping the text: `composite-metazoan.owl` came out with 94,660 reified
/// axioms against a reference 178,986, while the assertion counts looked right.
#[test]
fn species_and_equivalent_set_merges_keep_axiom_annotations() {
    let obo = "http://purl.obolibrary.org/obo";
    let oio = "http://www.geneontology.org/formats/oboInOwl#";

    // merge-equivalent-sets: the winning definition is re-stated, not stripped.
    let eq = tmp("axann-eq.ofn");
    std::fs::write(
        &eq,
        format!(
            "Prefix(:=<{obo}/>)\n\
             Ontology(<http://x.org/e>\n\
             Declaration(Class(<{obo}/UBERON_0000001>))\n\
             Declaration(Class(<{obo}/CL_0000001>))\n\
             EquivalentClasses(<{obo}/UBERON_0000001> <{obo}/CL_0000001>)\n\
             AnnotationAssertion(Annotation(<{oio}hasDbXref> \"SRC:2\") \
             <{obo}/IAO_0000115> <{obo}/UBERON_0000001> \"u definition\")\n\
             AnnotationAssertion(Annotation(<{oio}hasDbXref> \"SYN:1\") \
             <{oio}hasExactSynonym> <{obo}/CL_0000001> \"a synonym\")\n\
             )\n"
        ),
    )
    .unwrap();
    let eqo = tmp("axann-eq-o.ofn");
    assert!(bin().args(["uberon:merge-equivalent-sets", "-i"]).arg(&eq)
        .args(["-s", "UBERON=10", "-s", "CL=9", "-l", "UBERON=10", "-l", "CL=9",
               "-d", "UBERON=10", "-d", "CL=9", "-o"])
        .arg(&eqo).status().unwrap().success());
    let r = std::fs::read_to_string(&eqo).unwrap();
    assert!(r.contains("\"u definition\""), "the winning definition survives:\n{r}");
    assert!(r.contains("\"SRC:2\""), "the winning definition kept its provenance:\n{r}");
    // The renamed synonym keeps its own annotation too.
    assert!(r.contains("\"SYN:1\""), "a rewritten synonym kept its provenance:\n{r}");

    // merge-species: a translated assertion keeps its annotations.
    let ms = tmp("axann-ms.ofn");
    std::fs::write(
        &ms,
        format!(
            "Prefix(:=<{obo}/>)\n\
             Ontology(<http://x.org/m>\n\
             Declaration(Class(<{obo}/UBERON_0000001>))\n\
             Declaration(Class(<{obo}/FBbt_00000001>))\n\
             Declaration(Class(<{obo}/NCBITaxon_7227>))\n\
             Declaration(ObjectProperty(<{obo}/RO_0002162>))\n\
             SubClassOf(<{obo}/FBbt_00000001> ObjectSomeValuesFrom(<{obo}/RO_0002162> \
             <{obo}/NCBITaxon_7227>))\n\
             SubClassOf(<{obo}/FBbt_00000001> <{obo}/UBERON_0000001>)\n\
             AnnotationAssertion(Annotation(<{oio}hasDbXref> \"SYN:9\") \
             <{oio}hasExactSynonym> <{obo}/FBbt_00000001> \"fly synonym\")\n\
             )\n"
        ),
    )
    .unwrap();
    let batch = tmp("axann-tax.tsv");
    std::fs::write(&batch, "NCBITaxon:7227\tD melanogaster\tRO:0002162\t\n").unwrap();
    let mso = tmp("axann-ms-o.ofn");
    assert!(bin().args(["uberon:merge-species", "-i"]).arg(&ms)
        .arg("--batch-file").arg(&batch)
        .args(["--remove-declarations", "--extended-translation", "--translate-gcas", "-o"])
        .arg(&mso).status().unwrap().success());
    let r = std::fs::read_to_string(&mso).unwrap();
    assert!(r.contains("\"fly synonym\""), "the synonym survives the merge:\n{r}");
    // On the value, not its rendering: the fixture binds no `oboInOwl:` prefix, so
    // the property may print as a full IRI. If the annotation were stripped,
    // "SYN:9" would not appear at all.
    assert!(r.contains("\"SYN:9\""), "the translated synonym kept its provenance:\n{r}");
}

/// Sets of 2 to 13 equivalent classes are merged into the class UBERON's plugin
/// for ROBOT keeps. Where several have the highest priority it is the first in
/// the order of a hash set of the members, whose table grows as they go in. The
/// class kept has every label and definition of the one member they are taken
/// from, and without a priority for them those of every member. A value that is a
/// merged class is renamed in an assertion about a merged class, and in no other.
/// The document keeps the prefixes it declares.
///
/// Priorities without a score rank as they are given, a score is any number, and
/// of several prefixes an IRI has, the first in a hash table's order scores it.
/// `whelk` leaves one member of each set out, and of two members with one priority
/// keeps the one it hands over first. The classes of an import are merged
/// where the ontology names one, and the import stays one: what it holds is
/// renamed for the next command and not written. Recorded by `scripts/gen_uberon_plugin_fixture.sh`.
#[test]
fn equivalent_sets_are_merged_as_uberons_plugin_merges_them() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/uberon-plugin");
    let out = tmp("equivalent-sets.owl");
    let scored = ["UBERON=10", "CL=9"].map(|p| ["-l", p, "-d", p]).concat();
    let cases = [
        ("equivalent-sets.ofn", "equivalent-sets.scored", [&["-s", "UBERON=10", "-s", "CL=9", "-s", "CARO=5"][..], &scored].concat()),
        ("equivalent-sets.ofn", "equivalent-sets.leader-only", vec!["-s", "CL=9"]),
        (
            "equivalent-sets.ofn",
            "equivalent-sets.in-order",
            "-s UBERON -s CL -s ZFA -l UBERON -l CL -d CL -d ZFA -c ZFA -c MA".split(' ').collect(),
        ),
        (
            "equivalent-sets.ofn",
            "equivalent-sets.overlapping",
            "-s C=5 -s CL=9.5 -s U=7 -s UBERON=-3 -s Z=4 -s ZFA=1.1e1 -s http://purl.obolibrary.org/obo/M=8"
                .split(' ')
                .collect(),
        ),
        ("equivalent-sets.ofn", "equivalent-sets.whelk", vec!["-s", "CL=9", "-r", "whelk"]),
        ("whelk-ties.ofn", "whelk-ties", vec!["-s", "UBERON=2", "-s", "CL=1", "-r", "whelk"]),
        ("prefixes.owl", "prefixes", vec!["-s", "CL=9", "-l", "CL=9"]),
        ("imports.ofn", "imports", vec!["-s", "UBERON=10", "-s", "CL=9", "-l", "UBERON=10", "-l", "CL=9"]),
        ("imports.ofn", "imports.merged", vec!["-s", "UBERON=10", "-s", "CL=9", "merge"]),
        (
            "imports.ofn",
            "imports.climbed",
            "-s UBERON=10 -s CL=9 extract -m MIREOT --lower-term http://purl.obolibrary.org/obo/UBERON_3"
                .split(' ')
                .collect(),
        ),
    ];
    for (input, name, args) in cases {
        let run = bin()
            .args(["uberon:merge-equivalent-sets", "-i"])
            .arg(fixtures.join(input))
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let expected = std::fs::read_to_string(fixtures.join(format!("{name}.robot.owl"))).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{name}");
    }
}

/// `inference-diff` reports what a change to logical definitions does below the classes
/// they define: which classes an equivalence only one version has names, those an
/// annotation alone tells apart among them, and what each reasoner no longer infers below
/// one or newly does. A class is named by the label the ontology itself gives it, one of
/// its imports by none, and the classes stand as a hash set holds them. The ontology goes
/// on through the chain. Recorded by `scripts/gen_inference_diff_fixture.sh`.
#[test]
fn a_change_of_definitions_is_reported_as_uberons_plugin_reports_it() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/inference-diff");
    let recorded = |name: &str| std::fs::read_to_string(fixtures.join(name)).unwrap();
    let diff = |head: &str, base: &str, report: &std::path::Path, rest: &[&std::ffi::OsStr]| {
        let run = bin()
            .args(["uberon:inference-diff", "--input", head, "--base-file", base])
            .args(["--catalog", "catalog-v001.xml", "--base-catalog", "catalog-v001.xml", "-d"])
            .arg(report)
            .args(rest)
            .current_dir(&fixtures)
            .output()
            .unwrap();
        assert!(run.status.success(), "{head} {base} {rest:?}: {}", String::from_utf8_lossy(&run.stderr));
        std::fs::read_to_string(report).unwrap()
    };
    let cases: [(&str, &str, &str, &[&str]); 11] = [
        ("all", "head.ofn", "base.ofn", &[]),
        ("uberon", "head.ofn", "base.ofn", &["--base-iri", "http://purl.obolibrary.org/obo/UBERON_"]),
        ("curies", "head.ofn", "base.ofn", &["--base-iri", "CL:", "--base-iri", "UBERON:1"]),
        ("back", "base.ofn", "head.ofn", &[]),
        ("none", "head.ofn", "head.ofn", &[]),
        ("whelk", "head.ofn", "base.ofn", &["--reasoner", "whelk"]),
        ("hermit", "head.ofn", "base.ofn", &["-r", "HermiT"]),
        ("structural", "head.ofn", "base.ofn", &["-r", "structural"]),
        ("unsatisfiable", "unsatisfiable.ofn", "satisfiable.ofn", &[]),
        ("satisfiable", "satisfiable.ofn", "unsatisfiable.ofn", &[]),
        ("unsatisfiable-hermit", "unsatisfiable.ofn", "satisfiable.ofn", &["-r", "hermit"]),
    ];
    for (name, head, base, options) in cases {
        let options: Vec<&std::ffi::OsStr> = options.iter().map(std::ffi::OsStr::new).collect();
        let report = diff(head, base, &tmp(&format!("inference-diff-{name}.md")), &options);
        assert_eq!(report, recorded(&format!("{name}.robot.md")), "{name}");
    }
    let (report, out) = (tmp("inference-diff-chained.md"), tmp("inference-diff-chained.ofn"));
    let then = "annotate --annotation rdfs:comment later -o".split(' ').map(std::ffi::OsStr::new);
    let then: Vec<&std::ffi::OsStr> = then.chain([out.as_os_str()]).collect();
    assert_eq!(diff("head.ofn", "base.ofn", &report, &then), recorded("chained.robot.md"));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), recorded("chained.robot.ofn"));
}

/// The comment over a merged class, and beside its id in OBO, names the label its set
/// of assertions holds first under its new name. One it had stands before one the
/// merge gave it, and those an import gives are the import's to order, until a `merge`
/// gives them to the ontology. As UBERON's plugin for ROBOT has it
/// (`scripts/gen_uberon_plugin_fixture.sh`).
#[test]
fn a_comment_names_a_merged_class_as_robot_does() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/uberon-plugin");
    for (input, args, name) in [
        ("imports.ofn", "-s UBERON=10 -s CL=9", "imports.comments.robot.ofn"),
        ("imports.ofn", "-s UBERON=10 -s CL=9 merge", "imports.merged-comments.robot.ofn"),
        ("renamed-labels.ofn", "-s ZFA=2 convert -f obo", "renamed-labels.robot.obo"),
    ] {
        let out = tmp(name);
        let run = bin()
            .args(["uberon:merge-equivalent-sets", "-i"])
            .arg(fixtures.join(input))
            .args(args.split(' '))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let expected = std::fs::read_to_string(fixtures.join(name)).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{name}");
        let _ = std::fs::remove_file(&out);
    }
}

/// A priority whose score is no number, two classes of a preserved prefix that
/// would be merged, and a reasoner there is not are errors, and nothing is written.
#[test]
fn merging_equivalent_sets_refuses_what_it_cannot_do() {
    let input = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/uberon-plugin/equivalent-sets.ofn");
    let out = tmp("equivalent-sets.refused.owl");
    for (args, why) in [
        (&["-s", "CL=x"][..], "Invalid score value for prefix CL: x"),
        (&["-s", "CL=9", "-l", "UBERON="], "Invalid score value for prefix UBERON: "),
        (
            &["-s", "UBERON=2", "-p", "ZFA", "-p", "MA"],
            "Some preserved classes would be merged: http://purl.obolibrary.org/obo/ZFA_3737843 \
             http://purl.obolibrary.org/obo/MA_0422351 ",
        ),
        (&["-r", "emr"], "INVALID REASONER ERROR unknown reasoner: emr"),
    ] {
        let _ = std::fs::remove_file(&out);
        let run =
            bin().args(["uberon:merge-equivalent-sets", "-i"]).arg(&input).args(args).arg("-o").arg(&out).output().unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(1), "{args:?}: {said}");
        assert!(said.contains(why), "{args:?}: {said}");
        assert!(!out.exists(), "{args:?}");
    }
}

/// A command that is given no reasoner classifies in a chain as it does alone,
/// whatever reasoner the command before it was given.
#[test]
fn a_command_does_not_reason_as_the_one_before_it_did() {
    let input = tmp("unions.ofn");
    // Every entity is declared, as in a file any command writes.
    let declared: String =
        ["M_0", "M_1", "M_2", "M_3", "M_4", "T_1", "U_1"].map(|c| format!("Declaration(Class(:{c}))\n")).concat();
    std::fs::write(
        &input,
        format!(
            "Prefix(:=<http://purl.obolibrary.org/obo/>)\n\
             Ontology(<http://example.org/u>\n\
             Declaration(ObjectProperty(:P_in))\n{declared}\
             EquivalentClasses(:M_1 ObjectIntersectionOf(:U_1 ObjectSomeValuesFrom(:P_in :T_1)))\n\
             SubClassOf(:M_2 ObjectSomeValuesFrom(:P_in :T_1))\n\
             SubClassOf(:M_3 ObjectSomeValuesFrom(:P_in :T_1))\n\
             SubClassOf(:M_2 :M_0)\n\
             SubClassOf(:M_3 :M_0)\n\
             SubClassOf(:M_4 ObjectUnionOf(:M_2 :M_3))\n\
             SubClassOf(:M_4 ObjectSomeValuesFrom(:P_in :M_1))\n\
             )\n"
        ),
    )
    .unwrap();
    // Reasoning over unions without asserting what it finds, so that the next
    // command is given the same ontology either way.
    let reason = ["reason", "-r", "owlmake", "--axiom-generators", "EquivalentClass"];
    let run = |from: &std::path::Path, chain: &[&str], out: &std::path::Path| {
        let (first, rest) = chain.split_first().unwrap();
        let run = bin().args([first, "-i"]).arg(from).args(rest).arg("-o").arg(out).output().unwrap();
        assert!(run.status.success(), "{chain:?}: {}", String::from_utf8_lossy(&run.stderr));
        std::fs::read_to_string(out).unwrap()
    };
    let obo = |id: &str| format!("http://purl.obolibrary.org/obo/{id}");
    let [top, part, within] = ["M_0", "M_4", "P_in"].map(obo);
    let (reasoned, out) = (tmp("unions.reasoned.ofn"), tmp("unions.out.ofn"));
    run(&input, &reason, &reasoned);
    for command in [
        vec!["uberon:merge-species", "-t", "T:1", "-p", "P:in", "-s", "x"],
        vec!["extract", "-m", "subset", "-t", &top, "-t", &part, "-t", &within],
        vec!["information-content", "--relations"],
    ] {
        let chained = run(&input, &[&reason[..], &command].concat(), &out);
        assert_eq!(chained, run(&reasoned, &command, &out), "{command:?}");
    }
}

/// `query --update` writes the same file each time, whatever blank nodes the
/// ontology has and whatever ones the update makes.
#[test]
fn an_update_writes_the_same_file_each_time() {
    let (input, update, out) = (tmp("made-nodes.owl"), tmp("made-nodes.ru"), tmp("made-nodes.out.ofn"));
    let nodes: String = (0..20)
        .map(|i| {
            format!(
                "<rdf:Description><rdfs:comment>node {i}</rdfs:comment></rdf:Description>\n\
                 <owl:Class rdf:about=\"http://example.org/o#C{i}\"><rdfs:label>c{i}</rdfs:label></owl:Class>\n"
            )
        })
        .collect();
    std::fs::write(
        &input,
        format!(
            "<rdf:RDF xmlns:owl=\"http://www.w3.org/2002/07/owl#\" \
             xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
             xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\">\n\
             <owl:Ontology rdf:about=\"http://example.org/o\"/>\n{nodes}</rdf:RDF>\n"
        ),
    )
    .unwrap();
    let prefixes = "PREFIX owl: <http://www.w3.org/2002/07/owl#>\n\
                    PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n";
    for made in [
        "INSERT { ?c rdfs:comment \"touched\" } WHERE { ?c a owl:Class }",
        "INSERT { [] rdfs:comment ?l } WHERE { ?c a owl:Class ; rdfs:label ?l }",
        "INSERT { ?b a owl:Class ; rdfs:seeAlso [ rdfs:comment ?l ] } \
         WHERE { ?c a owl:Class ; rdfs:label ?l BIND(BNODE() AS ?b) }",
    ] {
        std::fs::write(&update, format!("{prefixes}{made}")).unwrap();
        let written: std::collections::BTreeSet<String> = (0..4)
            .map(|_| {
                let run = bin().args(["query", "-i"]).arg(&input).arg("--update").arg(&update).arg("-o").arg(&out).output();
                let run = run.unwrap();
                assert!(run.status.success(), "{made}: {}", String::from_utf8_lossy(&run.stderr));
                std::fs::read_to_string(&out).unwrap()
            })
            .collect();
        assert_eq!(written.len(), 1, "{made}: another file each time");
    }
}

/// Merging several species in one command writes what a command for each,
/// one after the other, writes: a species that changes nothing, one whose merge
/// gives a later one its classes, and one whose classes an earlier merge took
/// away. A species with classes to merge and one with none both say so.
#[test]
fn merging_species_together_writes_what_merging_them_one_by_one_does() {
    let input = tmp("ms-many.ofn");
    std::fs::write(
        &input,
        "Prefix(:=<http://purl.obolibrary.org/obo/>)\n\
         Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/m>\n\
         Declaration(Class(:U_1))\nDeclaration(Class(:U_2))\nDeclaration(Class(:U_3))\n\
         Declaration(Class(:F_1))\nDeclaration(Class(:F_2))\n\
         Declaration(Class(:M_1))\nDeclaration(Class(:M_2))\nDeclaration(Class(:M_3))\n\
         Declaration(Class(:T_fly))\nDeclaration(Class(:T_mouse))\nDeclaration(Class(:T_mammal))\n\
         Declaration(Class(:T_newt))\n\
         Declaration(ObjectProperty(:P_in))\nDeclaration(ObjectProperty(:P_part))\n\
         SubObjectPropertyOf(ObjectPropertyChain(:P_part :P_in) :P_in)\n\
         SubClassOf(:T_mouse :T_mammal)\n\
         SubClassOf(:U_2 :U_1)\n\
         EquivalentClasses(:F_1 ObjectIntersectionOf(:U_1 ObjectSomeValuesFrom(:P_in :T_fly)))\n\
         EquivalentClasses(:M_1 ObjectIntersectionOf(:U_1 ObjectSomeValuesFrom(:P_in :T_mouse)))\n\
         EquivalentClasses(:M_2 ObjectIntersectionOf(:U_2 ObjectSomeValuesFrom(:P_in :T_mouse)))\n\
         SubClassOf(:F_2 ObjectSomeValuesFrom(:P_part :F_1))\n\
         SubClassOf(:F_2 :U_3)\n\
         SubClassOf(:M_2 ObjectSomeValuesFrom(:P_part :M_1))\n\
         SubClassOf(:M_3 ObjectSomeValuesFrom(:P_part :M_2))\n\
         SubClassOf(ObjectIntersectionOf(:M_3 :U_3) ObjectSomeValuesFrom(:P_part :M_1))\n\
         AnnotationAssertion(rdfs:label :F_1 \"fly u1\")\n\
         AnnotationAssertion(rdfs:label :M_1 \"mouse u1\")\n\
         AnnotationAssertion(rdfs:label :M_2 \"mouse u2\")\n\
         )\n",
    )
    .unwrap();
    let species = [
        "T:newt\tnewt\tP:in\t\n",
        "T:fly\tfly\tP:in\t\n",
        "T:mouse\tmouse\tP:in,P:part\t\n",
        "T:mammal\tmammal\tP:in\t\n",
        "T:fly\tfly again\tP:in\t\n",
    ];
    let merge = |input: &std::path::Path, batch: &str, out: &std::path::Path| {
        let tsv = tmp("ms-many.tsv");
        std::fs::write(&tsv, batch).unwrap();
        let run = bin()
            .args(["uberon:merge-species", "-i"])
            .arg(input)
            .arg("--batch-file")
            .arg(&tsv)
            .args(["--extended-translation", "--translate-gcas", "-o"])
            .arg(out)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&run.stderr).to_string();
        assert!(run.status.success(), "{said}");
        said
    };
    let together = tmp("ms-many.together.ofn");
    let said = merge(&input, &species.concat(), &together);
    assert!(said.contains("merge-species: newt (1 of 5): no class is specific to it"), "{said}");
    assert!(said.contains("merge-species: fly (2 of 5): 2 class(es) specific to it, 1 of them merged"), "{said}");
    let step = |n: usize| tmp(&format!("ms-many.step{n}.ofn"));
    let mut from = input.clone();
    for (n, one) in species.iter().enumerate() {
        merge(&from, one, &step(n));
        from = step(n);
    }
    let together = std::fs::read_to_string(&together).unwrap();
    assert_eq!(together, std::fs::read_to_string(&from).unwrap());
    assert!(!together.contains(":M_1") && !together.contains(":F_1"), "{together}");
}

/// `--trim` and `--signature` are orthogonal: trim decides ANY-vs-ALL, signature
/// decides what counts as the axiom's objects. `--trim false` must therefore
/// survive `--signature true`, and `--axioms annotation` has to honour it too.
///
/// UBERON's `-basic` composites keep their labels with exactly one step —
/// `remove --term rdfs:label --select complement --axioms annotation --trim false
/// --signature true`, i.e. "drop every annotation axiom EXCEPT the labels". Under
/// any-entity semantics the labels went with everything else:
/// `composite-metazoan-basic.owl` had 0 `rdfs:label` against 81,374, and its
/// `.obo` no `name:` line at all.
#[test]
fn trim_false_keeps_an_annotation_whose_property_is_excluded() {
    let inp = tmp("trimlbl.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/l>\n\
         Declaration(Class(<http://x.org/A>))\n\
         AnnotationAssertion(rdfs:label <http://x.org/A> \"a label\")\n\
         AnnotationAssertion(rdfs:comment <http://x.org/A> \"a comment\")\n\
         SubClassOf(<http://x.org/A> owl:Thing)\n\
         )\n",
    )
    .unwrap();
    let out = tmp("trimlbl-o.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&inp)
        .args(["--term", "rdfs:label", "--select", "complement", "--axioms", "annotation",
               "--trim", "false", "--signature", "true", "-o"])
        .arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    assert!(r.contains("\"a label\""), "the label is what the step exists to keep:\n{r}");
    assert!(!r.contains("\"a comment\""), "every other annotation goes:\n{r}");

    // Inertness: with the default `--trim true` the same command takes both, so
    // the flag is doing the work rather than the fixture being trivially safe.
    let out2 = tmp("trimlbl-o2.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&inp)
        .args(["--term", "rdfs:label", "--select", "complement", "--axioms", "annotation", "-o"])
        .arg(&out2).status().unwrap().success());
    let r2 = std::fs::read_to_string(&out2).unwrap();
    assert!(!r2.contains("\"a label\""), "under --trim true the label goes too:\n{r2}");
}

/// `remove --select complement --select "classes individuals annotation-properties"`
/// is the cut the `minimal` module type makes: keep the seed, drop every other
/// class and individual, and bridge the hierarchy across what goes. The singular
/// `individual`, which the module type writes for a product of the repository's
/// own, is no selector: it selects nothing, so the individuals stay. As ROBOT
/// 1.9.11 does.
#[test]
fn class_complement_cuts_a_minimal_module_to_its_seed() {
    let inp = tmp("minimalmod.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/m>\n\
         Declaration(Class(<http://x.org/Seed>))\n\
         Declaration(Class(<http://x.org/Mid>))\n\
         Declaration(Class(<http://x.org/Top>))\n\
         Declaration(Class(<http://x.org/Stray>))\n\
         Declaration(NamedIndividual(<http://x.org/i1>))\n\
         Declaration(NamedIndividual(<http://x.org/i2>))\n\
         SubClassOf(<http://x.org/Seed> <http://x.org/Mid>)\n\
         SubClassOf(<http://x.org/Mid> <http://x.org/Top>)\n\
         SubClassOf(<http://x.org/Stray> <http://x.org/Top>)\n\
         ClassAssertion(<http://x.org/Stray> <http://x.org/i1>)\n\
         ClassAssertion(<http://x.org/Seed> <http://x.org/i2>)\n\
         AnnotationAssertion(rdfs:label <http://x.org/Seed> \"seed\")\n\
         AnnotationAssertion(rdfs:label <http://x.org/Stray> \"stray\")\n\
         )\n",
    )
    .unwrap();
    let out = tmp("minimalmod-o.ofn");
    let cut = |kinds: &str| -> String {
        assert!(bin().args(["remove", "-i"]).arg(&inp)
            .args(["--term", "rdfs:label",
                   "--term", "http://x.org/Seed", "--term", "http://x.org/Top",
                   "--term", "http://x.org/i2",
                   "--select", "complement",
                   "--select", kinds, "-o"])
            .arg(&out).status().unwrap().success());
        std::fs::read_to_string(&out).unwrap()
    };
    let r = cut("classes individuals annotation-properties");
    assert!(r.contains("\"seed\""), "the seed keeps its annotations:\n{r}");
    assert!(!r.contains("Stray"), "a class outside the seed goes:\n{r}");
    assert!(!r.contains("/Mid"), "so does an intermediate above the seed:\n{r}");
    assert!(!r.contains("/i1"), "an individual outside the seed goes:\n{r}");
    assert!(r.contains("<http://x.org/i2>"), "a seeded individual stays:\n{r}");
    assert!(
        r.contains("SubClassOf(<http://x.org/Seed> <http://x.org/Top>)"),
        "the hierarchy bridges across the removed intermediate:\n{r}"
    );
    let r = cut("classes individual annotation-properties");
    assert!(!r.contains("Stray"), "a class outside the seed goes:\n{r}");
    assert!(r.contains("Declaration(NamedIndividual(<http://x.org/i1>))"), "`individual` selects nothing:\n{r}");
    let _ = std::fs::remove_file(&out);
}

/// `filter --axioms <types>` selects axioms BY TYPE, and a declaration is a type
/// like any other — it survives only when the request names it. Retaining
/// declarations unconditionally does not dangle (the writer re-declares whatever
/// the signature holds) but it keeps every entity IN the signature, which changes
/// what later steps can reach.
///
/// UBERON's `-basic` composites turn on exactly that: after
/// `filter --axioms "subclass equivalent annotation"`, a class with annotations
/// and no logical axioms must appear only as an annotation SUBJECT — an IRI, not
/// an entity of any axiom's signature — so the later `remove --term rdfs:label
/// --select complement --axioms annotation --trim false` cannot reach its
/// definition. The reference keeps 1,512 such definitions, every one on a class
/// with no edge; holding the declarations took all 1,512.
#[test]
fn filter_by_axiom_type_does_not_hold_declarations() {
    let obo = "http://purl.obolibrary.org/obo";
    let inp = tmp("axdecl.ofn");
    std::fs::write(
        &inp,
        format!(
            "Prefix(:=<{obo}/>)\n\
             Ontology(<http://x.org/c>\n\
             Declaration(Class(<{obo}/UBERON_1>))\n\
             Declaration(Class(<{obo}/UBERON_9>))\n\
             SubClassOf(<{obo}/UBERON_1> <{obo}/UBERON_2>)\n\
             AnnotationAssertion(<{obo}/IAO_0000115> <{obo}/UBERON_9> \"annotation-only\")\n\
             AnnotationAssertion(rdfs:label <{obo}/UBERON_9> \"nine\")\n\
             )\n"
        ),
    )
    .unwrap();
    let filtered = tmp("axdecl-f.ofn");
    assert!(bin().args(["filter", "-i"]).arg(&inp)
        .args(["--axioms", "subclass equivalent annotation", "-o"]).arg(&filtered)
        .status().unwrap().success());

    // The end of the chain: keep only the labels among annotation axioms. The
    // definition on the annotation-only class survives because that class is not
    // in the signature — nothing but an annotation subject mentions it.
    let out = tmp("axdecl-o.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&filtered)
        .args(["--term", "rdfs:label", "--select", "complement", "--axioms", "annotation",
               "--trim", "false", "--signature", "true", "-o"]).arg(&out)
        .status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    assert!(r.contains("annotation-only"),
        "a definition on a class with no logical axioms survives:\n{r}");
    assert!(r.contains("\"nine\""), "and so does its label:\n{r}");
}

/// An annotation assertion's objects are its property, its subject and — when the
/// value is an IRI — that value. So removing an entity takes the assertions that
/// point AT it, not only the ones about it.
#[test]
fn removing_an_entity_takes_the_assertions_that_point_at_it() {
    let inp = tmp("annval.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/v>\n\
         Declaration(Class(<http://x.org/A>))\n\
         Declaration(NamedIndividual(<http://x.org/Who>))\n\
         Declaration(AnnotationProperty(<http://x.org/contributor>))\n\
         AnnotationAssertion(<http://x.org/contributor> <http://x.org/A> <http://x.org/Who>)\n\
         AnnotationAssertion(<http://x.org/contributor> <http://x.org/A> \"a literal\")\n\
         )\n",
    )
    .unwrap();
    let out = tmp("annval-o.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&inp)
        .args(["--term", "http://x.org/Who", "-o"]).arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    assert!(!r.contains("x.org/Who"), "the assertion pointing at Who goes with Who:\n{r}");
    // Inertness: the literal-valued assertion on the SAME subject and property
    // survives, so the value is what decided it — not the subject or the property.
    assert!(r.contains("\"a literal\""), "only the assertion naming Who is taken:\n{r}");
}

/// The all-branch (`--trim false`) removes an assertion only when EVERY object is
/// selected. An IRI that names no entity of the ontology is in no entity-derived
/// object set, so an assertion pointing at one is never wholly selected and stays.
/// This is what leaves a `-basic` composite holding the assertions whose value is
/// a dangling IRI, and dropping every literal-valued one.
#[test]
fn trim_false_spares_an_assertion_whose_value_names_no_entity() {
    let inp = tmp("dangle.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/d>\n\
         Declaration(Class(<http://x.org/A>))\n\
         Declaration(NamedIndividual(<http://x.org/Known>))\n\
         Declaration(AnnotationProperty(<http://x.org/contributor>))\n\
         AnnotationAssertion(rdfs:label <http://x.org/A> \"a label\")\n\
         AnnotationAssertion(<http://x.org/contributor> <http://x.org/A> <http://x.org/Known>)\n\
         AnnotationAssertion(<http://x.org/contributor> <http://x.org/A> <http://x.org/Dangling>)\n\
         AnnotationAssertion(<http://x.org/contributor> <http://x.org/A> \"a literal\")\n\
         )\n",
    )
    .unwrap();
    let out = tmp("dangle-o.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&inp)
        .args(["--term", "rdfs:label", "--select", "complement", "--axioms", "annotation",
               "--trim", "false", "--signature", "true", "-o"])
        .arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    assert!(r.contains("x.org/Dangling"), "a dangling value is not selected, so its assertion stays:\n{r}");
    // The DECLARATION of `Known` survives (only annotation axioms were selected),
    // so test the assertion itself rather than the bare IRI.
    assert!(
        !r.contains("<http://x.org/A> <http://x.org/Known>"),
        "a declared value IS selected, so its assertion goes:\n{r}"
    );
    assert!(!r.contains("\"a literal\""), "a literal contributes no object, so the rest are all selected:\n{r}");
}

/// A COMPLETE `filter` match (the default, `--trim true`) keeps an axiom's
/// annotations only when they lie in the seed themselves — and without
/// `--signature true` a LITERAL annotation value never does, so the annotation
/// here is stripped even though its property is selected. `--trim false` keeps
/// them. This is why a `-basic` composite carries no `owl:Axiom` block at all.
#[test]
fn a_complete_filter_match_strips_axiom_annotations() {
    let inp = tmp("axann.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/a>\n\
         Declaration(Class(<http://x.org/A>))\n\
         Declaration(Class(<http://x.org/B>))\n\
         Declaration(AnnotationProperty(<http://x.org/src>))\n\
         SubClassOf(Annotation(<http://x.org/src> \"PMID:1\") <http://x.org/A> <http://x.org/B>)\n\
         )\n",
    )
    .unwrap();
    let out = tmp("axann-o.ofn");
    assert!(bin().args(["filter", "-i"]).arg(&inp)
        .args(["--axioms", "subclass", "-o"]).arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    assert!(r.contains("SubClassOf"), "the logical content is kept:\n{r}");
    assert!(!r.contains("PMID:1"), "the complete match strips the axiom annotation:\n{r}");

    // Inertness: `--trim false` keeps the very same annotation, so the mode is
    // doing the work rather than the annotation being unreachable.
    let out2 = tmp("axann-o2.ofn");
    assert!(bin().args(["filter", "-i"]).arg(&inp)
        .args(["--axioms", "subclass", "--trim", "false", "-o"]).arg(&out2).status().unwrap().success());
    let r2 = std::fs::read_to_string(&out2).unwrap();
    assert!(r2.contains("PMID:1"), "a partial match keeps it:\n{r2}");
}

/// `--term` naming something the ontology does not contain leaves an EMPTY object
/// set, and an empty set selects nothing — so the command removes nothing. Only
/// the absence of `--term`/`--term-file` altogether means "the whole ontology".
/// Conflating the two turns a no-op step into one that strips every annotation.
#[test]
fn a_named_but_absent_term_selects_nothing_rather_than_everything() {
    let inp = tmp("absent.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/n>\n\
         Declaration(Class(<http://x.org/A>))\n\
         Declaration(AnnotationProperty(<http://x.org/contributor>))\n\
         AnnotationAssertion(<http://x.org/contributor> <http://x.org/A> \"kept\")\n\
         )\n",
    )
    .unwrap();
    // `rdfs:label` appears nowhere in this ontology, so the complement of it is empty.
    let out = tmp("absent-o.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&inp)
        .args(["--term", "rdfs:label", "--select", "complement", "--axioms", "annotation",
               "--trim", "false", "--signature", "true", "-o"])
        .arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    assert!(r.contains("\"kept\""), "a named term that is absent selects nothing:\n{r}");

    // Inertness: with NO --term at all the object set IS the whole ontology, and
    // the same annotation goes — so the two cases genuinely differ.
    let out2 = tmp("absent-o2.ofn");
    assert!(bin().args(["remove", "-i"]).arg(&inp)
        .args(["--axioms", "annotation", "-o"]).arg(&out2).status().unwrap().success());
    let r2 = std::fs::read_to_string(&out2).unwrap();
    assert!(!r2.contains("\"kept\""), "with no term named, the whole ontology is the object set:\n{r2}");
}

/// A complete `filter` match keeps a literal-valued axiom annotation only under
/// `--signature true` (tested separately below) — but an annotation assertion the
/// `annotations` selector re-adds comes back WHOLE regardless. An assertion that
/// merely passes the signature test, without `--signature true`, is kept stripped.
#[test]
fn the_annotations_selector_re_adds_assertions_with_their_annotations() {
    let x = "http://x.org";
    let xref = "http://www.geneontology.org/formats/oboInOwl#hasDbXref";
    let def = "http://purl.obolibrary.org/obo/IAO_0000115";
    let inp = tmp("backfill.ofn");
    std::fs::write(
        &inp,
        format!(
            "Prefix(:=<{x}/>)\n\
             Ontology(<{x}/bf>\n\
             Declaration(Class(<{x}/A>))\n\
             Declaration(Class(<{x}/B>))\n\
             Declaration(AnnotationProperty(<{xref}>))\n\
             Declaration(AnnotationProperty(<{def}>))\n\
             AnnotationAssertion(Annotation(<{xref}> \"PMID:9\") <{def}> <{x}/A> \"a definition\")\n\
             SubClassOf(Annotation(<{xref}> \"PMID:1\") <{x}/A> <{x}/B>)\n\
             )\n"
        ),
    )
    .unwrap();

    // Subject selected => the assertion is re-added whole, annotation and all.
    let out = tmp("backfill-o.ofn");
    assert!(bin().args(["filter", "-i"]).arg(&inp)
        .args(["--term", &format!("{x}/A"), "--term", &format!("{x}/B"),
               "--select", "annotations", "-o"])
        .arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    assert!(r.contains("a definition"), "the assertion is re-added:\n{r}");
    assert!(r.contains("PMID:9"), "…keeping its axiom annotation:\n{r}");

    // Inertness: with the SAME assertion reachable through the signature test
    // instead (its properties in the seed, no `annotations` selector), it is kept
    // but STRIPPED — so the selector is what preserves the annotation, not the
    // assertion merely surviving.
    let out2 = tmp("backfill-o2.ofn");
    assert!(bin().args(["filter", "-i"]).arg(&inp)
        .args(["--term", &format!("{x}/A"), "--term", &format!("{x}/B"),
               "--term", xref, "--term", def, "--axioms", "subclass annotation", "-o"])
        .arg(&out2).status().unwrap().success());
    let r2 = std::fs::read_to_string(&out2).unwrap();
    assert!(r2.contains("a definition"), "the assertion still passes the seed test:\n{r2}");
    assert!(!r2.contains("PMID:9"), "…but a complete match strips its annotation:\n{r2}");
}

/// Under `--signature true`, a complete `filter` match keeps its axiom annotations
/// WHOLE when every annotation property is in the seed — a literal value is
/// ignored. This is how `uberon-simple.owl` keeps 6,637 `oboInOwl:source`
/// reifications on `subClassOf`: the seed lists the property, the values are
/// literals, and the axioms' signatures lie in the seed. An annotation whose
/// property is NOT in the seed still strips — and one failing annotation strips
/// them all.
#[test]
fn signature_true_keeps_seed_annotations_on_logical_axioms() {
    let x = "http://x.org";
    let src = "http://www.geneontology.org/formats/oboInOwl#source";
    let inf = "http://www.geneontology.org/formats/oboInOwl#is_inferred";
    let inp = tmp("sigann.ofn");
    std::fs::write(
        &inp,
        format!(
            "Prefix(:=<{x}/>)\n\
             Ontology(<{x}/sg>\n\
             Declaration(Class(<{x}/A>))\n\
             Declaration(Class(<{x}/B>))\n\
             Declaration(Class(<{x}/C>))\n\
             Declaration(AnnotationProperty(<{src}>))\n\
             Declaration(AnnotationProperty(<{inf}>))\n\
             SubClassOf(Annotation(<{src}> \"ZFA\") <{x}/A> <{x}/B>)\n\
             SubClassOf(Annotation(<{inf}> \"true\") <{x}/B> <{x}/C>)\n\
             )\n"
        ),
    )
    .unwrap();
    // Seed: the classes plus `source`, but NOT `is_inferred`.
    let out = tmp("sigann-o.ofn");
    assert!(bin().args(["filter", "-i"]).arg(&inp)
        .args(["--term", &format!("{x}/A"), "--term", &format!("{x}/B"),
               "--term", &format!("{x}/C"), "--term", src,
               "--select", "annotations ontology anonymous self",
               "--trim", "true", "--signature", "true", "-o"])
        .arg(&out).status().unwrap().success());
    let r = std::fs::read_to_string(&out).unwrap();
    assert!(r.contains("ZFA"), "property in seed, literal value ⇒ kept whole:\n{r}");
    assert!(!r.contains("\"true\""), "property NOT in seed ⇒ kept stripped:\n{r}");
    assert!(
        r.contains(&format!("SubClassOf(<{x}/B> <{x}/C>)")),
        "…the stripped axiom's logical content survives:\n{r}"
    );
}

/// `--tdb-directory` pointed at a directory that holds the caller's own files leaves
/// them alone: what it writes and removes is a file of a name no other program gives.
#[test]
fn tdb_directory_leaves_the_caller_s_files_alone() {
    let dir = tmp("tdb-existing");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dataset = dir.join("dataset.rdf");
    std::fs::write(&dataset, "SENTINEL").unwrap();

    let inp = tmp("tdb.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(<http://x.org/A>))\n\
         )\n",
    )
    .unwrap();
    let q = tmp("tdb.sparql");
    std::fs::write(&q, "SELECT ?s WHERE { ?s ?p ?o } LIMIT 1\n").unwrap();

    for kept in ["false", "true", "false"] {
        let out = bin()
            .args(["query", "--tdb", "true", "--keep-tdb-mappings", kept, "-i"])
            .arg(&inp)
            .arg("--tdb-directory")
            .arg(&dir)
            .arg("--query")
            .arg(&q)
            .arg(tmp("tdb-res.csv"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::fs::read_to_string(&dataset).unwrap(), "SENTINEL", "the caller's file was overwritten");
        let files = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(files, if kept == "true" { 2 } else { 1 }, "--keep-tdb-mappings {kept}");
    }

    // …and an empty directory is still usable, with the dataset cleaned up after.
    let fresh = tmp("tdb-fresh");
    let _ = std::fs::remove_dir_all(&fresh);
    std::fs::create_dir_all(&fresh).unwrap();
    let ok = bin()
        .args(["query", "--tdb", "true", "-i"])
        .arg(&inp)
        .arg("--tdb-directory")
        .arg(&fresh)
        .arg("--query")
        .arg(&q)
        .arg(tmp("tdb-res2.csv"))
        .output()
        .unwrap();
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
    assert_eq!(std::fs::read_dir(&fresh).unwrap().count(), 0, "the dataset it created was left behind");
    assert!(fresh.is_dir(), "a directory it did not create was removed");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fresh);
}

/// `query --create-tdb true` leaves the ontology in a folder and runs no query, and a
/// later `query --tdb-directory` with no `--input` reads it from there, and removes the
/// folder unless it is told to keep it. An `--update` runs no query beside it either.
/// What is there after each command is what ROBOT 1.9.11 leaves.
#[test]
fn query_makes_a_dataset_in_a_folder_and_reads_it_later() {
    let dir = tmp("tdb-folder");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ontology = "@prefix : <http://x.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n<http://x.org/o> a owl:Ontology .\n\
                    :B a owl:Class ; rdfs:label \"b\" .\n:A a owl:Class ; rdfs:label \"a\" .\n";
    std::fs::write(dir.join("in.ttl"), ontology).unwrap();
    let query = "SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> }";
    std::fs::write(dir.join("q.rq"), query).unwrap();
    std::fs::write(dir.join("u.ru"), "INSERT DATA { <http://x.org/A> <http://www.w3.org/2000/01/rdf-schema#label> \"new\" }")
        .unwrap();
    let there = || {
        let mut names: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.retain(|name| !["in.ttl", "q.rq", "u.ru"].contains(&name.as_str()));
        names.sort();
        names.join(" ")
    };
    let rows = "?s\n<http://x.org/B>\n<http://x.org/A>\n";
    for (line, message, files) in [
        ("--update u.ru --query q.rq 1.tsv -o u.ofn -i in.ttl", "--update is given, so no query is run: q.rq", "u.ofn"),
        (
            "-i in.ttl --create-tdb true --tdb-directory db --select q.rq 2.tsv -o 2.ofn",
            "--create-tdb true is given, so no query is run: q.rq",
            "db u.ofn",
        ),
        ("--tdb-directory db --keep-tdb-mappings true --query q.rq 3.tsv", "", "3.tsv db u.ofn"),
        ("--create-tdb true --tdb-directory db", "", "3.tsv db u.ofn"),
        ("--tdb-directory db --query q.rq 4.tsv", "", "3.tsv 4.tsv u.ofn"),
        ("-i in.ttl --create-tdb true", "", ".tdb 3.tsv 4.tsv u.ofn"),
        ("--tdb-directory .tdb --query q.rq 5.tsv", "", "3.tsv 4.tsv 5.tsv u.ofn"),
        ("-i in.ttl --tdb-directory db --query q.rq 6.tsv", "", "3.tsv 4.tsv 5.tsv 6.tsv u.ofn"),
    ] {
        let run = bin().current_dir(&dir).arg("query").args(line.split(' ')).output().unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success() && said.contains(message), "{line}: {said}");
        assert_eq!(there(), files, "{line}");
    }
    for table in ["3.tsv", "4.tsv", "5.tsv", "6.tsv"] {
        assert_eq!(std::fs::read_to_string(dir.join(table)).unwrap(), rows, "{table}");
    }
    assert!(std::fs::read_to_string(dir.join("u.ofn")).unwrap().contains("\"new\""));
    for (line, message) in [
        ("--create-tdb true", "Either an --input or existing --tdb-directory is required"),
        ("--tdb true --query q.rq 7.tsv", "Either an --input or existing --tdb-directory is required"),
        ("--create-tdb true --tdb-directory db", "requires an existing TDB directory: db holds no dataset"),
        ("--tdb-directory db --query q.rq 7.tsv", "requires an existing TDB directory: db holds no dataset"),
    ] {
        let run = bin().current_dir(&dir).arg("query").args(line.split(' ')).output().unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && said.contains(message), "{line}: {said}");
        assert_eq!(there(), "3.tsv 4.tsv 5.tsv 6.tsv u.ofn", "{line}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Write a two-document import fixture: a root importing `other`, and a catalog
/// mapping the import IRI to the sibling file. Returns the root's path.
fn import_fixture(name: &str, with_catalog: bool) -> std::path::PathBuf {
    let dir = tmp(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("root.ofn"),
        "Prefix(:=<http://x.org/root#>)\n\
         Prefix(other:=<http://x.org/other#>)\n\
         Ontology(<http://x.org/root>\n\
         Import(<http://x.org/other>)\n\
         Declaration(Class(<http://x.org/root#A>))\n\
         Declaration(Class(<http://x.org/root#B>))\n\
         SubClassOf(<http://x.org/root#B> <http://x.org/root#A>)\n\
         )\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("other.ofn"),
        "Prefix(other:=<http://x.org/other#>)\n\
         Ontology(<http://x.org/other>\n\
         Declaration(Class(<http://x.org/other#IMPORTED>))\n\
         )\n",
    )
    .unwrap();
    if with_catalog {
        std::fs::write(
            dir.join("catalog-v001.xml"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
             <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
             <uri name=\"http://x.org/other\" uri=\"other.ofn\"/>\n\
             </catalog>\n",
        )
        .unwrap();
    }
    dir.join("root.ofn")
}

/// A command works over the whole import closure and writes the ROOT ontology:
/// its own axioms plus whatever it added, still importing.
///
/// The two halves go together. Keeping the imported axioms AND restoring the
/// import declaration would freeze one version of the import into a file that
/// also tells its consumer to load whatever the IRI resolves to later; dropping
/// the declaration would hand back a silently self-contained document in place of
/// the one that was asked for.
#[test]
fn a_processed_root_keeps_its_imports_and_not_their_axioms() {
    let root = import_fixture("imports-root", true);
    let out = tmp("imports-root-out.ofn");
    let st = bin()
        .args(["reason", "--reasoner", "structural", "-i"])
        .arg(&root)
        .args(["-o"])
        .arg(&out)
        .args(["-f", "ofn"])
        .output()
        .unwrap();
    assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stderr));
    let text = std::fs::read_to_string(&out).unwrap();

    assert!(
        text.contains("Import(<http://x.org/other>)"),
        "the root's import declaration must survive:\n{text}"
    );
    assert!(
        !text.contains("Declaration(Class(other:IMPORTED))"),
        "an axiom that exists only in the import was written into the root:\n{text}"
    );
    assert!(
        text.contains("Declaration(Class(:A))") && text.contains("SubClassOf(:B :A)"),
        "the root's own axioms must survive:\n{text}"
    );
}

/// `merge` means the opposite, and says so: it collapses the closure into ONE
/// document, so the imported axioms are its own content and it imports nothing.
#[test]
fn merge_collapses_the_closure_it_was_given() {
    let root = import_fixture("imports-merge", true);
    let out = tmp("imports-merge-out.ofn");
    let st = bin()
        .args(["merge", "-i"])
        .arg(&root)
        .args(["-o"])
        .arg(&out)
        .args(["--format", "ofn"])
        .output()
        .unwrap();
    assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stderr));
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(
        text.contains("IMPORTED"),
        "a collapsed merge must carry the imported axioms:\n{text}"
    );
    assert!(
        !text.contains("Import("),
        "a collapsed merge must not still import what it inlined:\n{text}"
    );
}

/// A declared `owl:imports` that resolves to nothing is an error.
///
/// A command is handed the whole closure so that it works over the complete axiom
/// set. Carrying on without an import does all of that over part of it, and the
/// answer — an unsatisfiability never checked, a report with no violations —
/// cannot be told apart from the right one.
#[test]
fn an_unresolvable_import_is_an_error() {
    let root = import_fixture("imports-broken", false);
    std::fs::remove_file(root.parent().unwrap().join("other.ofn")).unwrap();
    let out = bin()
        .args(["reason", "--reasoner", "structural", "-i"])
        .arg(&root)
        .args(["-o", "/dev/null", "-f", "ofn"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "an unresolved import was accepted silently");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("http://x.org/other"),
        "the error must NAME the import it could not resolve:\n{err}"
    );
}

/// A file that is not a tagger DB is a reported error, not a panic.
///
/// The format carries no magic number, so anything at all parses as plausible
/// offsets and state ids. For a long-lived tagging service, an unchecked one
/// means a single bad DB ends the process.
#[test]
fn a_malformed_tagger_db_is_rejected_not_followed() {
    let db = tmp("bogus-tagger.bin");
    std::fs::write(&db, vec![0xABu8; 4096]).unwrap();
    let out = bin()
        .args(["text-tagger", "stream"])
        .arg(&db)
        .output()
        .unwrap();
    assert!(!out.status.success(), "a malformed DB was accepted");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("panicked"), "the loader panicked instead of failing:\n{err}");
    assert!(
        err.contains("tagger DB"),
        "the error must say what it could not load:\n{err}"
    );

    // A truncated but otherwise real DB is caught the same way.
    let tsv = tmp("tagger-terms.tsv");
    std::fs::write(&tsv, "ontology_id\tlabel\tiri\nefo\tcarcinoma\thttp://x/EFO_1\n").unwrap();
    let good = tmp("tagger-good.bin");
    assert!(bin()
        .args(["text-tagger", "build", "-i"])
        .arg(&tsv)
        .args(["-o"])
        .arg(&good)
        .status()
        .unwrap()
        .success());
    let bytes = std::fs::read(&good).unwrap();
    let cut = tmp("tagger-cut.bin");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    let out = bin().args(["text-tagger", "stream"]).arg(&cut).output().unwrap();
    assert!(!out.status.success(), "a truncated DB was accepted");
    assert!(
        !String::from_utf8_lossy(&out.stderr).contains("panicked"),
        "a truncated DB panicked the loader"
    );

    // …and the whole DB still loads and tags.
    let mut tag = bin();
    tag.args(["text-tagger", "stream"]).arg(&good);
    tag.stdin(std::process::Stdio::piped());
    tag.stdout(std::process::Stdio::piped());
    let mut child = tag.spawn().unwrap();
    {
        use std::io::Write as _;
        child.stdin.as_mut().unwrap().write_all(b"a carcinoma here\n").unwrap();
    }
    let done = child.wait_with_output().unwrap();
    assert!(done.status.success());
    assert!(
        String::from_utf8_lossy(&done.stdout).contains("EFO_1"),
        "a valid DB must still tag: {}",
        String::from_utf8_lossy(&done.stdout)
    );
}

/// A rule's first prerequisite is a dependency edge; the pipeline opens with
/// whatever the recipe's first invocation names.
///
/// uPheno's mappings component is `components/upheno-mappings.owl: $(SRC)
/// …sssom.owl` and its recipe is `merge -i …sssom.owl -i …sssom.owl`. Opening
/// from `$(SRC)` there merges the edit ontology — and, through its
/// `owl:imports`, the component's own previous build — into its replacement.
#[test]
fn a_recipe_that_names_its_own_input_does_not_also_read_the_first_prerequisite() {
    let root = tmp("recipe_opens_pipeline");
    let _ = std::fs::remove_dir_all(&root);
    let ont = root.join("src/ontology");
    std::fs::create_dir_all(ont.join("components")).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();

    std::fs::write(
        ont.join("foo-odk.yaml"),
        "id: foo\nreasoner: ELK\nrelease_artefacts:\n  - full\n",
    )
    .unwrap();
    std::fs::write(
        ont.join("Makefile"),
        "VERSION = 2026-01-01\nONTBASE = http://example.org/foo\nROBOT = robot\nSRC = foo-edit.ofn\n\n\
         components/merged.ofn: $(SRC) components/a.ofn components/b.ofn\n\
         \t$(ROBOT) merge -i components/a.ofn -i components/b.ofn -o $@\n",
    )
    .unwrap();
    let ont_of = |iri: &str, decl: &str| {
        format!(
            "Prefix(:=<http://example.org/foo#>)\nOntology(<{iri}>\nDeclaration(Class(:{decl}))\n)\n"
        )
    };
    std::fs::write(ont.join("foo-edit.ofn"), ont_of("http://example.org/foo.owl", "EDIT_ONLY"))
        .unwrap();
    std::fs::write(ont.join("components/a.ofn"), ont_of("http://example.org/a.owl", "A")).unwrap();
    std::fs::write(ont.join("components/b.ofn"), ont_of("http://example.org/b.owl", "B")).unwrap();

    let out = bin()
        .current_dir(&ont)
        .args(["make", "--regenerate", "components/merged.ofn"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "the component should build: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let merged = std::fs::read_to_string(ont.join("components/merged.ofn")).unwrap();
    assert!(merged.contains(":A)") || merged.contains("/foo#A>"), "merged should carry A:\n{merged}");
    assert!(merged.contains(":B)") || merged.contains("/foo#B>"), "merged should carry B:\n{merged}");
    assert!(
        !merged.contains("EDIT_ONLY"),
        "the recipe never reads $<, so the edit ontology must not be in the product:\n{merged}"
    );

    // …and the plan says so: the recorded input is the recipe's own first
    // `--input`, not the rule's first prerequisite.
    let plan = std::fs::read_to_string(root.join("owlmake.yaml")).unwrap();
    let entry = plan
        .split("- target: ")
        .find(|s| s.starts_with("src/ontology/components/merged.ofn\n"))
        .expect("the plan should carry the component");
    let input = entry
        .lines()
        .find_map(|l| l.trim().strip_prefix("input: "))
        .expect("the component should record an input");
    assert_eq!(input, "src/ontology/components/a.ofn", "plan entry:\n{entry}");
}

/// An `.ofn` document a command writes is that one file: it holds its own content
/// and nothing about the document it was made from, and nothing is written beside
/// it, whatever its name.
#[test]
fn an_ofn_document_is_the_only_file_written() {
    let dir = tmp("ofn_alone");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("tmp")).unwrap();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shared-nodes/shared-nodes.owl");
    let written: Vec<String> = ["merged-src.ofn", "src.owl.ofn"]
        .iter()
        .map(|name| {
            let out = dir.join("tmp").join(name);
            let run = bin().args(["convert", "-i"]).arg(&source).args(["-f", "ofn", "-o"]).arg(&out).output().unwrap();
            assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
            std::fs::read_to_string(&out).unwrap()
        })
        .collect();
    assert!(written[0].starts_with("Prefix("), "a document opens with its own content:\n{}", written[0]);
    assert_eq!(written[0], written[1], "a document's name decides nothing of what it holds");
    let mut left: Vec<_> = std::fs::read_dir(dir.join("tmp")).unwrap().flatten().map(|e| e.file_name()).collect();
    left.sort();
    assert_eq!(left, ["merged-src.ofn", "src.owl.ofn"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A functional-syntax document says nothing of which expressions were one blank
/// node in the document it was made from, so a command that reads it writes each
/// where it stands, whatever the file is called: as ROBOT 1.9.10 (ODK v1.6.1)
/// writes `shared-nodes.owl` converted to `x.owl.ofn` and back.
#[test]
fn an_ofn_document_reads_back_as_what_it_says() {
    let dir = tmp("ofn_shared_nodes");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shared-nodes");
    let convert = |from: &std::path::Path, format: &str, to: &std::path::Path| {
        let run = bin()
            .args(["__emulate-robot-version=1.9.10", "__emulate-odk-version=1.6.1", "convert", "-i"])
            .arg(from)
            .args(["-f", format, "-o"])
            .arg(to)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}: {}", to.display(), String::from_utf8_lossy(&run.stderr));
    };
    convert(&fixtures.join("shared-nodes.owl"), "ofn", &dir.join("x.owl.ofn"));
    convert(&dir.join("x.owl.ofn"), "owl", &dir.join("out.owl"));
    let written = std::fs::read_to_string(dir.join("out.owl")).unwrap();
    let robot = std::fs::read_to_string(fixtures.join("shared-nodes.through-ofn.robot.owl")).unwrap();
    for (i, (got, want)) in written.lines().zip(robot.lines()).enumerate() {
        assert_eq!(got, want, "line {}", i + 1);
    }
    assert_eq!(written, robot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The prefixes `--add-prefixes` adds are the document's own once it is
/// written: a file written with them, read back by a command of its own, has
/// an OBO `idspace:` line for each and shortens with them, as ROBOT 1.9.8 does
/// for the same commands (`tests/fixtures/add-prefixes-chain`).
#[test]
fn an_ofn_document_reads_back_with_the_prefixes_added_when_it_was_written() {
    let dir = tmp("ofn_added_prefixes");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("tmp")).unwrap();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/add-prefixes-chain");
    let run = |args: &[&str]| {
        let out = bin().args(args).current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "{args:?} failed:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    let input = fixture.join("in.owl");
    let context = fixture.join("prefixes.jsonld");
    run(&["convert", "-i", input.to_str().unwrap(), "--add-prefixes", context.to_str().unwrap(), "-f", "ofn", "-o", "tmp/x.owl.ofn"]);
    run(&["convert", "-i", "tmp/x.owl.ofn", "--check", "false", "-f", "obo", "-o", "x.obo"]);

    let obo = std::fs::read_to_string(dir.join("x.obo")).unwrap();
    assert!(
        obo.contains("idspace: OMIM https://omim.org/entry/") && obo.contains("skos:exactMatch OMIM:100100"),
        "the file declares `OMIM`, added when it was written, but read back it has no `idspace: OMIM` \
         line or does not shorten with it:\n{obo}"
    );
    assert_eq!(
        obo,
        std::fs::read_to_string(fixture.join("robot-1.9.8/converted.obo")).unwrap(),
        "x.obo is not what ROBOT writes"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `SELECT` with an `ORDER BY` comes out in the order it asks for, in memory as
/// on disk, as ROBOT 1.9.11 returns it.
#[test]
fn an_order_by_orders_the_rows() {
    let out = tmp("ordered.csv");
    for input in ["selection-options.ofn", "selection-options.owl"] {
        let run = bin()
            .args(["query", "--input"])
            .arg(robot_fixture(input))
            .arg("--query")
            .arg(robot_fixture("select-classes.rq"))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{input}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("selection-options.classes.robot.csv"), "{input}");
    }
    let _ = std::fs::remove_file(&out);
}

/// Whether a query sorts, and what it groups on, is read from the query and not
/// from its text: a quote character in a comment or inside a string literal does
/// not hide the `ORDER BY` after it, and the words of a clause in a comment or a
/// literal are not a clause. The sorted rows are ROBOT 1.9.10's.
#[test]
fn an_order_by_is_found_past_a_quote_and_not_in_a_comment_or_literal() {
    let inp = tmp("order-scan.ttl");
    let mut g = String::from(
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         @prefix ex: <http://example.org/> .\nex:o a owl:Ontology .\n",
    );
    for i in (1..=30).rev() {
        g.push_str(&format!("ex:C{i:02} a owl:Class ; rdfs:label \"class {i:02}\" .\n"));
    }
    std::fs::write(&inp, g).unwrap();
    let q = tmp("order-scan.rq");
    let out = tmp("order-scan.tsv");
    let subjects = |query: &str| -> Vec<String> {
        std::fs::write(&q, query).unwrap();
        let run = bin().args(["query", "-i"]).arg(&inp).arg("--query").arg(&q).arg(&out).output().unwrap();
        assert!(run.status.success(), "{query}\n{}", String::from_utf8_lossy(&run.stderr));
        let tsv = std::fs::read_to_string(&out).unwrap();
        tsv.lines().skip(1).map(|l| l.split('\t').next().unwrap().to_string()).collect()
    };
    const PREFIX: &str = "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n";
    const SELECT: &str = "SELECT ?c (MIN(STR(?l)) AS ?label) WHERE { ?c rdfs:label ?l";

    let sorted: Vec<String> = (1..=30).map(|i| format!("<http://example.org/C{i:02}>")).collect();
    for (what, query) in [
        ("an apostrophe in a comment", format!("# each class's label\n{PREFIX}{SELECT} }} GROUP BY ?c ORDER BY ?c\n")),
        ("a double quote in a comment", format!("# one \" quote\n{PREFIX}{SELECT} }} GROUP BY ?c ORDER BY ?c\n")),
        (
            "an apostrophe in a literal",
            format!("{PREFIX}{SELECT} FILTER(?l != \"Crohn's disease\") }} GROUP BY ?c ORDER BY ?c\n"),
        ),
        (
            "a long string holding quotes",
            format!("{PREFIX}{SELECT} FILTER(?l != \"\"\"a \" and a '\"\"\") }} GROUP BY ?c ORDER BY ?c\n"),
        ),
    ] {
        assert_eq!(subjects(&query), sorted, "{what}");
    }

    // The same grouping with no ORDER BY: the groups' own order, which is not the
    // sorted one.
    let grouped = subjects(&format!("{PREFIX}{SELECT} }} GROUP BY ?c\n"));
    assert_ne!(grouped, sorted);
    for (what, query) in [
        ("ORDER BY in a comment", format!("{PREFIX}{SELECT} }} GROUP BY ?c\n# ORDER BY ?c\n")),
        ("ORDER BY in a literal", format!("{PREFIX}{SELECT} FILTER(?l != \"order by ?c\") }} GROUP BY ?c\n")),
        (
            "WHERE and GROUP BY in a comment",
            format!("# where do group by ?l labels live\n{PREFIX}{SELECT} }} GROUP BY ?c\n"),
        ),
        ("GROUP BY in a literal", format!("{PREFIX}{SELECT} FILTER(?l != \"group by ?l\") }} GROUP BY ?c\n")),
    ] {
        assert_eq!(subjects(&query), grouped, "{what}");
    }
    for f in [&inp, &q, &out] {
        let _ = std::fs::remove_file(f);
    }
}

/// A `SELECT` with no `ORDER BY` still has an order: the one the graph answers the
/// pattern in. An arbitrary-length path drives it — the rows walk out from the
/// path's object — and a `FILTER (?p IN (…))` is answered one alternative at a
/// time, so the rows come out grouped by alternative in the order the list names
/// them. `NOT IN` enumerates nothing and leaves the order alone.
#[test]
fn a_path_and_an_in_list_fix_the_row_order() {
    let inp = tmp("alp.ofn");
    let mut o = String::from(
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(<http://x.org/ROOT>))\n\
         AnnotationAssertion(rdfs:label <http://x.org/ROOT> \"root\")\n",
    );
    // A chain, so a walk from the root has only one order it can produce.
    for i in 0..6 {
        let me = format!("http://x.org/C{i}");
        let parent = if i == 0 { "http://x.org/ROOT".to_string() } else { format!("http://x.org/C{}", i - 1) };
        o.push_str(&format!("Declaration(Class(<{me}>))\n"));
        o.push_str(&format!("SubClassOf(<{me}> <{parent}>)\n"));
        o.push_str(&format!("AnnotationAssertion(rdfs:label <{me}> \"l{i}\")\n"));
        o.push_str(&format!(
            "AnnotationAssertion(<http://www.geneontology.org/formats/oboInOwl#hasExactSynonym> <{me}> \"s{i}\")\n"
        ));
    }
    o.push_str(")\n");
    std::fs::write(&inp, o).unwrap();

    let q = tmp("alp.sparql");
    std::fs::write(
        &q,
        "prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
         prefix oio: <http://www.geneontology.org/formats/oboInOwl#>\n\
         SELECT ?s ?p ?l WHERE { ?s rdfs:subClassOf* <http://x.org/ROOT> . ?s ?p ?l .\n\
         FILTER ( ?p IN (rdfs:label, oio:hasExactSynonym)) }\n",
    )
    .unwrap();
    let out = tmp("alp.csv");
    assert!(bin().args(["query", "-f", "csv", "-i"]).arg(&inp).args(["--query"]).arg(&q).arg(&out)
        .status().unwrap().success());
    let csv = std::fs::read_to_string(&out).unwrap();
    let preds: Vec<&str> = csv.lines().skip(1).map(|l| l.split(',').nth(1).unwrap()).collect();
    let labels = preds.iter().filter(|p| p.ends_with("#label")).count();
    // Grouped by alternative, in the order the list names them: every label first.
    assert_eq!(labels, 7, "one label per class:\n{csv}");
    assert!(
        preds[..labels].iter().all(|p| p.ends_with("#label"))
            && preds[labels..].iter().all(|p| p.ends_with("hasExactSynonym")),
        "rows group by the IN list's order:\n{csv}"
    );
    // The walk starts at the path's object and descends the chain.
    let subs: Vec<&str> = csv.lines().skip(1).take(labels).map(|l| l.split(',').next().unwrap()).collect();
    assert_eq!(subs[0], "http://x.org/ROOT", "the walk starts at the object:\n{csv}");
    assert_eq!(subs[1], "http://x.org/C0", "then its own reachers:\n{csv}");

    // `NOT IN` names no alternatives to answer one after another.
    let qn = tmp("alp-not.sparql");
    std::fs::write(
        &qn,
        "prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
         prefix oio: <http://www.geneontology.org/formats/oboInOwl#>\n\
         SELECT ?s ?p ?l WHERE { ?s rdfs:subClassOf* <http://x.org/ROOT> . ?s ?p ?l .\n\
         FILTER ( ?p NOT IN (oio:hasExactSynonym)) }\n",
    )
    .unwrap();
    let outn = tmp("alp-not.csv");
    assert!(bin().args(["query", "-f", "csv", "-i"]).arg(&inp).args(["--query"]).arg(&qn).arg(&outn)
        .status().unwrap().success());
    let csvn = std::fs::read_to_string(&outn).unwrap();
    assert!(!csvn.contains("hasExactSynonym"), "NOT IN excludes:\n{csvn}");
}

/// The import-closure shape behind EBISPOT/owlmake#2, in two documents: a
/// Plant-Ontology-like module carrying the hierarchy, a genus-differentia
/// definition of `Perianth` and the transitive `part_of`, and a root that
/// imports it and adds EFO's cyclic `part_of` definition, the bridging
/// existentials, and one OBO-style id (`…/efo/EFO_0000998`) under a namespace
/// the root binds as `efo:` and no context binds as `EFO`. Returns the root's
/// path; the catalog sits beside it.
fn plant_import_fixture(name: &str) -> std::path::PathBuf {
    let dir = tmp(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("root.ofn"),
        "Prefix(:=<http://x.org/root#>)\n\
         Prefix(po:=<http://x.org/po#>)\n\
         Prefix(efo:=<http://x.org/efo/>)\n\
         Ontology(<http://x.org/root>\n\
         Import(<http://x.org/po>)\n\
         Declaration(Class(:ReproSystem))\n\
         Declaration(Class(:LeafComponent))\n\
         Declaration(Class(efo:EFO_0000998))\n\
         Declaration(ObjectProperty(po:part_of))\n\
         EquivalentClasses(:ReproSystem ObjectIntersectionOf(po:Structure ObjectSomeValuesFrom(po:part_of :ReproSystem)))\n\
         EquivalentClasses(:LeafComponent ObjectIntersectionOf(po:Structure ObjectSomeValuesFrom(po:part_of po:Leaf)))\n\
         SubClassOf(po:Flower ObjectSomeValuesFrom(po:part_of :ReproSystem))\n\
         SubClassOf(po:Stoma ObjectSomeValuesFrom(po:part_of po:Leaf))\n\
         SubClassOf(efo:EFO_0000998 po:Structure)\n\
         )\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("po.ofn"),
        "Prefix(po:=<http://x.org/po#>)\n\
         Ontology(<http://x.org/po>\n\
         Declaration(Class(po:Structure))\n\
         Declaration(Class(po:Organ))\n\
         Declaration(Class(po:Tissue))\n\
         Declaration(Class(po:Flower))\n\
         Declaration(Class(po:Perianth))\n\
         Declaration(Class(po:Tepal))\n\
         Declaration(Class(po:Leaf))\n\
         Declaration(Class(po:Stoma))\n\
         Declaration(ObjectProperty(po:part_of))\n\
         TransitiveObjectProperty(po:part_of)\n\
         SubClassOf(po:Tepal po:Perianth)\n\
         EquivalentClasses(po:Perianth ObjectIntersectionOf(po:Organ ObjectSomeValuesFrom(po:part_of po:Flower)))\n\
         SubClassOf(po:Perianth po:Organ)\n\
         SubClassOf(po:Organ po:Structure)\n\
         SubClassOf(po:Flower po:Structure)\n\
         SubClassOf(po:Stoma po:Tissue)\n\
         SubClassOf(po:Tissue po:Structure)\n\
         SubClassOf(po:Leaf po:Structure)\n\
         )\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://x.org/po\" uri=\"po.ofn\"/>\n\
         </catalog>\n",
    )
    .unwrap();
    dir.join("root.ofn")
}

/// Both classifications the issue reported missing hold, and `explain` derives
/// them through the catalog under the EL engine and under hermit-rs — saying on
/// stderr which reasoner decided when it is not the EL engine.
#[test]
fn explain_derives_the_imported_plant_shape_under_elk_and_hermit() {
    let root = plant_import_fixture("plant-explain");
    let catalog = root.with_file_name("catalog-v001.xml");
    for reasoner in ["elk", "hermit"] {
        for (sub, sup) in [
            ("po:Tepal", "http://x.org/root#ReproSystem"),
            ("po:Stoma", "http://x.org/root#LeafComponent"),
        ] {
            let out = bin()
                .args(["explain", "-i"])
                .arg(&root)
                .arg("--catalog")
                .arg(&catalog)
                .args(["--sub", sub, "--sup", sup, "-r", reasoner])
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{reasoner} {sub} ⊑ {sup}: {err}");
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(text.contains("1 justification(s)"), "{reasoner} {sub}: {text}");
            if sub == "po:Tepal" {
                // The justification ROBOT finds: Tepal is a perianth, a perianth is
                // an organ part of a flower, and a flower is a structure part of a
                // reproductive system — so a flower is one, and Tepal is part of
                // one without leaning on part_of's transitivity.
                assert!(text.contains("Justification 1 (6 axioms)"), "{reasoner}: {text}");
                assert!(
                    text.contains("sup: Class(Class(IRI(\"http://x.org/po#Structure\"))), sub: Class(Class(IRI(\"http://x.org/po#Flower\")))"),
                    "the imported Flower ⊑ Structure is part of the justification:\n{text}"
                );
                assert!(!text.contains("TransitiveObjectProperty"), "{reasoner}: {text}");
            }
            assert_eq!(
                reasoner == "hermit",
                err.contains("decided by hermit-rs"),
                "{reasoner}: the deciding backend must be named exactly when it is not the EL engine:\n{err}"
            );
        }
    }
}

/// A query term that names no class is an error about the query, never a
/// verdict about the ontology. `EFO:0000998` against a document that binds
/// `efo:` — and an OBO context that binds no `EFO` — used to reach the reasoner
/// as an unknown IRI and come back "not entailed" (EBISPOT/owlmake#2).
#[test]
fn explain_rejects_a_term_that_names_no_class_instead_of_calling_it_unentailed() {
    let root = plant_import_fixture("plant-unbound");
    let catalog = root.with_file_name("catalog-v001.xml");
    let run = |sub: &str, sup: &str| {
        let out = bin()
            .args(["explain", "-i"])
            .arg(&root)
            .arg("--catalog")
            .arg(&catalog)
            .args(["--sub", sub, "--sup", sup])
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string())
    };

    // An unbound prefix, with the class it almost certainly meant named.
    let (ok, err) = run("po:Tepal", "EFO:0000998");
    assert!(!ok, "an unexpanded CURIE must fail:\n{err}");
    assert!(!err.contains("not entailed"), "not a verdict on the ontology:\n{err}");
    assert!(
        err.contains("`EFO:0000998` did not expand")
            && err.contains("<http://x.org/efo/EFO_0000998>")
            && err.contains("--prefix \"EFO: http://x.org/efo/EFO_\""),
        "{err}"
    );

    // An unbound prefix with nothing to suggest.
    let (ok, err) = run("ZZQ:Tepal", "http://x.org/root#ReproSystem");
    assert!(!ok && err.contains("no prefix `ZZQ` is bound") && !err.contains("not entailed"), "{err}");

    // A bound prefix whose expansion the ontology never uses as a class.
    let (ok, err) = run("po:Petal", "http://x.org/root#ReproSystem");
    assert!(!ok && err.contains("<http://x.org/po#Petal> is not a class in the ontology"), "{err}");

    // The document's own spelling of the same term works.
    let (ok, err) = run("po:Tepal", "efo:EFO_0000998");
    assert!(!ok && err.contains("is not entailed"), "a real class that is not a superclass:\n{err}");
}

/// `explain` validates `--reasoner` as `reason` does: a misspelt backend is an
/// error, not a quiet EL run reporting a verdict the requested reasoner never gave.
#[test]
fn explain_rejects_an_unknown_reasoner() {
    let root = plant_import_fixture("plant-reasoner");
    let catalog = root.with_file_name("catalog-v001.xml");
    let out = bin()
        .args(["explain", "-i"])
        .arg(&root)
        .arg("--catalog")
        .arg(&catalog)
        .args(["--sub", "po:Tepal", "--sup", "http://x.org/root#ReproSystem", "-r", "hermitt"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && err.contains("INVALID REASONER ERROR unknown reasoner: hermitt"), "{err}");
}

/// `reason` over a root that imports what it is reasoned with, as ROBOT
/// 1.9.11 writes it: an inference the import asserts is asserted in the root
/// and written with it. `--create-new-ontology` empties the root of its axioms
/// and of its import, keeping its ontology IRI, and puts the inferences in it;
/// the import's entities, still loaded, are declared by nothing written. And
/// `--include-indirect` needs redundancy removal switched off to keep its
/// indirect edges.
#[test]
fn reason_over_imports_writes_the_root_robot_writes() {
    let root = plant_import_fixture("plant-fresh");
    let catalog = root.with_file_name("catalog-v001.xml");
    let reason = |name: &str, extra: &[&str]| -> String {
        let out = tmp(name);
        let st = bin()
            .args(["reason", "-i"])
            .arg(&root)
            .arg("--catalog")
            .arg(&catalog)
            .args(extra)
            .args(["-f", "ofn", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(st.status.success(), "{name}: {}", String::from_utf8_lossy(&st.stderr));
        std::fs::read_to_string(&out).unwrap()
    };
    let cases: &[(&str, &[&str], &str)] = &[
        ("plant-root-out.ofn", &[], "reason-imports-root.robot.ofn"),
        ("plant-fresh-out.ofn", &["--create-new-ontology", "true"], "reason-imports-fresh.robot.ofn"),
        (
            "plant-fresh-indirect.ofn",
            &["--create-new-ontology", "true", "--include-indirect", "true", "--remove-redundant-subclass-axioms", "false"],
            "reason-imports-fresh-indirect.robot.ofn",
        ),
    ];
    for (name, extra, robot) in cases {
        assert_eq!(reason(name, extra), fixture_text(robot), "{robot}");
    }
}

/// A `.gz` path is a gzipped file of the format named inside the suffix:
/// `x.owl.gz` is gzipped RDF/XML, `x.ofn.gz` gzipped functional syntax. Both
/// directions, so a repository can commit a module GitHub would refuse as plain
/// text (EFO's untrimmed OBA module: 106 MB, or 2 MB gzipped).
#[test]
fn gzipped_ontologies_round_trip() {
    let a = tmp("gz_a.ofn");
    std::fs::write(
        &a,
        "Prefix(:=<http://ex/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://ex/o.owl>\nDeclaration(Class(:Gz))\nAnnotationAssertion(rdfs:label :Gz \"gzipped class\")\n)\n",
    )
    .unwrap();
    for (mid, back) in [("gz_b.owl.gz", "gz_c.ofn"), ("gz_d.ofn.gz", "gz_e.ofn")] {
        let m = tmp(mid);
        let out = bin().args(["convert", "-i"]).arg(&a).arg("-o").arg(&m).output().unwrap();
        assert!(out.status.success(), "convert to {mid} failed:\n{}", String::from_utf8_lossy(&out.stderr));
        let bytes = std::fs::read(&m).unwrap();
        assert!(bytes.starts_with(&[0x1f, 0x8b]), "{mid} must start with the gzip magic");
        let b = tmp(back);
        let out = bin().args(["convert", "-i"]).arg(&m).arg("-o").arg(&b).output().unwrap();
        assert!(out.status.success(), "convert from {mid} failed:\n{}", String::from_utf8_lossy(&out.stderr));
        let text = std::fs::read_to_string(&b).unwrap();
        assert!(text.contains("http://ex/Gz") && text.contains("gzipped class"), "round trip through {mid} lost content:\n{text}");
    }
}

/// An `owl:imports` the catalog maps to a `.gz` module loads like any other —
/// the OWL API does the same, so a gzipped module works in Protégé and ROBOT too.
#[test]
fn a_catalog_import_may_be_gzipped() {
    let dir = tmp("gzcat");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let module_ofn = dir.join("mod.ofn");
    std::fs::write(
        &module_ofn,
        "Prefix(:=<http://ex/mod/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://ex/imports/mod_import.owl>\nDeclaration(Class(:M1))\nAnnotationAssertion(rdfs:label :M1 \"module class\")\n)\n",
    )
    .unwrap();
    let module_gz = dir.join("mod_import.owl.gz");
    assert!(bin().args(["convert", "-i"]).arg(&module_ofn).arg("-o").arg(&module_gz).status().unwrap().success());
    std::fs::write(
        dir.join("edit.ofn"),
        "Prefix(:=<http://ex/edit/>)\nOntology(<http://ex/edit.owl>\nImport(<http://ex/imports/mod_import.owl>)\nDeclaration(Class(:E1))\nSubClassOf(:E1 <http://ex/mod/M1>)\n)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n  <uri name=\"http://ex/imports/mod_import.owl\" uri=\"mod_import.owl.gz\"/>\n</catalog>\n",
    )
    .unwrap();
    let out_path = dir.join("merged.ofn");
    let out = bin()
        .args(["merge", "--catalog"]).arg(dir.join("catalog-v001.xml")).arg("-i").arg(dir.join("edit.ofn")).arg("-o").arg(&out_path)
        .output()
        .unwrap();
    assert!(out.status.success(), "merge through a gzipped import failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let merged = std::fs::read_to_string(&out_path).unwrap();
    assert!(merged.contains("module class"), "the gzipped module's content did not reach the merge:\n{merged}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The reasoner that decides an entailment is the reasoner that justifies it.
///
/// `:A` here is unsatisfiable only through a cardinality clash — an axiom shape
/// the EL engine does not see — so under `-r hermit` the class must both be
/// FOUND unsatisfiable and be explained. Deciding with hermit-rs and minimizing
/// with EL reports the ontology coherent and returns nothing, which is what the
/// `elk` half of this test shows.
#[test]
fn explain_justifies_a_non_el_unsatisfiability_with_the_reasoner_that_decided_it() {
    let ont = tmp("cardinality-clash.ofn");
    std::fs::write(
        &ont,
        "Prefix(:=<http://example.org/>)\n\
         Ontology(\n\
         Declaration(Class(:A))\n\
         Declaration(ObjectProperty(:r))\n\
         SubClassOf(:A ObjectMinCardinality(2 :r))\n\
         SubClassOf(:A ObjectMaxCardinality(1 :r))\n\
         )\n",
    )
    .unwrap();

    let run = |reasoner: &str| {
        let out = bin()
            .args(["explain", "-i"])
            .arg(&ont)
            .args(["-M", "unsatisfiability", "-u", "all", "-r", reasoner])
            .output()
            .unwrap();
        assert!(out.status.success(), "{reasoner}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string()
    };

    let hermit = run("hermit");
    assert!(
        hermit.contains("1 justification(s)") && hermit.contains("http://example.org/A"),
        "hermit must explain the class it found unsatisfiable:\n{hermit}"
    );
    assert!(
        hermit.contains("ObjectMinCardinality") && hermit.contains("ObjectMaxCardinality"),
        "the justification is the clashing pair:\n{hermit}"
    );

    // The EL engine cannot see the clash at all, so there is nothing to explain.
    assert_eq!(run("elk"), "No explanations found.");

    let _ = std::fs::remove_file(&ont);
}

/// The justification search is bounded by the size of the justification's
/// neighbourhood, not by the size of the module around it: it grows a set
/// outward from the terms of the entailment until it entails, and minimizes
/// that. Both halves are measured here — how many entailment tests the search
/// asks, and how big the largest ontology it classified was. Contracting the
/// module itself instead costs one classification of the whole module per axiom
/// in it, which is hours on a module the size of a real import closure.
#[test]
fn explain_does_not_test_every_axiom_of_the_module() {
    // `:X ⊑ :A`, `:X ⊑ :B` and `DisjointClasses(:A :B)` make `:X` unsatisfiable
    // in three axioms; the 8,000 others are pulled into the ⊥-module by hanging
    // off `:A`, and none of them is part of any justification.
    const N: usize = 4000;
    let mut text = String::from("Prefix(:=<http://example.org/>)\nOntology(\n");
    text.push_str("SubClassOf(:X :A)\nSubClassOf(:X :B)\nDisjointClasses(:A :B)\n");
    for i in 0..N {
        text.push_str(&format!("SubClassOf(:A ObjectSomeValuesFrom(:p :F{i}))\n"));
        text.push_str(&format!("SubClassOf(:F{i} :G{i})\n"));
    }
    text.push_str(")\n");
    let ont = tmp("wide-module.ofn");
    std::fs::write(&ont, text).unwrap();

    let out = bin()
        .args(["explain", "-i"])
        .arg(&ont)
        .args(["-M", "unsatisfiability", "-u", "all"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{err}");
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(
        report.contains("1 justification(s)") && report.contains("DisjointClasses"),
        "the three-axiom justification must be found:\n{report}"
    );

    // The status line carries all three numbers.
    let line = err
        .lines()
        .find(|l| l.contains("entailment tests"))
        .unwrap_or_else(|| panic!("no search-cost status line:\n{err}"));
    let words: Vec<&str> = line.split_whitespace().collect();
    let num = |marker: &str, offset: isize| -> usize {
        let i = words.iter().position(|w| *w == marker).unwrap_or_else(|| panic!("{marker}: {line}"));
        words[(i as isize + offset) as usize]
            .trim_matches(|c: char| !c.is_ascii_digit())
            .parse()
            .unwrap_or_else(|_| panic!("{marker}: {line}"))
    };
    let (tests, widest, candidates) = (num("entailment", -1), num("widest", 1), num("over", 1));
    assert!(candidates > 2 * N, "the module must be wide: {line}");
    assert!(tests * 10 < candidates, "the search must not walk the module: {line}");
    assert!(
        widest * 10 < candidates,
        "the search must not classify the module: {line}"
    );

    let _ = std::fs::remove_file(&ont);
}

/// `-o /dev/null` is a discard, not a document: a command run for its verdict
/// writes nothing and does not need a format to infer.
#[cfg(unix)]
#[test]
fn output_to_dev_null_is_a_discard() {
    let ont = tmp("discard.ofn");
    std::fs::write(
        &ont,
        "Prefix(:=<http://example.org/>)\n\
         Ontology(\n\
         SubClassOf(:A :B)\n\
         SubClassOf(:B :C)\n\
         )\n",
    )
    .unwrap();
    let out = bin()
        .args(["reason", "-i"])
        .arg(&ont)
        .args(["-r", "elk", "-o", "/dev/null"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{err}");
    assert!(!err.contains("cannot infer ontology format"), "{err}");
    let _ = std::fs::remove_file(&ont);
}

/// `check-align`: a class is aligned when the reasoner puts it under a class of
/// the upper ontology. An unaligned class takes its ancestors with it; an obsolete
/// class is never checked; `--detail` picks which of them the report lists; and
/// any unaligned class fails the command unless `--fail false`. The expected
/// reports are the ones the `odk:check-align` plugin (0.3.1) writes for the same
/// input.
#[test]
fn check_align_reports_unaligned_classes() {
    let upper = tmp("align-upper.ofn");
    std::fs::write(
        &upper,
        "Prefix(:=<http://example.org/upper/>)\n\
         Ontology(<http://example.org/upper.owl>\n\
         Declaration(Class(:U1))\nDeclaration(Class(:U2))\nSubClassOf(:U2 :U1)\n)\n",
    )
    .unwrap();
    let ont = tmp("align.ofn");
    std::fs::write(
        &ont,
        "Prefix(:=<http://example.org/t/T_>)\n\
         Prefix(o:=<http://example.org/other/O_>)\n\
         Prefix(u:=<http://example.org/upper/>)\n\
         Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
         Ontology(<http://example.org/t.owl>\n\
         Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:C))\nDeclaration(Class(:D))\n\
         Declaration(Class(:E))\nDeclaration(Class(:F))\nDeclaration(Class(:G))\nDeclaration(Class(o:H))\n\
         Declaration(Class(:I))\nDeclaration(ObjectProperty(:r))\n\
         SubClassOf(:A u:U1)\nSubClassOf(:B :A)\n\
         AnnotationAssertion(rdfs:label :C \"unaligned root\")\n\
         SubClassOf(:D :C)\nSubClassOf(:D ObjectSomeValuesFrom(:r :G))\n\
         EquivalentClasses(:E u:U2)\n\
         AnnotationAssertion(owl:deprecated :F \"true\"^^xsd:boolean)\n\
         SubClassOf(o:H :C)\nSubClassOf(:I o:H)\n)\n",
    )
    .unwrap();
    let report = tmp("align-report.txt");
    let run = |extra: &[&str]| {
        let _ = std::fs::remove_file(&report);
        let out = bin()
            .args(["check-align", "-i"])
            .arg(&ont)
            .arg("-u")
            .arg(&upper)
            .arg("--report-output")
            .arg(&report)
            .args(extra)
            .output()
            .unwrap();
        (out.status.success(), std::fs::read_to_string(&report).unwrap_or_default())
    };
    let t = |n: &str| format!("http://example.org/t/T_{n}\n");

    // By default only the classes with nothing above them: C heads the unaligned
    // branch, G is only ever mentioned. F is obsolete, E sits under U1 through U2.
    let (ok, said) = run(&[]);
    assert!(!ok, "an unaligned class fails the command");
    assert_eq!(said, format!("{}{}", t("C"), t("G")));

    // Every unaligned class, the out-of-base one included.
    let (_, said) = run(&["--detail", "all"]);
    assert_eq!(
        said,
        format!("http://example.org/other/O_H\n{}{}{}{}", t("C"), t("D"), t("G"), t("I"))
    );

    // A class nothing is said about is skipped on request.
    let (_, said) = run(&["--detail", "all", "--ignore-dangling", "true"]);
    assert!(!said.contains("T_G") && said.contains("T_C"), "{said}");

    // Reported, not failed.
    let (ok, said) = run(&["--fail", "false"]);
    assert!(ok && said == format!("{}{}", t("C"), t("G")), "{said}");

    for f in [&upper, &ont, &report] {
        let _ = std::fs::remove_file(f);
    }
}

/// `sssom:inject --create --direct` — a mapping set exported as an ontology, in
/// the recipe ODK builds a mappings component with. The expected files are what
/// ROBOT 1.9.11 with the sssom plugin (1.13.5) writes for the same command: one set
/// read as SSSOM 1.0, where `predicate_type` is not a slot and decides nothing,
/// and one declaring 1.1, with every enumerated value and propagated set slots.
#[test]
fn sssom_inject_exports_a_mapping_set() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sssom-export");
    for version in ["v1.0", "v1.1"] {
        let written = tmp(&format!("sssom-export-{version}.ofn"));
        let out = bin()
            .args(["--add-prefix", "sssom: https://w3id.org/sssom/"])
            .args(["--add-prefix", "semapv: http://w3id.org/semapv/vocab/"])
            .args(["sssom:inject", "--sssom"])
            .arg(fixtures.join(format!("{version}.sssom.tsv")))
            .args(["--create", "--direct", "annotate"])
            .args(["--ontology-iri", "http://purl.obolibrary.org/obo/x/components/m.owl"])
            .args(["--version-iri", "http://purl.obolibrary.org/obo/x/releases/2026-09-21/components/m.owl"])
            .args(["convert", "-f", "ofn", "--output"])
            .arg(&written)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(
            std::fs::read_to_string(&written).unwrap(),
            std::fs::read_to_string(fixtures.join(format!("{version}.ofn"))).unwrap(),
            "{version}"
        );
    }
}

/// A prefix ADDED on the command line is declared by an ontology built from
/// nothing, used or not; one given with `--prefix` only reads CURIEs. As ROBOT
/// 1.9.7 writes them.
#[test]
fn an_added_prefix_is_declared_by_a_new_ontology() {
    let table = tmp("added-prefix.tsv");
    std::fs::write(&table, "ID\tLabel\nID\tA rdfs:label\nzz:A\ta\n").unwrap();
    let run = |option: &str, format: &str| {
        let written = tmp(&format!("added-prefix{option}.{format}"));
        let out = bin()
            .args([option, "zz: http://example.org/", "template", "--template"])
            .arg(&table)
            .arg("-o")
            .arg(&written)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        std::fs::read_to_string(&written).unwrap()
    };
    let added = run("--add-prefix", "ofn");
    assert!(added.contains("Prefix(zz:=<http://example.org/>)"), "{added}");
    assert!(added.contains("Declaration(Class(zz:A))"), "{added}");
    assert!(run("--add-prefix", "owl").contains("xmlns:zz=\"http://example.org/\""));
    let read_only = run("--prefix", "ofn");
    assert!(!read_only.contains("Prefix(zz:"), "{read_only}");
    assert!(read_only.contains("Declaration(Class(<http://example.org/A>))"), "{read_only}");
}

/// `tsvalid` — the table lint the standard build runs. The expected findings
/// are what the Python tool (0.0.5) prints for the same file: on standard error,
/// in a logger's format, failing nothing unless `--fail` is given.
#[test]
fn tsvalid_lints_a_table_as_the_tool_does() {
    let table = tmp("tsvalid-bad.tsv");
    std::fs::write(&table, "# comment\na\tb\tb\n 1\t2 \t3\n\n4\t5\r\n6\t7\t\u{e9}").unwrap();
    let name = table.display().to_string();
    let out = bin().arg("tsvalid").arg(&table).args(["--comment", "#", "--summary"]).output().unwrap();
    assert!(out.status.success());
    let expected: String = [
        (2, 0, "ERROR", "E10", "Header row has duplicate values, line 2."),
        (3, 1, "ERROR", "E2", "Redundant leading whitespace in column 1 at line number 3."),
        (3, 2, "ERROR", "E3", "Redundant trailing whitespace in column 2 at line number 3."),
        (4, 0, "ERROR", "E4", "Number of tabs in line 4 does not match tabs in header."),
        (5, 0, "ERROR", "E4", "Number of tabs in line 5 does not match tabs in header."),
        (5, 0, "ERROR", "E1", "Invalid line break in line 5."),
        (4, 0, "ERROR", "E5", "Empty line 4."),
        (6, 3, "WARNING", "W1", "Non ASCII character in column 3 at line number 6."),
        (5, 0, "ERROR", "E9", "Last row in file should be empty."),
    ]
    .iter()
    .map(|(line, column, level, code, text)| format!("{level}:root:{name}:{line}:{column}: {code}: {text}\n"))
    .collect();
    assert_eq!(String::from_utf8_lossy(&out.stderr), expected);
    let summary = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(summary.starts_with("\n##### TSValid Summary #####\n\nError: duplicate Value In Header Row\n * count: 1\n * error_code: E10\n"), "{summary}");
    assert!(summary.contains("\nError: number Of Tabs Check\n * count: 2\n * error_code: E4\n"), "{summary}");

    // Skipped by code or by pattern; and `--fail` stops at the first finding.
    let out = bin().arg("tsvalid").arg(&table).args(["--comment", "#", "--skip", "E.*"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stderr).lines().count(), 1);
    let out = bin().arg("tsvalid").arg(&table).args(["--comment", "#", "--fail"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(err.lines().count(), 2, "{err}");
    assert!(err.contains("tsvalid: Validation failed: {'line_number': 2, 'column': 0, "), "{err}");
}

/// In a build that emulates ODK 1.5 the findings of `tsvalid` are on standard output, as
/// the tool of that release (0.0.3) prints them, so the standard `validate-tsv`, which
/// fails where there is any output, fails for a table whose lines end in a carriage
/// return. Under a later release they are on standard error, and it passes.
#[test]
fn validate_tsv_fails_for_a_finding_under_odk_1_5() {
    let dir = tmp("validate-tsv");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("crlf.tsv"), "a\tb\r\n1\t2\r\n").unwrap();
    std::fs::write(dir.join("good.tsv"), "a\tb\n1\t2\n").unwrap();
    let check = |release: &str, table: &str| {
        let plan = format!(
            "id: ex\nversion: '2026-10-05'\nuse_builtin_rules: false\nemulate_odk_version: {release}\ntargets:\n\
             - target: validate-tsv\n  steps:\n  - op: shell\n    command: tsvalid {table} > said.txt; \
             if [ -s said.txt ]; then cat said.txt && exit 1; fi\n"
        );
        std::fs::write(dir.join("owlmake.yaml"), plan).unwrap();
        let out = bin().args(["make", "validate-tsv"]).current_dir(&dir).output().unwrap();
        (out.status.success(), std::fs::read_to_string(dir.join("said.txt")).unwrap())
    };
    let found = "crlf.tsv:1:0: E1: Invalid line break in line 1.\ncrlf.tsv:2:0: E1: Invalid line break in line 2.\n";
    assert_eq!(check("1.5.4", "crlf.tsv"), (false, found.to_string()));
    assert_eq!(check("1.5.4", "good.tsv"), (true, String::new()));
    assert_eq!(check("1.6.1", "crlf.tsv"), (true, String::new()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `context2csv` — a JSON-LD context as the prefix table the SQL export reads.
#[test]
fn context2csv_writes_the_prefix_table() {
    use std::io::Write as _;
    let mut child = bin()
        .arg("context2csv")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"@context": {"obo": "http://purl.obolibrary.org/obo/", "EX": "http://example.org/EX_"}}"#)
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "prefix,base\nobo,http://purl.obolibrary.org/obo/\nEX,http://example.org/EX_\n"
    );
}

/// Serve what `odk-helper download` is measured against: the last part of the
/// path picks the answer. `kept.owl` is given with the tag `"k1"` and answers
/// 304 to a request that has the tag; every request is recorded, as its path
/// and the two headers that ask whether a document is current.
fn serve_downloads() -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    let gzip = |bytes: &[u8]| {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    };
    let gz = gzip(HELLO.as_bytes());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = asked.clone();
    std::thread::spawn(move || {
        let mut busy = 0;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
            let mut said = path.clone();
            let mut has_tag = false;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                let (name, value) = header.trim().split_once(": ").unwrap_or_default();
                if ["If-None-Match", "If-Modified-Since"].iter().any(|n| n.eq_ignore_ascii_case(name)) {
                    said.push_str(&format!(" {}: {value}", name.to_ascii_lowercase()));
                    has_tag |= value == "\"k1\"";
                }
            }
            record.lock().unwrap().push(said);
            let zeros = [gz.clone(), vec![0, 0, 0]].concat();
            let garbage = [gz.clone(), b"garbage".to_vec()].concat();
            let hop = |from: &str, to: &str| path.strip_prefix(from).and_then(|n| n.parse::<u32>().ok()).map(|n| match n {
                0 => to.to_string(),
                n => format!("{from}{}", n - 1),
            });
            let moved = hop("/hop/", "/plain.owl").map(|to| format!("Location: {to}\r\n"));
            let (status, headers, body): (&str, &str, &[u8]) = match path.split('?').next().unwrap_or("").rsplit('/').next().unwrap_or("") {
                _ if moved.is_some() => ("302 Found", moved.as_deref().unwrap(), b""),
                "plain.owl" | "page.owl" | "garbage.owl" | "cut.owl" | "coded-gz.owl" => ("200 OK", "", HELLO.as_bytes()),
                "gz.owl.gz" => ("200 OK", "ETag: \"g1\"\r\n", &gz),
                "page.owl.gz" | "page-alone.owl.gz" => ("200 OK", "", b"<html>no such file</html>"),
                "cut.owl.gz" => ("200 OK", "", &gz[..20]),
                "empty.owl.gz" => ("200 OK", "", b""),
                "twice.owl.gz" => ("200 OK", "", &[gz.clone(), gz.clone()].concat()),
                "zeros.owl.gz" => ("200 OK", "", &zeros),
                "garbage.owl.gz" => ("200 OK", "", &garbage),
                "coded.owl" | "coded-gz.owl.gz" => ("200 OK", "Content-Encoding: gzip\r\n", &gz),
                "hello.owl.bz2" => ("200 OK", "", HELLO_BZ2),
                "page.owl.bz2" => ("200 OK", "", b"<html>no such file</html>"),
                "kept.owl" if has_tag => ("304 Not Modified", "ETag: \"k1\"\r\n", b""),
                "kept.owl" => ("200 OK", "ETag: \"k1\"\r\n", HELLO.as_bytes()),
                "busy.owl" => {
                    busy += 1;
                    if busy % 3 == 0 { ("200 OK", "", HELLO.as_bytes()) } else { ("503 Service Unavailable", "", b"busy") }
                }
                "down.owl" => ("503 Service Unavailable", "", b"busy"),
                "refused.owl" => ("403 Forbidden", "", b"no"),
                "part.owl" => ("206 Partial Content", "", b"hello"),
                _ => ("404 Not Found", "", b"no such file"),
            };
            let _ = write!(stream, "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(body);
        }
    });
    (port, asked)
}

const HELLO: &str = "hello world\n";
/// `HELLO`, as bzip2 1.0.8 writes it.
const HELLO_BZ2: &[u8] = &[0x42, 0x5a, 0x68, 0x39, 0x31, 0x41, 0x59, 0x26, 0x53, 0x59, 0x4e, 0xec, 0xe8, 0x36, 0x00, 0x00, 0x02, 0x51, 0x80, 0x00, 0x10, 0x40, 0x00, 0x06, 0x44, 0x90, 0x80, 0x20, 0x00, 0x31, 0x06, 0x4c, 0x41, 0x01, 0xa7, 0xa9, 0xa5, 0x80, 0xbb, 0x94, 0x31, 0xf8, 0xbb, 0x92, 0x29, 0xc2, 0x84, 0x82, 0x77, 0x67, 0x41, 0xb0];
const HELLO_SHA256: &str = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";

/// `odk-helper download`: what is left behind and the exit status, as the
/// `odk-helper` of ODK 1.7 has them, for each kind of answer. Where that one
/// leaves a part of a download that stopped (`a.owl.tmp`), and where it asks for
/// ever for a document answered with a status that is neither a document nor a
/// failure, the download fails and leaves nothing.
#[test]
fn odk_helper_downloads_what_a_server_gives() {
    let (port, asked) = serve_downloads();
    let at = |name: &str| format!("http://127.0.0.1:{port}/{name}");
    let dir = tmp("odk-helper-download");
    let run = |args: &[&str]| -> (i32, Vec<String>, String) {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = bin().arg("odk-helper").arg("download").args(args).current_dir(&dir).output().unwrap();
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        let text = std::fs::read_to_string(dir.join("a.owl")).unwrap_or_default();
        (out.status.code().unwrap(), left, text)
    };
    let twice = HELLO.repeat(2);
    for (name, options, text) in [
        ("plain.owl", &[][..], HELLO),
        ("gz.owl", &[], HELLO),
        ("gz.owl.gz", &[], HELLO),
        ("page.owl", &[], HELLO),
        ("empty.owl", &[], ""),
        ("twice.owl", &[], &twice),
        ("zeros.owl", &[], HELLO),
        ("garbage.owl", &[], HELLO),
        ("coded.owl", &[], HELLO),
        ("coded-gz.owl", &[], HELLO),
        ("hello.owl.bz2", &[], HELLO),
        ("busy.owl", &["--max-retry", "2"], HELLO),
        ("hop/10", &[], HELLO),
    ] {
        let (status, left, got) = run(&[options, &["--output", "a.owl", &at(name)]].concat());
        assert_eq!((status, left.join(" ").as_str(), got.as_str()), (0, "a.owl a.owl.info", text), "{name}");
    }
    for (name, options) in [
        ("none.owl", &[][..]),
        ("refused.owl", &[]),
        ("page-alone.owl", &[]),
        ("page.owl.bz2", &[]),
        ("cut.owl", &[]),
        ("part.owl", &[]),
        ("gz.owl", &["--no-try-gzip"]),
        ("down.owl", &["--max-retry", "0"]),
        ("hop/31", &["--no-try-gzip"]),
        ("", &[]),
    ] {
        let (status, left, _) = run(&[options, &["--output", "a.owl", &at(name)]].concat());
        assert_eq!((status, left.join(" ").as_str()), (1, ""), "{name}");
    }
    // Named after its URL, without the query; and nothing to name it by.
    assert_eq!(run(&[&at("x/plain.owl?v=1")]).1.join(" "), "plain.owl plain.owl.info");
    assert_eq!(run(&[&at("")]), (1, vec![], String::new()));
    // A command line it cannot read.
    for args in [&[][..], &["--bogus", "x"], &["--max-retry", "x", "y"]] {
        assert_eq!(run(args).0, 2, "{args:?}");
    }
    asked.lock().unwrap().clear();
    run(&["--max-retry", "1", "-o", "a.owl", &at("down.owl")]);
    assert_eq!(*asked.lock().unwrap(), ["/down.owl.gz", "/down.owl", "/down.owl"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `odk-helper download --reference`: a document is fetched where there is
/// something newer than the reference was made from, and otherwise the output
/// an earlier download left is taken away, so that a recipe that asks for the
/// file makes nothing. As the `odk-helper` of ODK 1.7 does.
#[test]
fn odk_helper_fetches_nothing_that_is_current() {
    let (port, asked) = serve_downloads();
    let kept = format!("http://127.0.0.1:{port}/kept.owl");
    let plain = format!("http://127.0.0.1:{port}/plain.owl");
    let dir = tmp("odk-helper-current");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    let download = |url: &str| {
        asked.lock().unwrap().clear();
        let args = ["odk-helper", "download", "--no-try-gzip", "--output", "a.owl", "--reference", "m.owl", url];
        let out = bin().args(args).current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let said = asked.lock().unwrap().join("; ");
        said
    };
    let tag = "sha256: x\netag: \"k1\"\ntime: Tue, 01 Dec 2020 00:00:00 GMT\n";

    // With no reference, what the last download was counts for nothing.
    write("a.owl.info", tag);
    assert_eq!(download(&kept), "/kept.owl");
    assert_eq!(read("a.owl").as_deref(), Some(HELLO));
    let info = read("a.owl.info").unwrap();
    let lines: Vec<&str> = info.lines().collect();
    assert_eq!(lines[..2], [format!("sha256: {HELLO_SHA256}").as_str(), "etag: \"k1\""], "{info}");
    assert!(lines.len() == 3 && lines[2].starts_with("time: ") && lines[2].ends_with(" GMT"), "{info}");

    // The server says the document is the one it was.
    write("m.owl", "made from it");
    write("a.owl.info", tag);
    assert_eq!(download(&kept), "/kept.owl if-modified-since: Tue, 01 Dec 2020 00:00:00 GMT if-none-match: \"k1\"");
    assert_eq!((read("a.owl"), read("a.owl.info").as_deref()), (None, Some(tag)));

    // The server says nothing, and the document has the checksum it had.
    write("a.owl", "left by the last run");
    let sha = format!("# the last one\nsha256: {HELLO_SHA256}\n");
    write("a.owl.info", &sha);
    assert_eq!(download(&plain), "/plain.owl");
    assert_eq!((read("a.owl"), read("a.owl.info")), (None, Some(sha)));

    // Another document.
    write("a.owl.info", "sha256: another\n");
    download(&plain);
    assert_eq!(read("a.owl").as_deref(), Some(HELLO));

    // A time that is none is no date to ask by.
    write("a.owl.info", "time: yesterday\n");
    let out = bin().args(["odk-helper", "download", "-o", "a.owl", "-r", "m.owl", &plain]).current_dir(&dir).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `odk-helper`'s other commands: what they print, and the exit status of a
/// file that fails, of one that is not there and of a line that cannot be read.
#[test]
fn odk_helper_checks_and_prints() {
    let dir = tmp("odk-helper-checks");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    let run = |args: &[&str]| -> (i32, String) {
        let out = bin().arg("odk-helper").args(args).current_dir(&dir).output().unwrap();
        (out.status.code().unwrap(), String::from_utf8_lossy(&out.stdout).into_owned())
    };
    write(
        "good.owl",
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\
         <owl:Ontology rdf:about=\"http://example.org/a\"/></rdf:RDF>\n",
    );
    write("bad.owl", "Ontology(<http://example.org/a>)\n");
    let rdf = "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\">";
    write("relative.owl", &format!("{rdf}<owl:Class rdf:about=\"#A\"/></rdf:RDF>\n"));
    write("part.owl", &format!("{rdf}<owl:Class rdf:about=\"http://example.org/A\"/>\n"));
    write("empty.owl", "");
    for (args, status) in [
        (&["check-rdfxml", "relative.owl"][..], 1),
        (&["check-rdfxml", "--no-lightrdf", "--jena", "relative.owl"], 0),
        (&["check-rdfxml", "part.owl"], 0),
        (&["check-rdfxml", "--jena", "--rdflib", "part.owl"], 1),
        (&["check-rdfxml", "empty.owl"], 0),
        (&["check-rdfxml", "--jena", "--rdflib", "empty.owl"], 1),
        (&["check-rdfxml", "good.owl"], 0),
        (&["check-rdfxml", "--jena", "--rdflib", "good.owl"], 0),
        (&["check-rdfxml", "bad.owl"], 1),
        (&["check-rdfxml", "--jena", "--rdflib", "bad.owl"], 1),
        (&["check-rdfxml", "--no-lightrdf", "bad.owl"], 0),
        (&["check-rdfxml", "--no-lightrdf", "--jena", "bad.owl"], 1),
        (&["check-rdfxml", "none.owl"], 2),
        (&["check-rdfxml", "good.owl", "bad.owl"], 2),
        (&["check-rdfxml"], 2),
        (&["frob"], 2),
        (&[], 2),
        (&["--help"], 0),
        (&["info", "--tools"], 0),
        (&["info", "--no-tools"], 0),
    ] {
        assert_eq!(run(args).0, status, "{args:?}");
    }

    // The rules of the standard profile that a repository's leaves out, which is
    // no failure.
    assert_eq!(run(&["check-robot-profile"]), (1, String::new()));
    write("profile.txt", "");
    let (status, all) = run(&["check-robot-profile"]);
    assert!(status == 0 && all.starts_with("Missing rules in current ROBOT profile:\n"), "{all}");
    assert_eq!(all.lines().count(), 33, "{all}");
    let rules: Vec<&str> = all.lines().skip(1).collect();
    write("own.txt", &format!(" {} \nERROR\tfile:own.rq\n", rules[1..].join("\n")));
    assert_eq!(
        run(&["check-robot-profile", "--profile", "own.txt"]),
        (0, format!("Missing rules in current ROBOT profile:\n{}\n", rules[0]))
    );
    write("own.txt", &rules.join("\n"));
    assert_eq!(run(&["check-robot-profile", "-p", "own.txt"]), (0, String::new()));

    write("context.json", r#"{"@context": {"a": "http://a/", "b": {"@id": "http://b/", "@prefix": true}}}"#);
    assert_eq!(
        run(&["context2csv", "context.json"]),
        (0, "prefix,base\na,http://a/\nb,{'@id': 'http://b/', '@prefix': True}\n".to_string())
    );
    write("context.json", "{}");
    assert_eq!(run(&["context2csv", "context.json"]).0, 1);
    assert_eq!(run(&["context2csv", "none.json"]).0, 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `odk-helper apply-patches`: each patch is worked into the ontology in the
/// order of their names and taken away, and one that cannot be is left where it
/// is and changes nothing, which fails nothing. The bytes are what the
/// `odk-helper` of ODK 1.7 writes (`scripts/gen_odk_helper_fixture.sh`). A folder
/// that holds a kind of patch owlmake does not apply is refused by the patch's
/// name with none of them applied.
#[test]
fn odk_helper_applies_the_patches_of_a_folder() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/odk-helper/apply-patches");
    let dir = tmp("odk-helper-patches");
    let _ = std::fs::remove_dir_all(&dir);
    let patches = |at: &std::path::Path| -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(at).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    };
    let lay = |name: &str| -> std::path::PathBuf {
        let work = dir.join(name);
        std::fs::create_dir_all(work.join("patches/folder.obo")).unwrap();
        for patch in patches(&fixture.join("patches")) {
            std::fs::copy(fixture.join("patches").join(&patch), work.join("patches").join(&patch)).unwrap();
        }
        std::fs::write(work.join("patches/note.txt"), "no patch").unwrap();
        work
    };
    for (format, options) in [("ofn", &["--format", "ofn"][..]), ("obo", &[])] {
        let work = lay(format);
        let edit = format!("edit.{format}");
        let made = bin()
            .args(["convert", "--input"])
            .arg(fixture.join("edit.owl"))
            .args(["--format", format, "--output", &edit])
            .current_dir(&work)
            .status()
            .unwrap();
        assert!(made.success());
        let out = bin()
            .args(["odk-helper", "apply-patches"])
            .args(options)
            .args([&edit, "patches"])
            .current_dir(&work)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{err}");
        assert!(err.contains("failed to apply patches/c-fails.tsv"), "{err}");
        assert_eq!(patches(&work.join("patches")), ["c-fails.tsv", "folder.obo", "note.txt"]);
        let expected = std::fs::read_to_string(fixture.join(format!("expect.{format}"))).unwrap();
        assert_eq!(std::fs::read_to_string(work.join(&edit)).unwrap(), expected, "{format}");
    }

    let work = lay("kgcl");
    std::fs::copy(fixture.join("edit.owl"), work.join("edit.owl")).unwrap();
    std::fs::write(work.join("patches/d.kgcl"), "rename EX:0000001 from 'one' to 'uno'\n").unwrap();
    let out = bin().args(["odk-helper", "apply-patches", "edit.owl", "patches"]).current_dir(&work).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("patches/d.kgcl: owlmake does not apply KGCL patches"), "{err}");
    assert_eq!(patches(&work.join("patches")).len(), 6);
    assert_eq!(
        std::fs::read(work.join("edit.owl")).unwrap(),
        std::fs::read(fixture.join("edit.owl")).unwrap(),
        "a refused folder changed the ontology"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `make-release-assets.py` — against a stand-in for GitHub's API, which records
/// what it is asked: an existing release and an existing asset are both replaced
/// under `--create --force`, and the file goes to the release's upload address.
#[test]
fn release_assets_are_uploaded_to_a_release() {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let mut asked: Vec<String> = Vec::new();
        for stream in listener.incoming().take(7) {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            let (mut length, mut token) = (0usize, String::new());
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                let header = header.trim();
                if header.is_empty() {
                    break;
                }
                let (name, value) = header.split_once(':').unwrap();
                match name.to_ascii_lowercase().as_str() {
                    "content-length" => length = value.trim().parse().unwrap(),
                    "authorization" => token = value.trim().to_string(),
                    _ => {}
                }
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).unwrap();
            let request = request.trim().trim_end_matches(" HTTP/1.1").to_string();
            assert_eq!(token, "token SECRET", "{request}");
            let answer = match request.as_str() {
                "GET /repos/org/repo/releases?per_page=100&page=1" => r#"[{"id": 7, "tag_name": "v1"}]"#.to_string(),
                "POST /repos/org/repo/releases" => r#"{"id": 8}"#.to_string(),
                "GET /repos/org/repo/releases/tags/v1" => format!(
                    r#"{{"id": 8, "upload_url": "http://127.0.0.1:{port}/upload/8/assets{{?name,label}}"}}"#
                ),
                "GET /repos/org/repo/releases/8/assets?per_page=100&page=1" => {
                    r#"[{"id": 3, "name": "x.owl", "size": 10, "download_count": 2}]"#.to_string()
                }
                "POST /upload/8/assets?name=x.owl&label=" => format!(r#"{{"name": "x.owl", "size": {length}}}"#),
                _ => String::new(),
            };
            asked.push(format!("{request} [{length}]"));
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            )
            .unwrap();
        }
        asked
    });

    let file = tmp("release-assets").join("x.owl");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "<rdf/>").unwrap();
    let out = bin()
        .args(["make-release-assets.py", "--api-url", &format!("http://127.0.0.1:{port}"), "-t", "SECRET", "-r", "org/repo", "--release", "v1", "-c", "-f"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let path = file.display();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("Existing assets:\nAsset: x.owl Size: 10 Downloads: 2\nUploading: {path}\nUploaded: x.owl 6 from {path}\n")
    );
    assert_eq!(
        server.join().unwrap(),
        [
            "GET /repos/org/repo/releases?per_page=100&page=1 [0]",
            "DELETE /repos/org/repo/releases/7 [0]",
            "POST /repos/org/repo/releases [72]",
            "GET /repos/org/repo/releases/tags/v1 [0]",
            "GET /repos/org/repo/releases/8/assets?per_page=100&page=1 [0]",
            "DELETE /repos/org/repo/releases/assets/3 [0]",
            "POST /upload/8/assets?name=x.owl&label= [6]",
        ]
    );
}

/// `reason --axiom-generators PropertyAssertion` asserts the entailed object
/// property assertions between individuals; with `--reasoner hermit` that
/// includes the inverse of an asserted assertion. Only a `SubClassOf` can be
/// annotated as inferred, so `--annotate-inferred-axioms true` refuses them. As
/// ROBOT 1.9.11 reasons over the same ontology.
#[test]
fn reason_property_assertion_generator() {
    let inp = tmp("pa.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://ex/>)\nOntology(\n\
         Declaration(ObjectProperty(:hasSubCohort))\nDeclaration(ObjectProperty(:isSubCohortOf))\n\
         Declaration(NamedIndividual(:twingene))\nDeclaration(NamedIndividual(:registry))\n\
         InverseObjectProperties(:hasSubCohort :isSubCohortOf)\n\
         ObjectPropertyAssertion(:isSubCohortOf :twingene :registry)\n)\n",
    )
    .unwrap();
    let out = tmp("pa-out.ofn");
    let status = bin()
        .args(["reason", "--reasoner", "hermit", "--axiom-generators", "PropertyAssertion"])
        .args(["--exclude-duplicate-axioms", "true"])
        .arg("-i").arg(&inp).arg("-o").arg(&out).args(["--format", "ofn"])
        .status()
        .unwrap();
    assert!(status.success(), "reason failed");
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(
        text.contains("ObjectPropertyAssertion(<http://ex/hasSubCohort> <http://ex/registry> <http://ex/twingene>)"),
        "the inverse assertion is asserted:\n{text}"
    );
    assert_eq!(
        text.matches("ObjectPropertyAssertion(").count(),
        2,
        "the asserted assertion is not duplicated:\n{text}"
    );

    let _ = std::fs::remove_file(&out);
    let run = bin()
        .args(["reason", "--reasoner", "hermit", "--axiom-generators", "PropertyAssertion"])
        .args(["--annotate-inferred-axioms", "true"])
        .arg("-i").arg(&inp).arg("-o").arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success() && stderr.contains("AXIOM TYPE ERROR"), "{stderr}");
    assert!(!out.exists());
}

/// `reason --reasoner hermit` on an inconsistent ontology fails with the
/// inconsistency error, as it does under the EL reasoner: never with a panic.
#[test]
fn reason_hermit_reports_inconsistency_as_an_error() {
    let inp = tmp("inconsistent.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://ex/>)\nOntology(\nDeclaration(Class(:A))\nDeclaration(NamedIndividual(:a))\n\
         SubClassOf(:A owl:Nothing)\nClassAssertion(:A :a)\n)\n",
    )
    .unwrap();
    let out = tmp("inconsistent-out.ofn");
    let output = bin()
        .args(["reason", "--reasoner", "hermit", "-i"]).arg(&inp).arg("-o").arg(&out)
        .output()
        .unwrap();
    assert!(!output.status.success(), "an inconsistent ontology fails reason");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("ontology is inconsistent"), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
}

/// `reason --properties` restricts the `PropertyAssertion` generator to the
/// named object properties, given as CURIEs of the ontology's own prefixes.
#[test]
fn reason_property_assertions_restricted_to_named_properties() {
    let inp = tmp("pa-props.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://ex/>)\nOntology(\n\
         Declaration(ObjectProperty(:hasSubCohort))\nDeclaration(ObjectProperty(:isSubCohortOf))\n\
         Declaration(ObjectProperty(:partOf))\n\
         Declaration(NamedIndividual(:a))\nDeclaration(NamedIndividual(:b))\nDeclaration(NamedIndividual(:c))\n\
         InverseObjectProperties(:hasSubCohort :isSubCohortOf)\n\
         TransitiveObjectProperty(:partOf)\n\
         ObjectPropertyAssertion(:isSubCohortOf :a :b)\n\
         ObjectPropertyAssertion(:partOf :a :b)\nObjectPropertyAssertion(:partOf :b :c)\n)\n",
    )
    .unwrap();
    let run = |properties: &str| {
        let out = tmp(&format!("pa-props-out-{}.ofn", properties.len()));
        let status = bin()
            .args(["reason", "--reasoner", "hermit", "--axiom-generators", "PropertyAssertion"])
            .args(["--exclude-duplicate-axioms", "true", "--properties", properties])
            .arg("-i").arg(&inp).arg("-o").arg(&out).args(["--format", "ofn"])
            .status()
            .unwrap();
        assert!(status.success(), "reason failed");
        std::fs::read_to_string(&out).unwrap()
    };
    let text = run(":hasSubCohort");
    assert!(
        text.contains("ObjectPropertyAssertion(<http://ex/hasSubCohort> <http://ex/b> <http://ex/a>)"),
        "the listed property's inverse assertion is asserted:\n{text}"
    );
    assert!(
        !text.contains("ObjectPropertyAssertion(<http://ex/partOf> <http://ex/a> <http://ex/c>)"),
        "the transitive closure of an unlisted property is not:\n{text}"
    );
    let text = run(":partOf,:hasSubCohort");
    assert!(
        text.contains("ObjectPropertyAssertion(<http://ex/partOf> <http://ex/a> <http://ex/c>)")
            && text.contains("ObjectPropertyAssertion(<http://ex/hasSubCohort> <http://ex/b> <http://ex/a>)"),
        "both listed properties' inferences are asserted:\n{text}"
    );
}

/// Where the `PropertyAssertion` generator has nothing to ask, because the reasoner infers
/// no assertion of a property, `reason` says so and names the reasoners that do. The
/// structural reasoner's assertions are of object and of data properties, `--properties`
/// chooses among both, and neither kind can be annotated as inferred.
#[test]
fn reason_says_which_reasoners_infer_property_assertions() {
    let values = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/property-assertions/values.ofn");
    let out = tmp("pa-reasoners-out.ofn");
    let reason = |reasoner: &str, args: &[&str]| {
        let _ = std::fs::remove_file(&out);
        bin()
            .args(["reason", "--reasoner", reasoner, "--axiom-generators", "PropertyAssertion", "-i"])
            .arg(&values)
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap()
    };
    let warning = "infers no property assertion";
    for (reasoner, infers) in [("elk", false), ("emr", false), ("structural", true), ("whelk", true)] {
        let run = reason(reasoner, &[]);
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{reasoner}: {stderr}");
        assert_eq!(stderr.contains(warning), !infers, "{reasoner}: {stderr}");
    }

    let new = ["--create-new-ontology", "true", "--properties"];
    for (property, only) in [("below", "DataPropertyAssertion("), ("r", "ObjectPropertyAssertion(")] {
        let run = reason("structural", &[&new[..], &[&format!("http://example.org/{property}")]].concat());
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        let assertions: Vec<&str> = text.lines().filter(|l| l.contains("PropertyAssertion(")).collect();
        let of_it = format!("{only}<http://example.org/{property}> ");
        assert!(!assertions.is_empty() && assertions.iter().all(|l| l.starts_with(&of_it)), "{property}: {text}");
    }

    let run = reason("structural", &["--annotate-inferred-axioms", "true"]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success() && stderr.contains("AXIOM TYPE ERROR"), "{stderr}");
    assert!(!out.exists());
}

/// `owltools … --list-cycles -f`: the asserted graph's cycles are listed and
/// counted, and a count above zero fails the command. `A ⊑ B ⊑ part_of some A`
/// puts A, B and the restriction in one cycle — three for each of A and B.
#[test]
fn owltools_list_cycles_counts_and_fails_on_a_cycle() {
    let cyclic = tmp("cycles.ofn");
    std::fs::write(
        &cyclic,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/o>\n\
         Declaration(Class(:A))\n\
         Declaration(Class(:B))\n\
         Declaration(ObjectProperty(:part_of))\n\
         SubClassOf(:A :B)\n\
         SubClassOf(:B ObjectSomeValuesFrom(:part_of :A))\n\
         )\n",
    )
    .unwrap();
    let out = bin().args(["owltools", cyclic.to_str().unwrap(), "--list-cycles", "-f"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "a cycle must fail the check:\n{text}");
    assert!(text.ends_with("Number of cycles: 6\n"), "{text}");
    assert!(
        text.contains("http://x.org/B in-cycle-with http://x.org/A // via [http://x.org/part_of some]"),
        "{text}"
    );

    // Without `-f` the same cycles are listed, and the command succeeds.
    let out = bin().args(["owltools", cyclic.to_str().unwrap(), "--list-cycles"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));

    // An acyclic graph has none.
    let acyclic = tmp("nocycles.ofn");
    std::fs::write(
        &acyclic,
        "Prefix(:=<http://x.org/>)\n\
         Ontology(<http://x.org/o>\n\
         SubClassOf(:A :B)\n\
         SubClassOf(:B ObjectSomeValuesFrom(:part_of :C))\n\
         EquivalentClasses(:C ObjectIntersectionOf(:A ObjectSomeValuesFrom(:part_of :B)))\n\
         )\n",
    )
    .unwrap();
    let out = bin().args(["owltools", acyclic.to_str().unwrap(), "--list-cycles", "-f"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "Number of cycles: 0\n");
    assert_eq!(out.status.code(), Some(0));
}

/// `report` warns on the console about a rule whose query does not PROJECT
/// `?entity`, `?property` or `?value`, a line per variable, whether or not it
/// matched anything, ahead of the summary. A projected variable left unbound is
/// not a defect: the bundled "missing X" rules bind `?value` only inside
/// `FILTER NOT EXISTS` or an `OPTIONAL … !bound`, and their rows are reported
/// with an empty Value and no warning.
#[test]
fn report_warns_only_for_variables_a_query_does_not_project() {
    let dir = tmp("report-vars");
    std::fs::create_dir_all(&dir).unwrap();
    let ont = dir.join("test.obo");
    std::fs::write(
        &ont,
        "format-version: 1.4\nontology: ex\n\n\
         [Term]\nid: EX:0000001\nname: root thing\n\n\
         [Term]\nid: EX:0000002\nname: thing A\nis_a: EX:0000001 ! root thing\n",
    )
    .unwrap();
    let no_value = dir.join("no_value.sparql");
    std::fs::write(
        &no_value,
        "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
         SELECT DISTINCT ?entity ?property WHERE { VALUES ?property { rdfs:label } ?entity ?property ?x }\n",
    )
    .unwrap();
    let never = dir.join("never.sparql");
    std::fs::write(&never, "SELECT ?entity WHERE { ?entity <http://example.org/nothing> ?o }\n").unwrap();

    // The default profile: four of its rules match rows with an unbound `?value`.
    let tsv = dir.join("default.tsv");
    let out = bin().args(["report", "-i"]).arg(&ont).arg("-o").arg(&tsv).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("query is missing"), "{stdout}");
    let rows = std::fs::read_to_string(&tsv).unwrap();
    assert!(rows.contains("WARN\tmissing_definition\tobo:EX_0000001\tIAO:0000115\t\n"), "{rows}");

    let profile = dir.join("profile.txt");
    std::fs::write(
        &profile,
        format!("WARN\tfile:{}\nINFO\tfile:{}\n", no_value.display(), never.display()),
    )
    .unwrap();
    let out = bin()
        .args(["report", "-i"])
        .arg(&ont)
        .arg("--profile")
        .arg(&profile)
        .arg("-o")
        .arg(dir.join("custom.tsv"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
    // …and a rule that matched nothing is told all the same.
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "WARN: 'no_value' query is missing ?value variable\n\
         WARN: 'never' query is missing ?property variable\n\
         WARN: 'never' query is missing ?value variable\n\
         Violations: 4\n\
         -----------------\n\
         ERROR:      0\n\
         WARN:       4\n\
         INFO:       0\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether `line` is a console log line: `YYYY-MM-DD HH:MM:SS,mmm ` and then `rest`.
fn is_log_line(line: &str, rest: &str) -> bool {
    let Some((stamp, tail)) = line.split_at_checked(24) else { return false };
    let shape = stamp.bytes().zip("0000-00-00 00:00:00,000 ".bytes()).all(|(b, s)| match s {
        b'0' => b.is_ascii_digit(),
        _ => b == s,
    });
    shape && tail == rest
}

/// A report that fails logs it on the console, after the rows it prints, and
/// says nothing on stderr; the run exits 1. The report file is written all the
/// same.
#[test]
fn report_logs_its_failure_on_the_console() {
    let dir = tmp("report-fail");
    std::fs::create_dir_all(&dir).unwrap();
    let ont = dir.join("test.obo");
    // No description, license or title: three ERROR violations under the default
    // profile.
    std::fs::write(&ont, "format-version: 1.4\nontology: ex\n\n[Term]\nid: EX:0000001\nname: root thing\n")
        .unwrap();
    let failed = "ERROR org.obolibrary.robot.ReportCommand - Report failed!";

    let out = bin().args(["report", "-i"]).arg(&ont).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(lines.contains(&"ERROR:      3"), "{stdout}");
    assert!(lines[lines.len() - 2].starts_with("INFO\tmissing_superclass\t"), "{stdout}");
    assert!(is_log_line(lines[lines.len() - 1], failed), "{stdout}");

    let tsv = dir.join("report.tsv");
    let out = bin().args(["report", "-i"]).arg(&ont).arg("-o").arg(&tsv).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(is_log_line(stdout.lines().last().unwrap(), failed), "{stdout}");
    assert!(std::fs::read_to_string(&tsv).unwrap().contains("ERROR\tmissing_ontology_title\t"));

    // Below the threshold nothing is logged and the run succeeds.
    let out = bin().args(["report", "-i"]).arg(&ont).args(["--fail-on", "none"]).output().unwrap();
    assert!(out.status.success());
    assert!(!String::from_utf8_lossy(&out.stdout).contains("Report failed!"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A row that binds no `?property` is a violation with no statement: it counts,
/// and has no row in the table, printed or written. YAML and JSON give its
/// subject alone.
#[test]
fn report_counts_a_violation_without_a_property_and_lists_no_statement() {
    let dir = tmp("report-noprop");
    std::fs::create_dir_all(&dir).unwrap();
    let ont = dir.join("test.obo");
    std::fs::write(&ont, "format-version: 1.4\nontology: ex\n\n[Term]\nid: EX:0000001\nname: root thing\n")
        .unwrap();
    let query = dir.join("noprop.rq");
    std::fs::write(
        &query,
        "PREFIX owl: <http://www.w3.org/2002/07/owl#>\n\
         SELECT ?entity ?value WHERE { ?entity a owl:Class . BIND(\"x\" AS ?value) }\n",
    )
    .unwrap();
    let profile = dir.join("profile.txt");
    std::fs::write(&profile, format!("WARN\tfile:{}\n", query.display())).unwrap();
    let report = |out: Option<&str>| {
        let mut cmd = bin();
        cmd.args(["report", "-i"]).arg(&ont).arg("--profile").arg(&profile);
        if let Some(name) = out {
            cmd.arg("-o").arg(dir.join(name));
        }
        let run = cmd.output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        String::from_utf8_lossy(&run.stdout).into_owned()
    };

    assert_eq!(
        report(None),
        "WARN: 'noprop' query is missing ?property variable\n\
         Violations: 1\n\
         -----------------\n\
         ERROR:      0\n\
         WARN:       1\n\
         INFO:       0\n\
         \n\
         First 0 violations:\n"
    );
    report(Some("r.tsv"));
    assert_eq!(std::fs::read_to_string(dir.join("r.tsv")).unwrap(), "Level\tRule Name\tSubject\tProperty\tValue\n");
    report(Some("r.yaml"));
    assert_eq!(
        std::fs::read_to_string(dir.join("r.yaml")).unwrap(),
        "- level: 'WARN'\n  violations:\n  - noprop:\n    - subject: \"obo:EX_0000001\"\n"
    );
    report(Some("r.json"));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("r.json")).unwrap()).unwrap();
    assert_eq!(json[0]["violations"][0]["noprop"], serde_json::json!([{ "subject": "obo:EX_0000001" }]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A quote in a literal value stands behind a backslash in a report's tables and
/// in the rows it prints, before the table's own quoting doubles it; a line
/// break and a backslash stand as they are, and so does a quote in the label of
/// an entity. As ROBOT 1.9.10 writes each (`scripts/gen_report_quotes_fixture.sh`).
#[test]
fn a_report_escapes_the_quotes_of_a_literal_value() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/report-quotes");
    let expected = |name: &str| std::fs::read_to_string(fixture.join(name)).unwrap();
    let report = |args: &[&str], out: Option<&std::path::Path>| {
        let mut cmd = bin();
        cmd.args(["report", "-i", "quotes.ofn", "--profile", "profile.txt", "--fail-on", "none"]).args(args);
        if let Some(out) = out {
            cmd.arg("-o").arg(out);
        }
        let run = cmd.current_dir(&fixture).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        String::from_utf8(run.stdout).unwrap()
    };
    for (name, args) in [("labels.tsv", &["--labels", "true"][..]), ("curies.csv", &[]), ("curies.html", &[])] {
        let out = tmp(name);
        report(args, Some(&out));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected(name), "{name}");
        let _ = std::fs::remove_file(&out);
    }
    assert_eq!(report(&[], None), expected("printed.txt"));
}

/// What a rule's query binds is an entity when its text names an IRI, whatever kind
/// of term it is: the literals `"GO:0008150"`, `"MF"` and `" https://a.org/lead"`
/// are entities, called by label or CURIE and linked in HTML, and a subject that
/// names none is "blank node". An entity with several labels, here or in an
/// import, has the one the ontologies hold first. YAML and JSON give a statement
/// when its value is an entity, and list every level the profile has a rule at. As
/// ROBOT 1.9.10 writes each file (`scripts/gen_report_names_fixture.sh`).
#[test]
fn a_report_names_the_entities_its_rules_find() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/report-names");
    let expected = |name: &str| std::fs::read_to_string(fixture.join(name)).unwrap();
    let report = |profile: &str, labels: &str, format: &str, print: &str| {
        let out = tmp(&format!("report-names.{profile}.{labels}.{format}"));
        let run = bin()
            .current_dir(&fixture)
            .args(["__emulate-robot-version=1.9.10", "--catalog", "catalog-v001.xml", "report", "-i", "names.ofn"])
            .args(["--fail-on", "none", "--profile", &format!("{profile}.txt"), "--print", print])
            .args(["--labels", if labels == "labels" { "true" } else { "false" }, "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        (written, String::from_utf8(run.stdout).unwrap())
    };
    for (profile, formats) in [("entities", &["tsv", "html", "yaml", "json"][..]), ("anything", &["tsv", "html"])] {
        for labels in ["labels", "curies"] {
            for format in formats {
                let name = format!("{profile}.{labels}.{format}");
                assert_eq!(report(profile, labels, format, "0").0, expected(&name), "{name}");
            }
        }
    }
    assert_eq!(report("entities", "curies", "html", "7").1, expected("printed.txt"));
}

/// RDF/XML is written with the prefixes its source binds: `dc:` stands for the
/// namespace the source gives it, and the elements and attributes of the layout are
/// named by the longest prefix, and the last of those of one length, that the source
/// has for theirs. The documents are ROBOT's.
#[test]
fn rdfxml_is_written_with_the_prefixes_of_its_source() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/source-prefixes");
    let mut sources: Vec<String> = std::fs::read_dir(&fixture)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !name.ends_with(".out.owl"))
        .collect();
    sources.sort();
    assert!(!sources.is_empty());
    let mut differ = Vec::new();
    for source in sources {
        let expected = fixture.join(&source).with_extension("out.owl");
        let out = tmp(&format!("source-prefixes.{source}.owl"));
        let run = bin()
            .args(["__emulate-robot-version=1.9.10", "convert", "-i"])
            .arg(fixture.join(&source))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{source}: {}", String::from_utf8_lossy(&run.stderr));
        if std::fs::read_to_string(&out).unwrap() != std::fs::read_to_string(&expected).unwrap() {
            differ.push(source);
        }
        let _ = std::fs::remove_file(&out);
    }
    assert!(differ.is_empty(), "written otherwise than ROBOT writes them: {differ:?}");
}

/// RDF/XML may call `owl:Ontology` plain `Ontology` and `rdf:RDF` by another prefix, and is
/// not OWL/XML for that. Each of these is written back as it is, as ROBOT 1.9.11 does.
#[test]
fn rdfxml_that_names_rdf_by_another_prefix_is_read_as_rdfxml() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/source-prefixes");
    for source in ["own-names-no-iri.out.owl", "own-names.out.owl"] {
        let out = tmp(&format!("read-back.{source}"));
        let run = bin().args(["convert", "-i"]).arg(fixture.join(source)).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{source}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), std::fs::read_to_string(fixture.join(source)).unwrap());
        let _ = std::fs::remove_file(&out);
    }
}

/// What an ontology says of `owl:Thing` is in the graph a query reads, whether the
/// document declares the class or not, and so is in what an update writes. The rows and
/// the lines are ROBOT's.
#[test]
fn what_is_said_of_owl_thing_is_in_the_graph_a_query_reads() {
    let dir = tmp("said-of-thing");
    std::fs::create_dir_all(&dir).unwrap();
    let query = "SELECT ?o WHERE { <http://www.w3.org/2002/07/owl#Thing> <http://e.org/p> ?o } ORDER BY ?o";
    std::fs::write(dir.join("said.rq"), query).unwrap();
    let update = "PREFIX owl: <http://www.w3.org/2002/07/owl#> INSERT { ?x a owl:Class } WHERE { ?x a owl:Class }";
    std::fs::write(dir.join("nothing.ru"), update).unwrap();
    for declared in ["", "Declaration(Class(owl:Thing))\n"] {
        std::fs::write(
            dir.join("o.ofn"),
            format!(
                "Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\nOntology(<http://e.org/o>\n{declared}\
                 Declaration(Class(<http://e.org/A>))\nDeclaration(AnnotationProperty(<http://e.org/p>))\n\
                 AnnotationAssertion(<http://e.org/p> owl:Thing \"plain\")\n\
                 AnnotationAssertion(Annotation(<http://e.org/p> \"of it\") <http://e.org/p> owl:Thing \"with\")\n)\n"
            ),
        )
        .unwrap();
        let ran = bin().current_dir(&dir).args(["query", "-i", "o.ofn", "-q", "said.rq", "said.csv"]).output().unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        assert_eq!(std::fs::read_to_string(dir.join("said.csv")).unwrap().replace('\r', ""), "o\nplain\nwith\n");
        let written = written_in(&dir, &["query", "-i", "o.ofn", "--update", "nothing.ru"], "said-of-thing.ofn").unwrap();
        for line in [
            "AnnotationAssertion(<http://e.org/p> owl:Thing \"plain\")",
            "AnnotationAssertion(Annotation(<http://e.org/p> \"of it\") <http://e.org/p> owl:Thing \"with\")",
        ] {
            assert!(written.lines().any(|l| l == line), "no `{line}` in what the update writes:\n{written}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// An ontology may bind `xml` or `xmlns` to a namespace of its own, and RDF/XML is
/// written with that binding. What is written is then no XML, so reading it back fails
/// and names the declaration. ROBOT refuses the same three files.
#[test]
fn rdfxml_that_declares_what_xml_keeps_for_itself_is_refused() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/source-prefixes");
    for (file, named) in [
        ("own-xml-name.out.owl", "xmlns:xml=\"https://www.w3.org/TR/xml#\""),
        ("own-xml-name-and-xml.out.owl", "xmlns:x=\"http://www.w3.org/XML/1998/namespace\""),
        ("own-xmlns-name.out.owl", "xmlns:xmlns=\"http://ex.org/n#\""),
    ] {
        let said = written_in(&fixture, &["convert", "-i", file], "refused-names.ofn").unwrap_err();
        assert!(said.contains(named), "{file}: the refusal does not name `{named}`: {said}");
    }
}

/// The text of the document `args` have the command write, run in `dir`.
fn written_in(dir: &std::path::Path, args: &[&str], name: &str) -> Result<String, String> {
    let out = tmp(name);
    let run = bin().current_dir(dir).arg("__emulate-robot-version=1.9.10").args(args).arg("-o").arg(&out).output().unwrap();
    let text = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    match run.status.success() {
        true => Ok(text),
        false => Err(String::from_utf8_lossy(&run.stderr).into_owned()),
    }
}

/// A literal that bounds a datatype and is not in quotes is of that datatype, in a
/// document of Manchester syntax and in a template's cell: `xsd:long[>= 5]` is
/// `"5"^^xsd:long`. Elsewhere it is an integer, a float, a decimal or a boolean. A cell
/// may name a datatype of the syntax by its IRI in angle brackets, and no other.
/// The documents are ROBOT's.
#[test]
fn a_bare_literal_is_of_the_datatype_it_bounds() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/manchester-read");
    let expected = |name: &str| std::fs::read_to_string(fixture.join(name)).unwrap();
    assert_eq!(written_in(&fixture, &["convert", "-i", "facets.omn"], "facets.ofn").unwrap(), expected("facets.out.ofn"));
    let template = ["--prefix", "e: http://e.org/", "template", "-i", "properties.ofn", "-t", "cells.csv"];
    assert_eq!(written_in(&fixture, &template, "cells.ofn").unwrap(), expected("cells.out.ofn"));
    let refused = template.map(|arg| if arg == "cells.csv" { "refused-cell.csv" } else { arg });
    assert!(written_in(&fixture, &refused, "refused-cell.ofn").is_err());
}

/// `Thing` and `Nothing` standing alone are the classes of OWL where a class stands, in
/// a document of Manchester syntax, and names of its default prefix anywhere else: an
/// individual, an annotation property, the value of an annotation. The document is
/// ROBOT's.
#[test]
fn thing_and_nothing_are_the_classes_of_owl_where_a_class_stands() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/manchester-read");
    let written = written_in(&fixture, &["convert", "-i", "bare-classes.omn"], "bare-classes.ofn").unwrap();
    assert_eq!(written, std::fs::read_to_string(fixture.join("bare-classes.out.ofn")).unwrap());
}

/// A document of Manchester syntax has a frame for every name it uses as a class, a
/// property, an individual or a datatype, or imports an ontology that declares it,
/// and is refused by the name that has none. `read.txt` says which ROBOT reads.
#[test]
fn a_manchester_document_declares_the_names_it_uses() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/manchester-read/names");
    let says = [
        ("annotation-property", "line 17: `skos:note` is used as an annotation property, and has no `AnnotationProperty:` frame"),
        ("bare-individual", "`Thing` names no class here, and the document declares no default prefix"),
        ("class", "line 17: `e:B` is used as a class, and has no `Class:` frame"),
        ("data-property", "line 17: `e:r` is used as a data property, and has no `DataProperty:` frame"),
        ("datatype", "line 17: `e:u` is used as a datatype, and has no `Datatype:` frame"),
        ("import-without", "line 18: `e:C` is used as a class, and has no `Class:` frame"),
        ("individual", "line 17: `e:j` is used as an individual, and has no `Individual:` frame"),
        ("object-property", "line 17: `e:r` is used as an object property, and has no `ObjectProperty:` frame"),
        ("other-kind", "line 17: `e:p` is used as a class, and has no `Class:` frame"),
        ("rule", "line 17: `e:B` is used as a class, and has no `Class:` frame"),
    ];
    let read = std::fs::read_to_string(fixture.join("read.txt")).unwrap();
    assert_eq!(read.lines().count(), says.len() + 4);
    for line in read.lines() {
        let (name, robot) = line.split_once(' ').unwrap();
        let converted = written_in(&fixture, &["convert", "-i", &format!("{name}.omn")], &format!("names.{name}.ofn"));
        match (robot, converted) {
            ("read", Ok(document)) => assert!(document.contains("Ontology(<http://e.org/o>"), "{name}: {document}"),
            ("refused", Err(said)) => {
                let (_, why) = says.iter().find(|(document, _)| *document == name).unwrap();
                assert!(said.contains(why), "{name}: {said}");
            }
            (_, converted) => panic!("{name}: ROBOT: {robot}, owlmake: {converted:?}"),
        }
    }
}

/// A quote in a label is escaped in YAML and in JSON, so that either reads back as
/// the label.
#[test]
fn a_report_reads_back_a_label_with_quotes() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/report-quotes");
    for format in ["yaml", "json"] {
        let out = tmp(&format!("report-quoted-label.{format}"));
        let run = bin()
            .current_dir(&fixture)
            .args(["report", "-i", "quotes.ofn", "--profile", "profile.txt", "--fail-on", "none"])
            .args(["--labels", "true", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        // JSON is YAML.
        let report: serde_yaml::Value = serde_yaml::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        let violations = report[0]["violations"][0]["file:annotations"].as_sequence().unwrap();
        assert_eq!(violations[0]["subject"].as_str(), Some("one \"quoted\" label"), "{format}");
        let stated = violations.iter().find(|v| v.get("values").is_some()).unwrap();
        assert_eq!(stated["property"].as_str(), Some("a \"quoted\" property"), "{format}");
        assert_eq!(stated["values"][0].as_str(), Some("one \"quoted\" label"), "{format}");
        let _ = std::fs::remove_file(&out);
    }
}

/// A query that does not project `?entity` is warned about like any other
/// missing variable. It stops the report only when one of its rows comes back,
/// as such a row names nothing to report.
#[test]
fn report_fails_on_a_row_without_an_entity() {
    let dir = tmp("report-noentity");
    std::fs::create_dir_all(&dir).unwrap();
    let ont = dir.join("test.obo");
    std::fs::write(&ont, "format-version: 1.4\nontology: ex\n\n[Term]\nid: EX:0000001\nname: root thing\n")
        .unwrap();
    let report = |name: &str, pattern: &str| {
        let query = dir.join(format!("{name}.rq"));
        std::fs::write(
            &query,
            format!("PREFIX owl: <http://www.w3.org/2002/07/owl#>\nSELECT ?thing WHERE {{ ?thing a {pattern} }}\n"),
        )
        .unwrap();
        let profile = dir.join(format!("{name}.txt"));
        std::fs::write(&profile, format!("WARN\tfile:{}\n", query.display())).unwrap();
        bin().args(["report", "-i"]).arg(&ont).arg("--profile").arg(&profile).output().unwrap()
    };

    let out = report("nothing", "owl:Nothing");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "WARN: 'nothing' query is missing ?entity variable\n\
         WARN: 'nothing' query is missing ?property variable\n\
         WARN: 'nothing' query is missing ?value variable\n\
         No violations found.\n\
         \n\
         First 0 violations:\n"
    );

    let out = report("classes", "owl:Class");
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("MISSING ENTITY BINDING query 'classes' must include an '?entity'"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A source in `tests/fixtures/robot-1.9.11/`, where each sits beside what ROBOT
/// 1.9.11 writes from it.
fn robot_fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/robot-1.9.11").join(name)
}

/// `om convert` a fixture with `args`, to a file named `out` (whose extension
/// picks the format); the text written.
fn convert_fixture(src: &str, out: &str, args: &[&str]) -> String {
    let path = tmp(out);
    let run = bin().args(["convert", "-i"]).arg(robot_fixture(src)).args(args).arg("-o").arg(&path).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    text
}

/// `om owltools` over a fixture, writing a file named `out`; the text written.
fn owltools_fixture(src: &str, out: &str) -> String {
    let path = tmp(&format!("owltools-{out}"));
    let run = bin().arg("owltools").arg(robot_fixture(src)).arg("-o").arg(&path).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    text
}

fn fixture_text(name: &str) -> String {
    std::fs::read_to_string(robot_fixture(name)).unwrap()
}

/// In RDF/XML the element of an individual, named or anonymous, is named after the last
/// of its types that may name one: a class of OWL's own such as `owl:Thing`, or
/// `rdfs:Datatype`, and not `rdf:Statement`, `rdfs:Resource` or `xsd:string`. The
/// expected files are ROBOT 1.9.11's and that of OWLTools (OWL API 4.5.6).
#[test]
fn an_individuals_element_is_the_last_of_its_types_that_names_one() {
    assert_eq!(convert_fixture("element-types.ofn", "element-types.owl", &[]), fixture_text("element-types.robot.owl"));
    assert_eq!(owltools_fixture("element-types.ofn", "element-types.owl"), fixture_text("element-types.owltools.owl"));
}

/// The block of an entity types every entity its axioms name that the document declares
/// nowhere, and where one of those has the entity's own IRI, the block is of that type
/// too: a property that is asserted of itself is an `owl:DatatypeProperty` with
/// `owl:NamedIndividual` inside, and one that annotates itself an
/// `owl:AnnotationProperty`. The expected files are ROBOT 1.9.11's and that of OWLTools,
/// which gives no type to a property an axiom is annotated with.
#[test]
fn a_property_that_describes_itself_is_typed_as_one_where_it_does() {
    assert_eq!(convert_fixture("self-described.ofn", "self-described.owl", &[]), fixture_text("self-described.robot.owl"));
    assert_eq!(owltools_fixture("self-described.ofn", "self-described.owl"), fixture_text("self-described.owltools.owl"));
}

/// Of an address that is two kinds of thing, each has a block, and what follows a block
/// is what is stated of that kind: the annotations of its declaration and of its other
/// axioms, and the blocks of the entities it is equivalent to or the same as. The
/// expected files are ROBOT 1.9.11's and that of OWLTools.
#[test]
fn what_follows_a_block_is_stated_of_the_kind_the_block_is_for() {
    for name in ["punned-blocks", "punned-chains"] {
        let source = format!("{name}.ofn");
        for extension in ["owl", "ttl"] {
            let written = convert_fixture(&source, &format!("{name}.{extension}"), &[]);
            assert_eq!(written, fixture_text(&format!("{name}.robot.{extension}")), "{name}.{extension}");
        }
    }
    assert_eq!(owltools_fixture("punned-blocks.ofn", "punned-blocks.owl"), fixture_text("punned-blocks.owltools.owl"));
}

/// The type of an entity that an axiom of its own address names, as in
/// `SubClassOf(Annotation(ex:p "a") ex:p ex:D)`, stands in the block where that axiom is:
/// ahead of its statement, or after it where only the axiom's annotations name the
/// entity. The expected files are ROBOT 1.9.11's and that of OWLTools.
#[test]
fn a_blocks_other_types_stand_where_its_axioms_name_them() {
    for extension in ["owl", "ttl"] {
        let written = convert_fixture("punned-types.ofn", &format!("punned-types.{extension}"), &[]);
        assert_eq!(written, fixture_text(&format!("punned-types.robot.{extension}")), "{extension}");
    }
    assert_eq!(owltools_fixture("punned-types.ofn", "punned-types.owl"), fixture_text("punned-types.owltools.owl"));
}

/// A string stated both untyped and as an `xsd:string` in one set is one string: one
/// value of a list, one operand, one facet, one atom, one annotation. It is typed as
/// the first of the two is, which puts it before or after a number.
#[test]
fn a_string_stated_typed_and_untyped_in_one_set_is_written_once() {
    for extension in ["ofn", "owl", "omn", "ttl"] {
        let written = convert_fixture("twice-typed.ofn", &format!("twice-typed.{extension}"), &[]);
        assert_eq!(written, fixture_text(&format!("twice-typed.robot.{extension}")), "{extension}");
    }
}

/// An element in the document's default namespace is written with no prefix. In the RDFS
/// and the OWL vocabularies, whose own IRI gives that namespace, those are the names the
/// layout itself is made of, `<domain>` and `<Class>`. Either reads back as the ontology
/// it was written from. The expected files are ROBOT 1.9.11's.
#[test]
fn a_vocabularys_own_elements_have_no_prefix() {
    for name in ["vocabulary-rdfs", "vocabulary-owl"] {
        let ttl = format!("{name}.ttl");
        let written = format!("{name}.robot.owl");
        assert_eq!(convert_fixture(&ttl, &format!("{name}.owl"), &[]), fixture_text(&written), "{name}");
        assert_eq!(
            convert_fixture(&written, &format!("{name}-again.ofn"), &[]),
            convert_fixture(&ttl, &format!("{name}.ofn"), &[]),
            "{name}"
        );
    }
}

/// RDF's own names keep their prefix where RDF's is the default namespace, since an
/// attribute with no prefix is in no namespace: the copy of such a document says of its
/// ontology and its classes what the document does.
#[test]
fn a_document_whose_default_namespace_is_rdfs_own_is_mirrored_whole() {
    let dir = tmp("mirror-rdf-default");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("in.owl");
    std::fs::write(
        &source,
        r#"<?xml version="1.0"?>
<rdf:RDF xmlns="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:owl="http://www.w3.org/2002/07/owl#">
    <owl:Ontology rdf:about="http://example.org/m"/>
    <owl:Class rdf:about="http://example.org/A"/>
</rdf:RDF>
"#,
    )
    .unwrap();
    let out = dir.join("mirror");
    let run = bin().args(["mirror", "-i"]).arg(&source).arg("-d").arg(&out).arg("-o").arg(dir.join("c.xml")).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let copy = std::fs::read_to_string(out.join("example.org/m")).unwrap();
    assert!(copy.contains(r#"<rdf:RDF xmlns="http://www.w3.org/1999/02/22-rdf-syntax-ns#""#), "{copy}");
    assert!(copy.contains(r#"<owl:Ontology rdf:about="http://example.org/m"/>"#), "{copy}");
    assert!(copy.contains(r#"<owl:Class rdf:about="http://example.org/A"/>"#), "{copy}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A SWRL rule may have nothing in its body, which says its head always holds, or
/// nothing in its head, which says its body never does: a side that is the empty list,
/// and one the document leaves out. Each is read, and an RDF format writes such a side
/// as `rdf:nil`. The expected files are ROBOT 1.9.11's.
#[test]
fn a_rule_with_nothing_on_one_side_is_kept() {
    for ext in ["ofn", "owl", "ttl"] {
        let expected = fixture_text(&format!("swrl-empty-side.robot.{ext}"));
        assert_eq!(convert_fixture("swrl-empty-side.ttl", &format!("swrl-empty-side.{ext}"), &[]), expected, "{ext}");
    }
    let read_back = convert_fixture("swrl-empty-side.robot.owl", "swrl-empty-side-again.ofn", &[]);
    assert_eq!(read_back.matches("DLSafeRule(").count(), 5, "{read_back}");
    // Every statement of the rules is read, so `--strict` has none to refuse.
    let strict = convert_fixture("swrl-empty-side.ttl", "swrl-empty-side-strict.ofn", &["--strict"]);
    assert_eq!(strict.matches("DLSafeRule(").count(), 5, "{strict}");
}

/// A SWRL rule may have an IRI. In RDF/XML what follows the statement that says it is a
/// rule is read as the rule, its body and head among it, and what stands above is said of
/// the IRI. In Turtle the rule has nothing on either side, and its body, its head and its
/// atoms are annotations of what states them. What is said of an atom that no rule says of
/// it is an annotation too. The expected files are ROBOT 1.9.11's.
#[test]
fn a_rule_with_an_iri_is_read() {
    for (src, name) in [("swrl-named-rule.ttl", "swrl-named-rule"), ("swrl-named-rule-xml.owl", "swrl-named-rule-xml")] {
        for ext in ["ofn", "owl"] {
            let expected = fixture_text(&format!("{name}.robot.{ext}"));
            assert_eq!(convert_fixture(src, &format!("{name}.made.{ext}"), &[]), expected, "{src} to {ext}");
        }
    }
}

/// An atom of a rule may have an IRI and be described more than a rule needs, a list of
/// atoms may be a side of two rules or lack its end, a variable may lack a type, and a
/// built-in may have no arguments. The expected files are ROBOT 1.9.11's.
#[test]
fn the_atoms_of_a_rule_are_read_however_the_document_states_them() {
    for ext in ["ofn", "owl", "ttl"] {
        let expected = fixture_text(&format!("swrl-atoms.robot.{ext}"));
        assert_eq!(convert_fixture("swrl-atoms.ttl", &format!("swrl-atoms.made.{ext}"), &[]), expected, "{ext}");
    }
}

/// A document with a rule whose head or body has a member that is no atom, or an atom
/// that lacks a part, is refused by the member and what it lacks, and nothing is written.
/// The head is read first.
#[test]
fn a_rule_with_a_member_that_is_no_atom_is_refused() {
    let good = "[ a swrl:ClassAtom ; swrl:classPredicate ex:A ; swrl:argument1 <urn:x> ]";
    let cases = [
        ("ex:nothing", good, "http://example.org/nothing"),
        ("ex:in-the-body", "ex:in-the-head", "http://example.org/in-the-head"),
        ("\"text\"", good, "\"text\" is a literal"),
        ("[ swrl:classPredicate ex:A ; swrl:argument1 <urn:x> ]", good, "an unnamed node"),
        ("_:lost", good, "_:lost"),
        ("[ a swrl:ClassAtom ; swrl:argument1 <urn:x> ]", good, "an unnamed node has no swrl:classPredicate, or only a literal"),
        ("[ a swrl:DatavaluedPropertyAtom ; swrl:propertyPredicate ex:d ; swrl:argument1 <urn:x> ]", good, "an unnamed node has no swrl:argument2"),
        ("[ a swrl:BuiltinAtom ; swrl:builtin ex:add ]", good, "an unnamed node has no swrl:arguments, or only a literal"),
        ("_:atom", "_:atom", "_:atom is a member of more than one list"),
    ];
    for (i, (body, head, named)) in cases.iter().enumerate() {
        let (src, out) = (tmp(&format!("no-atom-{i}.ttl")), tmp(&format!("no-atom-{i}.ofn")));
        std::fs::write(
            &src,
            format!(
                "@prefix ex: <http://example.org/> .\n\
                 @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                 @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n\
                 @prefix swrl: <http://www.w3.org/2003/11/swrl#> .\n\
                 ex:o a owl:Ontology . ex:A a owl:Class . <urn:x> a swrl:Variable .\n\
                 _:atom a swrl:ClassAtom ; swrl:classPredicate ex:A ; swrl:argument1 <urn:x> .\n\
                 [] a swrl:Imp ; swrl:body ( {body} ) ; swrl:head ( {head} ) .\n"
            ),
        )
        .unwrap();
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success(), "{body}: {said}");
        assert!(said.contains(&format!("Don't know how to translate SWRL Atom: {named}\n")), "{body}: {said}");
        assert!(!out.exists(), "{body}");
        let _ = std::fs::remove_file(&src);
    }
}

/// An axiom that uses a node which does not say what class or data range it is, such as a
/// restriction of no property, is read with an entity of the reader's making in the node's
/// place, and a message names the entity. What such a node, or a restriction no axiom
/// uses, states by a literal annotates it. A restriction of a datatype has the facets
/// stated of its own node, and those members of its list that are facets. The expected
/// files are ROBOT 1.9.11's.
#[test]
fn an_axiom_that_uses_an_incomplete_node_is_kept() {
    for ext in ["ofn", "owl"] {
        let out = tmp(&format!("incomplete-nodes.{ext}"));
        let run =
            bin().args(["convert", "-i"]).arg(robot_fixture("incomplete-nodes.ttl")).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let said = String::from_utf8_lossy(&run.stdout);
        let expected = fixture_text(&format!("incomplete-nodes.robot.{ext}"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{ext}");
        for n in 1..=10 {
            let entity = format!("missing triples in input? http://org.semanticweb.owlapi/error#Error{n} for type");
            assert!(said.contains(&entity), "{entity}: {said}");
        }
        let _ = std::fs::remove_file(&out);
    }
}

/// A restriction of a datatype that has no facet is the datatype, wherever a statement
/// names its node.
#[test]
fn a_datatype_restricted_by_no_facet_is_the_datatype() {
    let src = tmp("no-facet.ttl");
    for of in ["", "; owl:withRestrictions ()", "; owl:withRestrictions ( [] 3 [ :facet 3 ] )"] {
        std::fs::write(
            &src,
            format!(
                "@prefix : <http://ex.org/#> .\n\
                 @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                 @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                 @prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n\
                 <http://ex.org/o> a owl:Ontology . :A a owl:Class . :d a owl:DatatypeProperty . :facet a owl:AnnotationProperty .\n\
                 :d rdfs:range _:n . :A rdfs:subClassOf [ a owl:Restriction ; owl:onProperty :d ; owl:someValuesFrom _:n ] .\n\
                 _:n a rdfs:Datatype ; owl:onDatatype xsd:integer {of} .\n"
            ),
        )
        .unwrap();
        let made = convert_fixture(src.to_str().unwrap(), "no-facet.ofn", &[]);
        assert!(made.contains("DataPropertyRange(<http://ex.org/#d> xsd:integer)"), "{of}: {made}");
        assert!(made.contains("DataSomeValuesFrom(<http://ex.org/#d> xsd:integer)"), "{of}: {made}");
    }
    let _ = std::fs::remove_file(&src);
}

/// A node that annotates an annotation is read as such whether it is typed
/// `owl:Annotation` or `owl:Axiom`, and an axiom node whichever words name its parts and
/// whatever class it is an individual of too. A node typed `rdf:Statement` alone is an
/// individual, with what it says of itself. The expected files are ROBOT 1.9.11's.
#[test]
fn an_annotation_is_read_whatever_types_its_node() {
    for ext in ["ofn", "owl"] {
        let src = robot_fixture("annotation-blocks.ttl");
        let made = convert_fixture(src.to_str().unwrap(), &format!("annotation-blocks.{ext}"), &[]);
        assert_eq!(made, fixture_text(&format!("annotation-blocks.robot.{ext}")), "{ext}");
    }
}

/// The annotations of an annotation nest to any depth, whatever the nodes are called.
#[test]
fn an_annotation_nests_whatever_its_node_is_called() {
    let src = tmp("nested-blocks.ttl");
    for node in ["b", "e", "i", "s"] {
        std::fs::write(
            &src,
            format!(
                "@prefix ex: <http://example.org/> .\n\
                 @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                 @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                 ex:o a owl:Ontology . ex:A a owl:Class ; rdfs:label \"a\" .\n\
                 _:{node} a owl:Axiom ; owl:annotatedSource ex:A ; owl:annotatedProperty rdfs:label ; \
                 owl:annotatedTarget \"a\" ; rdfs:comment \"why\" .\n\
                 _:t a owl:Axiom ; owl:annotatedSource _:{node} ; owl:annotatedProperty rdfs:comment ; \
                 owl:annotatedTarget \"why\" ; rdfs:label \"because\" .\n\
                 [] a owl:Axiom ; owl:annotatedSource _:t ; owl:annotatedProperty rdfs:label ; \
                 owl:annotatedTarget \"because\" ; rdfs:seeAlso \"deep\" .\n"
            ),
        )
        .unwrap();
        let made = convert_fixture(src.to_str().unwrap(), "nested-blocks.ofn", &[]);
        let nested = "AnnotationAssertion(Annotation(Annotation(Annotation(rdfs:seeAlso \"deep\") rdfs:label \"because\") \
                      rdfs:comment \"why\") rdfs:label ex:A \"a\")";
        assert!(made.contains(nested), "{node}: {made}");
        assert_eq!(made.matches("nnotation(").count(), 3, "{node}: {made}");
    }
    let _ = std::fs::remove_file(&src);
}

/// The annotations of what the header of an ontology with no IRI says are read, and read
/// again from the RDF owlmake writes. The expected file is ROBOT 1.9.11's.
#[test]
fn the_annotations_of_an_unnamed_ontologys_header_are_read() {
    let src = robot_fixture("unnamed-ontology-blocks.ttl");
    let expected = fixture_text("unnamed-ontology-blocks.robot.ofn");
    assert_eq!(convert_fixture(src.to_str().unwrap(), "unnamed-ontology-blocks.ofn", &[]), expected);
    let header = |text: &str| {
        let lines = text.lines().map(|line| line.trim_start_matches("Ontology("));
        lines.filter(|line| line.starts_with("Annotation(")).map(str::to_string).collect::<Vec<_>>()
    };
    assert_eq!(header(&expected).len(), 6);
    for ext in ["owl", "ttl"] {
        let written = tmp(&format!("unnamed-ontology-blocks-written.{ext}"));
        std::fs::write(&written, convert_fixture(src.to_str().unwrap(), &format!("unnamed-ontology-blocks.{ext}"), &[])).unwrap();
        let read = convert_fixture(written.to_str().unwrap(), "unnamed-ontology-blocks-read.ofn", &[]);
        assert_eq!(header(&read), header(&expected), "{ext}");
        let _ = std::fs::remove_file(&written);
    }
}

/// The header of an ontology with no IRI keeps what it says where its node is a class, an
/// individual or the value of an annotation too.
#[test]
fn an_unnamed_ontology_whose_node_is_an_entity_too_keeps_its_header() {
    let src = tmp("unnamed-too.ttl");
    for (said, made) in [
        ("_:o rdfs:subClassOf ex:A .", "SubClassOf(<http://org.semanticweb.owlapi/error#Error1> ex:A)"),
        ("_:o a ex:A .", "ClassAssertion(ex:A _:genid2147483648)"),
        ("ex:p a owl:Ontology ; ex:n _:o .", "Annotation(ex:n _:genid2147483648)"),
    ] {
        std::fs::write(
            &src,
            format!(
                "@prefix ex: <http://example.org/> .\n\
                 @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                 @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                 {said}\n\
                 _:o a owl:Ontology ; rdfs:comment \"1\" . ex:A a owl:Class . ex:n a owl:AnnotationProperty .\n\
                 [] a owl:Axiom ; owl:annotatedSource _:o ; owl:annotatedProperty rdfs:comment ; \
                 owl:annotatedTarget \"1\" ; rdfs:label \"why\" .\n"
            ),
        )
        .unwrap();
        let text = convert_fixture(src.to_str().unwrap(), "unnamed-too.ofn", &[]);
        assert!(text.contains(made), "{said}: {text}");
        assert!(text.contains("Annotation(Annotation(rdfs:label \"why\") rdfs:comment \"1\")"), "{said}: {text}");
        assert!(!text.contains("AnnotationAssertion("), "{said}: {text}");
    }
    let _ = std::fs::remove_file(&src);
}

/// A statement whose property is a word that OWL uses for something else says what it can
/// of an unnamed individual, a text under it being an annotation, and takes nothing else
/// that is said of the individual with it. One that says nothing is named. The expected
/// files are ROBOT 1.9.11's.
#[test]
fn a_word_of_owls_leaves_the_rest_of_what_is_said_of_an_individual() {
    for ext in ["ofn", "owl"] {
        let out = tmp(&format!("reserved-words.{ext}"));
        let run = bin().args(["convert", "-i"]).arg(robot_fixture("reserved-words.ttl")).arg("-o").arg(&out).output().unwrap();
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let expected = fixture_text(&format!("reserved-words.robot.{ext}"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{ext}");
        assert_eq!(said.lines().filter(|line| line.starts_with(" - ")).count(), 10, "{said}");
        let _ = std::fs::remove_file(&out);
    }
}

/// A blank node is a property as the inverse of one alone. What a document says of any
/// other as a property is named in a message, and what else it says is read.
#[test]
fn a_blank_node_that_is_no_property_keeps_what_else_is_said_of_it() {
    let src = tmp("no-property.ttl");
    for (said, word) in [
        ("[] rdfs:label \"l\" ; rdfs:domain ex:A .", "domain"),
        ("[] rdfs:label \"l\" ; rdfs:range ex:A .", "range"),
        ("[] rdfs:label \"l\" ; rdfs:subPropertyOf ex:p .", "subPropertyOf"),
        ("ex:p rdfs:subPropertyOf [ rdfs:label \"l\" ] .", "subPropertyOf"),
        ("[] rdfs:label \"l\" ; owl:propertyChainAxiom ( ex:p ex:p ) .", "propertyChainAxiom"),
        ("[] rdfs:label \"l\" ; owl:equivalentProperty ex:p .", "equivalentProperty"),
        ("ex:p owl:equivalentProperty [ rdfs:label \"l\" ] .", "equivalentProperty"),
        ("[] rdfs:label \"l\" ; owl:propertyDisjointWith ex:p .", "propertyDisjointWith"),
    ] {
        std::fs::write(
            &src,
            format!(
                "@prefix ex: <http://example.org/> .\n\
                 @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                 @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                 ex:o a owl:Ontology . ex:A a owl:Class . ex:p a owl:ObjectProperty .\n{said}\n"
            ),
        )
        .unwrap();
        let out = tmp("no-property.ofn");
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{said}: {}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.contains("AnnotationAssertion(rdfs:label _:genid2147483648 \"l\")"), "{said}: {text}");
        assert!(!text.contains("<_:"), "{said}: {text}");
        let message = String::from_utf8_lossy(&run.stdout);
        let named = message.lines().filter(|line| line.starts_with(" - ")).collect::<Vec<_>>();
        assert!(named.len() == 1 && named[0].contains(word), "{said}: {message}");
        let _ = std::fs::remove_file(&out);
    }
    let _ = std::fs::remove_file(&src);
}

/// A qualifier in an OBO document whose key is a name the document gives a
/// relation, by a `[Typedef]` or in a `property_value:`, is that relation:
/// `{seeAlso="…"}` is `obo:own#seeAlso` where `seeAlso` is a typedef of ontology
/// `own`, and the IRI of its `xref` where the typedef has one. A key that names no
/// relation is in the oboInOwl namespace. The expected files are ROBOT 1.9.11's.
#[test]
fn an_obo_qualifier_named_after_a_relation_is_that_relation() {
    for format in ["ofn", "owl", "obo"] {
        let made = convert_fixture("obo-own-qualifiers.obo", &format!("own-qualifiers.{format}"), &["--check", "false"]);
        assert_eq!(made, fixture_text(&format!("obo-own-qualifiers.robot.{format}")), "{format}");
    }
}

/// An option of one value given twice is its first value, and nothing is asked
/// of the second: `--trim false --trim bogus` reads `false`, where the other
/// order fails on `bogus`. So it is for a method, a reasoner, a list of axiom
/// generators, an IRI and the prefix file a CURIE is read with, though a write
/// declares the prefixes of every file. As ROBOT 1.9.11 does.
#[test]
fn an_option_given_twice_is_its_first_value() {
    let src = robot_fixture("option-twice.ofn");
    let src = src.to_str().unwrap();
    let context = |n: u8| robot_fixture(&format!("option-twice-{n}.json")).to_str().unwrap().to_string();
    let (first, second) = (context(1), context(2));
    let x = |name: &str| format!("http://example.org/x#{name}");
    let (b, w) = (x("B"), x("W"));
    for (name, args) in [
        ("method", vec!["extract", "--method", "MIREOT", "--method", "BOT", "--lower-term", &w]),
        (
            "reason",
            vec![
                "reason", "--reasoner", "elk", "--reasoner", "hermit", "--axiom-generators", "EquivalentClass",
                "--axiom-generators", "SubClass",
            ],
        ),
        (
            "annotate",
            vec![
                "annotate", "--add-prefixes", &first, "--add-prefixes", &second, "--annotation", "zz:q", "v",
                "--ontology-iri", "http://a.org/1", "--ontology-iri=http://a.org/2",
            ],
        ),
        ("switch", vec!["filter", "--term", &b, "--trim", "false", "-r", "bogus"]),
    ] {
        let out = tmp(&format!("option-twice-{name}.ofn"));
        let run = bin().args(&args).args(["-i", src, "-o"]).arg(&out).output().unwrap();
        assert!(run.status.success(), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            fixture_text(&format!("option-twice.{name}.robot.ofn")),
            "{args:?}"
        );
        let _ = std::fs::remove_file(&out);
    }
    for args in [
        vec!["filter", "--term", &b, "--trim", "bogus", "--trim", "false"],
        vec!["extract", "--method", "BOT", "--method", "MIREOT", "--lower-term", &w],
        // One command works on one ontology, and `convert` writes one file.
        vec!["relax", "-i", src],
        vec!["convert", "-o", "option-twice-never.owl"],
    ] {
        let out = tmp("option-twice-none.ofn");
        let run = bin().args(&args).args(["-i", src, "-o"]).arg(&out).output().unwrap();
        assert!(!run.status.success(), "{args:?} succeeded");
        assert!(!out.exists(), "{args:?} wrote its output");
    }
    assert!(!std::path::Path::new("option-twice-never.owl").exists());
}

/// Each `--output` a command is given is a file its ontology is written to, in
/// the format its own name says, and the next command goes on with the ontology.
/// A command that writes a report writes one, at the first. As ROBOT 1.9.11 does,
/// on a command line and in a recipe.
#[test]
fn a_command_writes_every_output_it_is_given() {
    let dir = tmp("option-twice-outputs");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["option-twice.ofn", "option-twice-other.ofn"] {
        std::fs::copy(robot_fixture(name), dir.join(name)).unwrap();
    }
    let holds = |file: &str, robot: &str| {
        assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap(), fixture_text(robot), "{file}");
        std::fs::remove_file(dir.join(file)).unwrap();
    };
    let line = "merge -i option-twice.ofn -o one.ofn -o two.owl annotate --ontology-iri http://a.org/1 -o three.ofn";
    let written = || {
        holds("one.ofn", "option-twice.outputs.robot.ofn");
        holds("two.owl", "option-twice.outputs.robot.owl");
        holds("three.ofn", "option-twice.after-outputs.robot.ofn");
    };
    let run = bin().args(line.split(' ')).current_dir(&dir).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    written();
    std::fs::write(dir.join("Makefile"), format!("three.ofn: option-twice.ofn\n\trobot {line}\n")).unwrap();
    let run = bin().args(["make", "three.ofn"]).current_dir(&dir).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    written();
    let run = bin()
        .args(["diff", "--left", "option-twice.ofn", "--right", "option-twice-other.ofn", "--output", "diff.txt"])
        .args(["--output", "again.txt"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    holds("diff.txt", "option-twice.diff.robot.txt");
    assert!(!dir.join("again.txt").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Runs `cmd` to completion, failing the test once it has run for a minute.
/// Its output goes to files, so a full pipe cannot stall it.
fn output_within_a_minute(mut cmd: Command, tag: &str) -> std::process::Output {
    let (out, err) = (tmp(&format!("{tag}.stdout")), tmp(&format!("{tag}.stderr")));
    let mut child = cmd
        .stdout(std::fs::File::create(&out).unwrap())
        .stderr(std::fs::File::create(&err).unwrap())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > std::time::Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{tag}: still running after a minute");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let output = std::process::Output { status, stdout: std::fs::read(&out).unwrap(), stderr: std::fs::read(&err).unwrap() };
    let _ = (std::fs::remove_file(&out), std::fs::remove_file(&err));
    output
}

/// `om export` a fixture with `args` to a file named `out`, whose extension picks
/// the format when `args` names none; the bytes written.
fn export_fixture(src: &str, out: &str, args: &[&str]) -> Vec<u8> {
    let path = tmp(out);
    let run = bin().args(["export", "-i"]).arg(robot_fixture(src)).args(args).arg("--export").arg(&path).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    bytes
}

/// [`export_fixture`] as text.
fn export_text(src: &str, out: &str, args: &[&str]) -> String {
    String::from_utf8(export_fixture(src, out, args)).unwrap()
}

/// The prefixes the `export-terms` fixtures are written with.
const EXPORT_PREFIXES: [&str; 4] =
    ["--prefix", "EX: http://purl.obolibrary.org/obo/EX_", "--prefix", "ex: http://example.org/"];

/// `args` after the `export-terms` prefixes.
fn with_export_prefixes<'a>(args: &[&'a str]) -> Vec<&'a str> {
    EXPORT_PREFIXES.iter().copied().chain(args.iter().copied()).collect()
}

/// One part of a ZIP archive, inflated: the archive's entries are read in turn
/// from their local headers.
fn zip_part(zip: &[u8], name: &str) -> Option<String> {
    use std::io::Read;
    let u16_at = |i: usize| u16::from_le_bytes([zip[i], zip[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes([zip[i], zip[i + 1], zip[i + 2], zip[i + 3]]) as usize;
    let mut i = 0;
    while i + 30 <= zip.len() && zip[i..i + 4] == [0x50, 0x4b, 0x03, 0x04] {
        let (method, size, name_len, extra_len) = (u16_at(i + 8), u32_at(i + 18), u16_at(i + 26), u16_at(i + 28));
        let entry = &zip[i + 30..i + 30 + name_len];
        let data = &zip[i + 30 + name_len + extra_len..i + 30 + name_len + extra_len + size];
        if entry == name.as_bytes() {
            let mut text = String::new();
            match method {
                0 => text = String::from_utf8(data.to_vec()).unwrap(),
                _ => {
                    flate2::read::DeflateDecoder::new(data).read_to_string(&mut text).unwrap();
                }
            }
            return Some(text);
        }
        i += 30 + name_len + extra_len + size;
    }
    None
}

/// Entities render as ROBOT 1.9.11 renders them under each entity format: by
/// name (the label, quoted inside an expression when it holds a space, else the
/// CURIE), by label (empty without one) and by CURIE. Expressions are one line
/// with runs of spaces collapsed, an inverse property keeps the space its
/// keyword opens with, `owl:Thing` is no superclass, a superclass stated twice
/// is listed twice, and every keyword column — subclasses, equivalents,
/// disjoints, superproperties, domains, ranges, types, synonyms — holds what
/// ROBOT's does, for classes, properties and individuals.
#[test]
fn export_renders_entities_as_robot_does_by_name_label_and_id() {
    let all = "ID|LABEL|SubClass Of|Equivalent Class|Disjoint With|SubProperty Of|Domain|Range|Type|SYNONYMS|SubClasses|Equivalent Property";
    for (format, expected) in [
        (None, "export-terms.name.tsv"),
        (Some("LABEL"), "export-terms.label.tsv"),
        (Some("ID"), "export-terms.id.tsv"),
    ] {
        let mut args = with_export_prefixes(&["-n", "classes properties individuals", "-c", all]);
        if let Some(f) = format {
            args.extend(["-E", f]);
        }
        assert_eq!(export_text("export-terms.ofn", expected, &args), fixture_text(expected), "{expected}");
    }
}

/// A header names a property by its label — spaces and all — or by CURIE: an
/// object or data property named by label lists the fillers of the restrictions
/// on it and an individual's values of it, while a header that expands to an IRI
/// is an annotation property column, even for an IRI that names an object or
/// data property or none at all. `rdf:type` is the type column. As ROBOT 1.9.11
/// writes `export-terms.columns.tsv`.
#[test]
fn export_resolves_property_columns_as_robot_does() {
    let args = with_export_prefixes(&[
        "-n",
        "classes individuals",
        "-c",
        "ID|part of|has  two   spaces|weight|see also|EX:ap|BFO:0000051|EX:dp|rdfs:subClassOf|rdf:type|obo",
    ]);
    assert_eq!(
        export_text("export-terms.ofn", "export-terms.columns.tsv", &args),
        fixture_text("export-terms.columns.tsv")
    );
}

/// A column's tag sets how it renders entities and which values it holds, in
/// either case; `ID`, `CURIE`, `IRI` and `LABEL` columns keep their own
/// rendering whatever the tag says of an expression. With no `--include`,
/// individuals have rows as classes do. As ROBOT 1.9.11 writes
/// `export-terms.tags.tsv`.
#[test]
fn export_column_tags_set_rendering_and_selection() {
    let args = with_export_prefixes(&[
        "-c",
        "ID [NAME]|ID [LABEL]|ID [IRI]|CURIE|IRI [ID]|LABEL [ID]|label|SubClass Of [NAMED]|SubClass Of [ANON]|SubClass Of [id anon]",
    ]);
    assert_eq!(export_text("export-terms.ofn", "export-terms.tags.tsv", &args), fixture_text("export-terms.tags.tsv"));
}

/// Rows the sort leaves tied stay in the order the entity set holds them — by
/// hash bucket, then by bucket of the larger set they were gathered from, then
/// kind by kind in IRI order — which a column empty for every row exposes
/// whole: here three buckets hold two entities or more, and two pairs share
/// both. As ROBOT 1.9.11 writes `export-terms.ties.tsv`.
#[test]
fn export_keeps_tied_rows_in_the_entity_sets_order() {
    let args = ["-n", "classes properties individuals", "-c", "BFO:0000051|ID [IRI]|Type [IRI]"];
    assert_eq!(export_text("export-terms.ofn", "export-terms.ties.tsv", &args), fixture_text("export-terms.ties.tsv"));
}

/// A Turtle document types its untyped literals `xsd:string`, and so sorts an
/// axiom's annotations by that datatype: `"q"` after `"7"^^xsd:integer`, where
/// a document that keeps them untyped puts it first. The hash of `:A`'s label
/// `v`, annotated with both, decides which of `:A`'s two labels is its label.
/// As ROBOT 1.9.11 writes `export-typed-label-annotations.robot.tsv`.
#[test]
fn export_picks_a_label_by_the_documents_literal_order() {
    let args = ["--header", "ID|LABEL"];
    assert_eq!(
        export_text("export-typed-label-annotations.ttl", "export-typed-label-annotations.tsv", &args),
        fixture_text("export-typed-label-annotations.robot.tsv")
    );
}

/// `--sort` names several columns, `^` reverses one, and the last named orders
/// the rows while the earlier ones break its ties; an empty value sorts last,
/// or first in reverse. As ROBOT 1.9.11 writes `export-terms.sort.tsv`.
#[test]
fn export_sorts_on_several_columns_and_in_reverse() {
    let args = with_export_prefixes(&["-n", "classes", "-c", "ID|LABEL|SubClass Of", "-s", "^LABEL|SubClass Of"]);
    assert_eq!(export_text("export-terms.ofn", "export-terms.sort.tsv", &args), fixture_text("export-terms.sort.tsv"));
}

/// HTML links every entity and escapes its name, JSON writes `ID`, `CURIE` and
/// `IRI` as single values and every other column as an array, and CSV quotes as
/// TSV does; the format is read from the file's extension. As ROBOT 1.9.11
/// writes each.
#[test]
fn export_writes_html_json_and_csv_as_robot_does() {
    let html = with_export_prefixes(&[
        "-n",
        "classes properties individuals",
        "-c",
        "ID|LABEL|SubClass Of|Disjoint With|Type|see also|weight|part of|IRI",
    ]);
    assert_eq!(export_text("export-terms.ofn", "export-terms.html", &html), fixture_text("export-terms.html"));
    let json = with_export_prefixes(&[
        "-n",
        "classes properties individuals",
        "-c",
        "ID|LABEL|SubClass Of|Disjoint With|Type|see also|weight|part of|IRI|CURIE",
    ]);
    assert_eq!(export_text("export-terms.ofn", "export-terms.json", &json), fixture_text("export-terms.json"));
    let csv = with_export_prefixes(&["-n", "classes properties individuals", "-c", "ID|LABEL|SubClass Of|SYNONYMS", "-S", " | "]);
    assert_eq!(export_text("export-terms.ofn", "export-terms.csv", &csv), fixture_text("export-terms.csv"));
}

/// An `.xlsx` export is a workbook whose sheet and shared strings are those
/// ROBOT 1.9.11 writes, and the same rows make the same bytes.
#[test]
fn export_writes_a_workbook_with_robots_sheet() {
    let args = with_export_prefixes(&[
        "-n",
        "classes properties individuals",
        "-c",
        "ID|LABEL|SubClass Of|SYNONYMS|see also|weight",
    ]);
    let book = export_fixture("export-terms.ofn", "export-terms.xlsx", &args);
    assert_eq!(zip_part(&book, "xl/worksheets/sheet1.xml").unwrap(), fixture_text("export-terms.xlsx.sheet1.xml"));
    assert_eq!(zip_part(&book, "xl/sharedStrings.xml").unwrap(), fixture_text("export-terms.xlsx.sharedStrings.xml"));
    assert_eq!(book, export_fixture("export-terms.ofn", "export-terms.xlsx", &args));
}

/// IRIs are shortened against the built-in prefix map and the prefixes the
/// command line binds — never the document's own — the longest namespace
/// winning; `--noprefixes` leaves only the ones bound on the command line, and
/// an IRI no namespace starts stays whole. `owl:Thing` has no row. As ROBOT
/// 1.9.11 writes each.
#[test]
fn export_shortens_iris_with_the_built_in_and_given_prefixes() {
    let base = ["-c", "ID|SubClass Of", "-E", "ID"];
    assert_eq!(
        export_text("export-prefixes.ofn", "export-prefixes.default.tsv", &base),
        fixture_text("export-prefixes.default.tsv")
    );
    let none: Vec<&str> = base.iter().copied().chain(["--noprefixes"]).collect();
    assert_eq!(
        export_text("export-prefixes.ofn", "export-prefixes.noprefixes.tsv", &none),
        fixture_text("export-prefixes.noprefixes.tsv")
    );
    let ex: Vec<&str> = base.iter().copied().chain(["--prefix", "ex: http://example.org/ns/"]).collect();
    assert_eq!(export_text("export-prefixes.ofn", "export-prefixes.ex.tsv", &ex), fixture_text("export-prefixes.ex.tsv"));
}

/// A TSV or CSV cell holding a quote, its delimiter or a line break is quoted,
/// its quotes doubled, so a tab in a label never moves the cells after it; JSON
/// escapes control characters. As ROBOT 1.9.11 writes each.
#[test]
fn export_quotes_cells_holding_quotes_delimiters_and_line_breaks() {
    let args = ["-c", "ID|LABEL", "--prefix", "EX: http://purl.obolibrary.org/obo/EX_"];
    for out in ["export-quoting.tsv", "export-quoting.csv", "export-quoting.json"] {
        assert_eq!(export_fixture("export-quoting.ofn", out, &args), std::fs::read(robot_fixture(out)).unwrap(), "{out}");
    }
}

/// What ROBOT 1.9.11 refuses, `export` refuses, writing nothing: no header, a
/// column that names nothing (`Relations` among them, without `--relations`),
/// an unknown entity format, selection, output format or tag, two format tags,
/// an `--include` that names no kind, a sort column some rows have no value in,
/// and a sort position that names no column.
#[test]
fn export_refuses_what_robot_refuses() {
    let src = robot_fixture("export-terms.ofn");
    for (args, says) in [
        (vec![], "--header is a required option"),
        (vec!["-c", "ID|no such column"], "unable to find property for column header 'no such column'"),
        (vec!["-c", "ID|Definition"], "unable to find property for column header 'Definition'"),
        (vec!["-c", "ID|Relations"], "unable to find property for column header 'Relations'"),
        (vec!["-c", "ID", "-E", "CURIE"], "'CURIE' is not a valid entity rendering format"),
        (vec!["-c", "ID", "-l", "ALL"], "'ALL' is not a valid entity selection"),
        (vec!["-c", "ID", "-f", "yaml"], "--format yaml must be one of"),
        (vec!["-c", "ID", "-f", "TSV"], "--format TSV must be one of"),
        (vec!["-c", "ID|SubClass Of [CURIE]"], "unknown rendering tag: CURIE"),
        (vec!["-c", "ID|SubClass Of [ID IRI]"], "more than one entity format tag"),
        (vec!["-c", "ID|SubClass Of [NAMED ANON]"], "more than one entity selection tag"),
        (vec!["-c", "ID", "-n", "things"], "names no kind of entity"),
        (vec!["-c", "ID|SubClass Of", "-s", "SubClass Of"], "cannot sort on column 'SubClass Of'"),
        (vec!["-c", "ID|LABEL", "-s", "label"], "sort position 1 names no column"),
        (vec!["-c", "ID|LABEL", "-s", "nosuch|LABEL"], "sort position 1 names no column"),
    ] {
        let out = tmp("export-refused.tsv");
        let _ = std::fs::remove_file(&out);
        let run = bin().args(["export", "-i"]).arg(&src).args(&args).arg("--export").arg(&out).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success(), "{args:?} succeeded");
        assert!(stderr.contains(says), "{args:?}: {stderr}");
        assert!(!out.exists(), "{args:?} wrote {}", out.display());
    }
}

/// With `--relations`, a `Relations` column lists each class's `some`
/// restrictions on a named object property, taken from the conjuncts of its
/// anonymous superclasses and equivalents. A relation stated both ways is
/// listed once (EX_6), one inside an intersection counts and one inside a
/// union does not (EX_3), and a relation of a class to itself is listed as
/// stated (EX_4). `only`, cardinality, `value` and inverse restrictions are no
/// relations (EX_1), nor is a general axiom's (EX_5). `NAMED` keeps relations to
/// a named class and `ANON` those to an expression, and properties and
/// individuals have no value in the column.
#[test]
fn export_relations_lists_the_some_restrictions_of_superclasses_and_equivalents() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/export-relations");
    let out = tmp("export-relations.tsv");
    let run = bin()
        .args(["export", "-i"])
        .arg(fixtures.join("relations.ofn"))
        .args(["--relations", "-n", "classes properties individuals"])
        .args(["-c", "ID|Relations|Relations [NAMED]|Relations [ANON]|Relations [IRI NAMED]"])
        .arg("--export")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let written = std::fs::read_to_string(&out).unwrap();
    let _ = std::fs::remove_file(&out);
    assert_eq!(written, std::fs::read_to_string(fixtures.join("relations.tsv")).unwrap());
}

/// With `--declared`, an entity gets a row only where the document or its
/// imports declare it. The header's `owl:versionInfo`, the undeclared
/// `rdfs:comment` and IAO_0000233 of annotations, a class only named in an
/// axiom (EX_3), a property only used (RO_2, EX_50) and an individual only
/// asserted to be of a class (EX_101) or related to (EX_102) get none; the
/// class only the import declares (EX_4) and the declared `rdfs:label` keep
/// theirs. Without the flag every entity the document uses has a row, and the
/// rows the flag keeps are the same, in the same order.
#[test]
fn export_declared_gives_rows_only_to_what_the_document_or_its_imports_declare() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/export-declared");
    let export = |flags: &[&str], name: &str| {
        let out = tmp(name);
        let run = bin()
            .args(["export", "-i"])
            .arg(fixtures.join("declared.ofn"))
            .args(["-n", "classes properties individuals", "-c", "ID|Type|SubClass Of"])
            .args(flags)
            .arg("--export")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        written
    };
    let declared = export(&["--declared"], "export-declared.tsv");
    let used = export(&[], "export-used.tsv");
    assert_eq!(declared, std::fs::read_to_string(fixtures.join("declared.tsv")).unwrap());
    assert_eq!(used, std::fs::read_to_string(fixtures.join("used.tsv")).unwrap());
    let kept: Vec<&str> = used.lines().filter(|row| declared.lines().any(|d| d == *row)).collect();
    assert_eq!(kept, declared.lines().collect::<Vec<_>>());
}

/// Manchester syntax keeps what an ontology says about its terms — every
/// annotation assertion, the annotations on them, annotation property frames,
/// IRI and typed values, the ontology IRI — and reads all of it back. As ROBOT
/// 1.9.11 writes and reads `annotated-terms`, a Turtle source whose untyped
/// literals are `xsd:string`.
#[test]
fn manchester_keeps_annotations_and_reads_them_back() {
    assert_eq!(
        convert_fixture("annotated-terms.ttl", "annotated-terms.omn", &[]),
        fixture_text("annotated-terms.omn")
    );
    assert_eq!(
        convert_fixture("annotated-terms.omn", "annotated-terms.ofn", &[]),
        fixture_text("annotated-terms.omn.ofn")
    );
}

/// A prefix the command line adds is declared by every prefix format, used or
/// not, and abbreviates the IRIs it covers; a context given with `-P` only reads
/// CURIEs. As ROBOT 1.9.11 writes `prefixed-terms` and `anonymous-terms`.
#[test]
fn added_prefixes_are_declared_and_used_by_every_prefix_format() {
    let obo = ["--add-prefix", "obo: http://purl.obolibrary.org/obo/"];
    for ext in ["ofn", "owx", "omn", "ttl"] {
        assert_eq!(
            convert_fixture("prefixed-terms.ttl", &format!("added.{ext}"), &obo),
            fixture_text(&format!("prefixed-terms.add-obo.{ext}")),
            "{ext}"
        );
    }
    assert_eq!(
        convert_fixture("prefixed-terms.ttl", "unused.ofn", &["--add-prefix", "foo: http://example.org/foo/"]),
        fixture_text("prefixed-terms.add-unused.ofn")
    );
    let context = robot_fixture("obo-context.json");
    let read_only = ["-P", context.to_str().unwrap()];
    for ext in ["ofn", "ttl"] {
        assert_eq!(
            convert_fixture("prefixed-terms.ttl", &format!("read-only.{ext}"), &read_only),
            fixture_text(&format!("prefixed-terms.read-only.{ext}")),
            "{ext}"
        );
    }
    assert_eq!(
        convert_fixture(
            "anonymous-terms.ttl",
            "anonymous.ttl",
            &["--add-prefix", "obo: http://purl.obolibrary.org/obo/", "--add-prefix", "foo: http://example.org/foo/"]
        ),
        fixture_text("anonymous-terms.add-prefixes.ttl")
    );
}

/// Of the prefixes a document has for one namespace, RDF/XML declares and is
/// written with the last by length and then by name, wherever each was declared.
/// Every line is what ROBOT 1.9.10 writes.
#[test]
fn rdfxml_declares_the_last_prefix_of_a_namespace() {
    let input = tmp("two-prefixes.ofn");
    let out = tmp("two-prefixes.owl");
    for (given, added, declared) in [
        (&["a", "b"][..], &[][..], "b"),
        (&["b", "a"], &[], "b"),
        (&["n", "longer"], &[], "longer"),
        (&["longer", "n"], &[], "longer"),
        (&["ns", "NS"], &[], "ns"),
        (&["n1", "n10", "n2"], &[], "n10"),
        (&["n.a", "n-b", "n_c"], &[], "n_c"),
        (&["ICD11", "icd11.foundation"], &[], "icd11.foundation"),
        (&["terms"], &["dcterms"], "dcterms"),
        (&["dcterms"], &["terms"], "dcterms"),
        (&[], &["ICD10CM", "icd10cm"], "icd10cm"),
    ] {
        let mut text = String::from("Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\n");
        for prefix in given {
            text.push_str(&format!("Prefix({prefix}:=<http://n.org/v#>)\n"));
        }
        text.push_str(
            "Ontology(<http://e.org/o>\nDeclaration(AnnotationProperty(<http://n.org/v#p>))\n\
             Declaration(Class(<http://e.org/A>))\n\
             AnnotationAssertion(<http://n.org/v#p> <http://e.org/A> \"x\")\n)\n",
        );
        std::fs::write(&input, text).unwrap();
        let mut om = bin();
        for prefix in added {
            om.arg("--add-prefix").arg(format!("{prefix}: http://n.org/v#"));
        }
        let ran = om.arg("convert").arg("-i").arg(&input).arg("-o").arg(&out).output().unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        let names: Vec<&str> = written
            .lines()
            .filter_map(|l| l.trim().strip_prefix("xmlns:")?.split_once("=\"http://n.org/v#\""))
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, [declared], "{given:?} and {added:?}:\n{written}");
        assert!(written.contains(&format!("<{declared}:p>x</{declared}:p>")), "{written}");
    }
    for file in [input, out] {
        let _ = std::fs::remove_file(file);
    }
}

/// OWL/XML names an IRI by prefix only in `abbreviatedIRI`, and only with a
/// prefix whose namespace is the IRI's own. An `IRI` value is an IRI — absolute,
/// or relative to `xml:base` — and one that looks like a CURIE names the IRI it
/// spells. As ROBOT 1.9.11 writes `prefixed-terms` and reads
/// `curie-iri-attributes`.
#[test]
fn owlxml_names_an_iri_by_prefix_only_in_abbreviated_iri() {
    assert_eq!(convert_fixture("prefixed-terms.ttl", "plain.owx", &[]), fixture_text("prefixed-terms.owx"));
    assert_eq!(
        convert_fixture("curie-iri-attributes.owx", "curie-iri-attributes.ofn", &[]),
        fixture_text("curie-iri-attributes.ofn")
    );
}

/// The `idspace:` lines an OBO document gets from a Turtle source are the
/// prefixes it binds, less the built-in vocabularies and the OBO PURL space — as
/// for an RDF/XML source's `xmlns:` bindings. As ROBOT 1.9.11 writes
/// `prefixed-terms` and `custom-prefixes`.
#[test]
fn a_turtle_sources_prefixes_become_idspaces_as_xmlns_bindings_do() {
    assert_eq!(convert_fixture("prefixed-terms.ttl", "prefixed.obo", &[]), fixture_text("prefixed-terms.obo"));
    assert_eq!(convert_fixture("custom-prefixes.ttl", "custom.obo", &[]), fixture_text("custom-prefixes.obo"));
}

/// An OBO document read as ROBOT 1.9.11 reads it: every header tag kept (the
/// ones without a rule of their own as `oboInOwl:` ontology annotations), a
/// synonym type's scope, every boolean tag whether `true` or `false`, and
/// declarations for the properties the OBO vocabulary names but not for the ones
/// the document only uses — and written back out with the same tags.
#[test]
fn obo_tags_are_read_and_written_as_robot_does() {
    for ext in ["ofn", "owx", "owl"] {
        assert_eq!(
            convert_fixture("obo-terms.obo", &format!("obo-terms.{ext}"), &[]),
            fixture_text(&format!("obo-terms.{ext}")),
            "{ext}"
        );
    }
    for ext in ["ofn", "owx", "obo"] {
        assert_eq!(
            convert_fixture("obo-tags.obo", &format!("obo-tags.out.{ext}"), &[]),
            fixture_text(&format!("obo-tags.out.{ext}")),
            "{ext}"
        );
    }
}

/// `convert --clean-obo drop-untranslatable-axioms`, and `simple`, which holds
/// it, leave the `owl-axioms:` line out of the OBO document that `convert`
/// writes and nothing else: a class that only an axiom of that line is about
/// has its `[Term]`, and the next command of the chain has the axiom, whose OBO
/// document carries the line. What `drop-gci-axioms` and the `drop-extra-*`
/// options drop is gone from the chain. As ROBOT 1.9.10 writes each file
/// (`scripts/gen_clean_obo_fixture.sh`).
#[test]
fn clean_obo_leaves_the_axioms_it_does_not_write_in_the_ontology() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/clean-obo");
    for option in ["drop-untranslatable-axioms", "simple"] {
        let files = ["obo", "next.ofn", "next.obo"].map(|ext| tmp(&format!("clean-obo-{option}.{ext}")));
        let run = bin()
            .args(["__emulate-robot-version=1.9.10", "__emulate-odk-version=1.6.1"])
            .args(["convert", "--check", "false", "--clean-obo", option, "-i"])
            .arg(dir.join("axioms.ofn"))
            .arg("-o")
            .arg(&files[0])
            .args(["convert", "-o"])
            .arg(&files[1])
            .args(["convert", "--check", "false", "-o"])
            .arg(&files[2])
            .output()
            .unwrap();
        assert!(run.status.success(), "{option}: {}", String::from_utf8_lossy(&run.stderr));
        for (file, ext) in files.iter().zip(["obo", "next.ofn", "next.obo"]) {
            let expected = std::fs::read_to_string(dir.join(format!("{option}.{ext}"))).unwrap();
            assert_eq!(std::fs::read_to_string(file).unwrap(), expected, "{option}.{ext}");
            let _ = std::fs::remove_file(file);
        }
    }
}

/// `convert --check false` writes ITS document however a frame of it repeats a
/// single-valued tag. A later command of the chain that writes the ontology as
/// OBO is refused, as a command that starts from the file would be.
#[test]
fn an_unchecked_conversion_leaves_the_next_command_checked() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/clean-obo/axioms.ofn");
    let (first, second) = (tmp("unchecked.obo"), tmp("unchecked-next.obo"));
    let run = bin()
        .args(["convert", "--check", "false", "-i"])
        .arg(&source)
        .arg("-o")
        .arg(&first)
        .args(["annotate", "--annotation", "rdfs:comment", "x", "-o"])
        .arg(&second)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{said}");
    assert!(said.contains("multiple name tags not allowed"), "{said}");
    assert!(std::fs::read_to_string(&first).unwrap().contains("name: two b"));
    let _ = std::fs::remove_file(&first);
    let _ = std::fs::remove_file(&second);
}

/// An OBO document's `idspace:` lines, and the prefixes its ids are shortened
/// with, are the ones its source declared: a Turtle or RDF/XML source's
/// prefixes, an OBO source's own `idspace:` lines, less the OBO PURL and
/// built-in namespaces either way. A prefix the command line adds joins them
/// only when the document is cleaned. With `--clean-obo`, every added prefix
/// gets an `idspace:`, used or not, and shortens ids. Without it,
/// `--add-prefix` and `--add-prefixes` leave the OBO document as it was. As
/// ROBOT 1.9.11 writes all three sources.
#[test]
fn added_prefixes_become_obo_idspaces_only_when_cleaned() {
    let context = robot_fixture("obo-prefixes.json");
    let context = context.to_str().unwrap();
    let baz = "baz: http://example.org/baz/";
    for src in ["ttl", "owl", "obo"] {
        let input = format!("obo-prefixes.{src}");
        let out = format!("obo-prefixes-{src}.obo");
        let plain = fixture_text(&format!("obo-prefixes.{src}.out.obo"));
        for args in [&[][..], &["--add-prefixes", context], &["--add-prefix", baz], &["--clean-obo", "strict"]] {
            assert_eq!(convert_fixture(&input, &out, args), plain, "{src} {args:?}");
        }
        assert_eq!(
            convert_fixture(&input, &out, &["--add-prefixes", context, "--clean-obo", "strict"]),
            fixture_text(&format!("obo-prefixes.{src}.add-prefixes-clean.obo")),
            "{src}"
        );
        assert_eq!(
            convert_fixture(&input, &out, &["--add-prefix", baz, "--clean-obo", "strict"]),
            fixture_text(&format!("obo-prefixes.{src}.add-prefix-clean.obo")),
            "{src}"
        );
    }
}

/// General class axioms are written one frame per subclass expression, in the
/// order a hash map keyed by those expressions holds them: by bucket, and
/// within a bucket last-first. An individual in the expression is hashed as a
/// named individual, as a set member in a one-of, and by node id when it is
/// anonymous. As ROBOT 1.9.11 writes them.
#[test]
fn general_class_axioms_are_framed_in_hash_map_order() {
    for name in ["gci-individuals", "gci-anonymous"] {
        assert_eq!(
            convert_fixture(&format!("{name}.ofn"), &format!("{name}.omn"), &[]),
            fixture_text(&format!("{name}.omn")),
            "{name}"
        );
    }
}

/// An individual is typed first with its declared type, then with the classes
/// asserted for it in IRI order — `owl:Thing` among them, though RDF/XML names
/// the element after it — then with the asserted expressions. As ROBOT 1.9.11
/// writes `typed-individual` in RDF/XML and in Turtle.
#[test]
fn an_individual_lists_its_declared_type_first() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("typed-individual.ofn", &format!("typed-individual.{ext}"), &[]),
            fixture_text(&format!("typed-individual.{ext}")),
            "{ext}"
        );
    }
}

/// Every property axiom is stated where ROBOT 1.9.11 states it, in RDF/XML and
/// in Turtle: an annotated one reifies after its subject's block (an annotated
/// anonymous domain or range as a node of its own), a binary one is stated of
/// its first member in order, each axiom about an inverse property is a node of
/// its own after the property, a datatype's definition follows its annotations,
/// and the members of a data range, a one-of and a facet list come in order. The
/// closing general axiom's node id pins the numbering of every node before it.
#[test]
fn property_axioms_are_written_as_robot_writes_them() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-property-axioms.ofn", &format!("rdf-property-axioms.{ext}"), &[]),
            fixture_text(&format!("rdf-property-axioms.{ext}")),
            "{ext}"
        );
    }
}

/// Every individual axiom is stated where ROBOT 1.9.11 states it, in RDF/XML
/// and in Turtle: annotated class and property assertions reify after the
/// individual, an assertion on an inverse is stated the other way round, a pair
/// of individuals is stated of the first, and an anonymous individual's own
/// statements form its block. The closing general axiom's node id pins the
/// numbering of every node before it.
#[test]
fn individual_axioms_are_written_as_robot_writes_them() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-individual-axioms.ofn", &format!("rdf-individual-axioms.{ext}"), &[]),
            fixture_text(&format!("rdf-individual-axioms.{ext}")),
            "{ext}"
        );
    }
}

/// Axioms about inverse properties, keys, disjoint unions and annotated negative
/// assertions are stated where ROBOT 1.9.11 states them, in RDF/XML and in
/// Turtle. An annotated axiom about an inverse reifies with the inverse's node
/// nested as its source; a named property's annotated edge to an inverse names
/// the inverse by id; a key's inverse member is nested in its list; an
/// annotated key or disjoint union reifies with its list as the target, a list
/// Turtle names by id. The closing general axiom's node id pins the numbering
/// of every node before it.
#[test]
fn inverse_property_axioms_keys_and_unions_are_written_as_robot_writes_them() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-inverse-axioms.ofn", &format!("rdf-inverse-axioms.{ext}"), &[]),
            fixture_text(&format!("rdf-inverse-axioms.{ext}")),
            "{ext}"
        );
    }
}

/// Equivalences and samenesses of three or more members are stated as ROBOT
/// 1.9.11 states them, in RDF/XML and in Turtle: one triple per consecutive pair
/// of the ordered members, every named member after the first a block of its
/// own, and, annotated, every pair reified with its anonymous members defined by
/// id. Equivalences of classes and of object properties take their pairs in
/// order, those of data properties and samenesses in the order of a hash set of
/// the pairs, which this document's members do not share with their order. An
/// equivalence with no named class is a general axiom, and one whose inverse
/// member's property comes first is stated after that property.
#[test]
fn equivalences_and_samenesses_of_three_or_more_are_written_as_robot_writes_them() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-nary-axioms.ofn", &format!("rdf-nary-axioms.{ext}"), &[]),
            fixture_text(&format!("rdf-nary-axioms.{ext}")),
            "{ext}"
        );
    }
}

/// Annotations of annotations are stated as ROBOT 1.9.11 states them, in
/// RDF/XML and in Turtle: each annotated annotation is an `owl:Annotation` node
/// whose source is what it annotates, the roots of the graph are those whose own
/// annotations are not annotated, and the axiom's node is named by id after the
/// first of them. The pairs of a sameness share one set of such nodes, and the
/// ontology's come after its header in the order of a hash set of its triples.
/// The annotated axioms are on classes, individuals and an undeclared IRI, and
/// two are general axioms. Assertions of one statement that differ only in
/// their annotations are reified in the order of their annotations.
#[test]
fn annotations_of_annotations_are_written_as_robot_writes_them() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-nested-annotations.ofn", &format!("rdf-nested-annotations.{ext}"), &[]),
            fixture_text(&format!("rdf-nested-annotations.{ext}")),
            "{ext}"
        );
    }
}

/// Anonymous individuals are written as ROBOT 1.9.11 writes them, in RDF/XML
/// and in Turtle: each individual's statements are made in the first graph to
/// reach it — an entity's, the ontology's, a general axiom's, or its own in the
/// anonymous section — nested where it is an object, or named by id and
/// defined after the first block naming it when the document names it twice or
/// the graph names it as the object of two statements. Its reifications and
/// negative assertions are roots of that graph; an `owl:AllDifferent` reached
/// first from one of its members is too.
#[test]
fn anonymous_individuals_are_written_as_robot_writes_them() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-anonymous-individuals.ofn", &format!("rdf-anonymous-individuals.{ext}"), &[]),
            fixture_text(&format!("rdf-anonymous-individuals.{ext}")),
            "{ext}"
        );
    }
}

/// An anonymous individual in an annotation of an annotation is written as
/// ROBOT 1.9.11 writes it, in RDF/XML and in Turtle: as the value of an
/// annotation on the node of an annotated annotation, nested with what it is
/// stated to be, and as the value of an annotated annotation, named by id in
/// the axiom's node and as the `owl:annotatedTarget` of the annotation's. The
/// annotations are on the ontology, on assertions, class and property axioms,
/// a general axiom, n-ary axioms, a negative assertion and a rule.
#[test]
fn anonymous_individuals_in_annotations_of_annotations_are_written_as_robot_writes_them() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-nested-anonymous.ofn", &format!("rdf-nested-anonymous.{ext}"), &[]),
            fixture_text(&format!("rdf-nested-anonymous.{ext}")),
            "{ext}"
        );
    }
}

/// A Turtle document's anonymous individuals are numbered in the order the
/// reader translates them, which follows the names its blank nodes take and
/// the order the parse states the statements in: the statement naming a
/// `[ … ]` object before the statements inside it. As ROBOT 1.9.11 converts
/// `rdf-anonymous-individuals`, `rdf-nested-anonymous` and
/// `rdf-nested-annotations` from Turtle to functional syntax with the blank
/// nodes named as owlmake names them (`scripts/gen_robot_turtle_fixture.sh`).
#[test]
fn a_turtle_documents_anonymous_individuals_are_numbered_as_the_reader_translates_them() {
    for stem in ["rdf-anonymous-individuals", "rdf-nested-anonymous", "rdf-nested-annotations"] {
        assert_eq!(
            convert_fixture(&format!("{stem}.ttl"), &format!("{stem}.ttl.ofn"), &[]),
            fixture_text(&format!("{stem}.ttl.robot.ofn")),
            "{stem}"
        );
    }
}

/// A statement a document makes twice is one statement: the reification of a
/// property assertion between anonymous individuals annotates the one
/// assertion, which is not kept again unannotated. As ROBOT 1.9.11 converts
/// `rdf-repeated-statement` from RDF/XML and from Turtle (the latter with the
/// blank nodes named as owlmake names them) to functional syntax.
#[test]
fn a_statement_made_twice_is_one_statement() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture(&format!("rdf-repeated-statement.{ext}"), &format!("rdf-repeated-statement.{ext}.ofn"), &[]),
            fixture_text(&format!("rdf-repeated-statement.{ext}.robot.ofn")),
            "{ext}"
        );
    }
}

/// A relative reference in a Turtle document has each character an IRI may
/// not hold percent-encoded before it resolves: `{fixtures}` against the
/// document's own IRI is `…/%7Bfixtures%7D`, and against a base that already
/// holds it, twice over. As ROBOT 1.9.11 converts ROBOT's own Turtle of
/// `rdf-document-base` and `ttl-document-base`, whose IRIs carry the
/// `{fixtures}` placeholder, to functional syntax; the recorded outputs name
/// the fixture directory `{fixtures}`.
#[test]
fn a_relative_reference_has_its_refused_characters_encoded() {
    let fixtures = format!("file:{}/", robot_fixture("").display().to_string().trim_end_matches('/'));
    for stem in ["rdf-document-base", "ttl-document-base"] {
        assert_eq!(
            convert_fixture(&format!("{stem}.robot.ttl"), &format!("{stem}.robot.ttl.ofn"), &[])
                .replace(&fixtures, "{fixtures}/"),
            fixture_text(&format!("{stem}.robot.ttl.robot.ofn")),
            "{stem}"
        );
    }
}

/// A document read from RDF/XML or Turtle writes its anonymous individuals
/// from the model, as ROBOT 1.9.11 writes the document it reads: one typed
/// `owl:Thing` and a class, as the value of an entity's annotation, of an
/// axiom's, of an annotated annotation and of the ontology's, as the object of
/// assertions, of a value restriction in a general axiom and of an assertion on
/// an inverse property, and in an annotated difference; and the shapes of
/// `read-anonymous` and `rdf-individual-axioms`.
#[test]
fn anonymous_individuals_read_from_rdf_are_written_as_robot_writes_them() {
    for name in ["rdf-anonymous-rewrite", "read-anonymous", "rdf-individual-axioms"] {
        for src in ["owl", "ttl"] {
            assert_eq!(
                convert_fixture(&format!("{name}.{src}"), &format!("{name}-{src}.owl"), &[]),
                fixture_text(&format!("{name}.owl")),
                "{name}.{src} to RDF/XML"
            );
        }
    }
    for (src, expected) in [("owl", "rdf-anonymous-rewrite.owl.ttl"), ("ttl", "rdf-anonymous-rewrite.ttl")] {
        assert_eq!(
            convert_fixture(&format!("rdf-anonymous-rewrite.{src}"), &format!("rdf-anonymous-rewrite-{src}.ttl"), &[]),
            fixture_text(expected),
            "rdf-anonymous-rewrite.{src} to Turtle"
        );
    }
}

/// An RDF/XML document's anonymous individuals are named in the order the
/// reader translates them, as ROBOT 1.9.11 names them: one typed with a named
/// class, or the same as or different from another, as the parse reaches that
/// statement; the rest once the document is complete, pass by pass, in the hash
/// order of the reader's tables. The names are the `_:genid` numbers in
/// functional syntax and the order of the anonymous section in RDF/XML and
/// Turtle.
#[test]
fn an_rdfxml_documents_anonymous_individuals_are_named_as_robot_reads_them() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-anonymous-order.rdf", &format!("rdf-anonymous-order.{ext}"), &[]),
            fixture_text(&format!("rdf-anonymous-order.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A document and the documents it imports are numbered from one count, an
/// import where its importer names it: the importer's nodes after that
/// statement come after the import's, and after those of what the import
/// imports in turn, and a document named twice is numbered where it is first
/// named. An anonymous individual of the importer takes the same name whether
/// the imports are merged into it or left as imports, and whether the imports
/// are found through the catalog beside it or one the command names. As ROBOT
/// 1.9.10 reads `import-numbering/root.owl`, which imports `mid.owl` and then
/// `leaf.owl`, and `root2.owl`, which imports them the other way round, where
/// `mid.owl` imports `leaf.owl` after its first individual.
#[test]
fn an_import_is_numbered_where_its_importer_names_it() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/import-numbering");
    let expected = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    let written = |args: &[&std::ffi::OsStr], out: &str| -> String {
        let path = tmp(out);
        let run = bin().args(args).arg("-o").arg(&path).output().unwrap();
        assert!(run.status.success(), "{out}: {}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        text
    };
    for root in ["root", "root2"] {
        let input = dir.join(format!("{root}.owl"));
        assert_eq!(
            written(&["merge".as_ref(), "-i".as_ref(), input.as_os_str()], &format!("import-numbering-{root}-merge.ofn")),
            expected(&format!("{root}.merge.robot.ofn")),
            "{root} merged"
        );
        assert_eq!(
            written(
                &["convert".as_ref(), "-i".as_ref(), input.as_os_str(), "-f".as_ref(), "ofn".as_ref()],
                &format!("import-numbering-{root}-convert.ofn")
            ),
            expected(&format!("{root}.convert.robot.ofn")),
            "{root} converted"
        );
    }
    let input = dir.join("root.owl");
    assert_eq!(
        written(&["merge".as_ref(), "-i".as_ref(), input.as_os_str()], "import-numbering-root-merge.owl"),
        expected("root.merge.robot.owl"),
        "root merged, as RDF/XML"
    );

    // The same documents with no catalog beside them, and one the command names.
    let apart = tmp("import-numbering-apart");
    let _ = std::fs::remove_dir_all(&apart);
    std::fs::create_dir_all(apart.join("docs")).unwrap();
    for doc in ["root.owl", "mid.owl", "leaf.owl"] {
        std::fs::copy(dir.join(doc), apart.join("docs").join(doc)).unwrap();
    }
    let catalog = apart.join("named.xml");
    std::fs::write(&catalog, expected("catalog-v001.xml").replace("uri=\"", "uri=\"docs/")).unwrap();
    let input = apart.join("docs/root.owl");
    assert_eq!(
        written(
            &["merge".as_ref(), "--catalog".as_ref(), catalog.as_os_str(), "-i".as_ref(), input.as_os_str()],
            "import-numbering-root-named-catalog.ofn"
        ),
        expected("root.merge.robot.ofn"),
        "root merged through a catalog the command names"
    );
    let _ = std::fs::remove_dir_all(&apart);
}

/// Check what `command`, with the options it is given after its name, writes of
/// each input under `tests/fixtures/DIR` against the file recorded for it there.
fn assert_fixture_writes(dir: &str, cases: &[(&str, &str, &str)]) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(dir);
    let mut wrong = Vec::new();
    for (command, input, expected) in cases {
        let out = tmp(&format!("{}-{expected}", dir.file_name().unwrap().to_string_lossy()));
        let run = bin().args(command.split(' ')).arg("-i").arg(dir.join(input)).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{command} {input}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        if written == std::fs::read_to_string(dir.join(expected)).unwrap() {
            let _ = std::fs::remove_file(&out);
        } else {
            wrong.push(format!("{command} {input}: compare {expected} and {}", out.display()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// An id that holds a brace is written with the brace escaped in every
/// clause that names it and in the header, and is read back as the id it is, so
/// `is_a: http://e.org/a\{1\} {source="s"}` has a parent and a qualifier. The
/// `id:` of a frame, a `subsetdef:`, a synonym's type and a `property_value:` are
/// written as they are. As ROBOT 1.9.11 converts both documents.
#[test]
fn an_id_with_a_brace_is_escaped_where_a_clause_names_it() {
    assert_fixture_writes(
        "obo-escaped-ids",
        &[
            ("convert", "braces.ofn", "braces.robot.obo"),
            ("convert", "escaped.obo", "escaped.robot.obo"),
            ("convert", "escaped.obo", "escaped.robot.ofn"),
        ],
    );
}

/// A clause that names ids, quotes a text or says true or false holds that, its
/// qualifiers and a comment, and a document with anything after them is refused, as
/// ROBOT 1.9.11 refuses each of these.
#[test]
fn an_obo_clause_with_more_than_it_holds_is_refused() {
    let convert = |kind: &str, id: &str, clause: &str| {
        let source = tmp("obo-clause.obo");
        let out = tmp("obo-clause.ofn");
        let text = format!("format-version: 1.2\nontology: x\n\n[{kind}]\nid: {id}\nname: a\n{clause}\n");
        std::fs::write(&source, text).unwrap();
        let run = bin().args(["convert", "--check", "false", "-i"]).arg(&source).arg("-o").arg(&out).output().unwrap();
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_file(&out);
        run.status.success()
    };
    for clause in [
        "is_a: X:3 bar",
        "is_a: X:3 {source=\"a\"} bar",
        "is_a: X:3 {source=\"a\"} {source=\"b\"}",
        "is_a: ",
        "relationship: p",
        "relationship: p X:1 X:2",
        "intersection_of: p X:1 X:2\nintersection_of: X:2",
        "union_of: X:3 bar\nunion_of: X:4",
        "equivalent_to: X:3 bar",
        "disjoint_from: X:3 bar",
        "replaced_by: X:3 bar",
        "consider: X:3 bar",
        "property_value: p X:3 xsd:string b",
        "property_value: p \"a\" xsd:string b",
        "def: \"a\" [] b",
        "synonym: \"a\" EXACT [] b",
        "exact_synonym: \"a\" [] b",
    ] {
        assert!(!convert("Term", "X:1", clause), "read: {clause}");
    }
    for clause in [
        "domain: X:3 b",
        "range: X:3 b",
        "inverse_of: q b",
        "transitive_over: q b",
        "holds_over_chain: p q r",
        "holds_over_chain: p",
        "equivalent_to_chain: p q s",
        "intersection_of: p X:1",
    ] {
        assert!(!convert("Typedef", "r", clause), "read: {clause}");
    }
    for clause in ["is_a: X:3  {source=\"a\"}  ! b", "is_a:X:3", "intersection_of: p X:1\nintersection_of: X:2", "xref: X:3 b"] {
        assert!(convert("Term", "X:1", clause), "refused: {clause}");
    }
}

/// A document is read by its own words, though what it imports is read in the
/// middle of it: `nested-documents/root.obo` has the id space, the ontology id
/// and the `[Typedef]`s it states, and not those of the OBO file it imports,
/// which gives the same prefix and the same names other meanings. As ROBOT
/// 1.9.11 converts and merges it.
#[test]
fn an_obo_document_keeps_its_ids_from_the_obo_document_it_imports() {
    assert_fixture_writes(
        "nested-documents",
        &[
            ("convert", "root.obo", "root.convert.robot.ofn"),
            ("convert", "root.obo", "root.convert.robot.obo"),
            ("merge", "root.obo", "root.merge.robot.ofn"),
            ("merge", "root.obo", "root.merge.robot.obo"),
        ],
    );
}

/// The relative IRIs of a document fetched by its IRI are relative to that, and
/// those of a file it imports to the file's, as ROBOT 1.9.11 reads
/// `nested-documents/importing.ttl` behind a server.
#[test]
fn the_import_of_a_fetched_document_has_the_base_of_its_own_file() {
    use std::io::{BufRead as _, Write as _};
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/nested-documents");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let root = format!("http://127.0.0.1:{}/importing.ttl", listener.local_addr().unwrap().port());
    let body = std::fs::read_to_string(dir.join("importing.ttl")).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 && !line.trim().is_empty() {
                line.clear();
            }
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    let out = tmp("import-of-a-fetched-document.ofn");
    let run = bin()
        .args(["merge", "--catalog"])
        .arg(dir.join("catalog-v001.xml"))
        .args(["--input-iri", &root, "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let written = std::fs::read_to_string(&out).unwrap();
    let declared: Vec<&str> = written.lines().filter(|l| l.starts_with("Declaration(")).collect();
    assert_eq!(
        declared,
        [
            format!("Declaration(Class(<file:{}/relative.ttl#a>))", dir.display()),
            format!("Declaration(Class(<{root}#other>))"),
            format!("Declaration(Class(<{root}#own>))"),
        ]
    );
    let _ = std::fs::remove_file(&out);
}

/// An import no catalog maps is what its IRI gives, whatever a file of the same name beside
/// the ontology holds, as ROBOT 1.9.11 has it.
#[test]
fn an_import_with_no_catalog_entry_is_fetched_though_a_file_has_its_name() {
    use std::io::{BufRead as _, Write as _};
    let dir = tmp("import-beside");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let import = format!("http://127.0.0.1:{}/module.ofn", listener.local_addr().unwrap().port());
    let labelled = |label: &str| {
        format!(
            "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<{import}>\n\
             Declaration(Class(<http://x.org/B>))\nAnnotationAssertion(rdfs:label <http://x.org/B> \"{label}\"))\n"
        )
    };
    std::fs::write(dir.join("module.ofn"), labelled("beside")).unwrap();
    std::fs::write(
        dir.join("edit.ofn"),
        format!("Ontology(<http://x.org/edit>\nImport(<{import}>)\nDeclaration(Class(<http://x.org/A>)))\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("labels.rq"),
        "SELECT ?l { ?c <http://www.w3.org/2000/01/rdf-schema#label> ?l }",
    )
    .unwrap();
    let body = labelled("published");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 && !line.trim().is_empty() {
                line.clear();
            }
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    let labels = |chain: &str| {
        let mut args: Vec<&str> = chain.split(' ').collect();
        args.extend(["--query", "labels.rq", "labels.csv"]);
        let run = bin().args(args).current_dir(&dir).output().unwrap();
        assert!(run.status.success(), "{chain}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(dir.join("labels.csv")).unwrap();
        written.lines().map(String::from).collect::<Vec<_>>()
    };
    for chain in ["merge -i edit.ofn query", "query -i edit.ofn --use-graphs true"] {
        assert_eq!(labels(chain), ["l", "published"], "{chain}");
    }
    let catalog = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
                   <uri name=\"IMPORT\" uri=\"module.ofn\"/>\n</catalog>\n";
    std::fs::write(dir.join("catalog-v001.xml"), catalog.replace("IMPORT", &import)).unwrap();
    assert_eq!(labels("merge -i edit.ofn query"), ["l", "beside"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A bare name in an OBO document is one property: the one a `[Typedef]`'s
/// `xref:` names, whatever the xref is; else the document's own when the name is
/// used first as an id, and an oboInOwl one when it is first a qualifier or a tag.
/// The header comes first, then the `[Typedef]`s and the `[Term]`s in the order a
/// hash map holds them. A subset or a synonym type that is tagged as a metadata
/// tag has its `[Typedef]` beside its header line. As ROBOT 1.9.11 converts
/// `obo-names`.
#[test]
fn a_bare_name_in_obo_is_one_property() {
    assert_fixture_writes(
        "obo-names",
        &[
            ("convert", "names.obo", "names.robot.ofn"),
            ("convert", "first-use.obo", "first-use.robot.ofn"),
            ("convert --check false", "first-use.obo", "first-use.robot.obo"),
            ("convert", "tagged-subsets.obo", "tagged-subsets.robot.obo"),
        ],
    );
}

/// A bare name that is an id in one clause and a tag or a qualifier in another is what
/// it is used as first, whatever the id names: a parent, a filler, a frame, an
/// alternate id, a domain. The tags of a frame and the clauses of a tag come in the
/// order the files of `obo-first-uses` try, as ROBOT 1.9.10 reads them.
#[test]
fn an_id_and_a_tag_of_one_name_have_one_address_in_obo() {
    let names =
        ["parent", "parent-first", "frame", "clauses", "in-one-frame", "relations", "renamed", "truth-values", "header"];
    let files: Vec<(String, String)> =
        names.iter().map(|name| (format!("{name}.obo"), format!("{name}.robot.ofn"))).collect();
    let cases: Vec<(&str, &str, &str)> =
        files.iter().map(|(obo, ofn)| ("convert", obo.as_str(), ofn.as_str())).collect();
    assert_fixture_writes("obo-first-uses", &cases);
}

/// A backslash stands for one character in an OBO text, quoted or not: `\W` is a space,
/// `\t` a tab and `\n` a line break in a definition, a synonym, a qualifier, an xref's
/// description and a value alike. As ROBOT 1.9.10 converts `obo-escapes`.
#[test]
fn an_escape_in_a_quoted_obo_text_is_the_character_it_stands_for() {
    assert_fixture_writes("obo-escapes", &[("convert", "quoted.obo", "quoted.robot.ofn")]);
}

/// A synonym with a scope of its own states its text under the property the scope names,
/// as a `property_value:` would: a name of the document, the property of a `[Typedef]`, an
/// id with a prefix or an IRI. Its type and xrefs annotate that, and the name counts among
/// the ones that decide what a bare name stands for. As ROBOT 1.9.10 converts
/// `obo-synonym-scopes`.
#[test]
fn a_synonym_scope_that_is_none_of_the_four_names_a_property() {
    assert_fixture_writes(
        "obo-synonym-scopes",
        &[("convert", "scopes.obo", "scopes.robot.ofn"), ("convert", "names.obo", "names.robot.ofn")],
    );
}

/// `template --external-template` has the row of template strings for every `--template`,
/// whose tables hold a header and data, as ROBOT 1.9.10 builds `external-template`. Of
/// several, the first is read; one with another header, or with nothing below it, fails.
/// A build does as the command does.
#[test]
fn an_external_template_has_the_template_strings_of_every_table() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/external-template");
    let recorded = std::fs::read_to_string(dir.join("both.robot.ofn")).unwrap();
    let out = tmp("external-template.ofn");
    let template = |external: &[&str]| {
        let _ = std::fs::remove_file(&out);
        let mut command = bin();
        command.current_dir(&dir).args(["template", "-t", "animals.csv", "--template", "plants.csv"]);
        for table in external {
            command.args(["-E", table]);
        }
        let run = command.arg("-o").arg(&out).output().unwrap();
        (run.status.success(), String::from_utf8_lossy(&run.stderr).into_owned())
    };
    for external in [&["strings.csv"][..], &["strings.csv", "narrow.csv"]] {
        let (made, said) = template(external);
        assert!(made, "{external:?}: {said}");
        assert_eq!(std::fs::read_to_string(&out).unwrap(), recorded, "{external:?}");
    }
    for (external, reason) in [("narrow.csv", "MISMATCHED ROBOT HEADER"), ("header.csv", "MISSING ROBOT HEADER")] {
        let (made, said) = template(&[external]);
        assert!(!made && said.contains(reason), "{external}: {said}");
        assert!(!out.exists(), "{external}");
    }

    let build = tmp("external-template-build");
    let _ = std::fs::remove_dir_all(&build);
    std::fs::create_dir_all(&build).unwrap();
    for file in ["animals.csv", "plants.csv", "strings.csv"] {
        std::fs::copy(dir.join(file), build.join(file)).unwrap();
    }
    std::fs::write(
        build.join("Makefile"),
        "x.ofn: animals.csv plants.csv strings.csv\n\
         \trobot template -t animals.csv -t plants.csv --external-template strings.csv -o $@\n",
    )
    .unwrap();
    let make = |args: &[&str]| {
        let run = bin().arg("make").args(args).arg("-C").arg(&build).output().unwrap();
        assert!(run.status.success(), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
    };
    make(&["--plan-only", "--regenerate"]);
    std::fs::remove_file(build.join("Makefile")).unwrap();
    make(&["x.ofn"]);
    assert_eq!(std::fs::read_to_string(build.join("x.ofn")).unwrap(), recorded, "built from the plan alone");
    let _ = std::fs::remove_dir_all(&build);
}

/// `$(EXTENDED_PREFIX_MAP)` is the prefix map in the image of the release a build emulates,
/// wherever that image has it, and the last one's where the build emulates none.
#[test]
fn a_build_copies_the_prefix_map_of_the_release_it_emulates() {
    use owlmake::sssom::release::Release;
    let dir = tmp("prefix-map-of-a-release");
    let cases = [
        ("odk-1.6", "emulate_odk_version: 1.6.0\n", Release::V1_6_0),
        ("odk-1.6", "emulate_odk_version: 1.6.1\n", Release::V1_6_1),
        ("odk-1.6", "", Release::V1_7),
        ("odk-1.7", "emulate_odk_version: 1.7.0\n", Release::V1_7),
        ("odk-1.7", "emulate_odk_version: 1.6.1\n", Release::V1_6_1),
        ("odk-1.7", "", Release::V1_7),
    ];
    for (standard_build, emulates, release) in cases {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tmp")).unwrap();
        std::fs::write(dir.join("tiny-edit.obo"), "format-version: 1.2\nontology: tiny\n").unwrap();
        let file = format!("id: tiny\nedit_format: obo\nstandard_build: {standard_build}\n{emulates}");
        std::fs::write(dir.join("owlmake.yaml"), &file).unwrap();
        let run = bin().args(["make", "tmp/obo.epm.json", "-C"]).arg(&dir).output().unwrap();
        assert!(run.status.success(), "{file}: {}", String::from_utf8_lossy(&run.stderr));
        let copied = std::fs::read_to_string(dir.join("tmp/obo.epm.json")).unwrap();
        // Compared, not printed: a map has two thousand prefixes.
        assert!(copied == release.image_prefix_map(), "{file}: not the map of {release:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The datatype of an OBO `property_value:` is one of OWL 2's datatype map, given as
/// `xsd:` and a local name or as an IRI in full. Any other fails the read, and the
/// message names it. ROBOT 1.9.10 reads and refuses the same ones.
#[test]
fn an_obo_value_of_a_datatype_that_does_not_exist_is_refused() {
    let (source, out) = (tmp("obo-datatype.obo"), tmp("obo-datatype.ofn"));
    let convert = |datatype: &str| {
        let clause = format!("property_value: X:p \"v\" {datatype}");
        std::fs::write(&source, format!("format-version: 1.2\nontology: x\n\n[Term]\nid: X:1\n{clause}\n")).unwrap();
        let run = bin().args(["convert", "-i"]).arg(&source).arg("-o").arg(&out).output().unwrap();
        (run.status.success(), String::from_utf8_lossy(&run.stderr).into_owned())
    };
    for refused in [
        "foo", "X:dt", "\"\"", "\"a b\"", "xsd:foo", "xsd:date", "rdf:langString", "rdfs:Literal", "owl:real",
        "http://www.w3.org/2001/XMLSchema#date",
    ] {
        let (read, said) = convert(refused);
        let named = refused.trim_matches('"').replace("xsd:", "http://www.w3.org/2001/XMLSchema#");
        assert!(!read && said.contains(&format!("{named} is not a built in datatype")), "{refused}: {said}");
    }
    for read in [
        "xsd:string", "\"xsd:boolean\"", "http://www.w3.org/2001/XMLSchema#integer",
        "http://www.w3.org/2002/07/owl#real", "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString",
    ] {
        let (read_, said) = convert(read);
        assert!(read_, "{read}: {said}");
    }
    let _ = (std::fs::remove_file(&source), std::fs::remove_file(&out));
}

/// What a functional document asserts of an IRI of several kinds stands in the first
/// section that has an entity of it, declared or only used: what is said of a declared
/// class that annotates another is under Annotation Properties. The kinds of
/// `legal.ofn` may go together and are all declared; those of `illegal.ofn` may not,
/// and no declaration is added. As ROBOT 1.9.10 converts `several-kinds`.
#[test]
fn the_assertions_about_an_iri_stand_in_the_first_section_it_is_in() {
    assert_fixture_writes(
        "several-kinds",
        &[("convert", "legal.ofn", "legal.robot.ofn"), ("convert", "illegal.ofn", "illegal.robot.ofn")],
    );
}

/// A template is a `.csv`, a `.tsv` or a `.tab`, its ending in any case, and what
/// separates its columns goes by that. A file of any other name is no table, whatever it
/// holds, and one that is not there is named. As ROBOT 1.9.10 reads and refuses them.
#[test]
fn a_template_is_a_table_by_the_ending_of_its_name() {
    let dir = tmp("template-endings");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rows = [["ID", "Label"], ["ID", "LABEL"], ["http://example.org/a", "A"]];
    let template = |name: &str| {
        let out = dir.join("out.ofn");
        let _ = std::fs::remove_file(&out);
        let run = bin().arg("template").arg("-t").arg(dir.join(name)).arg("-o").arg(&out).output().unwrap();
        let said = String::from_utf8_lossy(&run.stderr).into_owned();
        assert_eq!(run.status.success(), out.exists(), "{name}: {said}");
        if out.exists() { Ok(std::fs::read_to_string(&out).unwrap()) } else { Err(said) }
    };
    let write = |name: &str, separator: &str| {
        let text: String = rows.iter().map(|row| row.join(separator) + "\n").collect();
        std::fs::write(dir.join(name), text).unwrap();
    };
    for (name, separator) in
        [("a.csv", ","), ("a.CSV", ","), ("a.Csv", ","), (".csv", ","), ("a.tsv", "\t"), ("a.TSV", "\t"), ("a.tab", "\t")]
    {
        write(name, separator);
        let made = template(name).unwrap_or_else(|said| panic!("{name}: {said}"));
        assert!(made.contains("AnnotationAssertion(rdfs:label <http://example.org/a> \"A\""), "{name}: {made}");
    }
    for name in ["a.txt", "a", "a.csv.bak"] {
        write(name, "\t");
        let said = template(name).unwrap_err();
        assert!(said.contains(&format!("FILE TYPE ERROR unrecognized file type for: {}", dir.join(name).display())), "{said}");
    }
    let said = template("none.csv").unwrap_err();
    assert!(said.contains("does not exist") && said.contains("none.csv"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The format of an output is one of the names `--format` takes, in any case, and an
/// extension is read as such a name. Another name for one of the formats is refused, as
/// ROBOT 1.9.10 refuses it.
#[test]
fn a_format_goes_by_one_name() {
    let source = tmp("format-names.ofn");
    std::fs::write(&source, "Ontology(<http://example.org/o>\nDeclaration(Class(<http://example.org/A>))\n)\n").unwrap();
    let convert = |format: &[&str], ending: &str| {
        let out = tmp(&format!("format-names-out.{ending}"));
        let _ = std::fs::remove_file(&out);
        let run = bin().args(["convert", "--check", "false", "-i"]).arg(&source).args(format).arg("-o").arg(&out).output().unwrap();
        let written = out.exists();
        let _ = std::fs::remove_file(&out);
        (run.status.success(), written, String::from_utf8_lossy(&run.stderr).into_owned())
    };
    for name in ["obo", "owl", "ttl", "owx", "omn", "ofn", "json", "OWL", "Ttl"] {
        for (format, ending) in [(&["-f", name][..], "out"), (&[][..], name)] {
            let (made, written, said) = convert(format, ending);
            assert!(made && written, "{format:?} {ending}: {said}");
        }
    }
    for name in ["rdf", "rdfxml", "turtle", "functional", "manchester", "owlxml", "obograph", "xml"] {
        for (format, ending) in [(&["-f", name][..], "out"), (&[][..], name)] {
            let (made, written, said) = convert(format, ending);
            assert!(!made && !written, "{format:?} {ending} was written");
            assert!(said.contains(&format!("INVALID FORMAT ERROR unknown format: {name}")), "{said}");
        }
    }
    let _ = std::fs::remove_file(&source);
}

/// The logical definitions of a document with a
/// `logical-definition-view-relation:` are read under that relation and written
/// without it, those in its `owl-axioms:` as well as the `intersection_of:` ones.
/// As ROBOT 1.9.11 converts `obo-view-relation`.
#[test]
fn logical_definitions_are_under_the_view_relation_of_their_document() {
    assert_fixture_writes(
        "obo-view-relation",
        &[
            ("convert", "relation.obo", "relation.robot.ofn"),
            ("convert", "relation.obo", "relation.robot.obo"),
            ("convert", "three-operands.obo", "three-operands.robot.obo"),
            ("convert --check false", "definitions.ofn", "definitions.robot.obo"),
        ],
    );
}

/// A definition that is not under the view relation cannot be stated in the
/// document, and the command says which one it leaves out.
#[test]
fn a_definition_the_view_relation_leaves_out_is_reported() {
    let out = tmp("view-relation-report.obo");
    let input = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/obo-view-relation/definitions.ofn");
    let run = bin().args(["convert", "--check", "false", "-i"]).arg(input).arg("-o").arg(&out).output().unwrap();
    let said = String::from_utf8_lossy(&run.stderr);
    assert!(
        said.contains("logical-definition-view-relation: has_part") && said.contains("1 are left out of the file: D:1"),
        "{said}"
    );
    let _ = std::fs::remove_file(&out);
}

/// Every clause of an OBO frame is read: each `def:` and `name:`, the qualifiers
/// of the relation axioms, `equivalent_to_chain:` as the chain that also holds the
/// other way, any scope of a synonym type, an xref with spaces or commas in it.
/// Frames of one id are one frame, an alternate id of an alternate id keeps its
/// frame, and a byte that is not UTF-8 is U+FFFD. As ROBOT 1.9.11 converts
/// `obo-clauses`.
#[test]
fn every_clause_of_an_obo_frame_is_read() {
    assert_fixture_writes(
        "obo-clauses",
        &[
            ("convert", "clauses.obo", "clauses.robot.ofn"),
            ("convert --check false", "clauses.obo", "clauses.robot.obo"),
            ("convert", "alternate-ids.obo", "alternate-ids.robot.ofn"),
            ("convert", "alternate-ids.obo", "alternate-ids.robot.obo"),
            ("convert", "not-utf-8.obo", "not-utf-8.robot.ofn"),
            ("convert", "not-utf-8.obo", "not-utf-8.robot.obo"),
        ],
    );
}

/// The imports a document names are numbered where its syntax has them: ahead
/// of its own anonymous individuals in functional syntax, OWL/XML and
/// Manchester syntax, after those of the `owl-axioms:` clause in OBO, and among
/// them in Turtle. A node id of the document is a name of its own, whatever it
/// spells. The individuals of a merged ontology are written in the order of
/// their numbers, whichever document each is from. As ROBOT 1.9.11 converts
/// and merges `import-numbering/syntaxes`, whose `imp1.ofn` imports `deep.owl`.
#[test]
fn an_import_is_numbered_where_each_syntax_names_it() {
    assert_fixture_writes(
        "import-numbering/syntaxes",
        &[
            ("convert", "root.ofn", "ofn.convert.robot.ofn"),
            ("merge", "root.ofn", "ofn.merge.robot.ofn"),
            ("merge", "root.ofn", "ofn.merge.robot.owl"),
            ("merge", "root.ofn", "ofn.merge.robot.ttl"),
            ("merge", "root.ofn", "ofn.merge.robot.omn"),
            ("convert", "root.owx", "owx.convert.robot.ofn"),
            ("merge", "root.owx", "owx.merge.robot.ofn"),
            ("convert", "root.omn", "omn.convert.robot.ofn"),
            ("merge", "root.omn", "omn.merge.robot.ofn"),
            ("convert", "root.obo", "obo.convert.robot.ofn"),
            ("merge", "root.obo", "obo.merge.robot.ofn"),
            ("convert", "root.ttl", "ttl.convert.robot.ofn"),
            ("merge", "root.ttl", "ttl.merge.robot.ofn"),
        ],
    );
}

/// RDF/XML declares a prefix for the namespace of each annotation property the
/// ontology or one it imports has. Those that generate one name are numbered in
/// the order a hash set of the properties of all of them iterates. As ROBOT
/// 1.9.11 converts `imported-prefixes/root.ofn`.
#[test]
fn generated_prefixes_are_numbered_over_the_properties_of_the_imports_too() {
    assert_fixture_writes("imported-prefixes", &[("convert", "root.ofn", "root.robot.owl")]);
}

/// Of the values one annotation property has, RDF/XML and Turtle write the IRIs
/// first, then the anonymous individuals in the order of their node ids, then
/// the literals: of an ontology, of an entity, of an anonymous individual and
/// of an axiom. As ROBOT 1.9.11 converts `anonymous-values.ofn`.
#[test]
fn anonymous_values_are_written_between_iris_and_literals() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("anonymous-values.ofn", &format!("anonymous-values.{ext}"), &[]),
            fixture_text(&format!("anonymous-values.robot.{ext}")),
            "{ext}"
        );
    }
}

/// Functional syntax names the imports of an ontology in the order of their
/// IRIs, namespace before local name, and a local name starts no earlier than
/// at a letter: `components/2DFTU.owl` is `DFTU.owl` in `components/2`, after
/// all of `components/`. As ROBOT 1.9.11 converts `import-order/root.ofn`.
#[test]
fn functional_syntax_names_imports_in_the_order_of_their_iris() {
    assert_fixture_writes("import-order", &[("convert", "root.ofn", "root.robot.ofn")]);
}

/// An import that only its own IRI leads to is numbered where the document names
/// it as one in a file is, and is fetched once: `import-numbering/syntaxes`
/// with its imports behind a server merges as it does through a catalog.
#[test]
fn a_fetched_import_is_numbered_where_its_importer_names_it() {
    use std::io::{BufRead as _, Write as _};
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/import-numbering/syntaxes");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}/", listener.local_addr().unwrap().port());
    let served = |file: &str| {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        ["imp1.owl", "imp2.owl", "deep.owl"].iter().fold(text, |text, name| {
            text.replace(&format!("Import(<http://example.org/{name}>)"), &format!("Import(<{base}{name}>)"))
        })
    };
    let documents: std::collections::HashMap<&str, String> =
        [("/imp1.owl", served("imp1.ofn")), ("/imp2.owl", served("imp2.owl")), ("/deep.owl", served("deep.owl"))].into();
    let root = tmp("fetched-imports-root.ofn");
    std::fs::write(&root, served("root.ofn").replace("Import(ex:imp1.owl)", &format!("Import(<{base}imp1.owl>)"))).unwrap();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            let mut header = String::new();
            while reader.read_line(&mut header).unwrap_or(0) > 0 && !header.trim().is_empty() {
                header.clear();
            }
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
            let body = documents.get(path.as_str()).cloned().unwrap_or_default();
            log.lock().unwrap().push(path);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    let out = tmp("fetched-imports.ofn");
    let run = bin().arg("merge").arg("-i").arg(&root).arg("-o").arg(&out).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        std::fs::read_to_string(dir.join("ofn.merge.robot.ofn")).unwrap()
    );
    assert_eq!(*asked.lock().unwrap(), ["/imp2.owl", "/imp1.owl", "/deep.owl"]);
    let _ = std::fs::remove_file(&root);
    let _ = std::fs::remove_file(&out);
}

/// What an ontology of a document's imports takes an IRI for, declared there or
/// only used, the document's own RDF is read with: which assertion a statement
/// makes, whether a restriction, a domain or a range is of data, and which
/// kind of property a sub-, an equivalent or a disjoint property is. Of a
/// property they have as an annotation property and as another kind too, a
/// literal makes an annotation and an IRI an object property assertion; one
/// nothing gives a kind is an annotation property. As ROBOT 1.9.11 converts and merges `import-kinds/root.owl`, which
/// imports `imp.ofn`, and that `deep.owl`, and the Turtle ROBOT writes of it.
#[test]
fn an_rdf_document_takes_the_kinds_of_entities_from_its_imports() {
    assert_fixture_writes(
        "import-kinds",
        &[
            ("convert", "root.owl", "root.robot.ofn"),
            ("convert", "root.owl", "root.robot.ttl"),
            ("convert", "root.owl", "root.robot.owl"),
            ("convert", "root.owl", "root.robot.owx"),
            ("convert", "root.owl", "root.robot.omn"),
            ("convert", "root.ttl", "turtle.robot.ofn"),
            ("merge", "root.owl", "merged.robot.ofn"),
        ],
    );
}

/// A property that an RDF document has as an object property and its import as a data
/// property, or the other way round, is both to the document's statements, and so is
/// one the import has as both. A property the document declares symmetric is declared
/// an object property by it, whatever the import declares. As ROBOT 1.9.11 converts
/// `import-kinds/second-kind.ttl`, which imports `second-kind-import.ttl`.
#[test]
fn a_property_has_its_import_s_kind_beside_the_document_s() {
    assert_fixture_writes(
        "import-kinds",
        &[
            ("convert", "second-kind.ttl", "second-kind.robot.ofn"),
            ("convert", "second-kind.ttl", "second-kind.robot.owl"),
        ],
    );
}

/// The kinds the properties of an RDF document have by its `rdfs:subPropertyOf`
/// statements, where it does not type both: the super-property's passes to the
/// sub-property, unless it is a data property, and the sub-property's to a
/// super-property without one, in the order of the document. An inverse and an
/// existential restriction to a datatype say the kind too. The use of a property
/// about a class or an individual says nothing: an annotation property under one
/// that annotates a class is an annotation property and nothing else. As ROBOT
/// 1.9.11 converts and merges them.
#[test]
fn an_rdf_document_s_sub_properties_have_the_kinds_its_statements_pass_on() {
    assert_fixture_writes(
        "property-kinds",
        &[
            ("merge", "annotates-a-class.owl", "annotates-a-class.merge.robot.owl"),
            ("convert", "kinds.ttl", "kinds.convert.robot.ofn"),
            ("convert", "kinds.ttl", "kinds.convert.robot.owl"),
            ("merge", "kinds.ttl", "kinds.merge.robot.ttl"),
        ],
    );
}

/// A blank node of an RDF document is the expression that the statement naming it wants
/// and that its own statements describe, whatever class or datatype its type says it is:
/// a union typed as a restriction or a datatype is a union of classes where a class is
/// wanted, and a restricted datatype typed as a class is one where a data range is. As
/// ROBOT 1.9.11 converts `classes.ttl` and `data-ranges.ttl`.
#[test]
fn an_unnamed_expression_is_read_by_what_it_describes_and_not_by_its_type() {
    assert_fixture_writes(
        "wrongly-typed",
        &[
            ("convert", "classes.ttl", "classes.robot.ofn"),
            ("convert", "classes.ttl", "classes.robot.owl"),
            ("convert", "classes.ttl", "classes.robot.ttl"),
            ("convert", "data-ranges.ttl", "data-ranges.robot.ofn"),
            ("convert", "data-ranges.ttl", "data-ranges.robot.owl"),
            ("convert", "data-ranges.ttl", "data-ranges.robot.ttl"),
        ],
    );
}

/// The axiom that uses a data range where a class is wanted, or a restriction where a
/// data range is, is kept, with a class or a datatype of the reader's own making in the
/// place of the expression. A facet of the data range annotates its node. As ROBOT 1.9.11
/// converts `no-class.ttl` and `no-data-range.ttl`.
#[test]
fn an_unnamed_expression_of_the_wrong_kind_leaves_its_axiom() {
    assert_fixture_writes(
        "wrongly-typed",
        &[
            ("convert", "no-class.ttl", "no-class.robot.ofn"),
            ("convert", "no-class.ttl", "no-class.robot.owl"),
            ("convert", "no-class.ttl", "no-class.robot.ttl"),
            ("convert", "no-data-range.ttl", "no-data-range.robot.ofn"),
            ("convert", "no-data-range.ttl", "no-data-range.robot.owl"),
            ("convert", "no-data-range.ttl", "no-data-range.robot.ttl"),
        ],
    );
}

/// A property that an RDF document types as several kinds is used as one of them by
/// each statement. A range is an annotation property's where the property is one,
/// unless it is a class or a datatype without a name; a domain is an object
/// property's before a data property's, and a data property's before an annotation
/// property's. A literal is the value of an annotation where the property is an
/// annotation property, and every other statement of an object property that is a
/// data property too is about the object property. `several.ttl` holds each kind of
/// statement about properties of each combination of kinds. As ROBOT 1.9.11
/// converts it.
#[test]
fn a_property_of_several_kinds_is_the_one_each_statement_uses_it_as() {
    assert_fixture_writes("property-kinds", &[("convert", "several.ttl", "several.robot.ofn")]);
}

/// A property is an object and a data property where an RDF document types it as a data
/// property and as symmetric, transitive or the like, limits it to values of a datatype
/// as an object property, or places it below an object property as a data property. Its
/// literals are data and its other values individuals, and a count of its values or a
/// key is the object property's. A sub-property axiom between two of them is about the
/// kind they have where the document states it. As ROBOT 1.9.11 converts
/// `object-and-data.ttl`.
#[test]
fn an_object_property_that_is_a_data_property_too_is_read_as_each() {
    assert_fixture_writes(
        "property-kinds",
        &[
            ("convert", "object-and-data.ttl", "object-and-data.robot.ofn"),
            ("convert", "object-and-data.ttl", "object-and-data.robot.owl"),
        ],
    );
}

/// Two properties that are both object and data properties are equivalent or disjoint as
/// each, whichever kind the document gives first, and as the one kind they share where
/// one of them is a single kind. An annotation is of both equivalences, and of a
/// disjointness it makes one of data properties alone. As ROBOT 1.9.11 converts
/// `pairs.ttl`.
#[test]
fn two_properties_of_both_kinds_are_related_as_each() {
    assert_fixture_writes(
        "property-kinds",
        &[("convert", "pairs.ttl", "pairs.robot.ofn"), ("convert", "pairs.ttl", "pairs.robot.owl")],
    );
}

/// The properties of an `owl:AllDisjointProperties` list are object properties where the
/// first of them is one, and data properties otherwise, annotation properties too: what
/// else the document says of those is of data properties, but for the values they have.
/// A list that comes back to a cell of its own ends there. As ROBOT 1.9.11 converts
/// `lists.ttl` and `list-loop.ttl`.
#[test]
fn a_list_of_disjoint_properties_is_of_the_kind_of_its_first() {
    assert_fixture_writes(
        "property-kinds",
        &[("convert", "lists.ttl", "lists.robot.ofn"), ("convert", "list-loop.ttl", "list-loop.robot.ofn")],
    );
}

/// A document of `rdf-nodes` beside what ROBOT 1.9.11 converts it to in functional syntax,
/// RDF/XML and Turtle (`scripts/gen_rdf_nodes_fixture.sh`).
fn assert_rdf_nodes_as_robot(input: &str) {
    let name = input.rsplit_once('.').unwrap().0;
    let expected = ["ofn", "owl", "ttl"].map(|ext| format!("robot/{name}.{ext}"));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rdf-nodes");
    let mut wrong = Vec::new();
    for expected in &expected {
        let out = tmp(&format!("rdf-nodes-{}", expected.replace('/', "-")));
        let run = bin().args(["convert", "-i"]).arg(dir.join(input)).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{input}: {}", String::from_utf8_lossy(&run.stderr));
        if std::fs::read_to_string(&out).unwrap() == std::fs::read_to_string(dir.join(expected)).unwrap() {
            let _ = std::fs::remove_file(&out);
        } else {
            wrong.push(format!("compare {expected} and {}", out.display()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A node that states an axiom, as one of type `owl:AllDisjointClasses` or `owl:Axiom`,
/// states it where the node has an IRI as where it is blank, and its annotations are the
/// axiom's. What else the document says of the IRI, as that it is an individual of a
/// class, is about what else it names; so are the values a blank one has of object and
/// data properties.
#[test]
fn an_axiom_node_with_an_iri_states_its_axiom() {
    assert_rdf_nodes_as_robot("named-blocks.ttl");
    assert_rdf_nodes_as_robot("named-blocks-xml.owl");
}

/// The cells of an RDF list may have IRIs, in each place a list stands.
#[test]
fn a_list_whose_cells_have_iris_is_read() {
    assert_rdf_nodes_as_robot("named-lists.ttl");
}

/// Each thing that has a list has all of it, where the document gives several the same one
/// or an equal one, and the axiom of each keeps its annotations. An axiom of an expression that only the `owl:Axiom` node annotating it states is read,
/// and a node with a part stated twice is read by one of the two.
#[test]
fn a_list_of_several_things_and_an_axiom_its_annotation_states_are_read() {
    assert_rdf_nodes_as_robot("shared-lists.ttl");
    assert_rdf_nodes_as_robot("equal-lists.ttl");
}

/// Two uses of one list whose cells have IRIs have all of it, both of them.
#[test]
fn a_list_with_an_iri_is_that_of_each_thing_that_has_it() {
    let (src, out) = (tmp("a-list-of-two.ttl"), tmp("a-list-of-two.ofn"));
    std::fs::write(
        &src,
        "@prefix ex: <http://example.org/> .\n\
         @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n\
         ex:o a owl:Ontology .\n\
         ex:A a owl:Class ; owl:unionOf ex:l .\n\
         ex:B a owl:Class ; owl:unionOf ( ex:p ex:q ) .\n\
         [] a owl:AllDisjointClasses ; owl:members ex:l .\n\
         ex:l rdf:first ex:C ; rdf:rest ex:m . ex:m rdf:first ex:D ; rdf:rest rdf:nil .\n",
    )
    .unwrap();
    let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let made = std::fs::read_to_string(&out).unwrap();
    for axiom in [
        "EquivalentClasses(ex:A ObjectUnionOf(ex:C ex:D))",
        "EquivalentClasses(ex:B ObjectUnionOf(ex:p ex:q))",
        "DisjointClasses(ex:C ex:D)",
    ] {
        assert!(made.lines().any(|line| line == axiom), "{axiom} is not in\n{made}");
    }
    let _ = (std::fs::remove_file(&src), std::fs::remove_file(&out));
}

/// A name defined by a connective of its own, as `ex:N owl:unionOf ( … )`, is a class
/// equivalent to the expression, whatever the document declares it, or if it does not.
#[test]
fn a_name_defined_by_a_connective_is_an_equivalent_class() {
    assert_rdf_nodes_as_robot("named-definitions.ttl");
}

/// Where such a definition lists literals, or holds another thing that only a data range
/// does, and the name is not a class alone, it defines a datatype: a class expression
/// would have none of the literals.
#[test]
fn a_datatype_defined_by_its_literals_keeps_them() {
    assert_fixture_writes("rdf-nodes", &[("convert", "literal-definitions.ttl", "literal-definitions.ofn")]);
}

/// That a name is equivalent to a datatype defines a datatype, and that one is equivalent
/// to a class makes it a class, whatever the document declares it, or if it does not.
#[test]
fn what_is_equivalent_is_of_the_kind_the_other_is() {
    assert_rdf_nodes_as_robot("equivalent-kinds.ttl");
}

/// Two names of which nothing says that they are classes are classes where they are said to
/// be equivalent, and a property is of the kind of the one it is equivalent to or disjoint
/// with. The statement is read, so it is none of those that are named as left out: two
/// properties of no known kind, and what is said to be equivalent to itself. `--strict`
/// reads none of them.
#[test]
fn equivalents_that_nothing_declares_are_read_and_not_named_as_left_out() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rdf-nodes");
    let out = tmp("undeclared-equivalents.ofn");
    let convert = |options: &[&str]| {
        let _ = std::fs::remove_file(&out);
        let input = dir.join("undeclared-equivalents.ttl");
        let run = bin().arg("convert").args(options).arg("-i").arg(input).arg("-o").arg(&out).output().unwrap();
        let said = String::from_utf8_lossy(&run.stdout).into_owned() + &String::from_utf8_lossy(&run.stderr);
        (run.status.success(), said)
    };
    let (read, said) = convert(&[]);
    assert!(read, "{said}");
    let expected = std::fs::read_to_string(dir.join("undeclared-equivalents.ofn")).unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), expected);
    assert!(said.contains("contains 2 triple(s) that could not be parsed"), "{said}");
    for left in ["ex/g1> <owl#equivalentProperty> <ex/g2>", "ex/h1> <owl#equivalentClass> <ex/h1>"] {
        let left = left.replace("ex/", "http://example.org/").replace("owl#", "http://www.w3.org/2002/07/owl#");
        assert!(said.contains(&left), "{left}: {said}");
    }
    let (read, said) = convert(&["--strict"]);
    assert!(!read && !out.exists(), "{said}");
}

/// The members of an `owl:AllDisjointProperties` list that holds the inverse of a property
/// are object properties, data properties too: only an object property has an inverse.
#[test]
fn a_list_of_disjoint_properties_with_an_inverse_is_of_object_properties() {
    assert_rdf_nodes_as_robot("lists-with-an-inverse.ttl");
    // The first member decides the kind where there is no inverse.
    let (src, out) = (tmp("a-data-property-first.ttl"), tmp("a-data-property-first.ofn"));
    std::fs::write(
        &src,
        "@prefix ex: <http://example.org/> .\n\
         @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
         ex:o a owl:Ontology .\n\
         ex:p a owl:ObjectProperty . ex:d a owl:DatatypeProperty .\n\
         [] a owl:AllDisjointProperties ; owl:members ( ex:d ex:p [ owl:inverseOf ex:p ] ) ; rdfs:comment \"c\" .\n",
    )
    .unwrap();
    let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let made = std::fs::read_to_string(&out).unwrap();
    let axiom = "DisjointObjectProperties(Annotation(rdfs:comment \"c\") ex:d ex:p ObjectInverseOf(ex:p))";
    assert!(made.lines().any(|line| line == axiom), "{made}");
    let _ = (std::fs::remove_file(&src), std::fs::remove_file(&out));
}

/// An axiom node annotates an axiom of an inverse property where it names a copy of the
/// inverse, as OWLTools writes it, and each of two that annotate one statement does.
#[test]
fn an_axiom_of_an_inverse_keeps_its_annotation_where_the_node_has_a_copy() {
    assert_rdf_nodes_as_robot("copied-inverses.ttl");
}

/// A node with an IRI that is typed as one that states an axiom or an annotation, and has
/// none of what that is about, is no individual of a class of that name: nothing is read
/// from what is said of it, and the log names each statement.
#[test]
fn an_axiom_node_with_an_iri_and_no_parts_is_no_individual() {
    assert_rdf_nodes_as_robot("blocks-without-parts.ttl");
}

/// A document that says that properties are disjoint and lists none for it is refused, also
/// where the node's list is the one of classes that it says are disjoint.
#[test]
fn disjoint_properties_without_a_list_are_refused() {
    let head = "@prefix ex: <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\nex:o a owl:Ontology .\n";
    for said_of in [
        "a owl:AllDisjointClasses , owl:AllDisjointProperties ; owl:members ( ex:p ex:q ) .",
        "a owl:AllDisjointProperties .",
    ] {
        let source = tmp("no-list-of-properties.ttl");
        std::fs::write(&source, format!("{head}ex:n {said_of}\n")).unwrap();
        let out = tmp("no-list-of-properties.ofn");
        let run = bin().args(["convert", "-i"]).arg(&source).arg("-o").arg(&out).output().unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success(), "{said_of}: {said}");
        assert!(
            said.contains("the owl:AllDisjointProperties http://example.org/n has no owl:members for them"),
            "{said_of}: {said}"
        );
    }
}

/// Two axioms that differ only in whether they restrict an object or a data property are
/// written alike in RDF, and each is written.
#[test]
fn restrictions_of_an_object_and_a_data_property_are_both_written() {
    assert_rdf_nodes_as_robot("written-alike.ofn");
}

/// One node may annotate the annotations of several axioms, as where they are annotated
/// alike. What it is annotated with itself is an annotation of the first axiom read.
#[test]
fn a_node_that_annotates_two_annotations_keeps_its_own_for_the_first() {
    assert_rdf_nodes_as_robot("shared-annotation-nodes.owl");
}

/// A document of `written-order` beside what `tool`, ROBOT 1.9.11 or the ODK's OWLTools,
/// converts it to (`scripts/gen_written_order_fixture.sh`), in each of `formats`.
fn assert_written_in_order(tool: &str, input: &str, formats: &[&str]) {
    assert_written_as("written-order", tool, input, formats);
}

/// The document `input` of the folder `fixtures` beside what `tool` converts it to, in each
/// of `formats`: the file of its name in the folder of the tool's.
fn assert_written_as(fixtures: &str, tool: &str, input: &str, formats: &[&str]) {
    let name = std::path::Path::new(input).file_stem().unwrap().to_str().unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(fixtures);
    let mut wrong = Vec::new();
    for format in formats {
        let expected = format!("{tool}/{name}.{format}");
        let out = tmp(&format!("{fixtures}-{}", expected.replace('/', "-")));
        let mut run = bin();
        match (tool, *format) {
            ("robot", _) => run.args(["convert", "-i"]).arg(dir.join(input)).arg("-o"),
            (_, "owl") => run.arg("owltools").arg(dir.join(input)).arg("-o"),
            (_, format) => run.arg("owltools").arg(dir.join(input)).args(["-o", "-f", format]),
        };
        let run = run.arg(&out).output().unwrap();
        assert!(run.status.success(), "{input}: {}", String::from_utf8_lossy(&run.stderr));
        if std::fs::read_to_string(&out).unwrap() == std::fs::read_to_string(dir.join(&expected)).unwrap() {
            let _ = std::fs::remove_file(&out);
        } else {
            wrong.push(format!("compare {expected} and {}", out.display()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Equivalences of three or more members of one class, or property, that state a pair in
/// common state it once, and each has the rest of its members: in a node of its own where
/// the pair is another's, which two plain axioms write in full and an annotated one names.
#[test]
fn equivalences_that_state_a_pair_in_common_keep_their_other_members() {
    assert_written_in_order("robot", "shared-pairs.ofn", &["owl", "ttl"]);
    assert_written_in_order("owltools", "shared-pairs.ofn", &["owl", "ttl"]);
}

/// An individual's edges to those it is the same as are in the order in which its graph
/// states them, and one that two samenesses state is stated once, its object named or
/// anonymous. A graph that reaches the anonymous member of another individual's sameness
/// states that one, and the block of the other then has neither the sameness nor a type.
/// The edges of classes and of properties that are equivalent are in that order too.
#[test]
fn samenesses_that_state_a_pair_in_common_state_it_once() {
    assert_written_in_order("robot", "shared-samenesses.ofn", &["owl", "ttl"]);
}

/// A prefix has any name in functional syntax that is a word there and begins with no
/// digit, as `_n:`, `n.:`, `-n:`, `a+b:` and `a#b:`, and only what begins with `_:` names
/// an anonymous individual: `n_:A` is an abbreviated IRI. In Manchester syntax one may
/// begin with a digit too. As ROBOT 1.9.11 converts the documents of `prefix-names`. What
/// `--add-prefix` writes is read back, and what is wrong with a document is said in its
/// own words.
#[test]
fn a_prefix_has_any_name_that_is_a_word() {
    assert_written_as("prefix-names", "robot", "names.ofn", &["ofn", "ttl"]);
    assert_written_as("prefix-names", "robot", "frames.omn", &["ofn", "omn"]);
    let input = tmp("prefix-named.ofn");
    let document = "Ontology(<http://example.org/o>\nDeclaration(Class(<http://example.org/n/A>))\n)\n";
    std::fs::write(&input, document).unwrap();
    for (name, format) in ["_n", "n.", "a+b"].into_iter().flat_map(|name| [(name, "ofn"), (name, "omn")]) {
        let (named, again) = (tmp(&format!("prefix-named-1.{format}")), tmp(&format!("prefix-named-2.{format}")));
        let prefix = format!("{name}: http://example.org/n/");
        let run = bin().args(["--add-prefix", &prefix, "convert", "-i"]).arg(&input).arg("-o").arg(&named).output().unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&named).unwrap();
        assert!(written.contains(&format!("{name}:A")), "{name}: {written}");
        let run = bin().args(["convert", "-i"]).arg(&named).arg("-o").arg(&again).output().unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&again).unwrap(), written, "{name}");
        let _ = (std::fs::remove_file(named), std::fs::remove_file(again));
    }
    std::fs::write(&input, "Prefix(a+b:=<http://example.org/n/>)\nOntology(\nDeclaration(Class(a+b:A) a+b:B)\n)\n").unwrap();
    let run = bin().args(["convert", "-i"]).arg(&input).arg("-o").arg(tmp("prefix-named.owl")).output().unwrap();
    let said = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success() && said.contains("--> 3:19"), "{said}");
    assert!(said.contains("3 | Declaration(Class(a+b:A) a+b:B)"), "{said}");
    let _ = std::fs::remove_file(input);
}

/// A rule read from functional syntax has its atoms in the order it states them, and
/// `owltools` has them in that of a hash set.
#[test]
fn the_atoms_of_a_rule_are_in_the_order_each_tool_keeps_them_in() {
    assert_written_in_order("robot", "rule-atoms.ofn", &["owl", "ttl"]);
    assert_written_in_order("owltools", "rule-atoms.ofn", &["owl", "ttl"]);
}

/// The element of a property is named by the XML name its IRI ends in, which stops at a
/// character no XML name has, as `×` and a dash, and goes on past a letter of any script.
/// Turtle gives the IRI as it is, an `&` in it and one that is all name among them.
/// (`scripts/gen_element_names_fixture.sh`)
#[test]
fn a_property_is_named_by_the_xml_name_its_iri_ends_in() {
    for tool in ["robot", "owltools"] {
        for input in ["names.ofn", "ampersand.ofn", "attributes.ofn"] {
            assert_written_as("element-names", tool, input, &["owl", "ttl"]);
        }
    }
}

/// Turtle binds the prefixes `xml` and `xmlns` to any namespace, though XML has its own for
/// each.
#[test]
fn turtle_has_the_prefixes_xml_reserves() {
    for tool in ["robot", "owltools"] {
        assert_written_as("element-names", tool, "reserved-prefixes.ofn", &["ttl"]);
    }
}

/// RDF/XML names an element by the property of an assertion or an annotation. Where the
/// property has no XML name, or a prefix that is none, nothing is written and the message
/// names the property. Turtle states it.
#[test]
fn a_property_that_can_name_no_element_is_refused_in_rdfxml() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/element-names");
    let refused = std::fs::read_to_string(dir.join("robot/refused.txt")).unwrap();
    assert_eq!(refused.lines().count(), 8);
    for line in refused.lines() {
        let (document, message) = line.split_once('\t').unwrap();
        // `owltools` writes a document of OWL/XML with none of the prefixes it has.
        let tools: &[&str] = if document.ends_with(".owx") { &["robot"] } else { &["robot", "owltools"] };
        for tool in tools {
            let out = tmp(&format!("element-names-{tool}-{document}.owl"));
            let mut run = bin();
            match *tool {
                "robot" => run.args(["convert", "-i"]),
                _ => run.arg("owltools"),
            };
            let run = run.arg(dir.join("refused").join(document)).arg("-o").arg(&out).output().unwrap();
            let said = String::from_utf8_lossy(&run.stderr);
            assert!(!run.status.success(), "{document}, {tool}: {}", std::fs::read_to_string(&out).unwrap());
            assert!(said.contains(message), "{document}, {tool}: {said}");
            assert_eq!(std::fs::read_to_string(&out).unwrap_or_default(), "", "{document}, {tool}");
        }
        assert_written_as("element-names", "robot", &format!("refused/{document}"), &["ttl"]);
    }
}

/// A mirrored document has the default namespace it had: an element without a prefix is a
/// property of that one, and one of the ontology's own namespace has a prefix.
#[test]
fn an_element_without_a_prefix_is_of_the_default_namespace_of_its_document() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/element-names");
    let out = tmp("element-names-mirror");
    let run = bin()
        .args(["mirror", "-i"])
        .arg(dir.join("default-namespace.owl"))
        .arg("-d")
        .arg(&out)
        .arg("-o")
        .arg(out.join("catalog.xml"))
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap();
    assert_eq!(read(out.join("example.org/o")), read(dir.join("robot/mirrored.owl")));
}

/// The literals of a list, and the facets of a datatype, are written in one order, whatever
/// the document they were read from: a literal that states no datatype is ordered as the
/// document it is written to orders it.
#[test]
fn the_literals_of_a_data_range_are_in_the_order_of_the_document_written() {
    assert_written_in_order("robot", "literals.ttl", &["ofn", "owl", "omn"]);
}

/// In functional syntax the heading over an entity whose IRI is a namespace the document
/// has a prefix for gives it as the prefix alone. One with a name after the namespace has
/// its own, and a line of a literal that reads as a heading is left as it is.
#[test]
fn the_heading_of_an_entity_named_as_a_prefix_is_the_prefix() {
    assert_written_in_order("robot", "prefixes-alone.ofn", &["ofn"]);
    assert_written_in_order("owltools", "prefixes-alone.ofn", &["ofn"]);
}

/// Of annotated equivalences and samenesses that have members in common, each states its
/// pairs, a pair of two is stated once, and the annotations of each pair follow in the
/// order of their nodes. OWLTools has each axiom in the block of each of its members.
#[test]
fn the_pairs_of_equivalences_with_members_in_common_are_in_the_order_of_their_nodes() {
    assert_written_in_order("robot", "annotated-chains.ofn", &["owl", "ttl"]);
    assert_written_in_order("owltools", "annotated-chains.ofn", &["owl", "ttl"]);
}

/// A general axiom's frame in Manchester syntax stands where a hash table of the classes
/// they are about has it, and the class that fills the table does not make it grow.
#[test]
fn the_frames_of_general_axioms_are_in_the_order_of_their_table() {
    assert_written_in_order("robot", "general-classes.ofn", &["omn"]);
    assert_written_in_order("owltools", "general-classes.ofn", &["omn"]);
}

/// A property or a class that an imported ontology has as one kind and this one uses as
/// another has no type here where the two cannot be the same thing.
#[test]
fn what_an_import_has_as_another_kind_is_given_no_type() {
    assert_written_in_order("robot", "importing-kinds.ofn", &["owl", "ttl"]);
}

/// The declarations a document adds, of what neither it nor an import declares, are in the
/// order of a hash table that the ontology and then each import filled.
#[test]
fn added_declarations_are_in_the_order_the_imports_name_the_entities() {
    assert_written_in_order("robot", "diamond-root.ofn", &["owx", "ofn"]);
}

/// OWLTools writes a node wherever a statement names it. An axiom with an annotation that
/// is annotated is written inside that annotation's node, with an id, and axioms of one
/// block that have an equal such annotation share its node. An anonymous individual has an
/// id where the ontology names it more than once. Turtle has an id where a node with one
/// is named, and the node after the block.
#[test]
fn owltools_writes_annotated_annotations_and_anonymous_individuals_in_place() {
    assert_written_in_order("owltools", "annotated-annotations.ofn", &["owl", "ttl"]);
    assert_written_in_order("owltools", "anonymous-individuals.ofn", &["owl", "ttl"]);
}

/// Anonymous individuals that only name each other have no place in OWLTools' layout. The
/// document is written as its plain RDF, and holds them.
#[test]
fn owltools_keeps_anonymous_individuals_that_only_name_each_other() {
    let (source, out) = (tmp("each-other.ofn"), tmp("each-other.owl"));
    std::fs::write(
        &source,
        "Prefix(ex:=<http://example.org/>)\nOntology(<http://example.org/o>\n\
         ObjectPropertyAssertion(ex:p _:a _:b)\nObjectPropertyAssertion(ex:p _:b _:a)\n)\n",
    )
    .unwrap();
    let run = bin().arg("owltools").arg(&source).arg("-o").arg(&out).output().unwrap();
    assert!(run.status.success());
    let said = String::from_utf8_lossy(&run.stderr);
    assert!(said.contains("cannot state 2 axiom(s)"), "{said}");
    let written = std::fs::read_to_string(&out).unwrap();
    assert_eq!(written.matches("<ex:p").count(), 2, "{written}");
}

/// An object property with a literal for a value, and a data property with a value that is
/// no literal, are kept as annotations, and the log has an error for each such statement.
#[test]
fn a_value_that_is_not_of_its_propertys_kind_is_an_error_in_the_log() {
    let (source, out) = (tmp("wrong-values.ttl"), tmp("wrong-values.ofn"));
    std::fs::write(
        &source,
        "@prefix ex: <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         ex:o a owl:Ontology .\nex:p a owl:ObjectProperty .\nex:d a owl:DatatypeProperty .\n\
         ex:x ex:p \"a text\" , ex:y ; ex:d ex:y , \"5\" .\n",
    )
    .unwrap();
    let run = bin().args(["convert", "-i"]).arg(&source).arg("-o").arg(&out).output().unwrap();
    assert!(run.status.success());
    let said = String::from_utf8_lossy(&run.stdout);
    let errors: Vec<&str> = said.lines().filter(|l| l.contains(" ERROR ")).collect();
    assert_eq!(errors.len(), 2, "{said}");
    assert!(
        errors[0].ends_with(
            "<http://example.org/d> is a data property, and has a value that is not a literal; kept as an annotation: \
             AnnotationAssertion(<http://example.org/d> <http://example.org/x> <http://example.org/y>)"
        ),
        "{said}"
    );
    assert!(
        errors[1].ends_with(
            "<http://example.org/p> is an object property, and has a literal for a value; kept as an annotation: \
             AnnotationAssertion(<http://example.org/p> <http://example.org/x> \"a text\")"
        ),
        "{said}"
    );
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("AnnotationAssertion(ex:p ex:x \"a text\")"), "{written}");
    assert!(written.contains("AnnotationAssertion(ex:d ex:x ex:y)"), "{written}");
}

/// A property is an annotation property by its `rdfs:domain` where no other
/// statement of an RDF document gives it a kind, and what is
/// `owl:FunctionalProperty` alone has no kind and is not read. What is typed
/// `owl:DeprecatedProperty` or `owl:DeprecatedClass` is annotated `owl:deprecated
/// true`. As ROBOT 1.9.11 converts `untyped.ttl`.
#[test]
fn an_rdf_document_s_domains_and_deprecated_types_are_read() {
    assert_fixture_writes("property-kinds", &[("convert", "untyped.ttl", "untyped.robot.ofn")]);
}

/// An axiom that uses a property as an annotation property is the one of the
/// property's own kind where the ontology and its imports declare the property
/// once, as an object or a data property: an assertion about an individual, a
/// domain, a range, a sub-property axiom. One that cannot be is left as it is,
/// and so is every axiom of a property declared as two things, or as none, and
/// what annotates an axiom or the ontology. It holds of what an import says of a
/// property that only its importer declares. An ontology with such an axiom,
/// corrected or not, declares what it names itself and leaves what only its
/// imports name to them. As ROBOT 1.9.11 converts and merges
/// `declared-properties`.
#[test]
fn an_axiom_fits_the_kind_its_property_is_declared_as() {
    assert_fixture_writes(
        "declared-properties",
        &[
            ("convert", "root.ofn", "root.convert.robot.ofn"),
            ("convert", "root.ofn", "root.convert.robot.owl"),
            ("convert", "root.ofn", "root.convert.robot.owx"),
            ("merge", "root.ofn", "root.merge.robot.ofn"),
            ("convert", "uncorrectable.ofn", "uncorrectable.convert.robot.ofn"),
            ("convert", "uncorrectable.ofn", "uncorrectable.convert.robot.owx"),
            ("convert", "alone.ofn", "alone.convert.robot.ofn"),
            ("convert", "alone.ofn", "alone.convert.robot.ttl"),
        ],
    );
}

/// An OWL/XML document written from one that declares no prefixes declares the
/// five every document has. As ROBOT 1.9.11 converts `no-prefixes`.
#[test]
fn a_document_that_declares_no_prefixes_has_the_builtin_ones() {
    assert_fixture_writes(
        "no-prefixes",
        &[
            ("convert", "root.ofn", "ofn.robot.owx"),
            ("convert", "root.omn", "omn.robot.owx"),
            ("convert", "root.owx", "owx.robot.owx"),
            ("convert", "anonymous.ofn", "anonymous.robot.owx"),
        ],
    );
}

/// An ontology whose axioms state their members out of order, or state one axiom both
/// ways round, is as it was read until a command changes it: functional syntax and
/// OWL/XML declare the entities only its import uses. As ROBOT 1.9.11 converts
/// `members.ttl`, which has each axiom that relates a set, and `edit.ofn`.
#[test]
fn entities_an_import_uses_are_declared_whatever_the_order_of_an_axiom_s_members() {
    assert_fixture_writes(
        "imported-declarations",
        &[
            ("convert", "members.ttl", "members.robot.ofn"),
            ("convert", "members.ttl", "members.robot.owx"),
            ("convert", "edit.ofn", "edit.robot.ofn"),
        ],
    );
}

/// RDF/XML and Turtle write every axiom about an entity that only an import
/// declares, as a block that states no type for it, whatever the axiom; and an
/// IRI the ontology uses as two kinds of property has a block for each that
/// some axiom gives it, with its annotations in neither but at the end. As
/// ROBOT 1.9.11 converts `imported-entities/axioms.ofn`, which has one
/// annotated axiom of each kind over entities `imp.ofn` declares, and
/// `punned.ofn`.
#[test]
fn axioms_about_imported_entities_are_written_in_rdf() {
    assert_fixture_writes(
        "imported-entities",
        &[
            ("convert", "axioms.ofn", "axioms.robot.owl"),
            ("convert", "axioms.ofn", "axioms.robot.ttl"),
            ("convert", "punned.ofn", "punned.robot.owl"),
            ("convert", "punned.ofn", "punned.robot.ttl"),
        ],
    );
}

/// An annotation of the ontology takes the annotations of the first node that
/// names it, in the order the reader reads them: an `owl:Annotation` node, or an
/// `owl:Axiom` block naming the ontology as its source, with a literal typed
/// `xsd:string` naming the untyped one. The other nodes are not read. An
/// annotation whose value is an IRI is read bare, and so is one only a block
/// states. The ontology is then given a bare copy of each later statement of
/// the first property the reader reaches, as stated, and of each block with a
/// literal target, as the block states it, and it holds of them what it holds
/// of what it is given: a copy typed `xsd:string` stays beside an untyped
/// annotation it follows, and the RDF writers state the two once. An
/// annotation of an axiom's annotation is matched the same way. As ROBOT
/// 1.9.11 reads `rdf-header-reifications`, `rdf-header-typed-reifications`
/// and `turtle-header-reifications`, in every format it writes.
#[test]
fn reifications_of_ontology_annotations_are_read_as_robot_reads_them() {
    for name in ["rdf-header-reifications", "rdf-header-typed-reifications"] {
        for ext in ["ofn", "owl", "ttl", "owx", "omn", "obo", "json"] {
            assert_eq!(
                convert_fixture(&format!("{name}.rdf"), &format!("{name}.{ext}"), &[]),
                fixture_text(&format!("{name}.robot.{ext}")),
                "{name}.{ext}"
            );
        }
    }
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("turtle-header-reifications.ttl", &format!("turtle-header-reifications.{ext}"), &[]),
            fixture_text(&format!("turtle-header-reifications.robot.{ext}")),
            "{ext}"
        );
    }
}

/// Of two annotations of the ontology with one property and one value, it
/// holds the first it is given, whatever annotations each carries; but an
/// untyped literal and the literal of its text typed `xsd:string` are two
/// values when the typed one is given after the untyped one. A reader gives
/// the ontology its header's annotations in document order, an OBO header's
/// tag by tag as a hash set of its tags iterates them, and `annotate` and
/// `merge --include-annotations` give it theirs after those it holds. As ROBOT
/// 1.9.11 reads `ontology-annotation-duplicates` in functional syntax, OWL/XML
/// and Manchester syntax and `obo-header-duplicates`, annotates the first and
/// merges `merge-annotations-1` and `-2`.
#[test]
fn an_ontology_holds_the_annotations_robot_holds_of_those_it_is_given() {
    for ext in ["ofn", "owx", "omn"] {
        assert_eq!(
            convert_fixture(
                &format!("ontology-annotation-duplicates.{ext}"),
                &format!("ontology-annotation-duplicates-{ext}.ofn"),
                &[]
            ),
            fixture_text(&format!("ontology-annotation-duplicates.{ext}.robot.ofn")),
            "{ext}"
        );
    }
    assert_eq!(
        convert_fixture("obo-header-duplicates.obo", "obo-header-duplicates.ofn", &[]),
        fixture_text("obo-header-duplicates.robot.ofn")
    );

    let annotated = tmp("ontology-annotation-duplicates-annotated.ofn");
    let run = bin()
        .args(["annotate", "-i"])
        .arg(robot_fixture("ontology-annotation-duplicates.ofn"))
        .args(["--annotation", "rdfs:comment", "h", "--annotation", "rdfs:comment", "e", "-o"])
        .arg(&annotated)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&annotated).unwrap(),
        fixture_text("ontology-annotation-duplicates.annotated.robot.ofn")
    );

    let merged = tmp("merge-annotations.ofn");
    let run = bin()
        .args(["merge", "-i"])
        .arg(robot_fixture("merge-annotations-1.ofn"))
        .arg("-i")
        .arg(robot_fixture("merge-annotations-2.ofn"))
        .args(["--include-annotations", "true", "-o"])
        .arg(&merged)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&merged).unwrap(), fixture_text("merge-annotations.robot.ofn"));
}

/// A document in the vocabulary of OWL 1.1 is read in OWL 2's (`owl11:onClass`
/// as `owl:onClass`), and an unqualified cardinality given a filler all the
/// same — `owl:onClass` for an object property, `owl:onDataRange` for a data
/// property — is the qualified one; the OWL 1.1 namespace is not declared in
/// RDF/XML. As ROBOT 1.9.11 reads `rdf-legacy-cardinality`, in functional
/// syntax, RDF/XML and Turtle.
#[test]
fn owl_1_1_vocabulary_and_cardinalities_with_a_filler_are_read_as_robot_reads_them() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-legacy-cardinality.rdf", &format!("rdf-legacy-cardinality.{ext}"), &[]),
            fixture_text(&format!("rdf-legacy-cardinality.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A restriction on a property declared for annotations is read as its filler
/// makes it, an object restriction for a class; and `owl:equivalentProperty`
/// between two properties of no known kind relates nothing, so the statement
/// is left unread rather than failing the document. As ROBOT 1.9.11 reads
/// `rdf-lax-property-kinds`, in functional syntax, RDF/XML and Turtle.
#[test]
fn properties_of_an_unexpected_kind_are_read_as_robot_reads_them() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-lax-property-kinds.rdf", &format!("rdf-lax-property-kinds.{ext}"), &[]),
            fixture_text(&format!("rdf-lax-property-kinds.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A reification that spells the axiom's class expression out again as its
/// `owl:annotatedTarget`, in place of naming the axiom's own node, annotates
/// the axiom, which is read once, annotated. As ROBOT 1.9.11 reads
/// `rdf-reified-copies`, in functional syntax, RDF/XML and Turtle.
#[test]
fn a_reification_that_copies_the_axioms_class_expression_annotates_it() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-reified-copies.rdf", &format!("rdf-reified-copies.{ext}"), &[]),
            fixture_text(&format!("rdf-reified-copies.robot.{ext}")),
            "{ext}"
        );
    }
}

/// Reading a document again names its anonymous individuals afresh, as ROBOT
/// 1.9.11 does: each read labels the blank nodes its own parse makes and names
/// the individuals in the hash order of those labels, so the document written
/// from one read can come back in another order. ROBOT's own `merge` output,
/// `rdf-anonymous-reread.owl`, is written in the reverse order when read again,
/// and that in turn in the first order.
#[test]
fn anonymous_individuals_read_again_are_ordered_as_robot_orders_them() {
    assert_eq!(
        convert_fixture("rdf-anonymous-reread.owl", "rdf-anonymous-reread-1.owl", &[]),
        fixture_text("rdf-anonymous-reread.robot.owl")
    );
    assert_eq!(
        convert_fixture("rdf-anonymous-reread.robot.owl", "rdf-anonymous-reread-2.owl", &[]),
        fixture_text("rdf-anonymous-reread.owl")
    );
}

/// An anonymous individual that is only annotated keeps every annotation it
/// carries, those under OWL's own annotation properties with the rest. The
/// document holds three obsoletion stubs of the shape EFO's edit file has
/// fourteen of — a bare `<rdf:Description>` with a replacement, a version, a
/// reason and `owl:deprecated`, two of them alike — and one with
/// `owl:deprecated` beside a label, one with `owl:deprecated` alone and one
/// with `owl:versionInfo`. Each is an individual of its own, and reading the
/// document again orders them afresh, as ROBOT 1.9.7 does on the OWL API
/// 4.5.29: `rdf-anonymous-annotations.owl` is ROBOT's own output, its
/// conversion is `rdf-anonymous-annotations.robot.owl`, and that converts back
/// to the first.
#[test]
fn an_anonymous_individuals_annotations_under_owls_own_properties_are_kept() {
    assert_eq!(
        convert_fixture("rdf-anonymous-annotations.owl", "rdf-anonymous-annotations.ofn", &[]),
        fixture_text("rdf-anonymous-annotations.robot.ofn")
    );
    assert_eq!(
        convert_fixture("rdf-anonymous-annotations.owl", "rdf-anonymous-annotations-1.owl", &[]),
        fixture_text("rdf-anonymous-annotations.robot.owl")
    );
    assert_eq!(
        convert_fixture("rdf-anonymous-annotations.robot.owl", "rdf-anonymous-annotations-2.owl", &[]),
        fixture_text("rdf-anonymous-annotations.owl")
    );
}

/// An annotated general axiom that reaches an anonymous individual is the
/// block of the node that reifies it, among the roots of its graph by that
/// node's id: after the axioms about the individual its graph takes in. When
/// its annotation carries an annotation of its own, the `owl:Annotation` node
/// that states it comes first; when an axiom about the individual carries one,
/// that axiom is the node the `owl:Annotation` names, and the general axiom
/// keeps its own block. As ROBOT 1.9.11 converts
/// `general-axioms-reaching-individuals`, its `-nested` twin and
/// `general-axioms-reaching-annotated-assertions`, in RDF/XML and Turtle.
#[test]
fn an_annotated_general_axiom_reaching_an_individual_is_its_reification_block() {
    for name in [
        "general-axioms-reaching-individuals",
        "general-axioms-reaching-individuals-nested",
        "general-axioms-reaching-annotated-assertions",
    ] {
        for ext in ["owl", "ttl"] {
            assert_eq!(
                convert_fixture(&format!("{name}.ofn"), &format!("{name}.{ext}"), &[]),
                fixture_text(&format!("{name}.robot.{ext}")),
                "{name}.{ext}"
            );
        }
    }
}

/// Axioms that differ only in their annotations make one statement: a domain,
/// a range, a datatype definition, a class assertion, a sameness, a
/// difference of two or a sub-property of an inverse is one edge, of one node
/// when its value is anonymous, and each annotated axiom reifies that edge, in
/// the order the axioms take. An inverse subject is a node of its own in each
/// axiom. As ROBOT 1.9.11 converts `axiom-twins`, in RDF/XML and Turtle.
#[test]
fn axioms_differing_only_in_annotations_state_one_edge() {
    let name = "axiom-twins";
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture(&format!("{name}.ofn"), &format!("{name}.{ext}"), &[]),
            fixture_text(&format!("{name}.robot.{ext}")),
            "{name}.{ext}"
        );
    }
}

/// An equivalence, a superclass and a disjointness over one class expression
/// are statements of three predicates, each of a node of its own, however
/// their axioms are annotated: a plain one is stated beside an annotated one
/// of another predicate, and twins of one predicate share their node. Two
/// predicates share one node only where the source names one node from both.
/// As ROBOT 1.9.11 converts `predicate-twins` and `predicate-twins-shared`, in
/// RDF/XML and Turtle.
#[test]
fn statements_of_two_predicates_share_a_node_only_where_the_source_does() {
    for (name, source) in [
        ("predicate-twins", "predicate-twins.ofn"),
        ("predicate-twins-shared", "predicate-twins-shared.owl"),
    ] {
        for ext in ["owl", "ttl"] {
            assert_eq!(
                convert_fixture(source, &format!("{name}.{ext}"), &[]),
                fixture_text(&format!("{name}.robot.{ext}")),
                "{name}.{ext}"
            );
        }
    }
}

/// Equivalences and samenesses of three or more members that differ only in
/// their annotations make one statement of each pair: the first states the
/// pairs, and each annotated one reifies them in turn, in the order the axioms
/// take. A pair's anonymous object is the first's node, but an anonymous
/// member after the first is, as the subject of its pair in a later axiom, a
/// node of its own, nested in that pair's reification. A general axiom is a
/// graph of its own and shares nothing. As ROBOT 1.9.11 converts
/// `chain-twins`, in RDF/XML and Turtle.
#[test]
fn chains_differing_only_in_annotations_state_each_pair_once() {
    let name = "chain-twins";
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture(&format!("{name}.ofn"), &format!("{name}.{ext}"), &[]),
            fixture_text(&format!("{name}.robot.{ext}")),
            "{name}.{ext}"
        );
    }
}

/// The nodes a class's block names by id are defined after it in turn, and
/// the nodes those definitions name after all of them: a chain's member that
/// the class's equivalence names is defined after the node of the class's
/// superclass. As ROBOT 1.9.11 converts `definition-order`, in RDF/XML and
/// Turtle.
#[test]
fn nodes_are_defined_level_by_level_after_the_block_naming_them() {
    let name = "definition-order";
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture(&format!("{name}.ofn"), &format!("{name}.{ext}"), &[]),
            fixture_text(&format!("{name}.robot.{ext}")),
            "{name}.{ext}"
        );
    }
}

/// A difference of one individual, an individual named twice, is an
/// `owl:AllDifferent` node with a list of one member, as a difference of three
/// or more is: stated in the graph that reaches its member, or among the
/// general axioms when none does, and numbered where it is stated. As ROBOT
/// 1.9.11 converts `one-member-difference`, in RDF/XML and Turtle.
#[test]
fn a_difference_of_one_individual_is_an_all_different_node() {
    let name = "one-member-difference";
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture(&format!("{name}.ofn"), &format!("{name}.{ext}"), &[]),
            fixture_text(&format!("{name}.robot.{ext}")),
            "{name}.{ext}"
        );
    }
}

/// A set axiom whose members come to one, or to none, is written as ROBOT
/// writes it: a disjoint union of one class, or of none, in its class's frame,
/// its empty list `rdf:nil`; a disjointness of one property as an
/// `owl:AllDisjointProperties` node in that property's frame, numbered among
/// the frame's other nodes; an equivalence of one property not at all. As
/// ROBOT 1.9.11 converts `set-axioms-of-one` and `disjoint-union-of-none`, in
/// functional syntax, RDF/XML, Turtle and OBO.
#[test]
fn set_axioms_of_one_member_are_written_as_robot_writes_them() {
    for source in ["set-axioms-of-one.ofn", "disjoint-union-of-none.owl"] {
        let name = source.rsplit_once('.').unwrap().0;
        for ext in ["ofn", "owl", "ttl", "obo"] {
            assert_eq!(
                convert_fixture(source, &format!("{name}.{ext}"), &[]),
                fixture_text(&format!("{name}.robot.{ext}")),
                "{name}.{ext}"
            );
        }
    }
}

/// Anonymous individuals that name only each other, with nothing else naming
/// any of them, are in no graph: one is an instance of a class enumerating the
/// other, the two are the same, and one is annotated. Those axioms are written
/// nowhere, and the command says so. A query reads the same document. As ROBOT
/// 1.9.11 converts `select-objects`, in RDF/XML and Turtle, and answers a
/// query over it.
#[test]
fn anonymous_individuals_naming_only_each_other_are_written_nowhere() {
    for ext in ["owl", "ttl"] {
        let path = tmp(&format!("select-objects.{ext}"));
        let mut cmd = bin();
        cmd.args(["convert", "-i"]).arg(robot_fixture("select-objects.ofn")).arg("-o").arg(&path);
        let run = output_within_a_minute(cmd, &format!("select-objects-{ext}"));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{stderr}");
        assert!(
            stderr.contains("3 axiom(s) about anonymous individuals no other statement reaches are written nowhere"),
            "{stderr}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), fixture_text(&format!("select-objects.robot.{ext}")), "{ext}");
    }
    let query = tmp("select-objects-labels.rq");
    std::fs::write(&query, "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nSELECT ?s ?l WHERE { ?s rdfs:label ?l } ORDER BY ?l ?s\n")
        .unwrap();
    let out = tmp("select-objects-labels.csv");
    let mut cmd = bin();
    cmd.args(["query", "-i"]).arg(robot_fixture("select-objects.ofn")).arg("--query").arg(&query).arg(&out);
    let run = output_within_a_minute(cmd, "select-objects-query");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("select-objects.labels.robot.csv"));
}

/// A sameness, or a difference of more than two, that an entity's graph
/// reaches through an anonymous member before any named member's own is stated
/// in that graph: each named member but the entity is a block of its own after
/// the entity's, holding the statements of the graph it is the subject of, a
/// reached difference of two and an assertion on an inverse property among
/// them, and followed again by the graph's anonymous roots, the blocks ordered
/// by kind and then by IRI. An annotated difference of two so reached is
/// stated by its reification there. Reached through an annotation property's
/// annotation value, an object property's range and two classes'
/// superclasses, as ROBOT 1.9.11 converts `individual-pairs-reached-elsewhere`,
/// in RDF/XML and Turtle.
#[test]
fn a_pair_reached_from_another_graph_is_stated_there() {
    let name = "individual-pairs-reached-elsewhere";
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture(&format!("{name}.ofn"), &format!("{name}.{ext}"), &[]),
            fixture_text(&format!("{name}.robot.{ext}")),
            "{name}.{ext}"
        );
    }
}

/// An `rdf:XMLLiteral` is written as the markup it is, under
/// `rdf:parseType="Literal"`, in an annotation, a reified annotation's target
/// and a data property assertion, its own prefixes kept where the ontology has
/// no IRI; Turtle writes it as a typed string. As ROBOT 1.9.11 converts
/// `xml-literal` and `xml-literal-anonymous`, in RDF/XML and Turtle.
#[test]
fn an_xml_literal_is_written_as_its_markup() {
    for name in ["xml-literal", "xml-literal-anonymous"] {
        for ext in ["owl", "ttl"] {
            assert_eq!(
                convert_fixture(&format!("{name}.ofn"), &format!("{name}.{ext}"), &[]),
                fixture_text(&format!("{name}.robot.{ext}")),
                "{name}.{ext}"
            );
        }
    }
}

/// An `rdf:XMLLiteral` that is not a document of its own cannot be markup, and
/// the RDF/XML holding it is not written, as ROBOT 1.9.11 does not write it.
#[test]
fn an_xml_literal_that_is_not_a_document_is_not_written() {
    let path = tmp("xml-literal-unwritable.owl");
    let run = bin()
        .args(["convert", "-i"])
        .arg(robot_fixture("xml-literal-unwritable.ofn"))
        .arg("-o")
        .arg(&path)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success(), "{stderr}");
    assert!(stderr.contains("XML literal is not self contained: \"plain text\""), "{stderr}");
}

/// What ROBOT 1.9.11 writes in RDF/XML reads back as ROBOT reads it: of the
/// `owl:Annotation` nodes naming one annotation, the one read first annotates
/// it; an ontology annotation whose value is an anonymous individual carries no
/// annotations; and a rule is annotated by its literal annotations alone,
/// each bare, while one whose value is an anonymous individual is asserted of
/// the rule's node. As ROBOT reads `rdf-nested-annotations` and
/// `rdf-nested-anonymous`, its own RDF/XML of the functional documents.
#[test]
fn robots_rdf_xml_reads_back_as_robot_reads_it() {
    for name in ["rdf-nested-annotations", "rdf-nested-anonymous"] {
        assert_eq!(
            convert_fixture(&format!("{name}.owl"), &format!("{name}-read-back.ofn"), &[]),
            fixture_text(&format!("{name}.owl.robot.ofn")),
            "{name}"
        );
    }
}

/// An annotation node shared by several reifications — the pairs an annotated
/// equivalence of three classes is written as — keeps its own annotations on
/// the reification the reader translates first, and the others carry the
/// annotation alone. As ROBOT 1.9.11 reads `rdf-nested-anonymous`: C ≡ D first.
#[test]
fn a_shared_annotation_node_keeps_its_annotations_on_the_axiom_read_first() {
    let text = convert_fixture("rdf-nested-anonymous.owl", "rdf-nested-anonymous-read.ofn", &[]);
    for line in [
        "EquivalentClasses(Annotation(nest:see _:genid2147483693) nest:B nest:C)\n",
        "EquivalentClasses(Annotation(Annotation(rdfs:comment \"equivalent value\") nest:see _:genid2147483693) nest:C nest:D)\n",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

/// `name`'s `.ofn` fixture written as RDF/XML and as Turtle holds every line of
/// ROBOT 1.9.11's, in order, around what it writes beyond them, but for the
/// lines `edits` names: for an extension, ROBOT's line and the one written in
/// its place, as a block ROBOT writes empty opens to hold a statement. `query`,
/// a SPARQL `ASK`, holds of it, and it reads back whole. `prefix` is the name
/// the document read back gives the fixture's namespace.
fn assert_written_around_the_layout(name: &str, prefix: &str, query: &str, edits: &[(&str, &str, &str)]) {
    use oxigraph::io::{RdfFormat, RdfParser};
    use oxigraph::sparql::{QueryResults, SparqlEvaluator};
    use oxigraph::store::Store;
    // The first line ROBOT writes that `written` does not, in order.
    fn missing<'a>(written: &str, robot: &'a str) -> Option<&'a str> {
        let mut lines = written.lines();
        robot.lines().find(|want| !lines.any(|l| l == *want))
    }
    // The axioms of a functional-syntax document, an assertion on an inverse
    // as the assertion of the named property it is, without anonymous labels.
    let axioms = |text: &str| -> Vec<String> {
        let mut out: Vec<String> = text
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with(['#', ')']) && !l.starts_with("Prefix(") && !l.starts_with("Ontology("))
            .map(|l| {
                let l = l.replace(prefix, ":");
                let l = match l.split_once("ObjectInverseOf(") {
                    Some((head, rest)) => {
                        let (p, terms) = rest.split_once(") ").unwrap();
                        let (a, b) = terms.trim_end_matches(')').split_once(' ').unwrap();
                        format!("{head}{p} {b} {a})")
                    }
                    None => l,
                };
                let mut bare = String::new();
                let mut rest = l.as_str();
                while let Some(at) = rest.find("_:") {
                    bare.push_str(&rest[..at + 2]);
                    rest = rest[at + 2..].trim_start_matches(|c: char| c.is_ascii_alphanumeric());
                }
                bare + rest
            })
            .collect();
        out.sort();
        out
    };
    let source = axioms(&convert_fixture(&format!("{name}.ofn"), &format!("{name}-source.ofn"), &[]));
    for (ext, format) in [("owl", RdfFormat::RdfXml), ("ttl", RdfFormat::Turtle)] {
        let written = convert_fixture(&format!("{name}.ofn"), &format!("{name}.{ext}"), &[]);
        let mut robot = fixture_text(&format!("{name}.{ext}"));
        for (_, from, to) in edits.iter().filter(|(e, _, _)| *e == ext) {
            assert!(robot.contains(from), "{ext}: {from}");
            robot = robot.replacen(from, to, 1);
        }
        assert_eq!(missing(&written, &robot), None, "{ext}\n{written}");
        let store = Store::new().unwrap();
        store.load_from_slice(RdfParser::from_format(format), written.as_bytes()).unwrap();
        let answer = SparqlEvaluator::new().parse_query(query).unwrap().on_store(&store).execute().unwrap();
        assert!(matches!(answer, QueryResults::Boolean(true)), "{ext}\n{written}");
        let path = tmp(&format!("{name}-written.{ext}"));
        std::fs::write(&path, &written).unwrap();
        let back = tmp(&format!("{name}-back-{ext}.ofn"));
        let run = bin().args(["convert", "-i"]).arg(&path).arg("-o").arg(&back).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(axioms(&std::fs::read_to_string(&back).unwrap()), source, "{ext} read back");
    }
}

/// A statement about an anonymous individual with no place in the layout is
/// written around it, and the rest of the document keeps the layout ROBOT
/// 1.9.11 writes, line for line, in RDF/XML and in Turtle: what a later graph
/// states about a node defined by id, the annotations of an assertion on an
/// inverse property, an assertion on an inverse whose subject is anonymous, and
/// an annotated assertion about an ontology annotation's value are blocks of
/// their own after the first block of the graph that makes them; and the
/// document reads back whole.
#[test]
fn statements_with_no_place_in_the_layout_are_written_around_it() {
    assert_written_around_the_layout(
        "rdf-dropped-statements",
        "drop:",
        "PREFIX owl: <http://www.w3.org/2002/07/owl#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
         PREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> PREFIX : <http://example.org/drop#> \
         ASK { :a1 owl:differentFrom ?x1 . :a2 :p ?x1 . :a3 :q ?x1 . ?x1 a :A . \
         <http://example.org/drop> :ap ?h . ?h a :A . ?r2 owl:annotatedSource ?h ; \
         owl:annotatedProperty rdf:type ; owl:annotatedTarget :A ; rdfs:comment \"ann\" . \
         ?x3 :p :c1 . FILTER(isBlank(?x3)) \
         ?r5 owl:annotatedSource :e2 ; owl:annotatedProperty :p ; owl:annotatedTarget :e1 ; rdfs:seeAlso ?x5 . :e3 :q ?x5 . \
         ?r6 owl:annotatedSource :f2 ; owl:annotatedProperty :p ; owl:annotatedTarget :f1 ; rdfs:seeAlso ?x6 . :f3 :q ?x6 . ?x6 a :B . \
         ?r7 owl:annotatedSource :g2 ; owl:annotatedProperty :p ; owl:annotatedTarget :g1 ; rdfs:comment \"c\" . \
         ?n7 owl:annotatedSource ?r7 ; owl:annotatedProperty rdfs:comment ; owl:annotatedTarget \"c\" ; rdfs:seeAlso ?x7 . :g3 :q ?x7 }",
        &[],
    );
}

/// A sameness or a difference of two with a named member, which a graph
/// reaches through its anonymous member before the named member's own, and
/// that graph's layout does not state, is written around the layout: an
/// unannotated pair is an edge of the named member's block, and the
/// reification of an annotated one, with the annotations of its annotations,
/// a root of the graph that reaches it. Here that graph is the ontology
/// header's, through the value of an ontology annotation, and, for a
/// difference, an object property's, through its range; and an individual
/// that graph names only in such a pair is a root of it, with what the graph
/// states about it. An assertion on an inverse property, of the anonymous
/// individual about a named one, is an edge of the named one's block, with
/// the reification of its annotations. The rest of the document is as ROBOT
/// 1.9.11 writes it, which states none of these pairs and assertions, nothing
/// about that individual, and not the annotations of a sameness of the
/// header's anonymous individuals.
#[test]
fn pairs_no_graph_states_are_written_around_the_layout() {
    assert_written_around_the_layout(
        "rdf-dropped-pairs",
        "pairs:",
        "PREFIX owl: <http://www.w3.org/2002/07/owl#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
         PREFIX : <http://example.org/pairs#> \
         ASK { <http://example.org/pairs> rdfs:seeAlso ?h . ?h a ?one . ?one owl:oneOf ?list . \
         :n1 owl:sameAs ?a . :n3 owl:differentFrom ?c . \
         ?r2 owl:annotatedSource :n2 ; owl:annotatedProperty owl:sameAs ; owl:annotatedTarget ?b ; rdfs:label \"same\" . \
         ?s2 owl:annotatedSource ?r2 ; owl:annotatedProperty rdfs:label ; owl:annotatedTarget \"same\" ; rdfs:comment \"nested\" . \
         ?r5 owl:annotatedProperty owl:sameAs ; rdfs:label \"anonymous\" . \
         ?s5 owl:annotatedSource ?r5 ; owl:annotatedProperty rdfs:label ; owl:annotatedTarget \"anonymous\" ; rdfs:comment \"deep\" . \
         :p rdfs:range ?range . ?range owl:hasValue ?d . :n4 owl:differentFrom ?d . \
         :q rdfs:range ?qrange . ?qrange owl:hasValue ?e . ?f :q ?e ; :dp \"1\" . :n5 owl:differentFrom ?f . \
         :n6 :q ?d . :n7 :q ?d . \
         ?r7 owl:annotatedSource :n7 ; owl:annotatedProperty :q ; owl:annotatedTarget ?d ; rdfs:comment \"inverse\" }",
        &[
            ("owl", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n1\"/>", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n1\">"),
            ("owl", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n3\"/>", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n3\">"),
            ("owl", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n4\"/>", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n4\">"),
            ("owl", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n5\"/>", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n5\">"),
            ("owl", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n6\"/>", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n6\">"),
            ("owl", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n7\"/>", "<owl:NamedIndividual rdf:about=\"http://example.org/pairs#n7\">"),
            ("ttl", ":n1 rdf:type owl:NamedIndividual .", ":n1 rdf:type owl:NamedIndividual ;"),
            ("ttl", ":n3 rdf:type owl:NamedIndividual .", ":n3 rdf:type owl:NamedIndividual ;"),
            ("ttl", ":n4 rdf:type owl:NamedIndividual .", ":n4 rdf:type owl:NamedIndividual ;"),
            ("ttl", ":n5 rdf:type owl:NamedIndividual .", ":n5 rdf:type owl:NamedIndividual ;"),
            ("ttl", ":n6 rdf:type owl:NamedIndividual .", ":n6 rdf:type owl:NamedIndividual ;"),
            ("ttl", ":n7 rdf:type owl:NamedIndividual .", ":n7 rdf:type owl:NamedIndividual ;"),
        ],
    );
}

/// A negative assertion about an anonymous individual a rule names, which no
/// other graph reaches, is a root of the rules' graph, written around the
/// layout with the `owl:Annotation` node its annotation's annotation makes;
/// every other line is as ROBOT 1.9.11 writes the RDF/XML owlmake writes of
/// `rdf-rule-nested`, which ROBOT's functional-syntax parser rejects, and the
/// document reads back whole.
#[test]
fn a_rule_graph_states_the_annotations_of_annotations() {
    assert_written_around_the_layout(
        "rdf-rule-nested",
        ":",
        "PREFIX owl: <http://www.w3.org/2002/07/owl#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
         PREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> PREFIX swrl: <http://www.w3.org/2003/11/swrl#> \
         PREFIX : <http://example.org/rule-nested#> \
         ASK { ?rule a swrl:Imp ; swrl:body ?body . ?body rdf:first ?atom . ?atom swrl:argument1 ?x . \
         ?neg a owl:NegativePropertyAssertion ; owl:sourceIndividual ?x ; owl:assertionProperty :p ; \
         owl:targetIndividual :i ; rdfs:label \"neg\" . \
         ?n owl:annotatedSource ?neg ; owl:annotatedProperty rdfs:label ; owl:annotatedTarget \"neg\" ; rdfs:comment \"nested\" }",
        &[],
    );
}

/// An assertion about an anonymous individual a rule names, which no other
/// graph reaches, is a statement of the individual's node in the rule: the one
/// line ROBOT 1.9.11 writes for that node, empty, becomes the node with its
/// statement, and every other line is as ROBOT writes it.
#[test]
fn an_assertion_about_an_individual_a_rule_names_is_stated_in_the_rule() {
    use oxigraph::io::{RdfFormat, RdfParser};
    use oxigraph::sparql::{QueryResults, SparqlEvaluator};
    use oxigraph::store::Store;
    let robot = fixture_text("rdf-dropped-rule.owl");
    let empty = "<swrl:argument2>\n                            <rdf:Description/>\n";
    assert!(robot.contains(empty));
    let stated = "<swrl:argument2>\n                            <rdf:Description>\n                                \
                  <rdf:type rdf:resource=\"http://example.org/drop#B\"/>\n                            </rdf:Description>\n";
    assert_eq!(convert_fixture("rdf-dropped-rule.ofn", "rdf-dropped-rule.owl", &[]), robot.replacen(empty, stated, 1));
    for (ext, format) in [("owl", RdfFormat::RdfXml), ("ttl", RdfFormat::Turtle)] {
        let out = tmp(&format!("rdf-dropped-rule-checked.{ext}"));
        let run = bin().args(["convert", "-i"]).arg(robot_fixture("rdf-dropped-rule.ofn")).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!stderr.contains("layout cannot state"), "{ext}: {stderr}");
        let store = Store::new().unwrap();
        store.load_from_slice(RdfParser::from_format(format), &std::fs::read(&out).unwrap()).unwrap();
        let query = "PREFIX swrl: <http://www.w3.org/2003/11/swrl#> PREFIX : <http://example.org/drop#> \
                     ASK { ?atom a swrl:IndividualPropertyAtom ; swrl:argument2 ?x . ?x a :B }";
        let answer = SparqlEvaluator::new().parse_query(query).unwrap().on_store(&store).execute().unwrap();
        assert!(matches!(answer, QueryResults::Boolean(true)), "{ext}");
    }
}

/// A data-property atom's subject is an individual argument: a variable or a
/// named individual. Rules naming an individual there are read and written in
/// every format, ROBOT 1.9.11's RDF/XML, Turtle, OWL/XML and Manchester
/// renderings of them read back to its functional syntax, and HermiT binds the
/// individual when it applies the rule, as ROBOT 1.9.11 does.
#[test]
fn a_data_property_atom_takes_an_individual_as_its_subject() {
    let name = "swrl-data-property-subject";
    for ext in ["ofn", "owl", "ttl", "owx", "omn", "obo", "json"] {
        assert_eq!(
            convert_fixture(&format!("{name}.ofn"), &format!("{name}.{ext}"), &[]),
            fixture_text(&format!("{name}.robot.{ext}")),
            "{ext}"
        );
    }
    for ext in ["owl", "ttl", "owx", "omn"] {
        let src = format!("{name}.robot.{ext}");
        assert_eq!(convert_fixture(&src, &format!("{src}.ofn"), &[]), fixture_text(&format!("{src}.robot.ofn")), "{src}");
    }
    let out = tmp(&format!("{name}-reason.ofn"));
    let run = bin()
        .args(["reason", "--reasoner", "hermit", "--axiom-generators", "SubClass ClassAssertion", "-i"])
        .arg(robot_fixture(&format!("{name}-reason.ofn")))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(&format!("{name}-reason.hermit.robot.ofn")));
    let _ = std::fs::remove_file(&out);
}

/// Under the EL reasoners an individual's direct types are the classes above
/// its own node, and a class equivalent to the individual's nominal is in that
/// node: `D ≡ {P}` and `D ⊑ E` give `P` the type `E`, two classes equivalent
/// to `{Q}` give `Q` the type above them, and one with nothing above it gives
/// `owl:Thing`. As ROBOT 1.9.10 (ODK v1.6.1) writes `reason --axiom-generators
/// "SubClass ClassAssertion"` under ELK and emr, the same twice each.
#[test]
fn an_individuals_direct_types_under_el_are_above_the_classes_equal_to_its_nominal() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/el-nominals");
    for reasoner in ["elk", "emr"] {
        let out = tmp(&format!("nominal-classes.{reasoner}.ofn"));
        let run = bin()
            .args(["reason", "--reasoner", reasoner, "--axiom-generators", "SubClass ClassAssertion", "-i"])
            .arg(fixtures.join("nominal-classes.ofn"))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{reasoner}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        let expected = std::fs::read_to_string(fixtures.join(format!("nominal-classes.{reasoner}.robot.ofn"))).unwrap();
        let assertions = |text: &str| -> Vec<String> {
            text.lines().filter(|l| l.starts_with("ClassAssertion(")).map(str::to_string).collect()
        };
        assert_eq!(assertions(&written), assertions(&expected), "{reasoner}");
        assert_eq!(written, expected, "{reasoner}");
    }
}

/// A key on an anonymous class expression is a statement of the expression's
/// own node: on a union, an intersection, a complement, a one-of or a
/// restriction, of no properties or several, annotated or not, beside a
/// general subclass axiom on the same node and on a node that is a named
/// class's superclass. Every format writes them in the order of their class
/// expressions, and an empty key as `rdf:nil`. As ROBOT 1.9.11 reads
/// `rdf-anonymous-keys` and writes it in every format, and reads its RDF/XML
/// and Turtle renderings back.
#[test]
fn keys_on_anonymous_classes_are_read_and_written_as_robot_does() {
    let name = "rdf-anonymous-keys";
    for ext in ["ofn", "owl", "ttl", "owx", "omn", "obo", "json"] {
        assert_eq!(
            convert_fixture(&format!("{name}.ttl"), &format!("{name}.{ext}"), &[]),
            fixture_text(&format!("{name}.robot.{ext}")),
            "{ext}"
        );
    }
    for ext in ["owl", "ttl"] {
        let src = format!("{name}.robot.{ext}");
        assert_eq!(convert_fixture(&src, &format!("{src}.ofn"), &[]), fixture_text(&format!("{name}.robot.ofn")), "{src}");
    }
}

/// An OBO document carries every axiom it has no tag for in its `owl-axioms:`
/// clause, as ROBOT 1.9.11 writes it: keys, data property axioms, datatype
/// definitions, and a disjointness of object properties with an inverse member.
#[test]
fn obo_carries_every_untranslatable_axiom_in_owl_axioms() {
    assert_eq!(convert_fixture("obo-owl-axioms.ofn", "obo-owl-axioms.obo", &[]), fixture_text("obo-owl-axioms.obo"));
}

/// Classes defined twice, over has-values, one-ofs, data restrictions, unions,
/// complements and inverse properties, are written as ROBOT 1.9.11 writes them
/// in OBO. The definitions reach a frame in the order of their hash; the first
/// one is its `intersection_of:` clauses, and a later one with an operand OBO
/// cannot spell adds the operands it can. A restriction on an inverse property
/// is its filler alone, and a class whose definitions all go to `owl-axioms:`
/// keeps an empty frame.
#[test]
fn classes_defined_twice_are_written_as_robot_writes_them_in_obo() {
    assert_eq!(
        convert_fixture("obo-two-definitions.ofn", "obo-two-definitions.obo", &[]),
        fixture_text("obo-two-definitions.obo")
    );
}

/// A class has a `[Term]` frame wherever an axiom's translation starts on it —
/// a subclass axiom with the class as its subclass, an equivalence of two
/// members with the class as its named member — even when that axiom goes to
/// `owl-axioms:` and the frame is empty. An equivalence of three members, a
/// disjointness or key with no clause, and a general axiom give it none. As
/// ROBOT 1.9.11 writes `obo-empty-frames`.
#[test]
fn a_class_whose_axioms_have_no_clause_keeps_its_frame() {
    assert_eq!(
        convert_fixture("obo-empty-frames.ofn", "obo-empty-frames.obo", &[]),
        fixture_text("obo-empty-frames.obo")
    );
}

/// A subclass axiom that relates its class through an inverse property has no
/// OBO spelling — its `relationship:` would name no relation — so the document
/// is not written as OBO, as ROBOT 1.9.11 does not write it, and the axiom is
/// named.
#[test]
fn a_relationship_through_an_inverse_property_is_not_written_as_obo() {
    let src = tmp("obo-inverse-relationship.ofn");
    std::fs::write(
        &src,
        "Prefix(:=<http://purl.obolibrary.org/obo/>)\n\
         Ontology(<http://purl.obolibrary.org/obo/z.owl>\n\
         Declaration(Class(:Z_A))\n\
         Declaration(Class(:Z_C))\n\
         Declaration(ObjectProperty(:Z_p))\n\
         SubClassOf(:Z_C ObjectSomeValuesFrom(ObjectInverseOf(:Z_p) :Z_A))\n\
         )\n",
    )
    .unwrap();
    let out = tmp("obo-inverse-relationship.obo");
    let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
    let _ = std::fs::remove_file(&src);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success(), "{stderr}");
    assert!(stderr.contains("cannot be saved in OBO format") && stderr.contains("ObjectInverseOf"), "{stderr}");
}

/// An equivalence or disjointness of named object properties is one clause of
/// its first member's [Typedef], naming its last member, with the axiom's
/// annotations as qualifiers; one with an inverse member goes to `owl-axioms:`;
/// and an annotated equivalence of classes keeps its qualifiers. As ROBOT 1.9.11
/// writes `obo-property-axioms`.
#[test]
fn obo_translates_property_equivalence_and_disjointness_as_robot_does() {
    assert_eq!(
        convert_fixture("obo-property-axioms.ofn", "obo-property-axioms.obo", &[]),
        fixture_text("obo-property-axioms.obo")
    );
}

/// A data restriction is written in the `owl-axioms:` clause wherever it sits
/// in a class expression, as ROBOT 1.9.11 writes it.
#[test]
fn obo_owl_axioms_write_data_restrictions() {
    let clause = |text: &str| text.lines().find(|l| l.starts_with("owl-axioms: ")).map(str::to_string);
    let written = convert_fixture("obo-data-restrictions.ofn", "obo-data-restrictions.obo", &[]);
    assert_eq!(clause(&written), clause(&fixture_text("obo-data-restrictions.obo")));
}

/// `om convert` a fixture to OBO as ROBOT 1.9.11, under ODK 1.6.1, writes it —
/// with no [Instance] frames; the text written.
fn convert_fixture_to_obo_as_robot(src: &str) -> String {
    convert_fixture_to_obo_as_robot_with(src, &[])
}

fn convert_fixture_to_obo_as_robot_with(src: &str, args: &[&str]) -> String {
    let path = tmp(&format!("{src}.as-robot.obo"));
    let run = bin()
        .args(["__emulate-robot-version=1.9.11", "__emulate-odk-version=1.6.1", "convert", "-i"])
        .arg(robot_fixture(src))
        .args(args)
        .arg("-o")
        .arg(&path)
        .output()
        .unwrap();
    assert!(run.status.success(), "{src}: {}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    text
}

/// An ontology's annotations are header clauses: a property with an OBO tag is
/// that tag's clause — rdfs:comment a `remark:` — and any other a
/// `property_value:`, each qualified by the annotation's own annotations, with
/// a definition's xrefs its bracket list and an xref's label its description.
/// Tags are written by rank, and those of one rank in the order of a hash set
/// of every tag the header holds, so `name:` follows `owl-axioms:`. A literal
/// outside OWL 2's datatype map, an anonymous individual and a blank value of a
/// tag have no clause: in the header they are dropped, on a frame they go to
/// `owl-axioms:`. As ROBOT 1.9.11 writes `obo-header-annotations`.
#[test]
fn ontology_annotations_are_written_as_robot_writes_them_in_obo() {
    assert_eq!(
        convert_fixture_to_obo_as_robot("obo-header-annotations.ofn"),
        fixture_text("obo-header-annotations.robot.obo")
    );
}

/// A [Typedef] clause carries its axiom's annotations as qualifiers — a
/// characteristic, `is_a:`, `inverse_of:` and `domain:` alike — and starts the
/// frame of a property that is not declared. A characteristic, domain or
/// inverse pair on an inverse property, and a domain of owl:Thing, go to
/// `owl-axioms:`; a sub-property of a top, bottom or OWL property, and a class
/// expression as domain, are written nowhere. An annotation property has a
/// frame through its `is_metadata_tag` assertion, whatever its value, and its
/// sub-property axiom goes to `owl-axioms:`. As ROBOT 1.9.11 writes
/// `obo-typedef-clauses`.
#[test]
fn typedef_clauses_are_written_as_robot_writes_them_in_obo() {
    assert_eq!(
        convert_fixture_to_obo_as_robot("obo-typedef-clauses.ofn"),
        fixture_text("obo-typedef-clauses.robot.obo")
    );
}

/// OWL input written as OBO, as ROBOT 1.9.11 writes it: an anonymous individual
/// is its node id where a tag or a qualifier holds it, and no
/// `property_value:`; only a declared class or property has its annotations
/// translated, while an axiom's translation starts the frame of the class or
/// property it is written on, declared or not; axioms that differ only in
/// annotations each go to `owl-axioms:`; a datatype other than XSD's is
/// written in full; and a label stated plain, as an `xsd:string` and with a
/// language tag is one `name:`.
#[test]
fn owl_input_is_written_as_robot_writes_it_in_obo() {
    for stem in [
        "rdf-anonymous-individuals",
        "rdf-nested-anonymous",
        "general-axioms-reaching-annotated-assertions",
        "imports-closure-leaf",
        "reason-annotate",
        "undeclared-properties",
        "rdf-root-block-types",
        "validate-prop-bottom",
        "chain-twins",
        "axioms-namespace",
        "xml-literal",
        "typed-string-duplicates",
    ] {
        assert_eq!(
            convert_fixture_to_obo_as_robot(&format!("{stem}.ofn")),
            fixture_text(&format!("{stem}.robot.obo")),
            "{stem}"
        );
    }
}

/// A frame holding a lone `intersection_of:`, and an ontology stating the range
/// of an inverse property, have no OBO document: neither is written, as ROBOT
/// 1.9.11 writes neither.
#[test]
fn obo_refuses_what_robot_refuses() {
    for (src, says) in [
        ("rdf-connective-members.owl", "single intersection_of tags are not allowed"),
        ("rdf-inverse-axioms.ofn", "states the range of an inverse property"),
    ] {
        let out = tmp(&format!("{src}.refused.obo"));
        let run = bin()
            .args(["__emulate-robot-version=1.9.11", "__emulate-odk-version=1.6.1", "convert", "-i"])
            .arg(robot_fixture(src))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && stderr.contains(says), "{src}: {stderr}");
        let _ = std::fs::remove_file(&out);
    }
}

/// `om convert --check false` of `tests/fixtures/obo-from-owl/<src>` to OBO
/// under ODK 1.6.1, whose ROBOT is 1.9.10; the text written.
fn convert_obo_from_owl_fixture(src: &str) -> String {
    let path = tmp(&format!("{src}.obo-from-owl.obo"));
    let run = bin()
        .args(["__emulate-robot-version=1.9.10", "__emulate-odk-version=1.6.1", "convert", "-i"])
        .arg(obo_from_owl_fixture(src))
        .args(["--check", "false", "-f", "obo", "-o"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(run.status.success(), "{src}: {}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    text
}

fn obo_from_owl_fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/obo-from-owl").join(name)
}

/// A conjunction nested in a class's intersection definition is an
/// `intersection_of:` clause only when it has two members. They are taken in
/// canonical order, and each existential, universal, minimum and maximum among
/// them names the relation and filler in turn, so the last one names both,
/// while each adds its own qualifier. Two named classes, three members, or a
/// last member whose filler is not a named class leave the definition with no
/// spelling: it goes to `owl-axioms:` with no clause written, or, when an
/// earlier definition already gave the class its clauses, with the rest of its
/// clauses written. The clause's own qualifiers come in the order they are
/// added, before the axiom's annotations. The expected file is ROBOT 1.9.10's
/// (ODK v1.6.1), the same twice.
#[test]
fn nested_conjunctions_in_a_definition_are_written_as_robot_writes_them_in_obo() {
    let written = convert_obo_from_owl_fixture("nested-definitions.ofn");
    let expected = std::fs::read_to_string(obo_from_owl_fixture("nested-definitions.robot.obo")).unwrap();
    let frame = |text: &str, id: &str| -> Vec<String> {
        let start = format!("id: {id}\n");
        let Some(at) = text.find(&start) else { return Vec::new() };
        text[at..].lines().take_while(|l| !l.is_empty()).map(str::to_string).collect()
    };
    for n in 1..=13 {
        let id = format!("X:{n:07}");
        assert_eq!(frame(&written, &id), frame(&expected, &id), "the frame of {id}");
    }
    assert_eq!(written, expected);
}

/// An IRI as a qualifier's value is a CURIE in a prefix the document declares,
/// outside the obo PURL space, and otherwise the OBO identifier of table 5.9.2:
/// after the last `/`, the parts around `#_` or `#`, the two parts around one
/// `_` with the second URL-decoded (`Arete_%28landform%29` is
/// `Arete:(landform)`, `+` a space, a broken UTF-8 escape U+FFFD), several
/// parts with a numeric last one, or the IRI itself. A block's qualifiers are
/// ordered by the IRIs, not by their spellings. A definition's or synonym's
/// bracket keeps the IRI whole. The expected file is ROBOT 1.9.10's (ODK
/// v1.6.1), the same twice.
#[test]
fn iris_in_qualifiers_are_written_as_robot_writes_them_in_obo() {
    let written = convert_obo_from_owl_fixture("qualifier-iris.ofn");
    let expected = std::fs::read_to_string(obo_from_owl_fixture("qualifier-iris.robot.obo")).unwrap();
    for (got, want) in written.lines().zip(expected.lines()) {
        assert_eq!(got, want);
    }
    assert_eq!(written, expected);
}

/// An xref id escapes a backslash, a newline, `,` and each `:` after the one
/// ending its idspace (all of them when it begins with `:`). In a definition's
/// or synonym's bracket list it escapes `[` and `]` as well, as ENVO's
/// `[DOI:10.1641/0006-3568(2001)051\[0933\:TEOTWA\]2.0.CO;2]`; on an `xref:`
/// clause it does not. A quote, a tab and a brace are written as they are. The
/// expected file is ROBOT 1.9.10's (ODK v1.6.1), the same twice.
#[test]
fn xref_ids_are_escaped_as_robot_escapes_them_in_obo() {
    let written = convert_obo_from_owl_fixture("xref-escapes.ofn");
    let expected = std::fs::read_to_string(obo_from_owl_fixture("xref-escapes.robot.obo")).unwrap();
    for (got, want) in written.lines().zip(expected.lines()) {
        assert_eq!(got, want);
    }
    assert_eq!(written, expected);
}

/// A term's `created_by:` and `creation_date:` clauses are written in the
/// order of their values, case-insensitively and then case-sensitively, so
/// ENVO:01001538's two creation dates come out in time order; clauses of one
/// value keep the order they were added in. The expected file is ROBOT
/// 1.9.10's (ODK v1.6.1), the same twice.
#[test]
fn created_by_and_creation_date_clauses_are_ordered_as_robot_orders_them() {
    let written = convert_obo_from_owl_fixture("clause-order.ofn");
    let expected = std::fs::read_to_string(obo_from_owl_fixture("clause-order.robot.obo")).unwrap();
    for (got, want) in written.lines().zip(expected.lines()) {
        assert_eq!(got, want);
    }
    assert_eq!(written, expected);
}

/// Characteristic, domain and range axioms of one property that differ only
/// in their annotations are each a clause, and clauses of one value come in
/// the order of their axioms' hash set: by bucket, in a table sized by how many
/// axioms of that kind the ontology holds. The expected file is ROBOT 1.9.10's
/// (ODK v1.6.1), the same in six runs.
#[test]
fn twin_property_axioms_are_written_in_robots_order_in_obo() {
    let written = convert_obo_from_owl_fixture("twin-property-axioms.ofn");
    let expected = std::fs::read_to_string(obo_from_owl_fixture("twin-property-axioms.robot.obo")).unwrap();
    for (got, want) in written.lines().zip(expected.lines()) {
        assert_eq!(got, want);
    }
    assert_eq!(written, expected);
}

/// Axioms that relate one entity to another and differ only in their annotations are
/// each an `is_a:`, `equivalent_to:`, `disjoint_from:` or `inverse_of:` clause, in the
/// order of the hash set of the axioms of their kind. The expected file is ROBOT
/// 1.9.10's (ODK v1.6.1), the same in six runs.
#[test]
fn twin_relating_axioms_are_written_in_robots_order_in_obo() {
    let written = convert_obo_from_owl_fixture("relating-axioms.ofn");
    let expected = std::fs::read_to_string(obo_from_owl_fixture("relating-axioms.robot.obo")).unwrap();
    assert_eq!(written, expected);
}

/// Every annotation of an axiom is in its OBO clause. An
/// `oboInOwl:hasSynonymType` is a qualifier of any clause but a `synonym:`,
/// whose type it is when it names one by IRI and which has no type when it is a
/// literal; a `replaced_by:` is qualified as a `consider:` is; and each property
/// chain axiom is a `transitive_over:` or `holds_over_chain:` clause with its
/// own annotations, those of one chain in the order of the axioms' hash set. An
/// `expand_expression_to:` shortens each `<http…>` in its template to what
/// follows the last `/`, an `expand_assertion_to:` stands as it is stored, and
/// the xrefs of either are qualifiers beside an empty bracket list. The expected
/// files are ROBOT 1.9.10's (ODK v1.6.1), the same in three runs.
#[test]
fn every_annotation_of_an_axiom_is_written_in_its_obo_clause() {
    let mut wrong = Vec::new();
    for src in [
        "annotated-property-chains",
        "header-synonym-type",
        "macro-assertions",
        "macro-templates",
        "synonym-type-qualifiers",
        "synonym-types",
    ] {
        let written = convert_obo_from_owl_fixture(&format!("{src}.ofn"));
        let expected = std::fs::read_to_string(obo_from_owl_fixture(&format!("{src}.robot.obo"))).unwrap();
        for (got, want) in written.lines().zip(expected.lines()).filter(|(got, want)| got != want) {
            wrong.push(format!("{src}: `{got}` where ROBOT writes `{want}`"));
        }
        if written.lines().count() != expected.lines().count() {
            wrong.push(format!("{src}: {} lines, not {}", written.lines().count(), expected.lines().count()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The `data-version:` of an OBO header is the version IRI relative to the
/// ontology's id: the name of an ontology under the OBO PURL base, with or
/// without `.owl`, and the whole IRI of any other. The first `<id>/` in it goes,
/// wherever it stands, and so does a `/<id>.owl`. Each value is what ROBOT
/// 1.9.10 (ODK v1.6.1) writes, the same in three runs.
#[test]
fn a_data_version_is_the_version_iri_relative_to_the_ontology_id() {
    const OBO: &str = "http://purl.obolibrary.org/obo";
    let cases = [
        ("http://example.org/d", "http://example.org/d/v1", "v1"),
        ("http://example.org/d.owl", "http://example.org/d.owl/1.0", "1.0"),
        ("http://example.org/d.owl", "http://example.org/releases/1.0/d.owl", "http://example.org/releases/1.0/d.owl"),
        ("http://example.org/d", "http://example.org/z/http://example.org/d/v1", "http://example.org/z/v1"),
        (&format!("{OBO}/x"), &format!("{OBO}/x/2020-01-01"), "2020-01-01"),
        (&format!("{OBO}/x"), &format!("{OBO}/x/releases/2020-01-01/x.owl"), "releases/2020-01-01"),
        (&format!("{OBO}/x.owl"), &format!("{OBO}/fox/releases/1/x.owl"), "foreleases/1"),
        (&format!("{OBO}/x.owl"), "http://example.org/x/1/x.owl", "http://example.org/1"),
        (&format!("{OBO}/x/y.owl"), &format!("{OBO}/x/releases/1/y.owl"), "x/releases/1/y.owl"),
        (&format!("{OBO}/x/y.owl"), &format!("{OBO}/x/y/releases/1/x/y.owl"), "releases/1"),
    ];
    for (n, (iri, version, value)) in cases.iter().enumerate() {
        let (src, out) = (tmp(&format!("data-version-{n}.ofn")), tmp(&format!("data-version-{n}.obo")));
        std::fs::write(&src, format!("Ontology(<{iri}> <{version}>\n)\n")).unwrap();
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{iri}: {}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(
            text.lines().any(|line| line == format!("data-version: {value}")),
            "<{version}> of <{iri}> is `{value}`:\n{text}"
        );
        for file in [src, out] {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// A `%` in a qualifier's IRI that starts no escape leaves the text after the
/// `_` as written, where ROBOT 1.9.10 stops with "unknown format: obo".
#[test]
fn a_qualifier_iri_whose_percent_starts_no_escape_is_written_as_it_is() {
    let src = tmp("bad-escape.ofn");
    std::fs::write(
        &src,
        "Prefix(obo:=<http://purl.obolibrary.org/obo/>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Prefix(oboInOwl:=<http://www.geneontology.org/formats/oboInOwl#>)\n\
         Ontology(<http://purl.obolibrary.org/obo/x.owl>\n\
         Declaration(Class(obo:X_0000001))\n\
         AnnotationAssertion(Annotation(oboInOwl:hasDbXref <http://example.org/A_b%zz>) rdfs:comment obo:X_0000001 \"ridge\")\n\
         )\n",
    )
    .unwrap();
    let out = tmp("bad-escape.obo");
    let run = bin().args(["convert", "-i"]).arg(&src).args(["-f", "obo", "-o"]).arg(&out).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&out).unwrap();
    let _ = (std::fs::remove_file(&src), std::fs::remove_file(&out));
    assert!(text.contains("comment: ridge {xref=\"A:b%zz\"}\n"), "{text}");
}

/// Each OBO clause read as ROBOT 1.9.11 reads it. An unquoted value — a name, a
/// comment, a created_by, a [Term]'s subset, a custom tag, a header tag — runs
/// to the first `!` or `{` no backslash escapes, with its escapes resolved and
/// its trailing white space dropped, and the qualifier blocks after it annotate
/// the assertion. A qualifier key or a custom tag names its property through the
/// OBO vocabulary or the oboInOwl namespace, `owl:`, `rdf:`, `rdfs:` and `xsd:`
/// names their vocabulary, a deprecated `<scope>_synonym:` is a synonym, and an
/// alt_id of a [Typedef] is a deprecated property. Written back as OBO, every
/// such clause keeps its qualifiers and escapes as ROBOT writes them, owl-axioms
/// included.
#[test]
fn obo_clauses_are_read_and_written_as_robot_does() {
    assert_eq!(
        convert_fixture("obo-unquoted-clauses.obo", "obo-unquoted-clauses.ofn", &[]),
        fixture_text("obo-unquoted-clauses.robot.ofn")
    );
    assert_eq!(
        convert_fixture_to_obo_as_robot("obo-unquoted-clauses.obo"),
        fixture_text("obo-unquoted-clauses.robot.obo")
    );
    assert_eq!(
        convert_fixture_to_obo_as_robot("obo-unquoted-values.ofn"),
        fixture_text("obo-unquoted-values.robot.obo")
    );
    assert_eq!(
        convert_fixture("obo-unquoted-values.robot.obo", "obo-unquoted-values.back.ofn", &[]),
        fixture_text("obo-unquoted-values.robot.obo.robot.ofn")
    );
}

/// An OBO clause ROBOT 1.9.11 cannot read fails the read: text after a value's
/// qualifier blocks, a block with no `key=`, a third block on a [Term] line or
/// a second on a header line, a line ending in a backslash, a tag with no value,
/// a qualifier key, custom tag or subset holding a space, and an owl-axioms
/// value that is not an ontology in functional syntax.
#[test]
fn obo_clauses_robot_cannot_read_are_refused() {
    for (clauses, says) in [
        ("[Term]\nid: Q:1\nname: e {comment=\"x\"} extra", "expected the end of the line"),
        ("[Term]\nid: Q:1\nname: g {}", "missing '='"),
        ("[Term]\nid: Q:1\nname: a {comment=\"x\"} {source=\"y\"} {seeAlso=\"z\"}", "expected the end of the line"),
        ("[Term]\nid: Q:1\nname: abc\\", "a backslash ends the line"),
        ("[Term]\nid: Q:1\ncomment:", "expected a value"),
        ("[Term]\nid: Q:1\ndef: \"d\" [] {comment = \"x\"}", "spaces not allowed: 'comment '"),
        ("[Term]\nid: Q:1\nsubset: s1 s2", "spaces not allowed: 's1 s2'"),
        ("[Term]\nid: Q:1\nfoo bar: x", "spaces not allowed: 'foo bar'"),
        ("[Term]\nid: Q:1\nnamespace: ns1 extra", "expected the end of the line"),
        ("remark: r1 {comment=\"a\"} {comment=\"b\"}", "expected the end of the line"),
        (
            "owl-axioms: Ontology(\\nAnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#comment> \
             <http://x/a> \\\"hi! there\\\")\\n)",
            "owl-axioms",
        ),
    ] {
        let src = tmp("unreadable-clause.obo");
        std::fs::write(&src, format!("format-version: 1.2\nontology: q\n\n{clauses}\n")).unwrap();
        let out = tmp("unreadable-clause.ofn");
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && stderr.contains(says), "{clauses}: {stderr}");
        assert!(!out.exists(), "{clauses}");
        let _ = std::fs::remove_file(&src);
    }
}

/// A relation clause's qualifiers make the class expression ROBOT 1.9.11 makes
/// of it — an exact, minimum or maximum cardinality, `only not` for none, the
/// intersection of a minimum and a maximum or of `some` and `only`, a value
/// restriction for a class-level relation — and `gci_relation`/`gci_filler`
/// make the subject of an is_a, relationship, disjoint_from or equivalent_to. A
/// metadata-tag [Typedef] is an annotation property every clause of which but
/// is_a is an annotation. A header date is read leniently, in the Julian
/// calendar before 15 October 1582, and written back normalised; the first
/// date of a header is the ontology's, one that does not read is not written,
/// several are written in the order of their sort text and two of one instant
/// once. A property whose tag a frame clause spells is written as that tag.
#[test]
fn obo_relations_metadata_tags_and_dates_are_read_and_written_as_robot_does() {
    for name in ["obo-relation-qualifiers", "obo-metadata-tags", "obo-header-date", "obo-header-dates"] {
        assert_eq!(
            convert_fixture(&format!("{name}.obo"), &format!("{name}.ofn"), &[]),
            fixture_text(&format!("{name}.robot.ofn")),
            "{name} to functional syntax"
        );
        assert_eq!(
            convert_fixture_to_obo_as_robot(&format!("{name}.obo")),
            fixture_text(&format!("{name}.robot.obo")),
            "{name} to OBO"
        );
    }
    for name in ["obo-tag-properties", "obo-date-annotation-1", "obo-date-annotation-2"] {
        assert_eq!(
            convert_fixture_to_obo_as_robot(&format!("{name}.ofn")),
            fixture_text(&format!("{name}.robot.obo")),
            "{name} to OBO"
        );
    }
    assert_eq!(
        convert_fixture_to_obo_as_robot_with("obo-date-annotation-3.ofn", &["--check", "false"]),
        fixture_text("obo-date-annotation-3.robot.obo"),
        "obo-date-annotation-3 to OBO"
    );
}

/// A cardinality that is not an integer, a gci_relation with no gci_filler and
/// a header date not of the form dd:MM:yyyy HH:mm, first or not, fail the read,
/// as they fail ROBOT 1.9.11's; a metadata tag with a single intersection_of
/// and a header with two dates or two saved-by values are not written as OBO,
/// while two dates of one instant are one.
#[test]
fn obo_relations_and_dates_robot_cannot_read_are_refused() {
    for (clauses, says) in [
        ("[Term]\nid: Q:1\nrelationship: R:1 Q:2 {cardinality=\"two\"}", "not an integer"),
        ("[Term]\nid: Q:1\nrelationship: R:1 Q:2 {gci_relation=\"R:1\"}", "no gci_filler"),
        ("date: 2021-03-05", "header date"),
        ("date: 05:03:2021", "header date"),
        ("date: 01:02:2020 10:00\ndate: 2021-03-05", "header date"),
    ] {
        let src = tmp("unreadable-relation.obo");
        std::fs::write(&src, format!("format-version: 1.2\nontology: q\n\n{clauses}\n")).unwrap();
        let out = tmp("unreadable-relation.ofn");
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && stderr.contains(says), "{clauses}: {stderr}");
        assert!(!out.exists(), "{clauses}");
        let _ = std::fs::remove_file(&src);
    }
    let src = tmp("single-intersection.obo");
    std::fs::write(
        &src,
        "format-version: 1.2\nontology: q\n\n[Typedef]\nid: R:1\nis_metadata_tag: true\nintersection_of: R:2\n",
    )
    .unwrap();
    let out = tmp("single-intersection.obo.out.obo");
    let run = bin()
        .args(["__emulate-robot-version=1.9.11", "__emulate-odk-version=1.6.1", "convert", "-i"])
        .arg(&src)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success() && stderr.contains("single intersection_of"), "{stderr}");
    let _ = std::fs::remove_file(&src);
    for (annotations, refused) in [
        (r#"Annotation(oboInOwl:date "01:01:2020 10:00") Annotation(oboInOwl:date "00:01:2020 10:00")"#, Some("date")),
        (r#"Annotation(oboInOwl:saved-by "a") Annotation(oboInOwl:saved-by "b")"#, Some("saved-by")),
        (r#"Annotation(oboInOwl:date "01:01:2020 10:00") Annotation(oboInOwl:date "31:12:2019 34:00")"#, None),
    ] {
        let src = tmp("two-header-values.ofn");
        std::fs::write(
            &src,
            format!(
                "Prefix(oboInOwl:=<http://www.geneontology.org/formats/oboInOwl#>)\n\
                 Ontology(<http://purl.obolibrary.org/obo/q.owl>\n{annotations}\n)\n"
            ),
        )
        .unwrap();
        let out = tmp("two-header-values.obo");
        let run = bin()
            .args(["__emulate-robot-version=1.9.11", "__emulate-odk-version=1.6.1", "convert", "-i"])
            .arg(&src)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        match refused {
            Some(tag) => assert!(
                !run.status.success() && stderr.contains(&format!("multiple {tag} tags not allowed")),
                "{annotations}: {stderr}"
            ),
            None => {
                assert!(run.status.success(), "{annotations}: {stderr}");
                let text = std::fs::read_to_string(&out).unwrap();
                assert_eq!(text.matches("\ndate: ").count(), 1, "{annotations}: {text}");
            }
        }
        let _ = std::fs::remove_file(&src);
        let _ = std::fs::remove_file(&out);
    }
}

/// An OBO document declares its frames and what its relations reach, and nothing
/// it only names: each [Term] and [Typedef], each alt_id, the filler of a
/// `relationship:`, of a GCI and of an `intersection_of:` relation, and each
/// property a tag is read as, with its OBO name as its label. An is_a,
/// disjoint_from, union_of or equivalent_to operand, a property_value predicate,
/// a subset, a synonym type and a relation with no [Typedef] stay undeclared, so
/// they leave with the last axiom that names them, and Turtle types them where
/// it types any undeclared entity. An id with no prefix is in the ontology's own
/// id space, `http://purl.obolibrary.org/obo/<ontology>#<id>`, whatever the
/// ontology id is. A [Typedef]'s equivalent_to and disjoint_from are property
/// equivalence and disjointness, and those clauses keep their qualifiers as a
/// [Term]'s equivalent_to keeps them. As ROBOT 1.9.11 reads them.
#[test]
fn obo_declares_and_resolves_ids_as_robot_reads_them() {
    for (command, input, args, fixture) in [
        ("convert", "obo-data-restrictions.obo", &[][..], "obo-data-restrictions.obo.robot.ofn"),
        ("convert", "obo-property-axioms.obo", &[], "obo-property-axioms.obo.robot.ofn"),
        ("convert", "obo-terms.obo", &[], "obo-terms.obo.robot.ttl"),
        ("remove", "obo-terms.obo", &["--select", "classes"], "obo-terms.obo.remove-classes.robot.ofn"),
        ("collapse", "obo-prefixes.obo", &[], "obo-prefixes.obo.collapse.robot.ofn"),
        ("convert", "obo-bare-ids.obo", &[], "obo-bare-ids.obo.robot.ofn"),
        ("convert", "obo-bare-ids-iri.obo", &[], "obo-bare-ids-iri.obo.robot.ofn"),
    ] {
        let out = tmp(&format!("obo-read.{}", fixture.rsplit('.').next().unwrap()));
        let run = bin().arg(command).arg("-i").arg(robot_fixture(input)).args(args).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{command} {input} {args:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(fixture), "{command} {input} {args:?}");
        let _ = std::fs::remove_file(&out);
    }
}

/// Turtle types an undeclared annotation property after its annotations when it
/// is the subject of a sub-property, domain or range axiom, and before them
/// otherwise; an undeclared object or data property is typed first. As ROBOT
/// 1.9.11 writes `undeclared-properties`.
#[test]
fn turtle_types_an_undeclared_annotation_property_after_its_annotations() {
    assert_eq!(
        convert_fixture("undeclared-properties.ofn", "undeclared-properties.ttl", &[]),
        fixture_text("undeclared-properties.robot.ttl")
    );
}

/// An RDF document stating a property equivalence and a property disjointness
/// from both ends holds each axiom once, and every syntax writes it once, as
/// ROBOT 1.9.11 writes `symmetric-pairs`.
#[test]
fn axioms_stated_from_both_ends_are_written_once() {
    for ext in ["ofn", "owl", "obo"] {
        assert_eq!(
            convert_fixture("symmetric-pairs.owl", &format!("symmetric-pairs-written.{ext}"), &[]),
            fixture_text(&format!("symmetric-pairs.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A disjointness of more than two properties is an `owl:AllDisjointProperties`
/// node. With an inverse member it is a root of the frame of the property that
/// member names, in node order among the frame's others, and of the first such
/// frame when two members are inverses; with none it is a general axiom. Its
/// annotations, nested ones included, are statements of the node. As ROBOT
/// 1.9.11 writes `all-disjoint-inverse.ofn` in RDF/XML and Turtle.
#[test]
fn a_disjointness_with_an_inverse_member_is_stated_in_the_frame_the_inverse_names() {
    for ext in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("all-disjoint-inverse.ofn", &format!("all-disjoint-inverse.{ext}"), &[]),
            fixture_text(&format!("all-disjoint-inverse.robot.{ext}")),
            "{ext}"
        );
    }
}

/// An annotated disjointness of more than two properties, one an inverse, is
/// written by the RDF layout without a warning, and comes back with its
/// annotation.
#[test]
fn an_annotated_disjointness_of_properties_comes_back_with_its_annotation() {
    let src = tmp("annotated-disjoint-properties.ofn");
    std::fs::write(
        &src,
        "Prefix(:=<http://example.org/t#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/t>\nDeclaration(ObjectProperty(:p))\nDeclaration(ObjectProperty(:q))\n\
         Declaration(ObjectProperty(:r))\n\
         DisjointObjectProperties(Annotation(rdfs:comment \"c\") :p ObjectInverseOf(:q) :r)\n)\n",
    )
    .unwrap();
    for ext in ["owl", "ttl"] {
        let out = tmp(&format!("annotated-disjoint-properties.{ext}"));
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!stderr.contains("cannot state"), "{ext}: {stderr}");
        let back = tmp(&format!("annotated-disjoint-properties-{ext}.ofn"));
        let run = bin().args(["convert", "-i"]).arg(&out).arg("-o").arg(&back).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&back).unwrap();
        assert!(
            text.contains("DisjointObjectProperties(Annotation(rdfs:comment \"c\") :p :r ObjectInverseOf(:q))"),
            "{ext}:\n{text}"
        );
    }
}

/// `remove --axioms external` removes every assertion about an anonymous
/// individual, which is in no base namespace whatever the class or property
/// the assertion names, and keeps an assertion about an internal individual
/// whose object is anonymous: as ROBOT 1.9.11 removes them from the document
/// in functional syntax and in RDF/XML. Read from RDF/XML, the individual it
/// keeps is numbered as owlmake's reader numbers it.
#[test]
fn assertions_about_anonymous_individuals_are_external() {
    fn unlabelled(text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find("_:genid") {
            out.push_str(&rest[..at + "_:".len()]);
            rest = rest[at + "_:genid".len()..].trim_start_matches(|c: char| c.is_ascii_digit());
        }
        out + rest
    }
    for (src, expected) in [
        ("ofn", "remove-external-anonymous.removed.ofn"),
        ("owl", "remove-external-anonymous.owl.removed.ofn"),
    ] {
        let out = tmp(&format!("remove-external-anonymous-{src}.ofn"));
        let run = bin()
            .args(["remove", "-i"])
            .arg(robot_fixture(&format!("remove-external-anonymous.{src}")))
            .args(["--base-iri", "http://example.org/x/E_", "--axioms", "external", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        if src == "ofn" {
            assert_eq!(text, fixture_text(expected), "{src}");
        } else {
            assert_eq!(unlabelled(&text), unlabelled(&fixture_text(expected)), "{src}");
        }
    }
}

/// `filter` keeps the root ontology's own axioms: a term the import closure
/// declares still selects, but what the import states stays with the import,
/// and the result imports nothing unless `--select imports` keeps the root's
/// `owl:imports`. As ROBOT 1.9.11 filters.
#[test]
fn filter_keeps_the_root_axioms_and_its_imports_only_when_selected() {
    for (expected, args) in [
        ("term-closure", &["--term", "http://example.org/int/K"][..]),
        ("terms", &["--term", "http://example.org/int/A", "--term", "http://example.org/int/K"]),
        ("select-imports", &["--term", "http://example.org/int/A", "--select", "self imports"]),
        ("all", &["--axioms", "all"]),
    ] {
        let out = tmp(&format!("filter-imports-{expected}.ofn"));
        let run = bin()
            .args(["filter", "--catalog"])
            .arg(robot_fixture("filter-imports-catalog.xml"))
            .arg("-i")
            .arg(robot_fixture("filter-imports.ofn"))
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(text, fixture_text(&format!("filter-imports.{expected}.ofn")), "{expected}");
    }
}

/// A functional-syntax banner names an entity by the label the document gives
/// it as written or, where it gives none, by the label a document opened with
/// it gives, an import's even after `--select imports`; a label that spans
/// lines stays a comment. An OBO comment, and the `id:` line of a stanza with
/// no `name:`, take an import's label only while the document imports it. As
/// ROBOT 1.9.11 writes `remove` over `banner-labels.ofn`.
#[test]
fn banners_and_obo_comments_take_the_labels_robot_takes() {
    for (tag, args) in [
        (
            "remove-labels",
            &[
                "--term",
                "http://purl.obolibrary.org/obo/EX_1",
                "--term",
                "http://purl.obolibrary.org/obo/EX_2",
                "--axioms",
                "annotation",
            ][..],
        ),
        (
            "remove-imports",
            &["--select", "imports", "--term", "http://purl.obolibrary.org/obo/EX_1", "--axioms", "annotation"],
        ),
    ] {
        for format in ["ofn", "obo"] {
            let out = tmp(&format!("banner-labels.{tag}.{format}"));
            let run = bin()
                .args(["remove", "--catalog"])
                .arg(robot_fixture("banner-labels-catalog.xml"))
                .arg("-i")
                .arg(robot_fixture("banner-labels.ofn"))
                .args(args)
                .arg("-o")
                .arg(&out)
                .output()
                .unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            let text = std::fs::read_to_string(&out).unwrap();
            let _ = std::fs::remove_file(&out);
            assert_eq!(text, fixture_text(&format!("banner-labels.{tag}.robot.{format}")), "{tag} {format}");
        }
    }
}

/// An entity whose `rdfs:label` is an IRI is named by that IRI's short form:
/// what follows its namespace, else what follows its last `/`, else the IRI in
/// angle brackets. A literal label names it before any IRI does. As ROBOT
/// 1.9.11 names the entities of `iri-labels` in a functional-syntax banner, in
/// `explain`'s report and in a markdown `diff`; only the diff's `Loaded from`
/// lines, which name where each side was read, are not compared.
#[test]
fn an_iri_label_names_an_entity_by_its_short_form() {
    assert_eq!(convert_fixture("iri-labels.ofn", "iri-labels.ofn", &[]), fixture_text("iri-labels.robot.ofn"));

    let md = tmp("iri-labels.explain.md");
    let run = bin()
        .args(["explain", "-i"])
        .arg(robot_fixture("iri-labels.ofn"))
        .args(["-M", "unsatisfiability", "-u", "all", "--explanation"])
        .arg(&md)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&md).unwrap(), fixture_text("iri-labels.robot.md"));
    let _ = std::fs::remove_file(&md);

    let out = tmp("iri-labels.diff.md");
    let run = bin()
        .args(["diff", "--left"])
        .arg(robot_fixture("iri-labels.ofn"))
        .arg("--right")
        .arg(robot_fixture("iri-labels-right.ofn"))
        .args(["-f", "markdown", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let comparable = |text: String| -> String {
        text.lines().filter(|l| !l.starts_with("- Loaded from: ")).map(|l| format!("{l}\n")).collect()
    };
    assert_eq!(
        comparable(std::fs::read_to_string(&out).unwrap()),
        comparable(fixture_text("iri-labels.diff.robot.md"))
    );
    let _ = std::fs::remove_file(&out);
}

/// A plain diff writes each axiom as OWL API's `toString()` does, and a pretty
/// one as its functional renderer does, naming every entity by its short form,
/// an OBO id as a CURIE, in angle brackets, then its label: `--labels` asks for
/// the pretty report, and `--label-langs-priority` picks each label by its
/// language. A side compares its own axioms and imports, and draws labels from
/// the ontologies it imports. An unnamed ontology's ID is numbered as the
/// documents read before it, and its own syntax, number it. A literal compares
/// and is written as its side's syntax reads it. As ROBOT 1.9.11 diffs
/// `diff-render`, `diff-imports`, `diff-unnamed` and Turtle fixtures against
/// `diff-render-left`, `diff-unnamed` against `diff-imports`, and
/// `custom-prefixes` in Turtle against OBO.
#[test]
fn diff_writes_each_report_as_robot_does() {
    let between = |left: &str, right: &str, args: &[&str], expected: &str| {
        let out = tmp(&format!("{expected}.txt"));
        let run = bin()
            .args(["diff", "--left"])
            .arg(robot_fixture(left))
            .arg("--right")
            .arg(robot_fixture(right))
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{expected}: {}", String::from_utf8_lossy(&run.stderr));
        let comparable = |text: String| -> String {
            let loaded = |l: &str| l.starts_with("- Loaded from: ") || l.starts_with("  <li>Loaded from: ");
            text.lines().filter(|l| !loaded(l)).map(|l| format!("{l}\n")).collect()
        };
        assert_eq!(
            comparable(std::fs::read_to_string(&out).unwrap()),
            comparable(fixture_text(expected)),
            "{expected}"
        );
        let _ = std::fs::remove_file(&out);
    };
    let run = |right: &str, args: &[&str], expected: &str| between("diff-render-left.ofn", right, args, expected);
    run("diff-render.ofn", &[], "diff-render.plain.robot.txt");
    run("diff-render.ofn", &["-f", "pretty"], "diff-render.pretty.robot.txt");
    run("diff-render.ofn", &["--labels", "true"], "diff-render.pretty.robot.txt");
    run("diff-render.ofn", &["-f", "pretty", "--label-langs-priority", "en,none"], "diff-render.langs.robot.txt");
    let catalog = robot_fixture("diff-imports-catalog.xml");
    let catalog = catalog.to_str().unwrap();
    run("diff-imports.ofn", &["--right-catalog", catalog], "diff-imports.plain.robot.txt");
    run("diff-imports.ofn", &["--right-catalog", catalog, "-f", "pretty"], "diff-imports.pretty.robot.txt");
    run("diff-imports.ofn", &["--right-catalog", catalog, "-f", "markdown"], "diff-imports.robot.md");
    // The plain report writes a cardinality's `owl:Thing` or `rdfs:Literal`
    // filler, an annotation property's range in full, a one-member set axiom
    // and a one-operand union as they stand; the pretty one names the entities
    // a declaration's annotation names by their entity types, and writes no
    // one-member set axiom.
    run("diff-styles.ofn", &[], "diff-styles.plain.robot.txt");
    run("diff-styles.ofn", &["-f", "pretty"], "diff-styles.pretty.robot.txt");
    run("rdf-connective-members.owl", &[], "rdf-connective-members.diff.plain.robot.txt");
    // An unnamed ontology is numbered by the ontology IDs reading both sides
    // mints, the left side first.
    between("diff-unnamed.ofn", "diff-render-left.ofn", &[], "diff-unnamed-left.robot.txt");
    between("diff-unnamed.omn", "diff-render-left.ofn", &[], "diff-unnamed-left-omn.robot.txt");
    between(
        "diff-imports.ofn",
        "diff-unnamed.owl",
        &["--left-catalog", catalog],
        "diff-unnamed-right.robot.txt",
    );
    between("diff-render-left.ofn", "diff-unnamed.omn", &["-f", "pretty"], "diff-unnamed-right-omn.robot.txt");
    // A literal typed `xsd:string` equals the untyped literal; each side
    // states its literals as its syntax reads them, Turtle and OBO typing an
    // untyped one, and orders an axiom's annotations by those types.
    between("custom-prefixes.ttl", "custom-prefixes.obo", &[], "custom-prefixes.diff.robot.txt");
    between("diff-render-left.ofn", "custom-prefixes.ttl", &[], "custom-prefixes.diff.plain.robot.txt");
    between("diff-render-left.ofn", "custom-prefixes.ttl", &["-f", "pretty"], "custom-prefixes.diff.pretty.robot.txt");
    between(
        "diff-render-left.ofn",
        "export-typed-label-annotations.ttl",
        &["-f", "pretty"],
        "export-typed-label-annotations.diff.pretty.robot.txt",
    );
    // The markdown report lists each change in its subject's frame, in
    // Manchester syntax with each entity linked by its label: an inverse
    // property, an anonymous individual and a datatype definition's data range
    // are subjects of their own, an anonymous class's axioms are GCIs. Frames
    // sort by their headers, tied ones in the order the report's frame map
    // iterates in; an object's annotations nest under it in the order a hash
    // set of them iterates in.
    run("diff-render.ofn", &["-f", "markdown"], "diff-render.robot.md");
    run("diff-markdown.ofn", &["-f", "markdown"], "diff-markdown.robot.md");
    run("diff-markdown-axioms.ofn", &["-f", "markdown"], "diff-markdown-axioms.robot.md");
    between("diff-markdown.ofn", "diff-render-left.ofn", &["-f", "markdown"], "diff-markdown-removed.robot.md");
    run("annotated-terms.omn.ofn", &["-f", "markdown"], "annotated-terms.diff.robot.md");
    run("diff-headless-rule.ofn", &[], "diff-headless-rule.plain.robot.txt");
    // The HTML report is a page of the same frames.
    let html = ["-f", "html"];
    run("diff-render.ofn", &html, "diff-render.robot.html");
    run("diff-imports.ofn", &["--right-catalog", catalog, "-f", "html"], "diff-imports.robot.html");
    run("diff-markdown.ofn", &html, "diff-markdown.robot.html");
    run("diff-markdown-axioms.ofn", &html, "diff-markdown-axioms.robot.html");
    between("diff-markdown.ofn", "diff-render-left.ofn", &html, "diff-markdown-removed.robot.html");
    run("annotated-terms.omn.ofn", &html, "annotated-terms.diff.robot.html");
    between("iri-labels.ofn", "iri-labels-right.ofn", &html, "iri-labels.diff.robot.html");
}

/// A report names each document by the path the command gives, made absolute and no more:
/// `..` and the name of a link stay, separators that repeat are one, and what a URI path
/// cannot hold is escaped. In a repository whose plan emulates an ODK release the path is
/// the one the file has at `/work`, where that ODK has the repository. As ROBOT 1.9.10 in
/// `odkfull:v1.6.1` names them.
#[cfg(unix)]
#[test]
fn diff_names_each_document_by_the_path_it_was_given() {
    let root = std::fs::canonicalize(scratch::dir()).unwrap().join("repository");
    let ontology = root.join("src/ontology");
    std::fs::create_dir_all(ontology.join("sub dir")).unwrap();
    std::fs::create_dir_all(root.join("\u{e9}")).unwrap();
    let declaring = |class: &str| format!("Ontology(<http://example.org/a.owl>\nDeclaration(Class(<http://example.org/{class}>))\n)\n");
    std::fs::write(ontology.join("a.ofn"), declaring("A")).unwrap();
    for file in ["b.ofn", "src/ontology/sub dir/b.ofn", "\u{e9}/b.ofn"] {
        std::fs::write(root.join(file), declaring("B")).unwrap();
    }
    std::os::unix::fs::symlink("../../b.ofn", ontology.join("link.ofn")).unwrap();
    let loaded_from = |command: &[&str], format: &str| -> Vec<String> {
        let report = root.join("report");
        let run = bin().current_dir(&ontology).args(command).args(["-f", format, "-o"]).arg(&report).output().unwrap();
        assert!(run.status.success(), "{command:?}: {}", String::from_utf8_lossy(&run.stderr));
        let report = std::fs::read_to_string(&report).unwrap();
        report.lines().filter(|l| l.contains("Loaded from")).map(|l| l.trim().to_string()).collect()
    };
    // The document as the one on the right, and as the one a command before `diff` opens.
    let named_as = |file: &str, format: &str| {
        let right = loaded_from(&["diff", "--left", "a.ofn", "--right", file], format).pop().unwrap();
        let chain = ["remove", "-i", file, "--term", "http://example.org/none", "diff", "--right", "a.ofn"];
        assert_eq!(loaded_from(&chain, format)[0], right, "{file}");
        right
    };
    let absolute = format!("{}//b.ofn", root.display());
    let cases = [
        ("../../b.ofn", "/src/ontology/../../b.ofn"),
        ("..//..//b.ofn", "/src/ontology/../../b.ofn"),
        ("sub dir/b.ofn", "/src/ontology/sub%20dir/b.ofn"),
        ("link.ofn", "/src/ontology/link.ofn"),
        ("../../\u{e9}/b.ofn", "/src/ontology/../../\u{e9}/b.ofn"),
        (&absolute, "/b.ofn"),
    ];
    for (plan, at) in [("", root.to_str().unwrap()), ("emulate_odk_version: 1.6.1\n", "/work")] {
        if !plan.is_empty() {
            std::fs::write(root.join("owlmake.yaml"), plan).unwrap();
        }
        for (file, named) in cases {
            assert_eq!(named_as(file, "markdown"), format!("- Loaded from: `file:{at}{named}`"), "{file}");
            let named = named.replace('\u{e9}', "&eacute;");
            assert_eq!(named_as(file, "html"), format!("<li>Loaded from: &lt;file:{at}{named}&gt;</li>"), "{file}");
        }
    }
}

/// A plan that states a release before 1.9.8 has a Markdown and an HTML diff list the
/// changes of a frame by the type of their axioms, those of one type in the order a set
/// of the changes iterates in. The Markdown one ends without its last newline, and the
/// HTML one is a page of another layout. The reports are ROBOT 1.9.7's.
#[test]
fn a_diff_is_written_as_the_release_a_plan_states_writes_it() {
    let catalog = robot_fixture("diff-imports-catalog.xml");
    for (left, right, expected) in [
        ("diff-class-left.ofn", "diff-class.ofn", "diff-class.1.9.7.robot.md"),
        ("diff-markdown-axioms.ofn", "diff-render-left.ofn", "diff-markdown-axioms-removed.1.9.7.robot.md"),
        ("diff-render-left.ofn", "annotated-terms.omn.ofn", "annotated-terms.diff.1.9.7.robot.md"),
        // Frames of three changes in a report of twelve, four changes in all of an
        // ontology of five axioms, and an ontology of four.
        ("diff-few-left.ofn", "diff-few.ofn", "diff-few.1.9.7.robot.md"),
        ("diff-four-changes-left.ofn", "diff-four-changes.ofn", "diff-four-changes.1.9.7.robot.md"),
        ("diff-four-axioms-left.ofn", "diff-four-axioms.ofn", "diff-four-axioms.1.9.7.robot.md"),
        ("diff-class-left.ofn", "diff-class.ofn", "diff-class.1.9.7.robot.html"),
        ("diff-markdown-axioms.ofn", "diff-render-left.ofn", "diff-markdown-axioms-removed.1.9.7.robot.html"),
        ("diff-render-left.ofn", "annotated-terms.omn.ofn", "annotated-terms.diff.1.9.7.robot.html"),
        ("diff-few-left.ofn", "diff-few.ofn", "diff-few.1.9.7.robot.html"),
        // Annotations of annotations, and an import, which has none.
        ("diff-markdown.ofn", "diff-render-left.ofn", "diff-markdown-removed.1.9.7.robot.html"),
        ("diff-render-left.ofn", "diff-imports.ofn", "diff-imports.1.9.7.robot.html"),
    ] {
        let out = tmp(&format!("{expected}.txt"));
        let format = if expected.ends_with(".html") { "html" } else { "markdown" };
        let run = bin()
            .args(["__emulate-robot-version=1.9.7", "diff", "--left"])
            .arg(robot_fixture(left))
            .arg("--right")
            .arg(robot_fixture(right))
            .arg("--right-catalog")
            .arg(&catalog)
            .args(["-f", format, "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{expected}: {}", String::from_utf8_lossy(&run.stderr));
        let comparable = |text: String| -> String {
            let loaded = |l: &str| l.starts_with("- Loaded from: ") || l.starts_with("<li>Loaded from: ");
            text.split_inclusive('\n').filter(|l| !loaded(l)).collect()
        };
        assert_eq!(comparable(std::fs::read_to_string(&out).unwrap()), comparable(fixture_text(expected)), "{expected}");
        let _ = std::fs::remove_file(&out);
    }
}

/// A rule with an empty head has no subject, so the markdown report has no
/// frame to list it in: the command fails and writes no report.
#[test]
fn diff_markdown_refuses_a_rule_with_an_empty_head() {
    let out = tmp("diff-headless-rule.md");
    let run = bin()
        .args(["diff", "--left"])
        .arg(robot_fixture("diff-render-left.ofn"))
        .arg("--right")
        .arg(robot_fixture("diff-headless-rule.ofn"))
        .args(["-f", "markdown", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("a rule with an empty head"));
    assert!(!out.exists());
}

/// `filter`'s bridges join the result whatever axiom types `--axioms` names:
/// a selected class keeps its path to its nearest selected superclass, through
/// classes dropped or directly, and a property likewise. Under `internal` or
/// `external` only the bridges whose subject is in, or outside, the base
/// namespaces join. The hierarchy bridged is the root ontology's own, so an
/// imported superclass link carries no bridge. As ROBOT 1.9.11 filters.
#[test]
fn filter_bridges_whatever_axiom_types_are_named() {
    let run = |input: &str, args: &[&str], expected: &str| {
        let out = tmp(&format!("{expected}.ofn"));
        let run = bin()
            .args(["filter", "--catalog"])
            .arg(robot_fixture("filter-imports-catalog.xml"))
            .arg("-i")
            .arg(robot_fixture(input))
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(text, fixture_text(&format!("{expected}.ofn")), "{expected}");
    };
    const C: &str = "http://example.org/int/C";
    const A: &str = "http://example.org/int/A";
    let label = "rdfs:label";
    run(
        "filter-bridges.ofn",
        &["--term", C, "--term", A, "--term", label, "--axioms", "annotation"],
        "filter-bridges.annotation",
    );
    run(
        "filter-bridges.ofn",
        &["--term", C, "--term", "http://example.org/int/B", "--term", label, "--axioms", "annotation"],
        "filter-bridges.direct",
    );
    run(
        "filter-bridges.ofn",
        &["--term", "http://example.org/int/r", "--term", "http://example.org/int/p", "--axioms", "annotation"],
        "filter-bridges.properties",
    );
    run(
        "filter-bridges.ofn",
        &[
            "--base-iri",
            "http://example.org/int/",
            "--term",
            C,
            "--term",
            A,
            "--term",
            "http://example.org/ext/D",
            "--axioms",
            "external annotation",
        ],
        "filter-bridges.external",
    );
    run("filter-imports-bridge.ofn", &["--term", C, "--term", A], "filter-imports-bridge.terms");
}

/// A bridge reaches a superclass expression only when everything it names is
/// still an object: its classes, properties and individuals, the datatypes its
/// data ranges name, and the datatypes of the literals a data one-of or facet
/// holds — though not the value of a data has-value. For `remove` the objects
/// are what the surviving axioms mention, a literal's datatype included where it
/// is logical content; for `filter`, what it selected. As ROBOT 1.9.11 bridges.
#[test]
fn bridges_reach_only_expressions_whose_entities_remain() {
    const B: &str = "http://example.org/B";
    for (input, expected, args) in [
        ("bridges-data.ofn", "bridges-data.remove-B", &["remove", "--term", B][..]),
        ("bridges-data.ofn", "bridges-data.remove-B-d", &["remove", "--term", B, "--term", "http://example.org/d"]),
        ("bridges-data.ofn", "bridges-data.remove-B-y", &["remove", "--term", B, "--term", "http://example.org/y"]),
        ("bridges-datatypes.ofn", "bridges-datatypes.remove-B", &["remove", "--term", B]),
        (
            "bridges-datatypes.ofn",
            "bridges-datatypes.filter",
            &[
                "filter",
                "--term",
                "http://example.org/C",
                "--term",
                "http://example.org/A",
                "--term",
                "http://example.org/d",
                "--term",
                "http://example.org/p",
            ],
        ),
    ] {
        let out = tmp(&format!("{expected}.ofn"));
        let run = bin()
            .args(&args[..1])
            .arg("-i")
            .arg(robot_fixture(input))
            .args(&args[1..])
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(text, fixture_text(&format!("{expected}.ofn")), "{expected}");
    }
}

/// A Turtle document is read as it is written: its anonymous individuals are
/// numbered in the order the document first mentions them, and each typed
/// literal keeps its lexical form and its datatype (`"007"^^xsd:integer`,
/// `"1.50"^^xsd:decimal`, `"+5"^^xsd:int`). As ROBOT 1.9.11 reads it, in
/// functional syntax, RDF/XML and Turtle.
#[test]
fn a_turtle_document_is_read_in_its_own_order_and_literals() {
    for name in ["turtle-anonymous-order", "turtle-literals"] {
        for ext in ["ofn", "owl", "ttl"] {
            let out = tmp(&format!("{name}.{ext}"));
            let run = bin()
                .args(["convert", "-i"])
                .arg(robot_fixture(&format!("{name}.ttl")))
                .arg("-o")
                .arg(&out)
                .output()
                .unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            let text = std::fs::read_to_string(&out).unwrap();
            let _ = std::fs::remove_file(&out);
            assert_eq!(text, fixture_text(&format!("{name}.robot.{ext}")), "{name}.{ext}");
        }
    }
}

/// A Turtle document's prefixes are the directives it makes, `@prefix` and
/// SPARQL-style `PREFIX`, wherever they stand: the same text inside a string
/// literal, short or long, an IRI or a comment declares nothing. As ROBOT
/// 1.9.11 reads it, in functional syntax, RDF/XML and Turtle.
#[test]
fn prefixes_quoted_in_a_turtle_document_declare_nothing() {
    for ext in ["ofn", "owl", "ttl"] {
        let out = tmp(&format!("turtle-quoted-prefixes.{ext}"));
        let run = bin()
            .args(["convert", "-i"])
            .arg(robot_fixture("turtle-quoted-prefixes.ttl"))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(text, fixture_text(&format!("turtle-quoted-prefixes.robot.{ext}")), "{ext}");
    }
}

/// An RDF/XML document's prefixes are the entities its internal subset
/// declares and the namespaces every element declares, a declaration reading
/// its entity references as any attribute does; and an element's name in a
/// default namespace given by entity is read through it. As ROBOT 1.9.11 reads
/// `rdf-declared-prefixes`, in functional syntax, Turtle, RDF/XML and as OBO
/// `idspace:` lines.
#[test]
fn an_rdfxml_documents_prefixes_are_its_entities_and_every_namespace_declaration() {
    for ext in ["ofn", "ttl", "owl"] {
        assert_eq!(
            convert_fixture("rdf-declared-prefixes.rdf", &format!("rdf-declared-prefixes.{ext}"), &[]),
            fixture_text(&format!("rdf-declared-prefixes.robot.{ext}")),
            "{ext}"
        );
    }
    // The individual is an `[Instance]` frame, which ROBOT does not write.
    let obo = convert_fixture("rdf-declared-prefixes.rdf", "rdf-declared-prefixes.obo", &[]);
    assert_eq!(obo.split("[Instance]").next().unwrap(), fixture_text("rdf-declared-prefixes.robot.obo"));
}

/// An inverse-properties axiom relates a pair, not an ordered couple:
/// `p owl:inverseOf q` and `q owl:inverseOf p` are one axiom, written with its
/// properties in the order the object model keeps them. As ROBOT 1.9.11 reads
/// `rdf-inverse-pairs`, in functional syntax, RDF/XML and Turtle.
#[test]
fn an_inverse_pair_stated_either_way_is_one_axiom() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-inverse-pairs.rdf", &format!("rdf-inverse-pairs.{ext}"), &[]),
            fixture_text(&format!("rdf-inverse-pairs.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A `file:` IRI given as an input names a file, which is read where any
/// other IRI would be fetched: `file:/abs`, `file:///abs` and a relative
/// `file:rel` alike. As ROBOT 1.9.11 converts `rdf-inverse-pairs` from
/// `--input-iri` and diffs `diff-unnamed` from `--left-iri`.
#[test]
fn a_file_iri_input_is_read_from_its_file() {
    let source = robot_fixture("rdf-inverse-pairs.rdf");
    for iri in [format!("file:{}", source.display()), format!("file://{}", source.display())] {
        let path = tmp("file-iri-input.ofn");
        let run = bin().args(["convert", "--input-iri", &iri, "-o"]).arg(&path).output().unwrap();
        assert!(run.status.success(), "{iri}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), fixture_text("rdf-inverse-pairs.robot.ofn"), "{iri}");
        let _ = std::fs::remove_file(&path);
    }
    let run = bin()
        .current_dir(robot_fixture(""))
        .args(["diff", "--left-iri", "file:diff-unnamed.ofn", "--right", "diff-render-left.ofn"])
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), fixture_text("diff-unnamed-left.robot.txt"));
}

/// Serve one RDF/XML ontology under names and codings a server may give it. The
/// first path segment picks the answer: `file` is the gzip file with no
/// `Content-Encoding`, `coded` the gzip file with `Content-Encoding: gzip`,
/// `twice` the gzip file gzipped again with `Content-Encoding: gzip`, and
/// `plain` the document. `to-file-gz`, `to-plain.gz`, `to-coded-gz.owl` and
/// `to-coded-owl.gz` move to `/file/a.owl.gz`, `/plain/a.owl`,
/// `/coded/a.owl.gz` and `/coded/a.owl`. The port and the document.
fn serve_gzip_files() -> (u16, &'static str) {
    use std::io::{BufRead as _, BufReader, Write as _};
    const DOCUMENT: &str = "<?xml version=\"1.0\"?>\n\
<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n\
\x20   <owl:Ontology rdf:about=\"http://example.org/a\"/>\n\
\x20   <owl:Class rdf:about=\"http://example.org/A\"/>\n\
</rdf:RDF>\n";
    let gzip = |bytes: &[u8]| {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    };
    let gz = gzip(DOCUMENT.as_bytes());
    let gz_twice = gzip(&gz);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
            }
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
            let moved = match path.as_str() {
                "/to-file-gz" => Some("/file/a.owl.gz"),
                "/to-plain.gz" => Some("/plain/a.owl"),
                "/to-coded-gz.owl" => Some("/coded/a.owl.gz"),
                "/to-coded-owl.gz" => Some("/coded/a.owl"),
                _ => None,
            };
            if let Some(location) = moved {
                let _ = write!(
                    stream,
                    "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                continue;
            }
            let (body, coding): (&[u8], &str) = match path.split('/').nth(1).unwrap_or("") {
                "file" => (&gz, ""),
                "coded" => (&gz, "Content-Encoding: gzip\r\n"),
                "twice" => (&gz_twice, "Content-Encoding: gzip\r\n"),
                _ => (DOCUMENT.as_bytes(), ""),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/rdf+xml\r\n{coding}\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
        }
    });
    (port, DOCUMENT)
}

/// An IRI ending `.gz` names a gzip file: its answer is gunzipped once,
/// whether or not it carries `Content-Encoding: gzip`, and an answer that is
/// not gzip is an error. Any other IRI is a document whose coding is undone,
/// and gunzipped as well when the address that answered ends `.gz` in any
/// case. Gzip bytes under any other name are not gunzipped. Every command
/// that reads an IRI reads it so. As ROBOT 1.9.10 converts each from
/// `--input-iri`.
#[test]
fn an_iri_naming_a_gzip_file_is_gunzipped() {
    let (port, document) = serve_gzip_files();
    let source = tmp("gzip-iri-source.owl");
    std::fs::write(&source, document).unwrap();
    let expected = tmp("gzip-iri-expected.ofn");
    assert!(bin().args(["convert", "-i"]).arg(&source).arg("-o").arg(&expected).status().unwrap().success());
    let expected_text = std::fs::read_to_string(&expected).unwrap();
    let out = tmp("gzip-iri.ofn");
    let convert = |name: &str| {
        let _ = std::fs::remove_file(&out);
        let iri = format!("http://127.0.0.1:{port}/{name}");
        let run = bin().args(["convert", "-I", &iri, "-o"]).arg(&out).output().unwrap();
        (run.status.success(), String::from_utf8_lossy(&run.stderr).into_owned())
    };
    for name in [
        "file/a.owl.gz",
        "coded/a.owl.gz",
        "file/a.gz",
        "coded/a.owl",
        "plain/a.owl",
        "file/a.owl.GZ",
        "twice/a.owl.GZ",
        "to-file-gz",
        "to-coded-owl.gz",
        "file/a.owl?as=a.owl.gz",
    ] {
        let (loaded, stderr) = convert(name);
        assert!(loaded, "{name}: {stderr}");
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected_text, "{name}");
    }
    for name in [
        "plain/a.owl.gz",
        "twice/a.owl.gz",
        "file/a.owl",
        "file/a",
        "coded/a.owl.GZ",
        "file/a.owl.gz?x=1",
        "to-plain.gz",
        "to-coded-gz.owl",
    ] {
        let (loaded, _) = convert(name);
        assert!(!loaded && !out.exists(), "{name} loaded");
    }
    let iri = format!("http://127.0.0.1:{port}/file/a.owl.gz");
    let run = bin().args(["merge", "-I", &iri, "-o"]).arg(&out).output().unwrap();
    assert!(run.status.success(), "merge: {}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), expected_text, "merge");
    let run = bin().args(["diff", "--left-iri", &iri, "--right"]).arg(&source).output().unwrap();
    assert!(run.status.success(), "diff: {}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "Ontologies are identical\n");
    for path in [&source, &expected, &out] {
        let _ = std::fs::remove_file(path);
    }
}

/// A same-individuals pair is written with the member whose frame it stands in
/// first; a pair of anonymous individuals stands in none and is written turned
/// round. A different-individuals pair is written in order. As ROBOT 1.9.11
/// converts `same-individual-pairs` to functional syntax.
#[test]
fn a_same_individual_pair_of_anonymous_individuals_is_written_turned_round() {
    assert_eq!(
        convert_fixture("same-individual-pairs.ofn", "same-individual-pairs.ofn", &[]),
        fixture_text("same-individual-pairs.robot.ofn")
    );
}

/// A document that states no base of its own resolves its relative IRIs
/// against its own IRI: `file:` and its path. As ROBOT 1.9.11 converts
/// `rdf-document-base` and `ttl-document-base`, in functional syntax, RDF/XML
/// and Turtle, read where the suite reads them; the recorded outputs name the
/// fixture directory `{fixtures}`.
#[test]
fn a_documents_relative_iris_resolve_against_its_own_iri() {
    let fixtures = format!("file:{}/", robot_fixture("").display().to_string().trim_end_matches('/'));
    for src in ["rdf-document-base.owl", "ttl-document-base.ttl"] {
        let stem = src.rsplit_once('.').unwrap().0;
        for ext in ["ofn", "owl", "ttl"] {
            assert_eq!(
                convert_fixture(src, &format!("{stem}.{ext}"), &[]).replace(&fixtures, "{fixtures}/"),
                fixture_text(&format!("{stem}.robot.{ext}")),
                "{src} as {ext}"
            );
        }
    }
}

/// A full IRI is every character up to the next `>`. Functional syntax reads a
/// relative one, a prefix declaration's among them, after the default prefix
/// bound before it, as `rdf-document-base` and `ttl-document-base` show once
/// written with the `{fixtures}` placeholder. Manchester syntax reads one with
/// no colon as a local name of the default prefix, angle brackets and all,
/// takes the header's IRIs, a prefix's and an annotation value as written, and
/// names a rule variable `?n` `urn:swrl:var#n`. An ontology or version IRI that
/// is still relative is made absolute by prefixing `urn:absolute:`, with an
/// error logged, in every reader and in `annotate`, `filter`, `extract` and
/// `template`; one that labels a blank node names no IRI. As ROBOT 1.9.11 reads
/// and writes them.
#[test]
fn relative_iris_are_read_as_robot_reads_them() {
    let run = |args: &[&str], out: &str| {
        let path = tmp(out);
        let mut cmd = bin();
        for arg in args {
            match arg.strip_prefix('@') {
                Some(fixture) => cmd.arg(robot_fixture(fixture)),
                None => cmd.arg(arg),
            };
        }
        let output = cmd.arg("-o").arg(&path).output().unwrap();
        let written = std::fs::read_to_string(&path).ok();
        let _ = std::fs::remove_file(&path);
        (output, written)
    };
    let cases: &[(&[&str], &str, &[&str])] = &[
        (&["convert", "-i", "@relative-iris.ofn"], "relative-iris.robot.ofn", &[]),
        (&["convert", "-i", "@relative-ontology-iri.ofn"], "relative-ontology-iri.robot.ofn", &["rel/o.owl", "rel/v.owl"]),
        (&["convert", "-i", "@relative-ontology-iri.owx"], "relative-ontology-iri.owx.robot.ofn", &["rel/o.owl", "rel/v.owl"]),
        (&["convert", "-i", "@relative-iris.omn"], "relative-iris.omn.robot.ofn", &["rel/o.owl", "rel/v.owl"]),
        (
            &["convert", "-i", "@rdf-document-base.robot.ofn"],
            "rdf-document-base.robot.ofn.robot.ofn",
            &["{fixtures}/rdf-document-base.owl#{fixtures}/rdf-document-base.owl"],
        ),
        (
            &["convert", "-i", "@ttl-document-base.robot.ofn"],
            "ttl-document-base.robot.ofn.robot.ofn",
            &["{fixtures}/ttl-document-base.ttl#{fixtures}/ttl-document-base.ttl"],
        ),
        (
            &["annotate", "-i", "@ontology-iri-options.ofn", "--ontology-iri", "rel/o.owl", "--version-iri", "rel/v.owl"],
            "ontology-iri-options.annotate.robot.ofn",
            &["rel/o.owl", "rel/v.owl"],
        ),
        (
            &["annotate", "-i", "@ontology-iri-options.ofn", "--version-iri", "rel/v.owl"],
            "ontology-iri-options.annotate-version.robot.ofn",
            &["rel/v.owl"],
        ),
        (
            &["filter", "-i", "@ontology-iri-options.ofn", "--term", "http://example.org/ontology-iri-options#A", "--ontology-iri", "rel/o.owl"],
            "ontology-iri-options.filter.robot.ofn",
            &["rel/o.owl"],
        ),
        (
            &["extract", "-i", "@ontology-iri-options.ofn", "--method", "STAR", "--term", "http://example.org/ontology-iri-options#A", "--output-iri", "rel/o.owl"],
            "ontology-iri-options.extract.robot.ofn",
            &["rel/o.owl"],
        ),
        (
            &["template", "--template", "@ontology-iri-options.tsv", "--ontology-iri", "rel/o.owl", "--version-iri", "rel/v.owl"],
            "ontology-iri-options.template.robot.ofn",
            &["rel/o.owl", "rel/v.owl"],
        ),
        (
            &["annotate", "-i", "@ontology-iri-options.ofn", "--ontology-iri", "_:genid1"],
            "ontology-iri-options.annotate-genid.robot.ofn",
            &[],
        ),
        (&["convert", "-i", "@ontology-iri-genid.ofn"], "ontology-iri-genid.robot.ofn", &[]),
    ];
    for (args, expected, relative) in cases {
        let (output, written) = run(args, &format!("relative-iris-{expected}"));
        assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(written.as_deref(), Some(fixture_text(expected).as_str()), "{args:?}");
        let logged: Vec<String> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|l| l.split_once(" ERROR org.semanticweb.owlapi.model.OWLOntologyID - ").map(|(_, m)| m.to_string()))
            .collect();
        let expected_log: Vec<String> = relative
            .iter()
            .map(|iri| {
                format!("Ontology IRIs must be absolute; IRI {iri} is relative and will be made absolute by prefixing urn:absolute: to it")
            })
            .collect();
        assert_eq!(logged, expected_log, "{args:?}");
    }
    // A version IRI with no ontology IRI is refused, and nothing is written.
    for args in [
        &["annotate", "-i", "@ontology-iri-options.ofn", "--ontology-iri", "_:genid1", "--version-iri", "http://example.org/v.owl"][..],
        &["convert", "-i", "@ontology-iri-genid-version.ofn"],
        &["annotate", "-i", "@ontology-iri-anonymous.ofn", "--version-iri", "http://example.org/v.owl"],
    ] {
        let (output, written) = run(args, "relative-iris-refused.ofn");
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("If the ontology IRI is null then it is not possible to specify a version IRI"),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(written, None, "{args:?}");
    }
}

/// Every node typed `owl:Ontology` states the ontology's annotations and
/// imports, a blank one as well as a named one, and the first the document
/// states names the ontology: no IRI when it is blank, and only its own version
/// IRI. As ROBOT 1.9.11 converts `rdf-ontology-headers`, whose blank header
/// comes first, and `rdf-ontology-headers-named`, whose first header is named,
/// in functional syntax, RDF/XML and Turtle.
#[test]
fn every_ontology_header_states_the_ontologys_annotations_and_imports() {
    let catalog = robot_fixture("rdf-ontology-headers-catalog.xml").display().to_string();
    for stem in ["rdf-ontology-headers", "rdf-ontology-headers-named"] {
        for ext in ["ofn", "owl", "ttl"] {
            assert_eq!(
                convert_fixture(&format!("{stem}.owl"), &format!("{stem}.{ext}"), &["--catalog", &catalog]),
                fixture_text(&format!("{stem}.robot.{ext}")),
                "{stem} as {ext}"
            );
        }
    }
}

/// A document that imports is written among the ontologies it imports,
/// directly or not. Functional syntax and OWL/XML declare every entity of the
/// document's signature and its imports' that nothing declares: an imported
/// ontology's undeclared classes and annotation property, and the datatype of a
/// literal, OWL/XML in hash order after the document's own declarations.
/// RDF/XML and Turtle state no type for an entity an import has in its
/// signature, a literal's datatype included, and RDF/XML binds a prefix for the
/// namespace of an imported annotation property. As ROBOT 1.9.11 converts
/// `imports-closure`, which imports a chain of two ontologies, in all four.
#[test]
fn a_document_is_written_among_the_ontologies_it_imports() {
    let catalog = robot_fixture("imports-closure-catalog.xml").display().to_string();
    for ext in ["ofn", "owx", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("imports-closure.ofn", &format!("imports-closure.{ext}"), &["--catalog", &catalog]),
            fixture_text(&format!("imports-closure.robot.{ext}")),
            "{ext}"
        );
    }
}

/// An intersection, union or enumeration holds the members its list names,
/// however many: none (`rdf:nil`), one or more, on a named class or an
/// anonymous one, and in a data range. Functional syntax writes a one-member
/// union or intersection as its member, RDF an empty list as `rdf:nil`. As
/// ROBOT 1.9.11 converts `rdf-connective-members`, in functional syntax,
/// RDF/XML, Turtle, OWL/XML and Manchester.
#[test]
fn a_connective_holds_the_members_its_list_names() {
    for ext in ["ofn", "owl", "ttl", "owx", "omn"] {
        assert_eq!(
            convert_fixture("rdf-connective-members.owl", &format!("rdf-connective-members.{ext}"), &[]),
            fixture_text(&format!("rdf-connective-members.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A literal typed `xsd:string` sorts by that datatype, after `xsd:anyURI`,
/// where the untyped literal of its text sorts by `rdf:PlainLiteral`; both are
/// written untyped. The two are one literal, so of the two statements the first
/// is kept, and an `owl:Axiom` block typing a statement's literal the other way
/// names that statement and gives the axiom its literal. As ROBOT 1.9.11
/// converts `rdf-typed-strings`, in functional syntax, RDF/XML and Turtle.
#[test]
fn a_string_typed_xsd_string_sorts_as_typed_and_is_its_untyped_text() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-typed-strings.owl", &format!("rdf-typed-strings.{ext}"), &[]),
            fixture_text(&format!("rdf-typed-strings.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A property chain stated twice, each statement a list of its own, and
/// reified once is one axiom, annotated. As ROBOT 1.9.11 converts
/// `rdf-restated-chain`, in functional syntax, RDF/XML and Turtle.
#[test]
fn a_chain_stated_twice_and_reified_once_is_one_annotated_axiom() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-restated-chain.owl", &format!("rdf-restated-chain.{ext}"), &[]),
            fixture_text(&format!("rdf-restated-chain.robot.{ext}")),
            "{ext}"
        );
    }
}

/// Of two axioms that differ only in typing a string `xsd:string`, the
/// ontology holds the one its document states first, in functional syntax,
/// Manchester syntax and OWL/XML alike. As ROBOT 1.9.11 converts
/// `typed-string-duplicates` from each to functional syntax.
#[test]
fn of_a_typed_and_an_untyped_string_the_first_stated_is_kept() {
    for ext in ["ofn", "omn", "owx"] {
        assert_eq!(
            convert_fixture(
                &format!("typed-string-duplicates.{ext}"),
                &format!("typed-string-duplicates-{ext}.ofn"),
                &[]
            ),
            fixture_text(&format!("typed-string-duplicates.{ext}.robot.ofn")),
            "{ext}"
        );
    }
}

/// An import names its ontology by the full IRI in functional syntax, whatever
/// prefix would abbreviate it; Turtle abbreviates it as it does any resource.
/// As ROBOT 1.9.11 converts `import-full-iri`, in all four.
#[test]
fn an_import_names_its_ontology_by_the_full_iri() {
    let catalog = robot_fixture("imports-closure-catalog.xml").display().to_string();
    for ext in ["ofn", "owl", "owx", "ttl"] {
        assert_eq!(
            convert_fixture("import-full-iri.ofn", &format!("import-full-iri.{ext}"), &["--catalog", &catalog]),
            fixture_text(&format!("import-full-iri.robot.{ext}")),
            "{ext}"
        );
    }
}

/// An `owl:Axiom` block whose source is an anonymous class stating the edge it
/// names, and whose target is a copy of the class at the other end, means one
/// annotated axiom: an equivalence, a disjointness and a general subclass axiom.
/// As ROBOT 1.9.11 converts `rdf-reified-anonymous-classes`, in functional
/// syntax, RDF/XML and Turtle.
#[test]
fn a_reification_of_an_anonymous_class_with_a_copied_target_keeps_its_annotation() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture(
                "rdf-reified-anonymous-classes.owl",
                &format!("rdf-reified-anonymous-classes.{ext}"),
                &[]
            ),
            fixture_text(&format!("rdf-reified-anonymous-classes.robot.{ext}")),
            "{ext}"
        );
    }
}

/// An `owl:Axiom` block means its axiom whether or not the document states the
/// triple it names, an anonymous individual's included: a difference, a
/// sameness and a property assertion whose object is a node stating nothing,
/// and a type of a node with a label and of one with nothing else. As ROBOT
/// 1.9.11 converts `rdf-reified-anonymous`, in functional syntax, RDF/XML and
/// Turtle.
#[test]
fn a_reified_statement_of_an_anonymous_individual_needs_no_stated_triple() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-reified-anonymous.owl", &format!("rdf-reified-anonymous.{ext}"), &[]),
            fixture_text(&format!("rdf-reified-anonymous.robot.{ext}")),
            "{ext}"
        );
    }
}

/// Every annotated general axiom is its own shared node: two of them with one
/// target, an equivalence of two anonymous classes beside them and a
/// disjointness stated twice with different comments each name a node of their
/// own, numbered in the order the axioms are written. As ROBOT 1.9.11 converts
/// `general-axiom-nodes`, in functional syntax, RDF/XML and Turtle.
#[test]
fn every_annotated_general_axiom_names_a_node_of_its_own() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("general-axiom-nodes.ofn", &format!("general-axiom-nodes.{ext}"), &[]),
            fixture_text(&format!("general-axiom-nodes.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A member of a same-individuals axiom or an equivalence is a root of its
/// host's graph, a block of its own after the host's, which states its type
/// when the document declares it nowhere. As ROBOT 1.9.11 converts
/// `rdf-root-block-types`, pairs and chains of individuals, classes, object
/// and data properties, each with and without a declared member, in
/// functional syntax, RDF/XML and Turtle.
#[test]
fn a_root_block_states_the_type_of_an_undeclared_member() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("rdf-root-block-types.ofn", &format!("rdf-root-block-types.{ext}"), &[]),
            fixture_text(&format!("rdf-root-block-types.robot.{ext}")),
            "{ext}"
        );
    }
}

/// Two axioms that state the same edge, one annotated and one not, are two
/// axioms and one statement: RDF writes the edge once, beside the annotated
/// one's reification. As ROBOT 1.9.11 converts `annotated-edge-twice`, in
/// functional syntax, RDF/XML and Turtle.
#[test]
fn an_edge_stated_by_two_axioms_is_written_once() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("annotated-edge-twice.ofn", &format!("annotated-edge-twice.{ext}"), &[]),
            fixture_text(&format!("annotated-edge-twice.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A functional document's prefix declarations count with white space around
/// their parts, as the syntax allows. As ROBOT 1.9.11 converts
/// `ofn-spaced-prefixes`, an anonymous ontology declaring `Prefix(: = <…>)`,
/// in functional syntax, RDF/XML and Turtle.
#[test]
fn a_functional_documents_prefix_declarations_may_be_spaced() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("ofn-spaced-prefixes.ofn", &format!("ofn-spaced-prefixes.{ext}"), &[]),
            fixture_text(&format!("ofn-spaced-prefixes.robot.{ext}")),
            "{ext}"
        );
    }
}

/// A document with no default prefix of its own is written with one for the
/// ontology IRI: the IRI itself when it ends in `/` or `#` or holds a `#`
/// anywhere, and the IRI with `#` appended otherwise. As ROBOT 1.9.11 writes
/// it, in functional syntax and Turtle.
#[test]
fn the_default_prefix_gains_a_hash_only_when_the_ontology_iri_has_none() {
    for (n, iri, ns) in [
        (0, "http://example.org/o/", "http://example.org/o/"),
        (1, "http://example.org/o#", "http://example.org/o#"),
        (2, "http://example.org/a#b/c", "http://example.org/a#b/c"),
        (3, "http://example.org/o", "http://example.org/o#"),
    ] {
        let src = tmp(&format!("default-prefix-{n}.owl"));
        std::fs::write(
            &src,
            format!(
                "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n<owl:Ontology rdf:about=\"{iri}\"/>\n<owl:Class rdf:about=\"http://example.org/A\"/>\n</rdf:RDF>\n"
            ),
        )
        .unwrap();
        for (ext, line) in [("ofn", format!("Prefix(:=<{ns}>)")), ("ttl", format!("@prefix : <{ns}> ."))] {
            let out = tmp(&format!("default-prefix-{n}.{ext}"));
            let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            let text = std::fs::read_to_string(&out).unwrap();
            let _ = std::fs::remove_file(&out);
            assert!(text.lines().any(|l| l == line), "{iri} as {ext}:\n{text}");
        }
        let _ = std::fs::remove_file(&src);
    }
}

/// A Turtle document may leave an anonymous class expression untyped: a node
/// with `owl:onProperty` is a restriction, and one with `owl:unionOf`,
/// `owl:intersectionOf`, `owl:complementOf` or `owl:oneOf` a class, nested or
/// not. As ROBOT 1.9.11 reads it, in functional syntax, RDF/XML and Turtle.
#[test]
fn untyped_class_expressions_in_turtle_are_read_by_their_predicates() {
    for ext in ["ofn", "owl", "ttl"] {
        let out = tmp(&format!("turtle-untyped-expressions.{ext}"));
        let run = bin()
            .args(["convert", "-i"])
            .arg(robot_fixture("turtle-untyped-expressions.ttl"))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(text, fixture_text(&format!("turtle-untyped-expressions.robot.{ext}")), "{ext}");
    }
}

/// A blank node that does not say what it is reads as the expression its
/// predicates describe, in RDF/XML as in Turtle. A `someValuesFrom`,
/// `allValuesFrom` or `hasValue` restriction and a range take their kind from
/// what fills them, so a data property restricted to an enumeration of literals
/// is an object restriction to the empty enumeration; and the property is then
/// declared once, as what it was declared. As ROBOT 1.9.11 reads and writes them,
/// in functional syntax, RDF/XML and Turtle.
#[test]
fn untyped_expressions_and_fillers_are_read_as_their_shape_says() {
    for src in ["untyped-data-ranges.ttl", "untyped-data-ranges-rdfxml.rdf"] {
        let name = src.rsplit_once('.').unwrap().0;
        for ext in ["ofn", "owl", "ttl"] {
            let out = tmp(&format!("{name}.{ext}"));
            let run = bin().args(["convert", "-i"]).arg(robot_fixture(src)).arg("-o").arg(&out).output().unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            let text = std::fs::read_to_string(&out).unwrap();
            let _ = std::fs::remove_file(&out);
            assert_eq!(text, fixture_text(&format!("{name}.robot.{ext}")), "{src} as {ext}");
        }
    }
}

/// Axioms and their operands are written in the order OWL's object model
/// compares them, as ROBOT 1.9.11 writes them: an assertion by its subject
/// first, a sub-property axiom by its sub-property, a property characteristic,
/// domain or range of an inverse by the property, an n-ary axiom by its operand
/// set; IRIs by namespace and then local name, so `…/p_b` precedes `…/p/c`; a
/// data union before every other data range, and a one-of's, union's and
/// restriction's operands sorted; a class's restrictions and an individual's
/// property values in a frame in that same order, with its `owl:sameAs`
/// statements ahead of its `owl:differentFrom` ones; and in OBO, a pair's
/// clause on the first member naming the other. In functional syntax, RDF/XML
/// and Turtle for all four documents, and in OBO for the one ROBOT can write as
/// OBO.
#[test]
fn axioms_and_operands_are_ordered_as_robot_orders_them() {
    for (name, exts) in [
        ("axiom-order-general", &["ofn", "owl", "ttl"][..]),
        ("axiom-order-operands", &["ofn", "owl", "ttl", "obo"]),
        ("axiom-order-frames", &["ofn", "owl", "ttl"]),
        ("frame-identity-edges", &["ofn", "owl", "ttl"]),
    ] {
        for ext in exts {
            let out = tmp(&format!("{name}.{ext}"));
            let run = bin()
                .args(["convert", "-i"])
                .arg(robot_fixture(&format!("{name}.ofn")))
                .arg("-o")
                .arg(&out)
                .output()
                .unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            let text = std::fs::read_to_string(&out).unwrap();
            let _ = std::fs::remove_file(&out);
            assert_eq!(text, fixture_text(&format!("{name}.robot.{ext}")), "{name}.{ext}");
        }
    }
}

/// Two expressions that differ only in a literal's datatype are two
/// expressions: a property's domains `DataHasValue(d "1")` and
/// `DataHasValue(d "1"^^xsd:integer)` are both written. As ROBOT 1.9.11 writes
/// them, in functional syntax, RDF/XML and Turtle.
#[test]
fn expressions_that_differ_only_in_a_datatype_are_both_written() {
    for ext in ["ofn", "owl", "ttl"] {
        let out = tmp(&format!("frame-distinct-values.{ext}"));
        let run = bin()
            .args(["convert", "-i"])
            .arg(robot_fixture("frame-distinct-values.ofn"))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(text, fixture_text(&format!("frame-distinct-values.robot.{ext}")), "{ext}");
    }
}

/// `--axioms internal` and `--axioms external` judge each axiom by its
/// subjects — the declared entity, the sub-class or sub-property, the named
/// individual asserted about, every member of a disjointness — and select from
/// every axiom, whatever the terms select; `--base-iri` names the namespaces and
/// nothing else. An axiom the namespace selector takes is kept whole, beside the
/// copy without annotations a type selector keeps of it. As ROBOT 1.9.11 does,
/// for `remove` and for `filter`.
#[test]
fn internal_and_external_axioms_are_judged_by_their_subjects() {
    const BASE: &str = "http://example.org/int/";
    for (expected, args) in [
        ("remove-external", &["remove", "--axioms", "external"][..]),
        ("remove-internal", &["remove", "--term", "http://example.org/ext/B", "--axioms", "internal"]),
        ("filter-internal", &["filter", "--term", "http://example.org/int/A", "--axioms", "internal"]),
        (
            "filter-internal-subclass",
            &[
                "filter",
                "--term",
                "http://example.org/int/C",
                "--term",
                "http://example.org/ext/B",
                "--axioms",
                "internal subclass",
            ],
        ),
        ("filter-external", &["filter", "--axioms", "external"]),
    ] {
        let out = tmp(&format!("axioms-namespace-{expected}.ofn"));
        let run = bin()
            .args(&args[..1])
            .arg("-i")
            .arg(robot_fixture("axioms-namespace.ofn"))
            .args(["--base-iri", BASE])
            .args(&args[1..])
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(text, fixture_text(&format!("axioms-namespace.{expected}.ofn")), "{expected}");
    }
}

/// The annotations of an assertion on an inverse property reify the
/// statement of the named property it is, with no warning, annotations of
/// annotations and anonymous values included, and the document reads back
/// whole.
#[test]
fn the_annotations_of_an_assertion_on_an_inverse_are_stated() {
    use oxigraph::io::{RdfFormat, RdfParser};
    use oxigraph::sparql::{QueryResults, SparqlEvaluator};
    use oxigraph::store::Store;
    let src = tmp("inverse-assertion.ofn");
    std::fs::write(
        &src,
        "Prefix(:=<http://example.org/w#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/w>\nDeclaration(Class(:A))\nDeclaration(ObjectProperty(:p))\n\
         Declaration(ObjectProperty(:q))\nDeclaration(NamedIndividual(:i))\nDeclaration(NamedIndividual(:j))\n\
         ObjectPropertyAssertion(Annotation(Annotation(rdfs:comment \"nn\") rdfs:comment \"ann\") ObjectInverseOf(:p) :i :j)\n\
         ObjectPropertyAssertion(Annotation(rdfs:seeAlso _:x) ObjectInverseOf(:q) :i :j)\nClassAssertion(:A _:x)\n)\n",
    )
    .unwrap();
    for (ext, format) in [("owl", RdfFormat::RdfXml), ("ttl", RdfFormat::Turtle)] {
        let out = tmp(&format!("inverse-assertion.{ext}"));
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!stderr.contains("layout cannot state"), "{ext}: {stderr}");
        let text = std::fs::read(&out).unwrap();
        let store = Store::new().unwrap();
        store.load_from_slice(RdfParser::from_format(format), &text).unwrap();
        let query = "PREFIX owl: <http://www.w3.org/2002/07/owl#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
                     PREFIX : <http://example.org/w#> \
                     ASK { :j :p :i ; :q :i . ?a owl:annotatedSource :j ; owl:annotatedProperty :p ; owl:annotatedTarget :i ; \
                     rdfs:comment \"ann\" . ?n owl:annotatedSource ?a ; owl:annotatedProperty rdfs:comment ; \
                     owl:annotatedTarget \"ann\" ; rdfs:comment \"nn\" . ?b owl:annotatedSource :j ; owl:annotatedProperty :q ; \
                     owl:annotatedTarget :i ; rdfs:seeAlso ?x . ?x a :A }";
        let answer = SparqlEvaluator::new().parse_query(query).unwrap().on_store(&store).execute().unwrap();
        assert!(matches!(answer, QueryResults::Boolean(true)), "{ext}\n{}", String::from_utf8_lossy(&text));
        // Read back, the document holds the assertions, stated of the named
        // properties, and the class assertion. RDF/XML declares the document's
        // namespace under a prefix of its own, `w`, which the read-back takes.
        let back = tmp(&format!("inverse-assertion-{ext}.ofn"));
        let run = bin().args(["convert", "-i"]).arg(&out).arg("-o").arg(&back).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let read = std::fs::read_to_string(&back).unwrap();
        let w = if ext == "owl" { "w:" } else { ":" };
        for axiom in [
            format!("ObjectPropertyAssertion(Annotation(Annotation(rdfs:comment \"nn\") rdfs:comment \"ann\") {w}p {w}j {w}i)"),
            "ObjectPropertyAssertion(Annotation(rdfs:seeAlso _:genid".to_string(),
            format!("ClassAssertion({w}A _:genid"),
        ] {
            assert!(read.contains(axiom.as_str()), "{ext}: {axiom}\n{read}");
        }
        let _ = std::fs::remove_file(&back);
        let _ = std::fs::remove_file(&out);
    }
    let _ = std::fs::remove_file(&src);
}

/// An annotated chain whose super-property is an inverse is stated of the
/// inverse's node, the nested source of its reification, with no warning, and
/// reads back whole.
#[test]
fn an_annotated_chain_under_an_inverse_is_stated() {
    use oxigraph::io::{RdfFormat, RdfParser};
    use oxigraph::sparql::{QueryResults, SparqlEvaluator};
    use oxigraph::store::Store;
    let src = tmp("inverse-chain.ofn");
    std::fs::write(
        &src,
        "Prefix(:=<http://example.org/w#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/w>\nDeclaration(ObjectProperty(:p))\nDeclaration(ObjectProperty(:q))\n\
         Declaration(ObjectProperty(:r))\n\
         SubObjectPropertyOf(Annotation(rdfs:comment \"chain\") ObjectPropertyChain(:p ObjectInverseOf(:q)) ObjectInverseOf(:r))\n)\n",
    )
    .unwrap();
    for (ext, format) in [("owl", RdfFormat::RdfXml), ("ttl", RdfFormat::Turtle)] {
        let out = tmp(&format!("inverse-chain.{ext}"));
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!stderr.contains("layout cannot state"), "{ext}: {stderr}");
        let text = std::fs::read(&out).unwrap();
        let store = Store::new().unwrap();
        store.load_from_slice(RdfParser::from_format(format), &text).unwrap();
        let query = "PREFIX owl: <http://www.w3.org/2002/07/owl#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
                     PREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> PREFIX : <http://example.org/w#> \
                     ASK { ?x owl:inverseOf :r ; owl:propertyChainAxiom ?l . ?l rdf:first :p ; rdf:rest/rdf:first/owl:inverseOf :q . \
                     ?a owl:annotatedSource ?x ; owl:annotatedProperty owl:propertyChainAxiom ; owl:annotatedTarget ?t ; \
                     rdfs:comment \"chain\" . ?t rdf:first :p ; rdf:rest/rdf:first/owl:inverseOf :q }";
        let answer = SparqlEvaluator::new().parse_query(query).unwrap().on_store(&store).execute().unwrap();
        assert!(matches!(answer, QueryResults::Boolean(true)), "{ext}\n{}", String::from_utf8_lossy(&text));
        let back = tmp(&format!("inverse-chain-{ext}.ofn"));
        let run = bin().args(["convert", "-i"]).arg(&out).arg("-o").arg(&back).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let read = std::fs::read_to_string(&back).unwrap();
        let axiom = "SubObjectPropertyOf(Annotation(rdfs:comment \"chain\") \
                     ObjectPropertyChain(:p ObjectInverseOf(:q)) ObjectInverseOf(:r))";
        assert!(read.contains(axiom), "{ext}: {axiom}\n{read}");
        let _ = std::fs::remove_file(&back);
        let _ = std::fs::remove_file(&out);
    }
    let _ = std::fs::remove_file(&src);
}

/// What ROBOT 1.9.11 writes of `read-annotations` as RDF/XML, Turtle and
/// OWL/XML reads back as ROBOT reads each of them: annotations of annotations
/// three deep, on an assertion and on the ontology's own annotation, and the
/// annotated axioms stated on a node of their own — negative assertions, n-ary
/// disjointness and difference, disjoint properties with an inverse member —
/// with theirs.
#[test]
fn annotations_are_read_as_robot_reads_them() {
    for ext in ["owl", "ttl", "owx"] {
        assert_eq!(
            convert_fixture(&format!("read-annotations.{ext}"), &format!("read-annotations-{ext}.ofn"), &[]),
            fixture_text("read-annotations.read.ofn"),
            "{ext}"
        );
    }
}

/// An anonymous individual is read wherever an axiom names one: a has-value's
/// value, the one its class assertion types; an enumeration's member; the other
/// member of a sameness and of a difference; the source and the target of a
/// negative assertion. As ROBOT 1.9.11 writes `read-anonymous` in RDF/XML and
/// Turtle, and as owlmake writes it.
#[test]
fn anonymous_individuals_are_read_wherever_an_axiom_names_one() {
    // The node id the first `_:genid…` after `prefix` names.
    fn id_after<'a>(read: &'a str, prefix: &str) -> Option<&'a str> {
        let at = read.find(prefix)? + prefix.len();
        let rest = &read[at..];
        Some(&rest[..rest.find([')', ' '])?])
    }
    let check = |what: &str, read: &str| {
        let value = id_after(read, "SubClassOf(:A ObjectHasValue(:p _:")
            .unwrap_or_else(|| panic!("{what}: the has-value\n{read}"));
        assert!(read.contains(&format!("ClassAssertion(:C _:{value})")), "{what}: the typed value\n{read}");
        let mut ids = vec![value];
        for (prefix, suffix) in [
            ("SubClassOf(:B ObjectOneOf(:i _:", "))"),
            ("SameIndividual(:i _:", ")"),
            ("DifferentIndividuals(:j _:", ")"),
            ("NegativeObjectPropertyAssertion(:p :i _:", ")"),
            ("NegativeObjectPropertyAssertion(:p _:", " :j)"),
        ] {
            let id = id_after(read, prefix).unwrap_or_else(|| panic!("{what}: {prefix}…\n{read}"));
            assert!(read.contains(&format!("{prefix}{id}{suffix}")), "{what}: {prefix}{id}{suffix}\n{read}");
            ids.push(id);
        }
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 6, "{what}: six individuals\n{read}");
    };
    for ext in ["owl", "ttl"] {
        let read = convert_fixture(&format!("read-anonymous.{ext}"), &format!("read-anonymous-{ext}.ofn"), &[]);
        check(&format!("ROBOT's {ext}"), &read);
        let written = tmp(&format!("read-anonymous-written.{ext}"));
        let run = bin().args(["convert", "-i"]).arg(robot_fixture("read-anonymous.ofn")).arg("-o").arg(&written).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let back = tmp(&format!("read-anonymous-written-{ext}.ofn"));
        let run = bin().args(["convert", "-i"]).arg(&written).arg("-o").arg(&back).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        check(&format!("owlmake's {ext}"), &std::fs::read_to_string(&back).unwrap());
        let _ = std::fs::remove_file(&written);
        let _ = std::fs::remove_file(&back);
    }
}

/// Each entry of an annotated list in Manchester syntax — `Facts:`,
/// `Characteristics:`, a data property's `Range:` — carries annotations of its
/// own after a comma, as ROBOT 1.9.11 writes `manchester-annotated-lists`, and
/// the document reads back as ROBOT reads it.
#[test]
fn annotated_list_entries_are_read_from_manchester_syntax() {
    assert_eq!(
        convert_fixture("manchester-annotated-lists.ofn", "annotated-lists.omn", &[]),
        fixture_text("manchester-annotated-lists.omn")
    );
    assert_eq!(
        convert_fixture("manchester-annotated-lists.omn", "annotated-lists.ofn", &[]),
        fixture_text("manchester-annotated-lists.omn.ofn")
    );
}

/// A namespace the document binds only to the empty prefix is declared under a
/// prefix of its own too, when a property in it is written as an element — an
/// object, a data or an annotation property — as ROBOT 1.9.11 writes
/// `rdf-generated-prefix`.
#[test]
fn a_property_namespace_bound_to_the_empty_prefix_gets_a_prefix_of_its_own() {
    assert_eq!(
        convert_fixture("rdf-generated-prefix.ofn", "generated-prefix.owl", &[]),
        fixture_text("rdf-generated-prefix.owl")
    );
}

/// An equivalence, inverse or disjointness between a named property and an
/// inverse whose property comes first in IRI order is stated of the named
/// property, with no warning, annotations and all, and reads back whole.
#[test]
fn an_axiom_between_a_property_and_an_earlier_inverse_is_stated() {
    use oxigraph::io::{RdfFormat, RdfParser};
    use oxigraph::sparql::{QueryResults, SparqlEvaluator};
    use oxigraph::store::Store;
    let src = tmp("inverse-first.ofn");
    std::fs::write(
        &src,
        "Prefix(:=<http://example.org/w#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/w>\nDeclaration(ObjectProperty(:p))\nDeclaration(ObjectProperty(:q))\n\
         Declaration(ObjectProperty(:r))\nEquivalentObjectProperties(:q ObjectInverseOf(:p))\n\
         InverseObjectProperties(Annotation(rdfs:comment \"inverse\") :q ObjectInverseOf(:p))\n\
         DisjointObjectProperties(:r ObjectInverseOf(:p))\n)\n",
    )
    .unwrap();
    for (ext, format) in [("owl", RdfFormat::RdfXml), ("ttl", RdfFormat::Turtle)] {
        let out = tmp(&format!("inverse-first.{ext}"));
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!stderr.contains("layout cannot state"), "{ext}: {stderr}");
        let text = std::fs::read(&out).unwrap();
        let store = Store::new().unwrap();
        store.load_from_slice(RdfParser::from_format(format), &text).unwrap();
        let holds = |pattern: &str| {
            let query = format!(
                "PREFIX owl: <http://www.w3.org/2002/07/owl#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
                 PREFIX : <http://example.org/w#> ASK {{ {pattern} }}"
            );
            let answer = SparqlEvaluator::new().parse_query(&query).unwrap().on_store(&store).execute().unwrap();
            matches!(answer, QueryResults::Boolean(true))
        };
        for pattern in [
            ":q owl:equivalentProperty ?x . ?x owl:inverseOf :p",
            ":r owl:propertyDisjointWith ?x . ?x owl:inverseOf :p",
            ":q owl:inverseOf ?x . ?x owl:inverseOf :p . ?a owl:annotatedSource :q ; owl:annotatedProperty owl:inverseOf ; \
             owl:annotatedTarget ?x ; rdfs:comment \"inverse\"",
        ] {
            assert!(holds(pattern), "{ext}: {pattern}\n{}", String::from_utf8_lossy(&text));
        }
        // Read back, the document holds the three axioms.
        let back = tmp(&format!("inverse-first-{ext}.ofn"));
        let run = bin().args(["convert", "-i"]).arg(&out).arg("-o").arg(&back).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let read = std::fs::read_to_string(&back).unwrap();
        for axiom in [
            "EquivalentObjectProperties(:q ObjectInverseOf(:p))",
            "InverseObjectProperties(Annotation(rdfs:comment \"inverse\") :q ObjectInverseOf(:p))",
            "DisjointObjectProperties(:r ObjectInverseOf(:p))",
        ] {
            assert!(read.contains(axiom), "{ext}: {axiom}\n{read}");
        }
        let _ = std::fs::remove_file(&back);
        let _ = std::fs::remove_file(&out);
    }
    let _ = std::fs::remove_file(&src);
}

/// A document holding an axiom the RDF layout cannot state is written in full
/// through the plain RDF mapping, with a warning naming the axiom. The layout
/// has no place for a sameness, its annotation annotated, of two anonymous
/// individuals that name each other and that nothing else names; in RDF/XML and in
/// Turtle the statements about both are there, with the reifications that carry the
/// annotations, and the rest of the document beside them.
#[test]
fn a_document_the_layout_cannot_state_is_written_whole_with_a_warning() {
    use oxigraph::io::{RdfFormat, RdfParser};
    use oxigraph::sparql::{QueryResults, SparqlEvaluator};
    use oxigraph::store::Store;
    let src = tmp("unstated.ofn");
    std::fs::write(
        &src,
        "Prefix(:=<http://example.org/a#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/a>\n\
         SameIndividual(Annotation(Annotation(rdfs:comment \"inner\") rdfs:comment \"c\") _:x _:y)\n\
         ObjectPropertyAssertion(:p _:x _:y)\nObjectPropertyAssertion(:p _:y _:x)\n\
         SubClassOf(:A :B)\n)\n",
    )
    .unwrap();
    for (ext, format) in [("owl", RdfFormat::RdfXml), ("ttl", RdfFormat::Turtle)] {
        let out = tmp(&format!("unstated.{ext}"));
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            stderr.contains("layout cannot state 1 axiom(s)")
                && stderr.contains("SameIndividual(Annotation(Annotation(rdfs:comment \"inner\") rdfs:comment \"c\")"),
            "{ext}: {stderr}"
        );
        let text = std::fs::read(&out).unwrap();
        let store = Store::new().unwrap();
        store.load_from_slice(RdfParser::from_format(format), &text).unwrap();
        let whole = SparqlEvaluator::new()
            .parse_query(
                "PREFIX owl: <http://www.w3.org/2002/07/owl#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
                 PREFIX : <http://example.org/a#> \
                 ASK { ?x owl:sameAs ?y ; :p ?y . ?y :p ?x . FILTER(isBlank(?x) && isBlank(?y)) \
                 ?a a owl:Axiom ; owl:annotatedSource ?x ; owl:annotatedProperty owl:sameAs ; \
                 owl:annotatedTarget ?y ; rdfs:comment \"c\" . \
                 ?r a owl:Annotation ; owl:annotatedSource ?a ; owl:annotatedProperty rdfs:comment ; \
                 owl:annotatedTarget \"c\" ; rdfs:comment \"inner\" . :A rdfs:subClassOf :B }",
            )
            .unwrap()
            .on_store(&store)
            .execute()
            .unwrap();
        assert!(matches!(whole, QueryResults::Boolean(true)), "{ext}: {}", String::from_utf8_lossy(&text));
        let _ = std::fs::remove_file(&out);
    }
    let _ = std::fs::remove_file(&src);
}

/// An annotated assertion on an inverse property that names an anonymous
/// individual is written where ROBOT 1.9.11 writes the statement it makes of
/// the named property, the other way round, which keeps none of its
/// annotations; owlmake writes that statement's reification around the
/// layout, each anonymous individual it names named by id where ROBOT nests
/// it. For an anonymous subject, an anonymous object, which ROBOT writes
/// nowhere and owlmake writes as a block of its own, and both, in RDF/XML and
/// in Turtle; the document reads back whole.
#[test]
fn annotated_inverse_assertions_keep_their_annotations_around_the_layout() {
    let k = "<rdf:type rdf:resource=\"http://example.org/inverse-annotated.owl#K\"/>";
    let nested_a = format!(
        "        <p>\n            <rdf:Description>\n                {k}\n            </rdf:Description>\n        </p>\n"
    );
    let root_z = format!("    <rdf:Description>\n{nested_a}    </rdf:Description>\n");
    assert_written_around_the_layout(
        "inverse-annotated",
        "inverse-annotated:",
        "PREFIX owl: <http://www.w3.org/2002/07/owl#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
         PREFIX : <http://example.org/inverse-annotated.owl#> \
         ASK { :b :p ?a . ?a a :K . \
         ?r1 owl:annotatedSource :b ; owl:annotatedProperty :p ; owl:annotatedTarget ?a ; rdfs:comment \"one\" . \
         ?x :p :s ; a :K . \
         ?r2 owl:annotatedSource ?x ; owl:annotatedProperty :p ; owl:annotatedTarget :s ; rdfs:comment \"two\" . \
         ?z :p ?y . ?y a :K . \
         ?r3 owl:annotatedSource ?z ; owl:annotatedProperty :p ; owl:annotatedTarget ?y ; rdfs:comment \"three\" }",
        &[
            ("owl", nested_a.as_str(), "        <p rdf:nodeID=\"genid1\"/>\n"),
            (
                "owl",
                root_z.as_str(),
                "    <rdf:Description rdf:nodeID=\"genid4\">\n        <p rdf:nodeID=\"genid3\"/>\n    </rdf:Description>\n",
            ),
            ("ttl", "   :p [ rdf:type :K\n      ] .\n", "   :p _:genid1 .\n"),
            ("ttl", "[ :p [ rdf:type :K\n     ]\n] .\n", "_:genid4 :p _:genid3 .\n"),
        ],
    );
}

/// A document is read in the syntax its content is in, whatever the file is
/// called, and comment lines before its first statement do not hide it. ROBOT's
/// `asserted-equiv.owl` example is Manchester syntax, and is written as ROBOT
/// 1.9.11 writes it.
#[test]
fn a_manchester_document_named_owl_is_read_as_manchester() {
    assert_eq!(
        convert_fixture("manchester-document.owl", "manchester-document.rdf.owl", &[]),
        fixture_text("manchester-document.robot.owl")
    );
    assert_eq!(
        convert_fixture("manchester-document.owl", "manchester-document.ttl", &[]),
        fixture_text("manchester-document.robot.ttl")
    );
    let src = tmp("commented-manchester.owl");
    let out = tmp("commented-manchester.rdf.owl");
    std::fs::write(&src, format!("# A comment\n\n{}", fixture_text("manchester-document.owl"))).unwrap();
    let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("manchester-document.robot.owl"));
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&out);
}

/// A literal is held as it is made, whatever syntax states it:
/// `"x@en"^^rdf:PlainLiteral` is `"x"@en`, a language tag is lower-cased, and
/// an `xsd:boolean`, `xsd:float`, `xsd:double` or `xsd:integer` takes the form
/// its value prints as. OWL/XML keeps `rdf:PlainLiteral` text whole, and
/// Manchester syntax reads a bare number by its form. As ROBOT 1.9.11 reads
/// `literal-forms` in functional syntax, RDF/XML, OWL/XML, Manchester syntax,
/// OBO and Turtle.
#[test]
fn literals_are_held_as_robot_makes_them_from_every_syntax() {
    for ext in ["ofn", "rdf", "owx", "omn", "obo", "ttl"] {
        assert_eq!(
            convert_fixture(&format!("literal-forms.{ext}"), &format!("literal-forms-{ext}.ofn"), &[]),
            fixture_text(&format!("literal-forms.{ext}.robot.ofn")),
            "{ext}"
        );
    }
}

/// `annotate --language-annotation`/`--typed-annotation` and a template's `AT`
/// and `AL` columns make their literals as a document's are made. As ROBOT
/// 1.9.11 runs them over `literal-annotate` and `literal-template`.
#[test]
fn annotate_and_template_make_literals_as_robot_makes_them() {
    let out = tmp("literal-annotate.ofn");
    let run = bin()
        .args(["annotate", "-i"])
        .arg(robot_fixture("literal-annotate.ofn"))
        .args(["--language-annotation", "rdfs:comment", "X", "EN-GB"])
        .args(["--typed-annotation", "rdfs:comment", "1", "xsd:boolean"])
        .args(["--typed-annotation", "rdfs:comment", "2e3", "xsd:double"])
        .args(["--typed-annotation", "rdfs:comment", "+5", "xsd:integer"])
        .args(["--typed-annotation", "rdfs:comment", "y@FR", "rdf:PlainLiteral"])
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("literal-annotate.robot.ofn"));
    let _ = std::fs::remove_file(&out);

    let out = tmp("literal-template.ofn");
    let run = bin()
        .args(["template", "-i"])
        .arg(robot_fixture("literal-template.ofn"))
        .args(["--prefix", "ex: http://example.org/t#", "-t"])
        .arg(robot_fixture("literal-template.tsv"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("literal-template.robot.ofn"));
    let _ = std::fs::remove_file(&out);
}

/// `annotate --interpolate` replaces `%{ontology_iri}` and `%{version_iri}` in
/// each value with the IRIs the ontology has as the command reads it, before its
/// own `--ontology-iri` and `--version-iri`, and leaves any other `%{…}`, and a
/// placeholder whose IRI the ontology lacks, as written. As ROBOT 1.9.11 runs it
/// over `interpolate` and `interpolate-unversioned`.
#[test]
fn annotate_interpolates_the_ontology_iris_as_robot_does() {
    let out = tmp("interpolate.ofn");
    let run = bin()
        .args(["annotate", "-i"])
        .arg(robot_fixture("interpolate.ofn"))
        .args(["--interpolate", "true"])
        .args(["--annotation", "rdfs:comment", "v %{ontology_iri} %{version_iri} %{rdfs:label}"])
        .args(["--link-annotation", "rdfs:seeAlso", "%{version_iri}"])
        .args(["--language-annotation", "rdfs:comment", "%{ontology_iri}", "en"])
        .args(["--typed-annotation", "rdfs:comment", "%{version_iri}", "xsd:anyURI"])
        .args(["--ontology-iri", "http://example.org/new.owl"])
        .args(["--version-iri", "http://example.org/new/v2.owl"])
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("interpolate.robot.ofn"));

    let run = bin()
        .args(["annotate", "-i"])
        .arg(robot_fixture("interpolate-unversioned.ofn"))
        .args(["--interpolate", "true"])
        .args(["--annotation", "rdfs:comment", "v %{ontology_iri} %{version_iri}"])
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("interpolate-unversioned.robot.ofn"));
    let _ = std::fs::remove_file(&out);
}

/// `reason -r hermit` writes every subsumption the ontology entails, those that
/// follow through a property chain among them. In this one the chain is on a
/// sub-property of a property that has a declared inverse: a disease of the
/// eyelid, which is part of the head, is a disease of the head. The properties
/// carry EFO's IRIs, then another IRI for one of them: the answer does not
/// depend on how a property is named.
#[test]
fn reason_with_hermit_derives_through_a_chain_below_a_property_with_an_inverse() {
    let ontology = "Prefix(:=<http://x/>)
Prefix(obo:=<http://purl.obolibrary.org/obo/>)
Prefix(efo:=<http://www.ebi.ac.uk/efo/>)
Ontology(<http://x/chain.owl>
SubObjectPropertyOf(obo:RO_0004027 efo:EFO_0000784)
SubObjectPropertyOf(ObjectPropertyChain(obo:RO_0004027 obo:BFO_0000050) obo:RO_0004027)
InverseObjectProperties(efo:EFO_0000784 efo:EFO_0000785)
EquivalentClasses(:HeadDisorder ObjectSomeValuesFrom(efo:EFO_0000784 :Head))
SubClassOf(:Blepharitis ObjectSomeValuesFrom(obo:RO_0004027 :Eyelid))
SubClassOf(:Eyelid ObjectSomeValuesFrom(obo:BFO_0000050 :Head))
)
";
    let (src, out) = (tmp("hermit-chain.ofn"), tmp("hermit-chain-out.ofn"));
    for ontology in [ontology.to_string(), ontology.replace("efo:EFO_0000784", ":disease_location")] {
        std::fs::write(&src, &ontology).unwrap();
        let run =
            bin().args(["reason", "-r", "hermit", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let reasoned = std::fs::read_to_string(&out).unwrap();
        assert!(reasoned.contains("SubClassOf(<http://x/Blepharitis> <http://x/HeadDisorder>)"), "{reasoned}");
    }
    let _ = (std::fs::remove_file(&src), std::fs::remove_file(&out));
}

/// `reason --annotate-inferred-axioms true` asserts each inferred `SubClassOf`
/// annotated `is_inferred "true"`, in place of the same axiom asserted without
/// annotations, and refuses to annotate an inferred axiom of any other type. The
/// "true" is an `xsd:string`, which stands after an `xsd:boolean` among the copies of
/// an axiom, but it is the "true" an axiom has already (`reason-annotate-beside.ofn`).
/// `materialize` annotates nothing and removes nothing, and with
/// `--create-new-ontology true` writes its input as it was. As ROBOT 1.9.11 runs
/// both over `reason-annotate.ofn`, `reason-annotate-equivalent.ofn`,
/// `materialize-options.ofn` and `materialize-redundant.ofn`.
#[test]
fn reason_and_materialize_take_the_reason_options_as_robot_does() {
    let p = ["--term", "http://example.org/p"];
    let cases: &[(&str, &str, &[&str], &str)] = &[
        ("reason", "reason-annotate.ofn", &["--annotate-inferred-axioms", "true"], "reason-annotate.robot.ofn"),
        ("reason", "reason-annotate-beside.ofn", &["--annotate-inferred-axioms", "true"], "reason-annotate-beside.robot.ofn"),
        ("reason", "reason-annotate-beside.ofn", &["--annotate-inferred-axioms", "true"], "reason-annotate-beside.robot.owl"),
        ("materialize", "materialize-options.ofn", &["--annotate-inferred-axioms", "true"], "materialize-options.robot.ofn"),
        ("materialize", "materialize-options.ofn", &["--create-new-ontology", "true"], "materialize-options.new.robot.ofn"),
        (
            "materialize",
            "materialize-redundant.ofn",
            &["--remove-redundant-subclass-axioms", "true"],
            "materialize-redundant.robot.ofn",
        ),
    ];
    let out = tmp("reason-options.ofn");
    for (command, src, args, robot) in cases {
        let out = out.with_extension(robot.rsplit_once('.').unwrap().1);
        let mut run = bin();
        run.arg(command).arg("--input").arg(robot_fixture(src)).args(["--reasoner", "ELK"]).args(*args);
        if *command == "materialize" {
            run.args(p);
        }
        let run = run.arg("--output").arg(&out).output().unwrap();
        assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{robot}");
        let _ = std::fs::remove_file(&out);
    }
    let run = bin()
        .args(["reason", "--input"])
        .arg(robot_fixture("reason-annotate-equivalent.ofn"))
        .args(["--reasoner", "ELK", "--axiom-generators", "SubClass EquivalentClass"])
        .args(["--annotate-inferred-axioms", "true", "--output"])
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success() && stderr.contains("AXIOM TYPE ERROR"), "{stderr}");
    assert!(!out.exists());
}

/// `reason` filters its inferences as ROBOT 1.9.11 does. An inference an
/// import asserts is asserted in the root and written with it.
/// `--exclude-duplicate-axioms` drops an inference asserted as it stands, not
/// one asserted with annotations; under `--create-new-ontology`, which empties
/// the root of its axioms and its imports and keeps its IRI, version IRI and
/// annotations, only what the imports assert counts.
/// `--exclude-external-entities` keeps a class axiom one of whose classes the
/// root declares — none, once the root is emptied — and never drops a class
/// or property assertion. Over `reason-imports/root.ofn`,
/// `reason-external-entities.ofn`, `reason-external-assertions.ofn` and
/// `reason-annotated-duplicates.ofn`.
#[test]
fn reason_filters_its_inferences_as_robot_does() {
    let sc = ["--axiom-generators", "SubClass ClassAssertion"];
    let cases: Vec<(&str, Vec<&str>, &str)> = vec![
        ("reason-imports/root.ofn", vec![], "reason-imports/root.robot.ofn"),
        ("reason-imports/root.ofn", vec!["--exclude-duplicate-axioms", "true"], "reason-imports/root.dup.robot.ofn"),
        ("reason-imports/root.ofn", vec!["--create-new-ontology", "true"], "reason-imports/root.new.robot.ofn"),
        (
            "reason-imports/root.ofn",
            vec!["--create-new-ontology", "true", "--exclude-duplicate-axioms", "true"],
            "reason-imports/root.new-dup.robot.ofn",
        ),
        (
            "reason-imports/root.ofn",
            vec!["--create-new-ontology-with-annotations", "true"],
            "reason-imports/root.new-ann.robot.ofn",
        ),
        (
            "reason-imports/root.ofn",
            vec!["--create-new-ontology-with-annotations", "true", "--exclude-owl-thing", "true"],
            "reason-imports/root.new-ann-no-thing.robot.ofn",
        ),
        ("reason-imports/root.ofn", vec!["--exclude-external-entities", "true"], "reason-imports/root.external.robot.ofn"),
        (
            "reason-external-entities.ofn",
            vec!["--exclude-external-entities", "true"],
            "reason-external-entities.robot.ofn",
        ),
        (
            "reason-external-entities.ofn",
            vec!["--create-new-ontology", "true", "--exclude-external-entities", "true"],
            "reason-external-entities.new.robot.ofn",
        ),
        ("reason-annotated-duplicates.ofn", vec![], "reason-annotated-duplicates.robot.ofn"),
        (
            "reason-annotated-duplicates.ofn",
            vec!["--exclude-duplicate-axioms", "true"],
            "reason-annotated-duplicates.dup.robot.ofn",
        ),
    ];
    let out = tmp("reason-filters-out.ofn");
    let reason = |src: &str, args: &[&str]| {
        let _ = std::fs::remove_file(&out);
        let run = bin().args(["reason", "--input"]).arg(robot_fixture(src)).args(args).arg("--output").arg(&out).output().unwrap();
        assert!(run.status.success(), "{src} {args:?}: {}", String::from_utf8_lossy(&run.stderr));
        std::fs::read_to_string(&out).unwrap()
    };
    for (src, extra, robot) in &cases {
        let mut args = vec!["--reasoner", "elk"];
        args.extend(sc);
        args.extend(extra);
        assert_eq!(reason(src, &args), fixture_text(robot), "{robot}");
    }
    // The SubClass generator alone: a class the root uses without declaring it
    // is below `owl:Thing` in the emptied root too.
    assert_eq!(
        reason("reason-external-entities.ofn", &["--reasoner", "elk", "--create-new-ontology", "true"]),
        fixture_text("reason-external-entities.fresh.robot.ofn")
    );
    assert_eq!(
        reason(
            "reason-external-assertions.ofn",
            &["--reasoner", "hermit", "--axiom-generators", "PropertyAssertion", "--exclude-external-entities", "true"],
        ),
        fixture_text("reason-external-assertions.robot.ofn")
    );
}

/// `reason`'s `ClassAssertion` generator asserts each named individual of the
/// signature with its types as the named reasoner gives them: its direct
/// types, or with `--include-indirect` all of them, an individual with no
/// named type below `owl:Thing` being an instance of `owl:Thing` and the
/// classes equivalent to it, as ROBOT 1.9.11 asserts them over
/// `class-assertions.ofn` and `class-assertions-top.ofn`. whelk holds no
/// class or individual that is only declared, so where `owl:Thing ⊑
/// owl:Nothing` it finds `owl:Thing` alone unsatisfiable and the ontology
/// consistent; and an inferred class assertion is not annotated.
#[test]
fn reason_asserts_individual_types_as_robot_does() {
    let mut cases: Vec<(&str, Vec<&str>, String)> = Vec::new();
    for r in ["elk", "hermit", "jfact", "whelk", "emr", "structural"] {
        cases.push(("class-assertions.ofn", vec!["--reasoner", r], format!("class-assertions.{r}.robot.ofn")));
    }
    for r in ["elk", "whelk", "structural"] {
        cases.push((
            "class-assertions.ofn",
            vec!["--reasoner", r, "--include-indirect", "true"],
            format!("class-assertions.{r}.indirect.robot.ofn"),
        ));
    }
    cases.push((
        "class-assertions.ofn",
        vec!["--reasoner", "elk", "--exclude-owl-thing", "true"],
        "class-assertions.elk.no-thing.robot.ofn".to_string(),
    ));
    for r in ["elk", "hermit", "whelk", "structural"] {
        cases.push(("class-assertions-top.ofn", vec!["--reasoner", r], format!("class-assertions-top.{r}.robot.ofn")));
    }
    for r in ["elk", "whelk", "structural"] {
        cases.push((
            "class-assertions-top.ofn",
            vec!["--reasoner", r, "--include-indirect", "true"],
            format!("class-assertions-top.{r}.indirect.robot.ofn"),
        ));
    }
    let out = tmp("class-assertions-out.ofn");
    let reason = |src: &str, args: &[&str]| {
        let _ = std::fs::remove_file(&out);
        bin()
            .args(["reason", "--input"])
            .arg(robot_fixture(src))
            .args(["--axiom-generators", "ClassAssertion"])
            .args(args)
            .arg("--output")
            .arg(&out)
            .output()
            .unwrap()
    };
    for (src, args, robot) in &cases {
        let run = reason(src, args);
        assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{robot}");
    }

    let run = reason("class-assertions-unsatisfiable-thing.ofn", &["--reasoner", "whelk"]);
    let stdout = String::from_utf8_lossy(&run.stdout);
    let logged: Vec<&str> = stdout
        .lines()
        .filter_map(|l| l.split_once(" ERROR org.obolibrary.robot.ReasonerHelper - ").map(|(_, m)| m))
        .collect();
    assert_eq!(run.status.code(), Some(1), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        logged,
        ["There are 1 unsatisfiable classes in the ontology.", "    unsatisfiable: http://www.w3.org/2002/07/owl#Thing"]
    );

    let run = reason("class-assertions.ofn", &["--reasoner", "elk", "--annotate-inferred-axioms", "true"]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        !run.status.success()
            && stderr.contains(
                "AXIOM TYPE ERROR cannot annotate axioms of type: class uk.ac.manchester.cs.owl.owlapi.OWLClassAssertionAxiomImpl"
            ),
        "{stderr}"
    );
    assert!(!out.exists());
}

/// A SWRL rule is DL-safe under hermit: its variables bind named individuals
/// only. `A(?x) -> B(?x)` makes the named `:a` a `:B` without making `:A` a
/// subclass of `:B`, `p(?x, ?y) -> q(?y, ?x)` gives `:b` the `:q` edge to
/// `:a`, and a rule whose head is `owl:Nothing` leaves its body class
/// satisfiable: the ontology is inconsistent only where a named individual
/// meets its body. jfact applies no rule, so it never meets an individual
/// that only rules name: it types one `owl:Nothing`, and with
/// `--include-indirect` every class it holds. As ROBOT 1.9.11 reasons over
/// `swrl-rules.ofn`, `swrl-rules-undeclared.ofn`,
/// `swrl-rules-individuals.ofn`, `swrl-rules-unsatisfiable.ofn` and
/// `swrl-rule-nothing.ofn`.
#[test]
fn reason_applies_swrl_rules_as_robot_does() {
    let out = tmp("swrl-rules-out.ofn");
    let reason = |src: &str, args: &[&str]| {
        let _ = std::fs::remove_file(&out);
        bin()
            .args(["reason", "--input"])
            .arg(robot_fixture(src))
            .args(args)
            .arg("--output")
            .arg(&out)
            .output()
            .unwrap()
    };
    for r in ["hermit", "jfact"] {
        for (src, generators, indirect) in [
            ("swrl-rules", "SubClass ClassAssertion PropertyAssertion", false),
            ("swrl-rules-undeclared", "SubClass ClassAssertion", false),
            ("swrl-rules-individuals", "SubClass ClassAssertion", false),
            ("swrl-rules-individuals", "SubClass ClassAssertion", true),
        ] {
            let robot = format!("{src}.{r}{}.robot.ofn", if indirect { ".indirect" } else { "" });
            let indirect = if indirect { "true" } else { "false" };
            let args = ["--reasoner", r, "--axiom-generators", generators, "--include-indirect", indirect];
            let run = reason(&format!("{src}.ofn"), &args);
            assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(&robot), "{robot}");
        }
    }

    let generators = "SubClass ClassAssertion PropertyAssertion";
    let run = reason("swrl-rules-unsatisfiable.ofn", &["--reasoner", "hermit", "--axiom-generators", generators]);
    let stdout = String::from_utf8_lossy(&run.stdout);
    let logged: Vec<&str> = stdout
        .lines()
        .filter_map(|l| l.split_once(" ERROR org.obolibrary.robot.ReasonerHelper - ").map(|(_, m)| m))
        .collect();
    assert_eq!(run.status.code(), Some(1), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(logged, ["The ontology is inconsistent. TIP: use a tool like Protege to find explanations"]);
    assert!(!out.exists());
    let run = reason("swrl-rules-unsatisfiable.ofn", &["--reasoner", "jfact", "--axiom-generators", generators]);
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("swrl-rules-unsatisfiable.jfact.robot.ofn"));

    for r in ["hermit", "jfact"] {
        let run = reason("swrl-rule-nothing.ofn", &["--reasoner", r]);
        assert!(run.status.success(), "{r}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("swrl-rule-nothing.robot.ofn"), "{r}");
    }
}

/// The subclass generator reads the top node — `owl:Thing` and the classes
/// equivalent to it — as a node: a class with no parent outside it has every
/// class of it as a direct superclass (under whelk `owl:Thing` alone), a
/// class in it has none, and under the structural reasoner it holds what a
/// told cycle puts with `owl:Thing`. `SubClassOf(owl:Nothing owl:Nothing)` is
/// written whenever the closure names `owl:Nothing`, nested in an expression
/// or only declared; whelk, which reads no declaration, has
/// `SubClassOf(owl:Nothing owl:Thing)` for one only declared. Removing
/// redundant subclass axioms keeps the subclass axioms of `owl:Thing` and
/// `owl:Nothing`, removes `C ⊑ owl:Thing` where the top node does not hold
/// `C`'s direct superclasses, and under emr removes nothing. As ROBOT 1.9.11
/// reasons over each source, with each reasoner and option the reference
/// stands for.
#[test]
fn reason_writes_the_top_and_bottom_nodes_as_robot_does() {
    let out = tmp("reason-top-bottom-out.ofn");
    let six = &["elk", "emr", "hermit", "jfact", "whelk", "structural"][..];
    let five = &["elk", "hermit", "jfact", "whelk", "structural"][..];
    let el_dl = &["elk", "hermit", "jfact", "whelk"][..];
    let all_options = &["", "indirect", "nored"][..];
    // (source, options, reasoners, reference)
    let cases: &[(&str, &[&str], &[&str], &str)] = &[
        ("reason-top-node", &["", "indirect"], &["elk", "hermit"], "elk"),
        ("reason-top-node", &["nored"], &["elk", "hermit"], "elk.nored"),
        ("reason-top-node", &["", "indirect"], &["whelk"], "whelk"),
        ("reason-top-node", &["nored"], &["whelk"], "whelk.nored"),
        ("reason-top-node", &["", "nored"], &["structural"], "structural"),
        ("reason-top-node", &["indirect"], &["structural"], "structural.indirect"),
        ("reason-thing-subclass", all_options, &["elk", "emr", "hermit", "jfact"], "elk"),
        ("reason-thing-subclass", all_options, &["whelk"], "whelk"),
        ("reason-thing-subclass", all_options, &["structural"], "structural"),
        ("reason-redundant-thing", &["", "indirect"], el_dl, "elk"),
        ("reason-redundant-thing", all_options, &["emr", "structural"], "emr"),
        ("reason-redundant-thing", &["nored"], el_dl, "emr"),
        ("reason-redundant-thing", &["tautologies"], el_dl, "elk.tautologies"),
        ("reason-nothing-subclass", &[""], six, "elk"),
        ("reason-nothing-subclass", &["indirect"], el_dl, "elk"),
        ("reason-nothing-nested", all_options, five, "elk"),
        ("reason-nothing-declared", all_options, &["elk", "hermit", "jfact", "structural"], "elk"),
        ("reason-nothing-declared", all_options, &["whelk"], "whelk"),
        ("reason-nothing-declared", &["new"], &["elk", "hermit", "jfact", "structural"], "elk.new"),
        ("reason-nothing-declared", &["new"], &["whelk"], "whelk.new"),
    ];
    for &(src, options, reasoners, robot) in cases {
        let robot = format!("{src}.{robot}.robot.ofn");
        for &option in options {
            let args: &[&str] = match option {
                "" => &[],
                "indirect" => &["--include-indirect", "true"],
                "nored" => &["--remove-redundant-subclass-axioms", "false"],
                "new" => &["--create-new-ontology", "true"],
                "tautologies" => &["--exclude-tautologies", "structural"],
                _ => unreachable!(),
            };
            for &r in reasoners {
                let _ = std::fs::remove_file(&out);
                let run = bin()
                    .args(["reason", "--reasoner", r, "--input"])
                    .arg(robot_fixture(&format!("{src}.ofn")))
                    .args(args)
                    .arg("--output")
                    .arg(&out)
                    .output()
                    .unwrap();
                assert!(run.status.success(), "{src} {r} {option}: {}", String::from_utf8_lossy(&run.stderr));
                assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(&robot), "{src} {r} {option}");
            }
        }
    }
}

/// `reason --reasoner emr` asserts each class's inferred `p some C` superclasses
/// beside its named ones, over the object properties and classes the ontology
/// names: the direct ones — those over a property's equivalents among them — or
/// with `--include-indirect true` all of them, and those of `owl:Nothing` where
/// the ontology names it. A restriction several classes get is one node in
/// RDF/XML. The members of a class's own node are no superclass of it, whichever
/// reasoner is asked for the indirect ones. As ROBOT 1.9.11 reasons over both
/// sources, the same twice.
#[test]
fn reason_with_emr_asserts_the_restrictions_it_infers() {
    let text = |path: &std::path::Path| {
        // A banner names its entity in an order of its own.
        let text = std::fs::read_to_string(path).unwrap();
        text.lines().filter(|l| !l.trim_start().starts_with("<!--")).collect::<Vec<_>>().join("\n")
    };
    let reason = |source: &str, reasoner: &str, options: &[&str], reference: &str| {
        let out = tmp(reference);
        let run = bin()
            .args(["reason", "--reasoner", reasoner, "--input"])
            .arg(robot_fixture(&format!("{source}.ofn")))
            .args(options)
            .arg("--output")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{reference}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(text(&out), text(&robot_fixture(reference)), "{reference}");
        let _ = std::fs::remove_file(&out);
    };
    let indirect = ["--include-indirect", "true"];
    for source in ["reason-emr", "reason-emr-nothing"] {
        for format in ["ofn", "owl"] {
            reason(source, "emr", &[], &format!("{source}.plain.robot.{format}"));
            reason(source, "emr", &indirect, &format!("{source}.indirect.robot.{format}"));
        }
    }
    let kept = ["--include-indirect", "true", "--remove-redundant-subclass-axioms", "false"];
    reason("reason-emr", "elk", &kept, "reason-emr.elk-indirect.robot.ofn");
}

/// `explain --axiom` explains that two classes are equivalent or disjoint, and what holds
/// of class expressions, as ROBOT 1.9.11 does with each reasoner that `axioms.tsv` lists
/// for the axiom (`scripts/gen_explained_axioms_fixture.sh`). `elk` finds no equivalence,
/// and one the ontology does not entail has no explanation.
#[test]
fn an_axiom_about_two_classes_or_class_expressions_is_explained() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/explained-axioms");
    let axioms = std::fs::read_to_string(fixtures.join("axioms.tsv")).unwrap();
    let explained = |axiom: &str, reasoner: &str, out: &std::path::Path| {
        bin()
            .args(["explain", "--reasoner", reasoner, "--axiom", axiom, "--input"])
            .arg(fixtures.join("terms.ofn"))
            .arg("--explanation")
            .arg(out)
            .output()
            .unwrap()
    };
    for line in axioms.lines() {
        let [name, axiom, reasoners] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("{line}") };
        for reasoner in reasoners.split(' ') {
            let file = format!("{name}.{reasoner}.md");
            let out = tmp(&format!("explained-{file}"));
            let run = explained(axiom, reasoner, &out);
            assert!(run.status.success(), "{file}: {}", String::from_utf8_lossy(&run.stderr));
            let robot = std::fs::read_to_string(fixtures.join("robot").join(&file)).unwrap();
            assert_eq!(std::fs::read_to_string(&out).unwrap(), robot, "{file}: {axiom}");
        }
    }
    // An axiom about properties is refused by its kind, and one that names one class twice
    // by its text.
    for (axiom, said) in [
        ("part Domain: cell", "only an axiom between two classes is explained"),
        ("cell EquivalentTo cell", "cell EquivalentTo cell names one class"),
    ] {
        let run = explained(axiom, "hermit", &tmp("explained-refused.md"));
        assert!(!run.status.success(), "{axiom}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(said), "{axiom}: {stderr}");
    }
}

/// A union has the classes above it that every member of it is below, a member that is an
/// expression among them, and none of its own where no member has any. ROBOT 1.9.11 wrote
/// `whelk-unions/above.robot.ofn`, and refused `without-members.ofn` for the class
/// `without-members.robot.txt` names (`scripts/gen_whelk_unions_fixture.sh`).
#[test]
fn whelk_follows_the_expressions_among_the_members_of_a_union() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/whelk-unions");
    let recorded = |name: &str| std::fs::read_to_string(fixtures.join(name)).unwrap();
    let out = tmp("whelk-unions.ofn");
    let reason = |input: &str| {
        let mut reason = bin();
        reason.args(["reason", "--reasoner", "whelk", "--input"]).arg(fixtures.join(input)).arg("--output").arg(&out);
        reason.output().unwrap()
    };
    let run = reason("above.ofn");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), recorded("above.robot.ofn"));
    let run = reason("without-members.ofn");
    assert!(!run.status.success());
    let said = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    let named: Vec<&str> = said.lines().filter_map(|l| l.split(" unsatisfiable: ").nth(1)).map(str::trim).collect();
    assert_eq!(named.join("\n"), recorded("without-members.robot.txt").trim_end());
}

/// Of classes that are equivalent, whelk names the one it came to first: with four or
/// fewer superclasses the one a class is stated to be below, or `owl:Thing` where an
/// axiom names it, and with more the first in the order of its hash trie, `owl:Thing` or
/// not. Of a class's few subclasses it is the first of the concepts it goes through.
/// ROBOT 1.9.11 wrote `whelk-small-sets/robot`
/// (`scripts/gen_whelk_small_sets_fixture.sh`).
#[test]
fn whelk_names_the_class_of_a_clique_that_it_came_to_first() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/whelk-small-sets");
    let written = |command: &[&str], input: &str| {
        let out = tmp(&format!("whelk-small-sets-{input}"));
        let run = bin()
            .args(command)
            .args(["--reasoner", "whelk", "--input"])
            .arg(fixtures.join(input))
            .arg("--output")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{command:?} {input}: {}", String::from_utf8_lossy(&run.stderr));
        std::fs::read_to_string(&out).unwrap()
    };
    let robot = |name: &str| std::fs::read_to_string(fixtures.join("robot").join(name)).unwrap();
    for name in ["cliques", "thing", "thing-among-many"] {
        let input = format!("{name}.ofn");
        assert_eq!(written(&["reason"], &input), robot(&input), "{name}");
        let indirect = written(&["reason", "--include-indirect", "true"], &input);
        assert_eq!(indirect, robot(&format!("{name}.indirect.ofn")), "{name} --include-indirect");
    }
    let reduced = written(&["reduce", "--named-classes-only", "true"], "subclasses.ofn");
    assert_eq!(reduced, robot("subclasses.ofn"), "subclasses");
}

/// Under whelk a class's direct superclass is the member of an equivalence clique
/// its walk over the class's subsumers reaches first, and a data restriction holds
/// its own place in that walk: `:G27`, below `d some xsd:integer`, is below `:F28`
/// of the three classes equivalent to it. As ROBOT 1.9.11 reasons, the same twice.
#[test]
fn whelk_places_a_data_restriction_among_the_subsumers_as_robot_does() {
    let out = tmp("whelk-data-clique-out.ofn");
    let run = bin()
        .args(["reason", "--reasoner", "whelk", "--input"])
        .arg(robot_fixture("whelk-data-clique.ofn"))
        .arg("--output")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("whelk-data-clique.robot.ofn"));
    let _ = std::fs::remove_file(&out);
}

/// The `EquivalentClass` generator states each node of equivalent classes in one
/// axiom, `EquivalentClasses(:A :B :C)`, whichever reasoner found it, and the
/// classes equivalent to `owl:Thing` with it — but not under
/// `--exclude-duplicate-axioms true`, which leaves out every axiom naming
/// `owl:Thing` and every node the ontology states in one axiom of its own. Whelk
/// differs in the `SubClassOf` it removes. A class whose members are related to
/// themselves by a property lies in the property's range. As ROBOT 1.9.11 reasons
/// over each source, the same twice.
#[test]
fn reason_states_a_node_of_equivalent_classes_in_one_axiom() {
    let out = tmp("reason-equivalence-nodes-out.ofn");
    let reason = |source: &str, reasoner: &str, options: &[&str], robot: &str| {
        let run = bin()
            .args(["reason", "--reasoner", reasoner, "--input"])
            .arg(robot_fixture(source))
            .args(options)
            .arg("--output")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{source} {reasoner}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{source} {reasoner} {options:?}");
    };
    let equivalents = ["--axiom-generators", "EquivalentClass"];
    let new_ones = ["--axiom-generators", "EquivalentClass", "--exclude-duplicate-axioms", "true"];
    for (reasoner, robot) in [("elk", ""), ("hermit", ""), ("jfact", ""), ("whelk", ".whelk")] {
        let source = "reason-equivalence-nodes";
        reason(&format!("{source}.ofn"), reasoner, &equivalents, &format!("{source}{robot}.robot.ofn"));
        reason(&format!("{source}.ofn"), reasoner, &new_ones, &format!("{source}{robot}.duplicates.robot.ofn"));
        reason("reason-self-range.ofn", reasoner, &[], "reason-self-range.robot.ofn");
    }
    let _ = std::fs::remove_file(&out);
}

/// A statement of an RDF document that nothing is read from — an annotation of a
/// node the document says no more of, an `rdf:Statement` — is named on the
/// console, those of the document that was asked for and not those of its imports,
/// and fails it under `--strict`. The list is ROBOT 1.9.11's, line for line, the
/// same twice.
#[test]
fn a_statement_left_unread_is_named() {
    let out = tmp("rdf-unread-out.ofn");
    const MARK: &str = " ERROR org.obolibrary.robot.IOHelper - ";
    for source in ["rdf-unread", "rdf-nested-annotations"] {
        let convert = |options: &[&str]| {
            let source = robot_fixture(&format!("{source}.owl"));
            bin().args(["convert", "--input"]).arg(source).args(options).arg("--output").arg(&out).output().unwrap()
        };
        let run = convert(&[]);
        assert!(run.status.success(), "{source}: {}", String::from_utf8_lossy(&run.stderr));
        let said = String::from_utf8_lossy(&run.stdout).to_string();
        let list = said.split_once(MARK).map_or("", |(_, list)| list);
        assert_eq!(list, fixture_text(&format!("{source}.unread.txt")), "{source}");
        let strict = convert(&["--strict"]);
        assert!(!strict.status.success(), "{source} passed --strict");
        let why = String::from_utf8_lossy(&strict.stderr).to_string();
        assert!(why.contains("UNPARSED TRIPLES ERROR input ontology contains"), "{source}: {why}");
    }
    // An import's are its own.
    let importer = tmp("rdf-unread-importer.owl");
    let catalog = tmp("rdf-unread-catalog.xml");
    std::fs::write(
        &importer,
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\
         <owl:Ontology rdf:about=\"http://example.org/importer\">\
         <owl:imports rdf:resource=\"http://example.org/unread\"/></owl:Ontology></rdf:RDF>",
    )
    .unwrap();
    std::fs::write(
        &catalog,
        format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"http://example.org/unread\" uri=\"{}\"/></catalog>",
            robot_fixture("rdf-unread.owl").display()
        ),
    )
    .unwrap();
    let run = bin()
        .args(["merge", "--catalog"])
        .arg(&catalog)
        .arg("--input")
        .arg(&importer)
        .arg("--output")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert!(std::fs::read_to_string(&out).unwrap().contains("example.org/unread#A"), "the import is not merged");
    assert!(!String::from_utf8_lossy(&run.stdout).contains(MARK), "{}", String::from_utf8_lossy(&run.stdout));
    for file in [&out, &importer, &catalog] {
        let _ = std::fs::remove_file(file);
    }
}

/// No axiom relates two annotation properties as equivalent or disjoint, and no
/// class expression restricts one. A statement of the first kind is left unread and
/// named on the console; a cardinality restriction is a class of the reader's own
/// making, numbered on through the run and an import's before its importer's, and
/// its cardinality annotates the node. Between properties that are both object or
/// both data properties, whatever else they are, each is what it says. As ROBOT
/// 1.9.11 reads and writes the document in every syntax, reads its own RDF/XML of it
/// back, merges it into a document that imports it, and merges the two in one run;
/// the same twice.
#[test]
fn an_axiom_or_restriction_on_annotation_properties_is_read_as_robot_reads_it() {
    let name = "annotation-property-axioms";
    let source = format!("{name}.owl");
    for format in ["ofn", "owl", "ttl", "omn"] {
        let made = convert_fixture(&source, &format!("{name}.{format}"), &[]);
        assert_eq!(made, fixture_text(&format!("{name}.robot.{format}")), "{format}");
    }
    let reread = convert_fixture(&format!("{name}.robot.owl"), &format!("{name}.reread.ofn"), &[]);
    assert_eq!(reread, fixture_text(&format!("{name}.reread.robot.ofn")), "read back");

    let dir = tmp(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let importer = robot_fixture(&format!("{name}-importer.owl"));
    let source = robot_fixture(&source);
    let (catalog, out) = (dir.join("catalog-v001.xml"), dir.join("out.ofn"));
    std::fs::write(
        &catalog,
        format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"http://example.org/kinds\" uri=\"{}\"/></catalog>",
            source.display()
        ),
    )
    .unwrap();
    // Merge the importer, after the commands `before` it.
    let merge = |before: &[&std::ffi::OsStr], options: &[&str]| {
        let mut run = bin();
        run.args(before).args(["merge", "--catalog"]).arg(&catalog).arg("--input").arg(&importer);
        run.args(options).arg("--output").arg(&out).output().unwrap()
    };
    let run = merge(&[], &[]);
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        fixture_text(&format!("{name}-importer.merged.robot.ofn")),
        "merged with its import"
    );
    let run = merge(&["merge".as_ref(), "--input".as_ref(), source.as_ref()], &["--include-annotations", "true"]);
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(&format!("{name}.chain.robot.ofn")), "in one run");

    // What is named, and that `--strict` takes neither.
    let convert = |options: &[&str]| {
        bin().args(["convert", "--input"]).arg(&source).args(options).arg("--output").arg(&out).output().unwrap()
    };
    let run = convert(&[]);
    let said = String::from_utf8_lossy(&run.stdout).to_string();
    let (made, unread) = said.split_once(" ERROR org.obolibrary.robot.IOHelper - ").expect("nothing is named unread");
    assert_eq!(unread, fixture_text(&format!("{name}.unread.txt")));
    let classes = made.matches("Entity not properly recognized, missing triples in input?").count();
    assert_eq!(classes, 7, "{made}");
    assert!(!convert(&["--strict"]).status.success(), "--strict takes a restriction on an annotation property");

    // An annotation of such a statement goes with it, and nothing else does.
    let annotated = dir.join("annotated.ttl");
    for property in ["equivalentProperty", "propertyDisjointWith"] {
        std::fs::write(
            &annotated,
            format!(
                "@prefix : <http://example.org/kinds#> .\n\
                 @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                 @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                 <http://example.org/kinds> a owl:Ontology .\n\
                 :p a owl:AnnotationProperty ; rdfs:label \"p\" ; owl:{property} :q .\n\
                 :q a owl:AnnotationProperty .\n\
                 [ a owl:Axiom ; owl:annotatedSource :p ; owl:annotatedProperty owl:{property} ;\n\
                 owl:annotatedTarget :q ; rdfs:comment \"why\" ] .\n"
            ),
        )
        .unwrap();
        let run = bin().args(["convert", "--input"]).arg(&annotated).arg("--output").arg(&out).output().unwrap();
        assert!(run.status.success(), "{property}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        let axioms: Vec<&str> =
            written.lines().filter(|l| l.contains('(') && !l.starts_with(['#', 'P', 'O'])).collect();
        assert_eq!(
            axioms,
            [
                "Declaration(AnnotationProperty(:p))",
                "Declaration(AnnotationProperty(:q))",
                "AnnotationAssertion(rdfs:label :p \"p\")"
            ],
            "{property}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A restriction on an annotation property that also states something it is read by, an
/// intersection or a filler, is that expression, and a cardinality it states annotates
/// the node. As ROBOT 1.9.11 writes the document.
#[test]
fn a_cardinality_on_an_annotation_property_annotates_a_node_read_by_something_else() {
    for format in ["ofn", "owl"] {
        let made = convert_fixture("leftover-cardinality.owl", &format!("leftover-cardinality.{format}"), &[]);
        assert_eq!(made, fixture_text(&format!("leftover-cardinality.robot.{format}")), "{format}");
    }
}

/// What an RDF document types `rdfs:Class` is a class: it is declared, an annotation of
/// the type annotates the declaration, and a blank node of the type is a class
/// expression. As the value of an annotation it is an IRI like any other. As ROBOT
/// 1.9.11 writes the document.
#[test]
fn an_rdfs_class_is_declared_a_class() {
    for format in ["ofn", "owl"] {
        let made = convert_fixture("rdfs-class.owl", &format!("rdfs-class.{format}"), &[]);
        assert_eq!(made, fixture_text(&format!("rdfs-class.robot.{format}")), "{format}");
    }
}

/// `--strict` refuses a document that uses a name as something nothing declares it to be,
/// and names the statements: those ROBOT 1.9.11 names, in its words
/// (`scripts/gen_strict_kinds_fixture.sh`). A second ontology in the document is one that is
/// lost, and is refused too. A document that declares what it uses is read as it is without
/// the option, its restrictions and its annotated axioms with it, and so is one whose names
/// need no declaration where they stand.
#[test]
fn a_strict_reading_takes_no_kind_that_nothing_declares() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/strict-kinds");
    let convert = |name: &str, strict: Option<&str>| {
        let out = tmp(&format!("strict-kinds-{name}.ofn"));
        let _ = std::fs::remove_file(&out);
        let input = fixtures.join(format!("{name}.ttl"));
        let run = bin().args(strict).args(["convert", "-i"]).arg(input).arg("-o").arg(&out).output().unwrap();
        let made = std::fs::read_to_string(&out).ok();
        let _ = std::fs::remove_file(&out);
        assert_eq!(run.status.success(), made.is_some(), "{name}");
        (made, String::from_utf8_lossy(&run.stderr).into_owned())
    };
    for name in [
        "domain",
        "literal",
        "literal-of-object-property",
        "ontology-annotation",
        "superclass",
        "superclass-annotated",
        "rdfs-class",
        "disjoint",
        "inverse",
        "subproperty",
    ] {
        assert!(convert(name, None).0.is_some(), "{name}");
        let (made, said) = convert(name, Some("--strict"));
        assert!(made.is_none(), "{name} passed --strict");
        let robot = std::fs::read_to_string(fixtures.join(format!("robot/{name}.txt"))).unwrap();
        assert!(said.contains(robot.trim_end()), "{name}: {said}");
    }
    for (name, statement) in [
        ("two-ontologies", "<http://example.org/second> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type>"),
        ("negative-assertion", " <http://www.w3.org/2002/07/owl#assertionProperty> <http://example.org/p>."),
    ] {
        let (made, said) = convert(name, Some("--strict"));
        assert!(made.is_none(), "{name} passed --strict");
        assert!(said.contains("contains 1 triple(s)") && said.contains(statement), "{name}: {said}");
    }
    let (declared, said) = convert("declared", Some("--strict"));
    assert!(declared.is_some(), "{said}");
    assert_eq!(declared, convert("declared", None).0);
    let robot = std::fs::read_to_string(fixtures.join("robot/named-definition.ofn")).unwrap();
    assert_eq!(convert("named-definition", Some("--strict")).0, Some(robot));
}

/// A property that no statement gives a kind has the one its `rdfs:range` is of: a data
/// property where that is a data range, an object property where it is a class. Its
/// values are then data or individuals, and its sub-properties are of the same kind,
/// while an `owl:equivalentProperty` to one without a kind relates nothing. One declared
/// an annotation property stays one. As ROBOT 1.9.11 writes the document. Under
/// `--strict` its range says nothing of it, so the range is a statement that cannot be
/// read, and the document is refused.
#[test]
fn a_property_without_a_kind_has_that_of_its_range() {
    for format in ["ofn", "owl"] {
        let made = convert_fixture("property-kind-by-range.owl", &format!("kind-by-range.{format}"), &[]);
        assert_eq!(made, fixture_text(&format!("property-kind-by-range.robot.{format}")), "{format}");
    }
    let (input, output) = (tmp("kind-by-range-strict.ttl"), tmp("kind-by-range-strict.ofn"));
    let document = "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
        <http://example.org/date> rdfs:range rdfs:Literal .\n";
    std::fs::write(&input, document).unwrap();
    let read = |strict: Option<&str>| {
        let _ = std::fs::remove_file(&output);
        let run = bin().arg("convert").args(strict).arg("-i").arg(&input).arg("-o").arg(&output).output().unwrap();
        (run.status.success(), String::from_utf8_lossy(&run.stderr).into_owned(), std::fs::read_to_string(&output).ok())
    };
    let (done, _, made) = read(None);
    assert!(done);
    assert_eq!(made.unwrap().matches("Declaration(DataProperty(").count(), 1);
    let (done, said, made) = read(Some("--strict"));
    assert!(!done && made.is_none(), "{said}");
    let left = "UNPARSED TRIPLES ERROR input ontology contains 1 triple(s) that could not be parsed:\n - \
                <http://example.org/date> <http://www.w3.org/2000/01/rdf-schema#range> \
                <http://www.w3.org/2000/01/rdf-schema#Literal>.\n";
    assert!(said.contains(left), "{said}");
}

/// A blank node with an `owl:onProperty` is the restriction it describes, whether the
/// document types it a restriction, a class or a data range, and one that is an
/// intersection too is read as that. As ROBOT 1.9.11 writes the document.
#[test]
fn a_restriction_typed_as_a_class_is_a_restriction() {
    for format in ["ofn", "owl"] {
        let made = convert_fixture("restriction-typed-as-class.owl", &format!("restriction-as-class.{format}"), &[]);
        assert_eq!(made, fixture_text(&format!("restriction-typed-as-class.robot.{format}")), "{format}");
    }
}

/// What an anonymous individual is annotated by under OWL's own annotation properties is
/// annotated in turn by the document's axiom nodes, as an annotation under any other
/// property is: by several, one of them with an annotation of its own, and by one that
/// alone makes the statement. As ROBOT 1.9.11 writes the document.
#[test]
fn an_owl_annotation_of_an_anonymous_individual_keeps_its_annotations() {
    for format in ["ofn", "owl"] {
        let made = convert_fixture("annotated-owl-annotations.owl", &format!("annotated-owl.{format}"), &[]);
        assert_eq!(made, fixture_text(&format!("annotated-owl-annotations.robot.{format}")), "{format}");
    }
}

/// An ontology whose document says more of its IRI, or of its node, is an entity beside
/// its header: an individual of the classes it is typed with, by a statement or by an
/// axiom node alone, and the same as another. What annotates the ontology stays in the
/// header, with its annotations. As ROBOT 1.9.11 writes the documents, the one without
/// annotated axioms under `--strict` too.
#[test]
fn an_ontology_is_an_individual_of_the_classes_it_is_typed_with() {
    for format in ["ofn", "owl"] {
        for document in ["ontology-described.owl", "ontology-node-described.ttl"] {
            let (stem, _) = document.split_once('.').unwrap();
            let made = convert_fixture(document, &format!("{stem}.{format}"), &[]);
            assert_eq!(made, fixture_text(&format!("{stem}.robot.{format}")), "{document} {format}");
        }
    }
    let strict = convert_fixture("ontology-node-described.ttl", "ontology-node-strict.ofn", &["--strict"]);
    assert_eq!(strict, fixture_text("ontology-node-described.robot.ofn"));
}

/// A blank node that is a class expression, a data range, a property or a cell of a list,
/// and that also has a label, a class or an assertion of its own, is read as both: the
/// axiom it stands in is about the expression, and the rest is about an anonymous
/// individual, whose name an annotation that names the node has as its value. An axiom
/// node annotates the one or the other. As ROBOT 1.9.11 writes the document.
#[test]
fn an_expression_with_a_label_is_an_expression_and_an_individual() {
    for format in ["ofn", "owl"] {
        let made = convert_fixture("labelled-expressions.owl", &format!("labelled-expressions.{format}"), &[]);
        assert_eq!(made, fixture_text(&format!("labelled-expressions.robot.{format}")), "{format}");
    }
}

/// A header that follows a class expression with two definitions, of which one is read,
/// has its own annotations and no other statement of the document among them. As ROBOT
/// 1.9.11 writes the document.
#[test]
fn a_header_after_an_expression_with_two_definitions_keeps_its_annotations() {
    for format in ["ofn", "owl"] {
        let to = format!("two-definitions-before-the-header.{format}");
        let made = convert_fixture("two-definitions-before-the-header.ttl", &to, &[]);
        assert_eq!(made, fixture_text(&format!("two-definitions-before-the-header.robot.{format}")), "{format}");
    }
}

/// A property that a document also declares an individual, a class or a datatype is a
/// property in its own axioms, in its assertions and in a restriction whose filler does
/// not say its kind, whichever it is declared first, and a class or a datatype where one
/// stands. As ROBOT 1.9.11 writes the document.
#[test]
fn a_property_declared_as_something_else_too_keeps_its_kind() {
    for format in ["ofn", "owl"] {
        let to = format!("properties-that-are-more.{format}");
        let made = convert_fixture("properties-that-are-more.owl", &to, &[]);
        assert_eq!(made, fixture_text(&format!("properties-that-are-more.robot.{format}")), "{format}");
    }
}

/// A property at either end of an `owl:inverseOf`, that of an anonymous inverse too, is
/// an object property, whether nothing else says its kind or it is declared an
/// annotation property. As ROBOT 1.9.11 writes the document.
#[test]
fn a_property_with_an_inverse_is_an_object_property() {
    for format in ["ofn", "owl"] {
        let to = format!("properties-by-their-inverse.{format}");
        let made = convert_fixture("properties-by-their-inverse.owl", &to, &[]);
        assert_eq!(made, fixture_text(&format!("properties-by-their-inverse.robot.{format}")), "{format}");
    }
}

/// A property of the RDF or RDFS vocabulary that says nothing of what a node is, as
/// `rdf:value`, says of an anonymous individual what a property of the document's own
/// does: an annotation, or an assertion where it is declared an object or a data
/// property, and the individual keeps all else that is said of it. An IRI under one that
/// is no object property, and what annotates an axiom under one that is not declared, are
/// left unread. As ROBOT 1.9.11 writes the document.
#[test]
fn a_reserved_property_with_no_meaning_of_its_own_annotates_an_individual() {
    for format in ["ofn", "owl"] {
        let to = format!("individuals-by-reserved-properties.{format}");
        let made = convert_fixture("individuals-by-reserved-properties.owl", &to, &[]);
        assert_eq!(made, fixture_text(&format!("individuals-by-reserved-properties.robot.{format}")), "{format}");
    }
}

/// An entity is what the first declaration of it in the DOCTYPE says, with the entities
/// its text names in turn. What a comment or a processing instruction holds declares
/// none, and quotes and angle brackets in either, or in an entity's text, end no
/// declaration. As ROBOT 1.9.11 writes the documents.
#[test]
fn an_entity_in_a_comment_of_the_doctype_is_none() {
    for format in ["ofn", "owl"] {
        for stem in ["entities-in-comments", "doctype-with-markup-characters"] {
            let made = convert_fixture(&format!("{stem}.owl"), &format!("{stem}.{format}"), &[]);
            assert_eq!(made, fixture_text(&format!("{stem}.robot.{format}")), "{stem}.{format}");
        }
    }
}

/// A text of several lines is written as it is wherever it stands: its lines are not
/// the layout's to indent, nor to tell where an element begins or ends. As ROBOT 1.9.11
/// writes the document, and again from what it wrote.
#[test]
fn the_lines_of_a_text_are_written_as_they_are() {
    for (from, format) in [("", "owl"), ("", "ttl"), (".robot", "owl")] {
        let stem = format!("lines-of-a-nested-text{from}");
        let source = if from.is_empty() { "ofn" } else { "owl" };
        let made = convert_fixture(&format!("{stem}.{source}"), &format!("{stem}.made.{format}"), &[]);
        assert_eq!(made, fixture_text(&format!("{stem}.robot.{format}")), "{stem}.{format}");
    }
}

/// What a document says of its ontology under an object or a data property is said of
/// the individual the ontology's IRI names, or its node, with the annotations of the
/// statement. Under any other property, or where the value is no value of the property's
/// kind, it annotates the ontology. As ROBOT 1.9.11 writes the documents.
#[test]
fn an_ontology_has_values_of_object_and_data_properties() {
    for format in ["ofn", "owl"] {
        for stem in [
            "ontology-with-property-values",
            "ontology-with-annotated-property-values",
            "unnamed-ontology-with-property-values",
        ] {
            let made = convert_fixture(&format!("{stem}.ttl"), &format!("{stem}.{format}"), &[]);
            assert_eq!(made, fixture_text(&format!("{stem}.robot.{format}")), "{stem}.{format}");
        }
    }
}

/// A document that is not RDF leaves nothing unread, whatever the RDF document it
/// imports does: `--strict` takes it, and nothing is named.
#[test]
fn what_an_import_leaves_unread_is_not_its_importers() {
    let dir = tmp("unread-import");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let import = "http://example.org/unread";
    std::fs::write(
        dir.join("catalog-v001.xml"),
        format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"{import}\" uri=\"{}\"/></catalog>",
            robot_fixture("rdf-unread.owl").display()
        ),
    )
    .unwrap();
    for (name, text) in [
        ("root.ofn", format!("Ontology(<http://example.org/root>\nImport(<{import}>)\n)\n")),
        ("root.obo", format!("format-version: 1.2\nontology: root\nimport: {import}\n")),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
        let out = dir.join("out.ofn");
        let run = bin().args(["convert", "--strict", "-i"]).arg(dir.join(name)).arg("-o").arg(&out).output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
        assert!(run.status.success() && !said.contains("could not be parsed"), "{name}: {said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Turtle document whose IRIs hold characters no IRI may — `<…/a{b}>`,
/// `<…/x|y^z>` — is read with them as they are written. Its unlabelled nodes are
/// numbered with its anonymous individuals, and a string it does not type stays
/// untyped, which places it before a tagged one. As ROBOT 1.9.11 converts it, the
/// same twice. A document that is not Turtle otherwise is still refused.
#[test]
fn turtle_with_characters_no_iri_holds_is_read_as_written() {
    for format in ["ofn", "owl"] {
        let got = convert_fixture("turtle-iri-braces.ttl", &format!("turtle-iri-braces-out.{format}"), &[]);
        assert_eq!(got, fixture_text(&format!("turtle-iri-braces.robot.{format}")), "{format}");
    }
    let (source, out) = (tmp("turtle-iri-space.ttl"), tmp("turtle-iri-space-out.ofn"));
    std::fs::write(&source, "<http://x.org/a{b}> <http://x.org/p> <http://x.org/c d> .\n").unwrap();
    let run = bin().args(["convert", "--input"]).arg(&source).arg("--output").arg(&out).output().unwrap();
    assert!(!run.status.success());
    let why = String::from_utf8_lossy(&run.stderr).to_string();
    assert!(why.contains("Unexpected character U+7B at index 14"), "{why}");
    let _ = std::fs::remove_file(&source);
}

/// `materialize` asserts the direct superclasses its reasoner infers, the
/// restrictions over the ontology's object properties among them. The EL
/// reasoners infer nothing from a universal restriction or a functional
/// property, whelk does from a union, the DL reasoners from all three, and the
/// structural reasoner only what an equivalence or a superclass names. Every
/// class of a direct superclass's node is asserted, except under whelk, which
/// asserts the one its walk over the subsumers reaches first — a restriction
/// equivalent to a named class among them. A class gains superclasses only
/// where the ontology's own axioms define it. As ROBOT 1.9.11 materializes
/// `materialize-reasoners.ofn` with each reasoner.
#[test]
fn materialize_asserts_what_its_reasoner_infers() {
    let out = tmp("materialize-reasoners.ofn");
    for reasoner in ["elk", "hermit", "jfact", "whelk", "structural"] {
        let run = bin()
            .args(["materialize", "--input"])
            .arg(robot_fixture("materialize-reasoners.ofn"))
            .args(["--reasoner", reasoner, "--output"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{reasoner}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            fixture_text(&format!("materialize-reasoners.{reasoner}.robot.ofn")),
            "{reasoner}"
        );
    }
    let _ = std::fs::remove_file(&out);
}

/// The structural reasoner's parents of a class are the named classes and the
/// named conjuncts of an intersection that a `SubClassOf` it is the subclass
/// of, or an `EquivalentClasses` it is a member of, names. As ROBOT 1.9.11
/// reasons over `materialize-reasoners.ofn` with it.
#[test]
fn the_structural_reasoner_takes_named_conjuncts_as_parents() {
    let out = tmp("materialize-reasoners.reason-structural.ofn");
    let run = bin()
        .args(["reason", "--input"])
        .arg(robot_fixture("materialize-reasoners.ofn"))
        .args(["--reasoner", "structural", "--output"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        fixture_text("materialize-reasoners.reason-structural.robot.ofn")
    );
    let _ = std::fs::remove_file(&out);
}

/// Before anything is inferred, `reason` and `materialize` check the ontology:
/// an inconsistent ontology fails, then one with an unsatisfiable class, then
/// one with an unsatisfiable object property, each logged as errors first. A
/// property is unsatisfiable where its probe `P ⊑ ∃p.⊤` is (`reason` with `elk`
/// or `whelk`), where it is a told sub-property of `owl:bottomObjectProperty`
/// (`materialize` and `emr`, and `jfact`), or where the classified property
/// hierarchy puts it at the bottom (`hermit`); `structural` finds nothing.
/// `materialize` checks with `--create-new-ontology true` too, and has no `emr`.
/// As ROBOT 1.9.11 runs both, with every reasoner, over the `validate-*.ofn`
/// fixtures: `validate.robot.txt` holds each run's exit code and logged lines.
/// Where ROBOT answered differently on the same input, a `varies:` line says
/// how often each answer came, and the expected one is the most complete:
/// its ELK property hierarchy at times leaves out a property that reaches
/// `owl:bottomObjectProperty` through another one.
#[test]
fn reason_and_materialize_check_the_ontology_as_robot_does() {
    // A logged reasoner error's message, marked `\n` where the message itself
    // ends in a newline (an empty line follows it).
    fn logged(stdout: &str) -> Vec<String> {
        const MARK: &str = " ERROR org.obolibrary.robot.ReasonerHelper - ";
        let lines: Vec<&str> = stdout.split('\n').collect();
        let mut out = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            if let Some(at) = line.find(MARK) {
                let mut msg = line[at + MARK.len()..].to_string();
                if lines.get(i + 1) == Some(&"") && i + 2 < lines.len() {
                    msg.push_str("\\n");
                }
                out.push(msg);
            }
        }
        out
    }
    let expected = fixture_text("validate.robot.txt");
    let out = tmp("validate-out.ofn");
    let dump = tmp("validate-dump.ofn");
    let mut cases: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in expected.lines() {
        match line.strip_prefix("# ") {
            Some(header) => cases.push((header, Vec::new())),
            None => cases.last_mut().expect("a case header first").1.push(line),
        }
    }
    assert_eq!(cases.len(), 105);
    let mut differ = Vec::new();
    for (header, lines) in &cases {
        let (src, command) = header.split_once(" | ").unwrap();
        let exit: i32 = lines[0].strip_prefix("exit ").unwrap().parse().unwrap();
        let errors: Vec<&str> = lines[1..].iter().filter_map(|l| l.strip_prefix("error: ")).collect();
        let want: Vec<&str> = lines[1..]
            .iter()
            .filter(|l| !l.starts_with("error: ") && !l.starts_with("varies: "))
            .copied()
            .collect();
        let args: Vec<std::ffi::OsString> = command
            .split_whitespace()
            .map(|a| if a == "DUMP" { dump.clone().into_os_string() } else { a.into() })
            .collect();
        let run = bin().args(&args).arg("--input").arg(robot_fixture(src)).arg("--output").arg(&out).output().unwrap();
        let stdout = String::from_utf8_lossy(&run.stdout);
        let stderr = String::from_utf8_lossy(&run.stderr);
        let got = logged(&stdout);
        if run.status.code() != Some(exit)
            || got != want
            || errors.iter().any(|e| !stderr.contains(e))
        {
            differ.push(format!("{header}: exit {:?} (ROBOT {exit})\n  om:    {got:?}\n  ROBOT: {want:?}\n  {stderr}", run.status.code()));
        }
    }
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&dump);
    assert!(differ.is_empty(), "{} of {} differ:\n{}", differ.len(), cases.len(), differ.join("\n"));
}

/// Every reasoner counts each member of a disjointness or a difference once:
/// `DifferentIndividuals(:j :j)` says nothing, `DisjointClasses(:A :A :B)`
/// leaves an instance of `:A` consistent, and `DisjointUnion(:U :C :C)` makes
/// `:U` and `:C` equivalent without emptying `:C` (whelk reads no disjoint
/// union, and the structural reasoner no equivalence). As ROBOT 1.9.11
/// reasons over `repeated-operands` and `repeated-union`.
#[test]
fn every_reasoner_counts_a_repeated_member_once() {
    for r in ["elk", "hermit", "jfact", "whelk", "structural"] {
        let union = match r {
            "whelk" | "structural" => "repeated-union.ignored.robot.ofn",
            _ => "repeated-union.equivalent.robot.ofn",
        };
        for (src, expected) in [("repeated-operands", "repeated-operands.robot.ofn"), ("repeated-union", union)] {
            let out = tmp(&format!("{src}.{r}.ofn"));
            let run =
                bin().args(["reason", "-r", r, "-i"]).arg(robot_fixture(&format!("{src}.ofn"))).arg("-o").arg(&out).output().unwrap();
            assert!(run.status.success(), "{src} {r}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(expected), "{src} {r}");
            let _ = std::fs::remove_file(&out);
        }
    }
}

/// A class and an individual that share an IRI are two things to every
/// reasoner: the individual `:P` is a `:B`, which makes `:D ≡ {:P}` a `:B` and
/// leaves the class `:P` under `:E` alone; and the class `:P` being empty
/// leaves the ontology consistent, with `:P` its one unsatisfiable class. As
/// ROBOT 1.9.11 reasons over `el-punning` and `el-punning-unsat`.
#[test]
fn a_class_and_an_individual_sharing_an_iri_are_reasoned_apart() {
    for r in ["elk", "hermit", "jfact", "whelk"] {
        let out = tmp(&format!("el-punning.{r}.ofn"));
        let run = bin().args(["reason", "-r", r, "-i"]).arg(robot_fixture("el-punning.ofn")).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{r}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("el-punning.robot.ofn"), "{r}");
        let _ = std::fs::remove_file(&out);
    }
    for r in ["elk", "hermit", "whelk"] {
        let out = tmp(&format!("el-punning-unsat.{r}.ofn"));
        let run =
            bin().args(["reason", "-r", r, "-i"]).arg(robot_fixture("el-punning-unsat.ofn")).arg("-o").arg(&out).output().unwrap();
        let stdout = String::from_utf8_lossy(&run.stdout);
        let logged: Vec<&str> = stdout
            .lines()
            .filter_map(|l| l.split_once(" ERROR org.obolibrary.robot.ReasonerHelper - ").map(|(_, m)| m))
            .collect();
        assert_eq!(run.status.code(), Some(1), "{r}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            logged,
            [
                "There are 1 unsatisfiable classes in the ontology.",
                "    unsatisfiable: http://example.org/el-punning-unsat#P",
            ],
            "{r}"
        );
    }
}

/// An individual is no class to the EL reasoner: a class below a one-of —
/// `:A3 ⊑ {:s2}`, `:A4 ⊑ {:u3}`, `:A5 ⊑ {:v}` — takes no superclass its
/// individuals name, and the output declares no class for them. As ROBOT
/// 1.9.11 reasons with elk over `explain-individuals`, with and without
/// `--include-indirect`.
#[test]
fn elk_reads_no_individual_as_a_class() {
    let out = tmp("explain-individuals.reason-elk.ofn");
    for (args, robot) in [
        (&[][..], "explain-individuals.reason-elk.robot.ofn"),
        (&["--include-indirect", "true"][..], "explain-individuals.reason-elk.indirect.robot.ofn"),
    ] {
        let _ = std::fs::remove_file(&out);
        let run = bin()
            .args(["reason", "--reasoner", "elk", "--axiom-generators", "SubClass ClassAssertion", "--input"])
            .arg(robot_fixture("explain-individuals.ofn"))
            .args(args)
            .arg("--output")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{robot}");
    }
}

/// whelk reads `p value i` as `p some {i}`, a one-of as the union of its named
/// members, each a one-of alone, and `p max 0 C` as `not (p some C)`; it reads
/// no disjoint union. So `:A` falls under `:B`, `:D` and `:H` under `:C`, and
/// `:X` stays out of `:U`; and `:K` and `:C`, each with a `p` its maximum
/// forbids, are empty, where `:L`'s `p` has another filler. As ROBOT 1.9.11
/// reasons with whelk over `whelk-expressions` and `whelk-max-zero`.
#[test]
fn whelk_reads_class_expressions_as_it_does() {
    let out = tmp("whelk-expressions.ofn");
    let run = bin()
        .args(["reason", "-r", "whelk", "-i"])
        .arg(robot_fixture("whelk-expressions.ofn"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("whelk-expressions.whelk.robot.ofn"));
    let _ = std::fs::remove_file(&out);

    let out = tmp("whelk-max-zero.ofn");
    let run = bin()
        .args(["reason", "-r", "whelk", "-i"])
        .arg(robot_fixture("whelk-max-zero.ofn"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    let logged: Vec<&str> = stdout
        .lines()
        .filter_map(|l| l.split_once(" ERROR org.obolibrary.robot.ReasonerHelper - ").map(|(_, m)| m))
        .collect();
    assert_eq!(run.status.code(), Some(1), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        logged,
        [
            "There are 2 unsatisfiable classes in the ontology.",
            "    unsatisfiable: http://example.org/whelk-max-zero#K",
            "    unsatisfiable: http://example.org/whelk-max-zero#C",
        ]
    );
}

/// whelk reasons over named individuals: their property values through sub-,
/// equivalent and inverse properties, symmetry, transitivity, chains and
/// equality; equalities from `SameIndividual` and (inverse-)functional
/// properties; a difference as the disjointness of the nominals it names; and
/// the SWRL rules over class, object-property, same- and different-individual
/// atoms, each holding every individual it names whether it fires or not. A
/// negative assertion, an irreflexive, asymmetric or disjoint property, a
/// difference between equal individuals or a rule concluding `owl:Nothing`
/// makes the ontology inconsistent, and a class under two different
/// individuals is empty. A same- or different-individuals axiom pairing an
/// anonymous individual fails, as does a rule that fires with a head variable
/// its body does not bind. As ROBOT 1.9.11 reasons with whelk over each source,
/// with and without `--include-indirect`, and over each case written here.
#[test]
fn whelk_reasons_over_individuals_as_robot_does() {
    let out = tmp("whelk-individuals-out.ofn");
    let reason = |src: &std::path::Path, indirect: &str| {
        let _ = std::fs::remove_file(&out);
        bin()
            .args(["reason", "--reasoner", "whelk", "--axiom-generators", "SubClass ClassAssertion PropertyAssertion"])
            .args(["--include-indirect", indirect, "--input"])
            .arg(src)
            .arg("--output")
            .arg(&out)
            .output()
            .unwrap()
    };
    for src in [
        "whelk-individuals",
        "whelk-individuals-rules",
        "swrl-rules",
        "swrl-rules-undeclared",
        "swrl-rules-individuals",
        "swrl-rule-nothing",
    ] {
        for (indirect, robot) in [("false", format!("{src}.whelk.robot.ofn")), ("true", format!("{src}.whelk.indirect.robot.ofn"))] {
            let run = reason(&robot_fixture(&format!("{src}.ofn")), indirect);
            assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(&robot), "{robot}");
        }
    }

    let src = tmp("whelk-individuals-case.ofn");
    let run_case = |axioms: &str| {
        let text = format!(
            "Prefix(:=<http://example.org/w#>)\nPrefix(owl:=<http://www.w3.org/2002/07/owl#>)\nOntology(<http://example.org/w>\n{axioms}\n)\n"
        );
        std::fs::write(&src, text).unwrap();
        reason(&src, "false")
    };
    let logged = |run: &std::process::Output| -> Vec<String> {
        String::from_utf8_lossy(&run.stdout)
            .lines()
            .filter_map(|l| l.split_once(" ERROR org.obolibrary.robot.ReasonerHelper - ").map(|(_, m)| m.to_string()))
            .collect()
    };
    let x = "Variable(<urn:swrl:var#x>)";
    for (case, axioms) in [
        ("a negative assertion", "NegativeObjectPropertyAssertion(:p :a :b) ObjectPropertyAssertion(:p :a :b)".to_string()),
        ("a negative assertion on a super-property", "SubObjectPropertyOf(:p :r) NegativeObjectPropertyAssertion(:r :a :b) ObjectPropertyAssertion(:p :a :b)".to_string()),
        ("a negative assertion on an inverse", "InverseObjectProperties(:p :r) NegativeObjectPropertyAssertion(:r :b :a) ObjectPropertyAssertion(:p :a :b)".to_string()),
        ("a negative assertion on a chain", "SubObjectPropertyOf(ObjectPropertyChain(:p :r) :s) NegativeObjectPropertyAssertion(:s :a :c) ObjectPropertyAssertion(:p :a :b) ObjectPropertyAssertion(:r :b :c)".to_string()),
        ("an asymmetric property", "AsymmetricObjectProperty(:p) ObjectPropertyAssertion(:p :a :b) ObjectPropertyAssertion(:p :b :a)".to_string()),
        ("a symmetric asymmetric property", "AsymmetricObjectProperty(:p) SymmetricObjectProperty(:p) ObjectPropertyAssertion(:p :a :b)".to_string()),
        ("an irreflexive property", "IrreflexiveObjectProperty(:p) ObjectPropertyAssertion(:p :a :a)".to_string()),
        ("an irreflexive super-property", "IrreflexiveObjectProperty(:r) SubObjectPropertyOf(:p :r) ObjectPropertyAssertion(:p :a :a)".to_string()),
        ("an irreflexive property between equal individuals", "IrreflexiveObjectProperty(:p) SameIndividual(:a :b) ObjectPropertyAssertion(:p :a :b)".to_string()),
        ("disjoint properties", "DisjointObjectProperties(:p :q) ObjectPropertyAssertion(:p :a :b) ObjectPropertyAssertion(:q :a :b)".to_string()),
        ("a property disjoint with its super-property", "DisjointObjectProperties(:p :r) SubObjectPropertyOf(:r :p) ObjectPropertyAssertion(:r :a :b)".to_string()),
        ("a property disjoint with an inverse", "DisjointObjectProperties(ObjectInverseOf(:p) :r) ObjectPropertyAssertion(:p :a :b) ObjectPropertyAssertion(:r :b :a)".to_string()),
        ("different individuals made the same", "DifferentIndividuals(:a :c) ClassAssertion(:A :a) SameIndividual(:a :c)".to_string()),
        ("different values of a functional property", "FunctionalObjectProperty(:p) DifferentIndividuals(:b :c) ObjectPropertyAssertion(:p :a :b) ObjectPropertyAssertion(:p :a :c)".to_string()),
        ("a rule concluding owl:Nothing", format!("DLSafeRule(Body(ClassAtom(:A {x})) Head(ClassAtom(owl:Nothing {x}))) ClassAssertion(:A :a)")),
        ("a rule concluding an empty class", format!("SubClassOf(:B owl:Nothing) DLSafeRule(Body(ClassAtom(:A {x})) Head(ClassAtom(:B {x}))) ClassAssertion(:A :a)")),
    ] {
        let run = run_case(&axioms);
        assert_eq!(run.status.code(), Some(1), "{case}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(logged(&run), ["The ontology is inconsistent. TIP: use a tool like Protege to find explanations"], "{case}");
        assert!(!out.exists(), "{case}");
    }
    let run = run_case(
        "SubClassOf(:C ObjectOneOf(:a)) SubClassOf(:C ObjectOneOf(:b)) DifferentIndividuals(:a :b) ClassAssertion(:A :a) ClassAssertion(:A :b)",
    );
    assert_eq!(run.status.code(), Some(1), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(logged(&run), ["There are 1 unsatisfiable classes in the ontology.", "    unsatisfiable: http://example.org/w#C"]);
    for (case, axioms, error) in [
        (
            "a same-individuals axiom pairing an anonymous individual",
            "SameIndividual(:a _:x) ClassAssertion(:A :a)".to_string(),
            "an implementation is missing",
        ),
        (
            "a different-individuals axiom pairing an anonymous individual",
            "DifferentIndividuals(:a :b _:x) ClassAssertion(:A :a)".to_string(),
            "an implementation is missing",
        ),
        (
            "a rule that fires with an unbound head variable",
            format!("DLSafeRule(Body(ClassAtom(:A {x})) Head(ObjectPropertyAtom(:q {x} Variable(<urn:swrl:var#y>)))) ClassAssertion(:A :a)"),
            "key not found: Variable(urn:swrl:var#y)",
        ),
    ] {
        let run = run_case(&axioms);
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(1), "{case}: {stderr}");
        assert!(stderr.contains(error), "{case}: {stderr}");
        assert!(!out.exists(), "{case}");
    }
}

/// Under `--reasoner whelk` a universal restriction, a max-1 restriction and a
/// data some-values-from or has-value restriction are classes of their own,
/// one for each expression. `p only C` makes each value of `p` a named
/// individual in it has a `C`; `p max 1 C` makes its values that are `C`s
/// equal; an individual below another's nominal is that individual. As ROBOT
/// 1.9.11 reasons with whelk over `whelk-restrictions` and
/// `whelk-restrictions-rules` (107 probes merged); over
/// `whelk-restriction-order`, where which of two equivalent superclasses is a
/// class's direct one depends on where its restriction falls in the order
/// whelk visits subsumers in; and over each case below:
/// the inconsistencies and unsatisfiable classes these readings make, the
/// empty union whelk fails on where it reads one, and `owl:Thing` asserted a
/// subclass of itself under `--include-indirect` where no axiom whelk reads
/// names it.
#[test]
fn whelk_reads_restrictions_as_robot_does() {
    let out = tmp("whelk-restrictions-out.ofn");
    let reason = |src: &std::path::Path, indirect: &str| {
        let _ = std::fs::remove_file(&out);
        bin()
            .args(["reason", "--reasoner", "whelk", "--axiom-generators", "SubClass ClassAssertion PropertyAssertion"])
            .args(["--include-indirect", indirect, "--input"])
            .arg(src)
            .arg("--output")
            .arg(&out)
            .output()
            .unwrap()
    };
    for src in ["whelk-restrictions", "whelk-restrictions-rules", "whelk-restriction-order"] {
        for (indirect, robot) in [("false", format!("{src}.whelk.robot.ofn")), ("true", format!("{src}.whelk.indirect.robot.ofn"))] {
            let run = reason(&robot_fixture(&format!("{src}.ofn")), indirect);
            assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(&robot), "{robot}");
        }
    }

    let src = tmp("whelk-restrictions-case.ofn");
    let run_case = |axioms: &str, indirect: &str| {
        let text = format!(
            "Prefix(:=<http://example.org/w#>)\nPrefix(owl:=<http://www.w3.org/2002/07/owl#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nPrefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\nOntology(<http://example.org/w>\n{axioms}\n)\n"
        );
        std::fs::write(&src, text).unwrap();
        reason(&src, indirect)
    };
    let logged = |run: &std::process::Output| -> Vec<String> {
        String::from_utf8_lossy(&run.stdout)
            .lines()
            .filter_map(|l| l.split_once(" ERROR org.obolibrary.robot.ReasonerHelper - ").map(|(_, m)| m.to_string()))
            .collect()
    };
    let inconsistent = ["The ontology is inconsistent. TIP: use a tool like Protege to find explanations"];
    let unsatisfiable = |c: &str| ["There are 1 unsatisfiable classes in the ontology.".to_string(), format!("    unsatisfiable: http://example.org/w#{c}")];
    for (case, axioms, errors) in [
        ("a universal restriction to owl:Nothing", "ClassAssertion(ObjectAllValuesFrom(:r owl:Nothing) :a) ObjectPropertyAssertion(:r :a :b)", inconsistent.map(String::from).to_vec()),
        ("a universal restriction to an empty class", "SubClassOf(:A ObjectAllValuesFrom(:r :C)) SubClassOf(:C owl:Nothing) ClassAssertion(:A :a) ObjectPropertyAssertion(:r :a :b)", inconsistent.map(String::from).to_vec()),
        ("a universal restriction to a class disjoint with the value's", "DisjointClasses(:C :D) ClassAssertion(ObjectAllValuesFrom(:r :C) :a) ObjectPropertyAssertion(:r :a :b) ClassAssertion(:D :b)", inconsistent.map(String::from).to_vec()),
        ("a max-1 restriction over different values", "ClassAssertion(ObjectMaxCardinality(1 :r) :a) ObjectPropertyAssertion(:r :a :b) ObjectPropertyAssertion(:r :a :c) DifferentIndividuals(:b :c)", inconsistent.map(String::from).to_vec()),
        ("a max-1 restriction against a negative assertion", "ClassAssertion(ObjectMaxCardinality(1 :r) :a) ObjectPropertyAssertion(:r :a :b) ObjectPropertyAssertion(:r :a :c) NegativeObjectPropertyAssertion(:p :b :d) ObjectPropertyAssertion(:p :c :d)", inconsistent.map(String::from).to_vec()),
        ("a max-1 restriction against a complement", "ClassAssertion(ObjectMaxCardinality(1 :r) :a) ObjectPropertyAssertion(:r :a :b) ObjectPropertyAssertion(:r :a :c) ClassAssertion(:B :b) ClassAssertion(ObjectComplementOf(:B) :c)", inconsistent.map(String::from).to_vec()),
        ("a universal restriction to an empty class, with no value", "SubClassOf(:A ObjectAllValuesFrom(:r :C)) SubClassOf(:C owl:Nothing) SubClassOf(:A ObjectSomeValuesFrom(:r :D))", unsatisfiable("C").to_vec()),
        ("an empty data restriction", "SubClassOf(DataSomeValuesFrom(:dp xsd:integer) owl:Nothing) SubClassOf(:B DataSomeValuesFrom(:dp xsd:integer))", unsatisfiable("B").to_vec()),
        ("disjoint data restrictions", "DisjointClasses(DataSomeValuesFrom(:dp xsd:integer) DataHasValue(:dp \"5\"^^xsd:integer)) SubClassOf(:B DataSomeValuesFrom(:dp xsd:integer)) SubClassOf(:B DataHasValue(:dp \"5\"^^xsd:integer))", unsatisfiable("B").to_vec()),
        ("a data restriction and its complement", "SubClassOf(:B ObjectComplementOf(DataSomeValuesFrom(:dp xsd:integer))) SubClassOf(:B DataSomeValuesFrom(:dp xsd:integer))", unsatisfiable("B").to_vec()),
    ] {
        let run = run_case(axioms, "false");
        assert_eq!(run.status.code(), Some(1), "{case}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(logged(&run), errors, "{case}");
        assert!(!out.exists(), "{case}");
    }

    let ttl = tmp("whelk-restrictions-case.ttl");
    let empty = "[ rdf:type owl:Class ; owl:unionOf () ]";
    for (case, statements, fails) in [
        ("in a class assertion", format!(":a rdf:type owl:NamedIndividual , {empty} ."), true),
        ("as a subclass", format!(":A rdf:type owl:Class . {empty} rdfs:subClassOf :A ."), true),
        ("in a domain", format!(":r rdf:type owl:ObjectProperty ; rdfs:domain {empty} ."), true),
        ("in an equivalence", format!(":A rdf:type owl:Class ; owl:equivalentClass {empty} ."), true),
        ("in an intersection in a superclass", format!(":A rdf:type owl:Class ; rdfs:subClassOf [ rdf:type owl:Class ; owl:intersectionOf ( :B {empty} ) ] . :B rdf:type owl:Class ."), true),
        ("in a range", format!(":r rdf:type owl:ObjectProperty ; rdfs:range {empty} ."), false),
        ("in a disjoint union", format!(":A rdf:type owl:Class ; owl:disjointUnionOf ( {empty} :B ) . :B rdf:type owl:Class ."), false),
        (
            "below a subclass whelk does not read",
            format!(":r rdf:type owl:ObjectProperty . [ rdf:type owl:Restriction ; owl:onProperty :r ; owl:minCardinality \"2\"^^xsd:nonNegativeInteger ] rdfs:subClassOf {empty} ."),
            false,
        ),
    ] {
        std::fs::write(
            &ttl,
            format!(
                "@prefix : <http://example.org/w#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n<http://example.org/w> rdf:type owl:Ontology .\n{statements}\n"
            ),
        )
        .unwrap();
        let run = reason(&ttl, "false");
        let stderr = String::from_utf8_lossy(&run.stderr);
        if fails {
            assert_eq!(run.status.code(), Some(1), "an empty union {case}: {stderr}");
            assert!(stderr.contains("empty.reduceLeft"), "an empty union {case}: {stderr}");
            assert!(!out.exists(), "an empty union {case}");
        } else {
            assert!(run.status.success(), "an empty union {case}: {stderr}");
        }
    }

    let x = "Variable(<urn:swrl:var#x>)";
    let declared = "Declaration(Class(owl:Thing))";
    for (case, axioms, edge) in [
        ("a max-2 restriction", "ClassAssertion(ObjectMaxCardinality(2 :r) :a)".to_string(), true),
        ("owl:Thing only declared", declared.to_string(), true),
        ("a min-1 restriction", "SubClassOf(:A ObjectMinCardinality(1 :p))".to_string(), true),
        ("a data restriction", format!("{declared} SubClassOf(:A DataSomeValuesFrom(:dp rdfs:Literal))"), true),
        ("a functional property", format!("{declared} FunctionalObjectProperty(:r)"), true),
        ("a difference", format!("{declared} DifferentIndividuals(:a :b)"), true),
        ("a max-1 restriction", "ClassAssertion(ObjectMaxCardinality(1 :r) :a)".to_string(), false),
        ("a universal restriction to owl:Thing", "ClassAssertion(ObjectAllValuesFrom(:r owl:Thing) :a)".to_string(), false),
        ("a range", format!("{declared} ObjectPropertyRange(:r :C)"), false),
        ("a rule", format!("{declared} DLSafeRule(Body(ClassAtom(:A {x})) Head(ClassAtom(:B {x})))"), false),
        ("a negative assertion", format!("{declared} NegativeObjectPropertyAssertion(:r :a :b)"), false),
        ("an irreflexive property", format!("{declared} IrreflexiveObjectProperty(:r)"), false),
        ("disjoint properties", format!("{declared} DisjointObjectProperties(:r :s)"), false),
        ("a disjointness of one property", format!("{declared} DisjointObjectProperties(:r :r)"), true),
    ] {
        let run = run_case(&axioms, "true");
        assert!(run.status.success(), "{case}: {}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        assert_eq!(text.contains("SubClassOf(owl:Thing owl:Thing)"), edge, "{case}: {text}");
    }
    let run = run_case(declared, "false");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert!(!std::fs::read_to_string(&out).unwrap().contains("SubClassOf(owl:Thing owl:Thing)"));
}

/// A disjointness of one class is that class's disjointness from
/// `owl:Thing`, so the class is empty, and so is every class below it. Every
/// reasoner reports both, as ROBOT 1.9.11 logs them for
/// `one-class-disjointness`.
#[test]
fn a_disjointness_of_one_class_empties_it() {
    let out = tmp("one-class-disjointness.ofn");
    for r in ["elk", "hermit", "jfact", "whelk"] {
        let run = bin()
            .args(["reason", "-r", r, "-i"])
            .arg(robot_fixture("one-class-disjointness.ofn"))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&run.stdout);
        let logged: Vec<&str> = stdout
            .lines()
            .filter_map(|l| l.split_once(" ERROR org.obolibrary.robot.ReasonerHelper - ").map(|(_, m)| m))
            .collect();
        assert_eq!(run.status.code(), Some(1), "{r}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            logged,
            [
                "There are 2 unsatisfiable classes in the ontology.",
                "    unsatisfiable: http://example.org/one-class-disjointness#F",
                "    unsatisfiable: http://example.org/one-class-disjointness#E",
            ],
            "{r}"
        );
    }
}

/// HermiT's reasoner factory reads past a datatype outside the OWL 2 datatype
/// map, so `reason` and `reduce` do under `hermit` and `jfact`. Wrapped for
/// expression materialization HermiT refuses it, with its own message, where
/// JFact still reads past it. As ROBOT 1.9.11 runs them over
/// `unsupported-datatype`, whose `xsd:date` is both a literal and a data range.
#[test]
fn only_materialize_under_hermit_refuses_a_datatype_outside_the_owl_2_map() {
    let src = robot_fixture("unsupported-datatype.ofn");
    let refusal = "HermiT supports all and only the datatypes of the OWL 2 datatype map, see \n\
                   http://www.w3.org/TR/owl2-syntax/#Datatype_Maps. \n\
                   The datatype 'http://www.w3.org/2001/XMLSchema#date' is not part of the OWL 2 datatype map and \n\
                   no custom datatype definition is given; \n\
                   therefore, HermiT cannot handle this datatype.";
    for (command, r, expected) in [
        ("reason", "hermit", Some("unsupported-datatype.reason.robot.ofn")),
        ("reason", "jfact", Some("unsupported-datatype.reason.robot.ofn")),
        ("reduce", "hermit", Some("unsupported-datatype.robot.ofn")),
        ("reduce", "jfact", Some("unsupported-datatype.robot.ofn")),
        ("materialize", "jfact", Some("unsupported-datatype.robot.ofn")),
        ("materialize", "hermit", None),
    ] {
        let out = tmp(&format!("unsupported-datatype.{command}.{r}.ofn"));
        let run = bin().args([command, "-r", r, "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        match expected {
            Some(expected) => {
                assert!(run.status.success(), "{command} {r}: {stderr}");
                assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(expected), "{command} {r}");
            }
            None => {
                assert_eq!(run.status.code(), Some(1), "{command} {r}: {stderr}");
                assert!(stderr.contains(refusal), "{command} {r}: {stderr}");
            }
        }
        let _ = std::fs::remove_file(&out);
    }
}

/// A command writes its ontology with the prefixes its own `--add-prefix` adds,
/// also where it builds the ontology afresh. As ROBOT 1.9.11 runs `filter` over
/// `filter-own-add-prefix.ofn`.
#[test]
fn filter_writes_the_prefixes_its_own_options_add() {
    let out = tmp("filter-own-add-prefix.ofn");
    let run = bin()
        .args(["filter", "--input"])
        .arg(robot_fixture("filter-own-add-prefix.ofn"))
        .args(["--term", "http://example.org/A", "--add-prefix", "zz: http://zz.org/", "--output"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("filter-own-add-prefix.robot.ofn"));
    let _ = std::fs::remove_file(&out);
}

/// A graph has a node for what the ontology declares, and none for a property it
/// only uses: an object, data or annotation property used without a declaration,
/// or a relation and a `property_value:` predicate an OBO document names without
/// a frame of their own. Read back from the RDF/XML it writes, which types every
/// property it uses, the same ontology has a node for each. As ROBOT 1.9.11
/// converts `obographs-undeclared.ofn`, directly and through RDF/XML, and
/// `obographs-relation.obo`.
#[test]
fn a_graph_has_a_node_for_a_property_only_where_the_ontology_declares_it() {
    assert_eq!(
        convert_fixture("obographs-undeclared.ofn", "obographs-undeclared.json", &[]),
        fixture_text("obographs-undeclared.robot.json")
    );
    assert_eq!(
        convert_fixture("obographs-relation.obo", "obographs-relation.json", &[]),
        fixture_text("obographs-relation.robot.json")
    );
    let owl = tmp("obographs-undeclared.owl");
    let json = tmp("obographs-undeclared-roundtrip.json");
    for (input, output) in [(robot_fixture("obographs-undeclared.ofn"), &owl), (owl.clone(), &json)] {
        let run = bin().args(["convert", "-i"]).arg(&input).arg("-o").arg(output).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    }
    assert_eq!(
        std::fs::read_to_string(&json).unwrap(),
        fixture_text("obographs-undeclared.roundtrip.robot.json")
    );
    let _ = std::fs::remove_file(&owl);
    let _ = std::fs::remove_file(&json);
}

/// `convert` of `src` to OBO Graphs JSON, as ROBOT 1.9.11 writes it under ODK
/// 1.6.1.
fn convert_to_json_as_robot(src: &std::path::Path, tag: &str) -> String {
    let path = tmp(&format!("{tag}.as-robot.json"));
    let run = bin()
        .args(["__emulate-robot-version=1.9.11", "__emulate-odk-version=1.6.1", "convert", "-i"])
        .arg(src)
        .arg("-o")
        .arg(&path)
        .output()
        .unwrap();
    assert!(run.status.success(), "{tag}: {}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    text
}

/// RDF/XML and Turtle state what an ontology says of its anonymous individuals as
/// ROBOT 1.9.11 states it. An assertion on an inverse property stands among a named
/// individual's others where its own axiom sorts, by the individual it is about
/// (`inverse`); a statement that the document has reified is not written again of an
/// individual already defined (`different`); an individual named by id is defined
/// where a statement names it, though it had a block of its own before
/// (`nested-value`); one related to itself has one block (`itself`); and the value
/// of annotations on two axioms is one node (`values`).
#[test]
fn anonymous_individuals_are_stated_where_robot_states_them() {
    let cases: Vec<(String, String)> = ["inverse", "different", "nested-value", "itself", "values"]
        .iter()
        .flat_map(|name| ["owl", "ttl"].map(|format| (format!("{name}.ofn"), format!("{name}.robot.{format}"))))
        .collect();
    let cases: Vec<(&str, &str, &str)> =
        cases.iter().map(|(input, expected)| ("convert", input.as_str(), expected.as_str())).collect();
    assert_fixture_writes("anonymous-individuals", &cases);
}

/// The namespace of a property that only an annotation of an annotation uses is
/// declared, as ROBOT 1.9.11 declares it.
#[test]
fn a_property_of_an_annotation_s_annotation_has_its_namespace_declared() {
    for format in ["owl", "ttl"] {
        assert_eq!(
            convert_fixture("nested-property.ofn", &format!("nested-property.{format}"), &[]),
            fixture_text(&format!("nested-property.robot.{format}"))
        );
    }
}

/// An ontology with no IRI whose annotation is annotated is written in sections, as
/// any other is, and its node has the id by which the annotation's annotation names
/// it, so that both are read back.
#[test]
fn an_ontology_with_no_iri_keeps_the_annotations_of_its_annotations() {
    let source = tmp("no-iri.ofn");
    let annotation = "Annotation(Annotation(rdfs:comment \"inner\") rdfs:comment \"c\")";
    std::fs::write(
        &source,
        format!(
            "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(\n{annotation}\n\
             Declaration(Class(<http://example.org/a#A>))\n)\n"
        ),
    )
    .unwrap();
    for format in ["owl", "ttl"] {
        let (written, back) = (tmp(&format!("no-iri.{format}")), tmp(&format!("no-iri.{format}.ofn")));
        for (from, to) in [(&source, &written), (&written, &back)] {
            let run = bin().args(["convert", "-i"]).arg(from).arg("-o").arg(to).output().unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        }
        let text = std::fs::read_to_string(&written).unwrap();
        assert!(text.contains("Classes") && text.contains("Generated by the OWL API"), "{text}");
        assert_eq!(text.matches("genid0").count(), 2, "{text}");
        let text = std::fs::read_to_string(&back).unwrap();
        assert!(text.contains(annotation), "{format}: {text}");
        let _ = std::fs::remove_file(&written);
        let _ = std::fs::remove_file(&back);
    }
    let _ = std::fs::remove_file(&source);
}

/// An OWL/XML document that holds a text that is no IRI is refused, as ROBOT 1.9.11
/// refuses it: `{` stands in no IRI. One with a no-break space, which RFC 3987 allows,
/// is read.
#[test]
fn an_owl_xml_document_holds_only_iris() {
    let convert = |attribute: &str| {
        let (source, out) = (tmp("iris.owx"), tmp("iris.ofn"));
        std::fs::write(
            &source,
            format!(
                "<?xml version=\"1.0\"?>\n<Ontology xmlns=\"http://www.w3.org/2002/07/owl#\" \
                 ontologyIRI=\"http://example.org/iris\">\n<Prefix name=\"e\" IRI=\"http://example.org/\"/>\n\
                 <Declaration><Class {attribute}/></Declaration>\n</Ontology>\n"
            ),
        )
        .unwrap();
        let run = bin().args(["convert", "-i"]).arg(&source).arg("-o").arg(&out).output().unwrap();
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_file(&out);
        (run.status.success(), String::from_utf8_lossy(&run.stderr).into_owned())
    };
    for attribute in ["IRI=\"http://example.org/{x}\"", "abbreviatedIRI=\"e:{x}\"", "IRI=\" http://example.org/x\""] {
        let (read, stderr) = convert(attribute);
        assert!(!read && stderr.contains("Illegal character in"), "{attribute}: {stderr}");
    }
    for attribute in ["IRI=\"http://example.org/x\u{a0}y\"", "abbreviatedIRI=\"e:x\""] {
        let (read, stderr) = convert(attribute);
        assert!(read, "{attribute}: {stderr}");
    }
}

/// The comment over an entity in functional syntax names it by the first label that
/// the loaded ontologies give it, each with what it imports in the order of their
/// IRIs: an import may name an entity before the ontology that imports it does. As
/// ROBOT 1.9.11 converts `closure.ofn`.
#[test]
fn an_import_s_label_may_name_an_entity_first() {
    assert_fixture_writes("banner-labels/closure", &[("convert", "closure.ofn", "closure.robot.ofn")]);
}

/// Of the labels several ontologies give a class, its comment in functional syntax has
/// that of the first in the order the ontologies are held in. This goes by when each was
/// opened, and so by the order a document names its imports in and by whether its syntax
/// says what the ontology is before it names them; and by how many are open. As ROBOT
/// 1.9.11 converts the first ontology of each graph
/// (`scripts/gen_opened_order_fixture.py`, which says how `graphs.txt` is read).
#[test]
fn a_class_is_named_by_the_first_label_of_the_ontologies_opened_together() {
    const BASE: &str = "http://example.org/";
    const CLASSES: usize = 20;
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/opened-order");
    let graphs = std::fs::read_to_string(fixtures.join("graphs.txt")).unwrap();
    let recorded = std::fs::read_to_string(fixtures.join("labels.robot.txt")).unwrap();
    assert_eq!(graphs.trim().split("\n\n").count(), recorded.lines().count());
    let numbers = |field: &str| -> Vec<usize> {
        field.split(',').filter(|n| *n != "-").map(|n| n.parse().unwrap()).collect()
    };
    let mut wrong = Vec::new();
    for (graph, recorded) in graphs.trim().split("\n\n").zip(recorded.lines()) {
        let (name, rows) = graph.split_once('\n').unwrap();
        let rows: Vec<Vec<&str>> = rows.lines().map(|row| row.split(' ').collect()).collect();
        let dir = tmp(&format!("opened-order-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut catalog = String::from("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n");
        for (i, row) in rows.iter().enumerate() {
            let [iri, syntax, version, imports, labelled] = row[..] else { panic!("{row:?}") };
            let (imports, labelled) = (numbers(imports), numbers(labelled));
            let classes: Vec<usize> = if i == 0 { (0..CLASSES).collect() } else { labelled.clone() };
            let imports = imports.iter().map(|&import| rows[import][0]);
            let mut text = match (syntax, version) {
                ("ofn", "-") => format!("Ontology(<{iri}>\n"),
                ("ofn", _) => format!("Ontology(<{iri}> <{version}>\n"),
                ("omn", "-") => format!("Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nOntology: <{iri}>\n"),
                ("omn", _) => {
                    format!("Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nOntology: <{iri}> <{version}>\n")
                }
                (_, "-") => format!("@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<{iri}> a owl:Ontology .\n"),
                (_, _) => format!(
                    "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<{iri}> a owl:Ontology ; owl:versionIRI <{version}> .\n"
                ),
            };
            for import in imports {
                text += &match syntax {
                    "ofn" => format!("Import(<{import}>)\n"),
                    "omn" => format!("Import: <{import}>\n"),
                    _ => format!("<{iri}> owl:imports <{import}> .\n"),
                };
            }
            if syntax == "omn" {
                text += "AnnotationProperty: rdfs:label\nAnnotationProperty: rdfs:comment\n";
            }
            for class in classes {
                text += &match syntax {
                    "ofn" => format!("Declaration(Class(<{BASE}C{class}>))\n"),
                    "omn" => format!("Class: <{BASE}C{class}>\n"),
                    _ => format!("<{BASE}C{class}> a owl:Class .\n"),
                };
                if i == 0 {
                    text += &match syntax {
                        "ofn" => format!(
                            "AnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#comment> <{BASE}C{class}> \"a class\")\n"
                        ),
                        "omn" => "  Annotations: rdfs:comment \"a class\"\n".to_string(),
                        _ => format!("<{BASE}C{class}> <http://www.w3.org/2000/01/rdf-schema#comment> \"a class\" .\n"),
                    };
                }
                if labelled.contains(&class) {
                    text += &match syntax {
                        "ofn" => format!(
                            "AnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#label> <{BASE}C{class}> \"{i}\")\n"
                        ),
                        "omn" => format!("  Annotations: rdfs:label \"{i}\"\n"),
                        _ => format!("<{BASE}C{class}> <http://www.w3.org/2000/01/rdf-schema#label> \"{i}\" .\n"),
                    };
                }
            }
            if syntax == "ofn" {
                text += ")\n";
            }
            std::fs::write(dir.join(format!("{i}.{syntax}")), text).unwrap();
            catalog += &format!("<uri name=\"{iri}\" uri=\"{i}.{syntax}\"/>\n");
        }
        std::fs::write(dir.join("catalog-v001.xml"), catalog + "</catalog>\n").unwrap();
        let run = bin()
            .args(["convert", "-i", &format!("0.{}", rows[0][1]), "-o", "out.ofn"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(dir.join("out.ofn")).unwrap();
        let headed = (0..CLASSES).map(|class| {
            let head = format!("# Class: <{BASE}C{class}> (");
            let label = text.lines().find_map(|line| line.strip_prefix(&head)?.strip_suffix(')'));
            label.filter(|label| label.bytes().all(|b| b.is_ascii_digit())).unwrap_or("-").to_string()
        });
        let headed = format!("{name} {}", headed.collect::<Vec<_>>().join(" "));
        if headed != recorded {
            wrong.push(format!("ROBOT: {recorded}\nom:    {headed}"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A graph keeps the last definition its axioms give a class. Two definitions of
/// one text, one a plain literal and the other an `xsd:string`, sort by the
/// order the ontology's set of axioms holds them in, which the hash of every
/// axiom decides: `definitions-twice.ofn` defines each of 46 classes twice, by
/// literals and annotations that differ in one way at a time. As ROBOT 1.9.11
/// converts it.
#[test]
fn a_graph_keeps_the_definition_that_sorts_last() {
    assert_eq!(
        convert_to_json_as_robot(&robot_fixture("definitions-twice.ofn"), "definitions-twice"),
        fixture_text("definitions-twice.robot.json")
    );
}

/// A graph is built from the ontology's axioms in their sorted order. A node
/// takes its place where an axiom first names it — a declaration, the named
/// subclass of `SubClassOf`, either side of a class assertion, the subject of a
/// property assertion or of an annotation assertion — and keeps the last type
/// and label any axiom gives it; edges stand in the order of their axioms, so
/// property assertions follow class assertions and order by subject. An
/// anonymous individual is a node of its own (`_:genid…`). An axiom's
/// annotations are the `meta` of its edge or equivalence — `owl:deprecated
/// true`, xrefs, subsets and synonym types, property values — and the property
/// values among an annotation assertion's annotations the `meta` of the value it
/// writes. Axioms that differ only in their annotations are each written. A
/// control character and a character outside the Basic Multilingual Plane are
/// escaped in upper-case hex. As ROBOT 1.9.11 writes `obographs-axioms.ofn`.
#[test]
fn a_graph_is_built_from_the_axioms_in_their_sorted_order() {
    assert_eq!(
        convert_to_json_as_robot(&robot_fixture("obographs-axioms.ofn"), "obographs-axioms"),
        fixture_text("obographs-axioms.robot.json")
    );
}

/// A document that imports is written as its own graph and one graph for each
/// ontology of its imports closure, in the order of their ontology ids' text:
/// the root `uberon/core.owl` follows the `uberon/components/mappings.owl` it
/// imports, and `mrg.owl` follows `merged-one/components/part.owl` and
/// `merged-one/imports/merged_import.owl`. As ROBOT 1.9.11 converts
/// `xref-twins/twin.obo` and the ODK 1.6.1 repository's `mrg-edit.obo`.
#[test]
fn a_graph_is_written_for_each_ontology_of_the_imports_closure() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for (src, expected) in [
        ("xref-twins/twin.obo", "obographs-closure-twin.robot.json"),
        ("odk-1.6.1-update/merged/after/src/ontology/mrg-edit.obo", "obographs-closure-mrg.robot.json"),
    ] {
        assert_eq!(convert_to_json_as_robot(&fixtures.join(src), expected), fixture_text(expected), "{src}");
    }
}

/// A node's subset and a synonym's type are the text of their value as an
/// object: a literal tagged or typed other than `xsd:string` its rendering, and
/// one held as an `xsd:string` — typed so, or untyped in a Turtle document — its
/// class name and hash, `uk.ac.manchester.cs.owl.owlapi.OWLLiteralImplString@…`.
/// A subset among an axiom's annotations is the literal's text. The expected
/// files are ROBOT 1.9.10's (ODK v1.6.1), each the same twice.
#[test]
fn a_string_literal_subset_or_synonym_type_is_written_as_robot_writes_it_in_json() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/json-from-owl");
    for src in ["string-literal-values.ofn", "string-literal-values.ttl"] {
        let path = tmp(&format!("{src}.json"));
        let run = bin()
            .args(["__emulate-robot-version=1.9.10", "__emulate-odk-version=1.6.1", "convert", "-i"])
            .arg(fixtures.join(src))
            .arg("-o")
            .arg(&path)
            .output()
            .unwrap();
        assert!(run.status.success(), "{src}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let expected = std::fs::read_to_string(fixtures.join(format!("{src}.robot.json"))).unwrap();
        for (got, want) in written.lines().zip(expected.lines()) {
            assert_eq!(got, want, "{src}");
        }
        assert_eq!(written, expected, "{src}");
    }
}

/// Where a property has several values they are written, and of several labels
/// or definitions one is kept, in the order of their datatypes, and a Turtle
/// document's untyped literals are `xsd:string`: after an `xsd:anyURI` and
/// before an `xsd:token`. So it is for the ontology's annotations, a node's and
/// an axiom's. The expected file is ROBOT 1.9.10's (ODK v1.6.1), the same twice.
#[test]
fn a_turtle_documents_untyped_literals_are_ordered_as_strings_in_json() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/json-from-owl");
    let path = tmp("untyped-literal-order.json");
    let run = bin()
        .args(["__emulate-robot-version=1.9.10", "__emulate-odk-version=1.6.1", "convert", "-i"])
        .arg(fixtures.join("untyped-literal-order.ttl"))
        .arg("-o")
        .arg(&path)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let written = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let expected = std::fs::read_to_string(fixtures.join("untyped-literal-order.ttl.robot.json")).unwrap();
    for (i, (got, want)) in written.lines().zip(expected.lines()).enumerate() {
        assert_eq!(got, want, "line {}", i + 1);
    }
    assert_eq!(written, expected);
}

/// What no graph can hold is refused, as ROBOT 1.9.11 fails to convert it: an
/// axiom annotated with an anonymous individual, an ontology annotation whose
/// value is one, and a domain or range of an inverse property.
#[test]
fn json_refuses_what_robot_refuses() {
    for (src, says) in [
        ("rdf-nested-anonymous.ofn", "is annotated with an anonymous individual"),
        ("obo-header-annotations.ofn", "annotates the ontology with an anonymous individual"),
        ("rdf-inverse-axioms.ofn", "states the domain of an inverse property"),
    ] {
        let out = tmp(&format!("{src}.refused.json"));
        let run = bin().args(["convert", "-i"]).arg(robot_fixture(src)).arg("-o").arg(&out).output().unwrap();
        assert!(!run.status.success(), "{src} was written");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains(says), "{src}: {err}");
        let _ = std::fs::remove_file(&out);
    }
}

/// `annotate`'s options do what ROBOT 1.9.11 does with them over
/// `annotate-options.ofn` and its siblings: `--annotation-file` merges a file's
/// axioms and ontology annotations; `--annotate-derived-from` annotates every
/// axiom without a `prov:wasDerivedFrom` with the version IRI, or the ontology
/// IRI where there is none; `--annotate-defined-by` asserts `rdfs:isDefinedBy`
/// of every entity of the signature outside the reserved vocabularies that has
/// none; and `--axiom-annotation`, three values at a time read in pairs,
/// replaces the annotations of every `SubClassOf`.
#[test]
fn annotate_options_do_what_robot_does() {
    let extra = robot_fixture("annotate-options-extra.ofn");
    let extra = extra.to_str().unwrap();
    let cases: &[(&str, &[&str], &str)] = &[
        ("annotate-options.ofn", &["--annotation-file", extra], "annotate-options.file.robot.ofn"),
        ("annotate-options.ofn", &["--annotate-derived-from", "true"], "annotate-options.derived.robot.ofn"),
        (
            "annotate-options-unversioned.ofn",
            &["--annotate-derived-from", "true"],
            "annotate-options-unversioned.derived.robot.ofn",
        ),
        ("annotate-options.ofn", &["--annotate-defined-by", "true"], "annotate-options.defined.robot.ofn"),
        (
            "annotate-options.ofn",
            &[
                "--annotation", "dc:creator", "me", "--annotation-file", extra,
                "--annotate-derived-from", "true", "--annotate-defined-by", "true",
            ],
            "annotate-options.all.robot.ofn",
        ),
        (
            "annotate-options-subclasses.ofn",
            &["--axiom-annotation", "rdfs:comment", "x", "rdfs:comment", "--axiom-annotation", "y", "dc:source", "s"],
            "annotate-options-subclasses.axiom.robot.ofn",
        ),
    ];
    let out = tmp("annotate-options.ofn");
    for (src, args, robot) in cases {
        let run = bin().args(["annotate", "-i"]).arg(robot_fixture(src)).args(*args).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{robot}");
    }
    let _ = std::fs::remove_file(&out);
}

/// `annotate` refuses what ROBOT 1.9.11 refuses: an `--axiom-annotation` of two
/// values, options that ask for nothing, an axiom annotation over an ontology
/// with an axiom other than `SubClassOf`, and axiom annotation values that do
/// not pair up.
#[test]
fn annotate_refuses_what_robot_refuses() {
    let cases: &[(&str, &[&str], &str)] = &[
        ("annotate-options.ofn", &["--axiom-annotation", "rdfs:comment", "x"], "--axiom-annotation"),
        ("annotate-options.ofn", &["--interpolate", "true"], "MISSING ANNOTATION ERROR"),
        (
            "annotate-options.ofn",
            &["--axiom-annotation", "rdfs:comment", "x", "rdfs:comment", "--axiom-annotation", "y", "dc:source", "s"],
            "AXIOM TYPE ERROR",
        ),
        (
            "annotate-options-subclasses.ofn",
            &["--axiom-annotation", "rdfs:comment", "x", "dc:source"],
            "ANNOTATION FORMAT ERROR",
        ),
    ];
    let out = tmp("annotate-refused.ofn");
    for (src, args, message) in cases {
        let _ = std::fs::remove_file(&out);
        let run = bin().args(["annotate", "-i"]).arg(robot_fixture(src)).args(*args).arg("-o").arg(&out).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && stderr.contains(message), "{args:?}: {stderr}");
        assert!(!out.exists(), "{args:?} wrote an ontology");
    }
}

/// What an ontology with no IRI states of itself annotates the ontology,
/// OWL's own annotation properties as much as any other, and is the ontology's
/// once `annotate` names it; what an anonymous individual states beside it stays
/// the individual's. As ROBOT 1.9.10 (ODK v1.6.1) writes `unnamed-ontology.owl`
/// and `unnamed-ontology.ttl`.
#[test]
fn an_unnamed_ontologys_annotations_are_its_own() {
    for syntax in ["owl", "ttl"] {
        let src = format!("unnamed-ontology.{syntax}");
        assert_eq!(
            convert_fixture(&src, &format!("unnamed-ontology-{syntax}.ofn"), &[]),
            fixture_text(&format!("{src}.robot.ofn")),
            "{src} converted"
        );
        let out = tmp(&format!("unnamed-ontology-{syntax}-named.owl"));
        let run = bin()
            .args(["annotate", "-i"])
            .arg(robot_fixture(&src))
            .args(["--ontology-iri", "http://example.org/named.owl", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{src}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            fixture_text("unnamed-ontology.annotate.robot.owl"),
            "{src} named"
        );
        let _ = std::fs::remove_file(&out);
    }
}

/// `unmerge` subtracts axioms alone: the ontology keeps its own annotations and
/// imports where the subtracted ontology states the same ones. As ROBOT 1.9.10
/// (ODK v1.6.1) subtracts `unmerge-header-part.ofn` from `unmerge-header.ofn`.
#[test]
fn unmerge_keeps_the_ontologys_own_annotations_and_imports() {
    let out = tmp("unmerge-header.ofn");
    let run = bin()
        .args(["unmerge", "--catalog"])
        .arg(robot_fixture("unmerge-header-catalog.xml"))
        .arg("-i")
        .arg(robot_fixture("unmerge-header.ofn"))
        .arg("-i")
        .arg(robot_fixture("unmerge-header-part.ofn"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("unmerge-header.robot.ofn"));
    let _ = std::fs::remove_file(&out);
}

/// `unmerge --inputs` removes the axioms of each file its pattern names, after those of
/// every `--input`. Where the command names no other ontology, the first of the files is
/// the one it works on, and an ontology with nothing to remove from it is written as it is.
/// As ROBOT 1.9.10 (ODK v1.6.1) runs the same lines.
#[test]
fn unmerge_removes_the_files_of_a_pattern() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plan-time/unmerge-inputs-pattern");
    let dir = tmp("unmerge-inputs");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("parts")).unwrap();
    std::fs::create_dir_all(dir.join("made")).unwrap();
    for (from, to) in [("a.ofn", "a.ofn"), ("b.ofn", "b.ofn"), ("parts/p2.ofn", "parts/p2.ofn"), ("a.ofn", "made/q1.ofn")] {
        std::fs::copy(fixture.join("tree").join(from), dir.join(to)).unwrap();
    }
    let written = |args: &[&str]| -> String {
        let run = bin().current_dir(&dir).args(args).args(["-o", "out.ofn"]).output().unwrap();
        assert!(run.status.success(), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
        std::fs::read_to_string(dir.join("out.ofn")).unwrap()
    };
    let parts = ["--inputs", "parts/p*.ofn"];
    for (line, robot) in [
        (vec!["unmerge", "-i", "a.ofn", parts[0], parts[1]], "out.ofn"),
        (vec!["unmerge", parts[0], parts[1], "-i", "a.ofn"], "out.ofn"),
        (vec!["merge", "-i", "a.ofn", "unmerge", "-i", "b.ofn", parts[0], parts[1]], "both.ofn"),
        (vec!["unmerge", "-i", "a.ofn", parts[0], parts[1], "-i", "b.ofn"], "both.ofn"),
        (vec!["unmerge", "--inputs", "made/*.ofn", "annotate", "--ontology-iri", "http://example.org/only.owl"], "only.ofn"),
    ] {
        assert_eq!(written(&line), std::fs::read_to_string(fixture.join("expect-gone").join(robot)).unwrap(), "{line:?}");
    }
    let whole = written(&["convert", "-i", "a.ofn"]);
    for line in [&["unmerge", "-i", "a.ofn"][..], &["unmerge", "-i", "a.ofn", "--inputs", "none/*.ofn"]] {
        assert_eq!(written(line), whole, "{line:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `merge` and `unmerge` read every `--input` before any `--input-iri`, in
/// whatever order the command line gives them, and a chain opens over what its
/// first command reads. As ROBOT 1.9.10 (ODK v1.6.1) runs the same lines over
/// `input-order-a.ofn`, given by its IRI, and `input-order-b.ofn`.
#[test]
fn an_input_file_is_read_before_an_input_iri() {
    let dir = tmp("input-order");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["input-order-a.ofn", "input-order-b.ofn", "input-order-catalog.xml"] {
        std::fs::copy(robot_fixture(name), dir.join(name)).unwrap();
    }
    let iri = "http://example.org/input-order/a.owl";
    let cases: &[(&[&str], &str)] = &[
        (&["merge", "-I", iri, "-i", "input-order-b.ofn"], "input-order.merge.robot.ofn"),
        (&["unmerge", "-I", iri, "-i", "input-order-b.ofn"], "input-order.unmerge.robot.ofn"),
        (&["merge", "-I", iri, "merge", "-i", "input-order-b.ofn"], "input-order.chain.robot.ofn"),
    ];
    for (line, robot) in cases {
        let run = bin()
            .current_dir(&dir)
            .args(["--catalog", "input-order-catalog.xml"])
            .args(*line)
            .args(["-o", "out.ofn"])
            .output()
            .unwrap();
        assert!(run.status.success(), "{line:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(dir.join("out.ofn")).unwrap(), fixture_text(robot), "{line:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `convert` given no `--output` is refused wherever it stands: alone, part
/// way through a chain, or ending one. The commands before it have run, and
/// those after it do not. As ROBOT 1.9.10 (ODK v1.6.1) refuses the same lines.
#[test]
fn a_convert_with_no_output_is_refused() {
    let src = robot_fixture("input-order-a.ofn");
    let src = src.to_str().unwrap();
    let (side, last) = (tmp("convert-refused-side.ofn"), tmp("convert-refused-last.ofn"));
    let (side, last) = (side.to_str().unwrap(), last.to_str().unwrap());
    let named = ["annotate", "--ontology-iri", "http://example.org/z.owl", "-o", last];
    let cases: &[(&[&str], &[&str])] = &[
        (&["convert", "-i", src], &[]),
        (&["convert", "-i", src, "-f", "obo"], &named),
        (&["merge", "-i", src, "-o", side, "convert"], &[]),
        (&["merge", "-i", src, "-o", side, "convert", "-f", "obo"], &named),
    ];
    for (line, rest) in cases {
        let _ = (std::fs::remove_file(side), std::fs::remove_file(last));
        let run = bin().args(*line).args(*rest).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            !run.status.success() && stderr.contains("OUTPUT ERROR an output file is required"),
            "{line:?} {rest:?}: {stderr}"
        );
        assert_eq!(std::path::Path::new(side).exists(), line.contains(&side), "{line:?}: the command before it");
        assert!(!std::path::Path::new(last).exists(), "{line:?} {rest:?}: the command after it ran");
    }
    let _ = std::fs::remove_file(side);
}

/// A template's `LABEL` and `A` cells make their text an `xsd:string` literal,
/// which sorts after a language-tagged literal of the same property whatever the
/// two say. As ROBOT 1.9.11 builds `text-literals.tsv`.
#[test]
fn a_template_makes_a_cells_text_an_xsd_string() {
    let out = tmp("text-literals.ofn");
    let run = bin()
        .args(["template", "--template"])
        .arg(robot_fixture("text-literals.tsv"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("text-literals.robot.ofn"));
    let _ = std::fs::remove_file(&out);
}

/// A CURIE a command is given is read with the command line's prefixes — the
/// built-in map and what `--prefix` and its kin bind — never with the ones the
/// document declares. As ROBOT 1.9.11 runs `annotate`, `filter`, `template` and
/// `export-prefixes` over `cli-curies.ofn`, whose `ex:` no command line binds.
#[test]
fn a_command_line_curie_is_read_with_the_command_lines_prefixes() {
    let input = robot_fixture("cli-curies.ofn");
    let out = tmp("cli-curies.ofn");
    let stderr = |o: &std::process::Output| String::from_utf8_lossy(&o.stderr).to_string();

    // `oboInOwl:`, `dc:` (dc/terms/) and `GO:` are the built-in map's.
    let run = bin()
        .args(["annotate", "-i"])
        .arg(&input)
        .args(["--annotation", "oboInOwl:date", "07:10:2026 03:41"])
        .args(["--annotation", "dc:title", "curies"])
        .args(["--link-annotation", "rdfs:seeAlso", "GO:0000001"])
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("cli-curies.annotate.robot.ofn"));

    // A prefix only the document binds, and one nothing binds, name nothing.
    for term in ["ex:foo", "foo:bar"] {
        let run = bin()
            .args(["annotate", "-i"])
            .arg(&input)
            .args(["--annotation", term, "x"])
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        let said = stderr(&run);
        let refusal = format!("INVALID IRI ERROR property \"{term}\" is not a valid CURIE or IRI");
        assert!(!run.status.success() && said.contains(&refusal), "{said}");
    }

    // A term that names nothing is no term at all, so `filter` keeps everything.
    let run = bin()
        .args(["filter", "-i"])
        .arg(&input)
        .args(["--term", "ex:A"])
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("cli-curies.filter.robot.ofn"));

    // A template cell that names nothing is refused.
    let table = tmp("cli-curies.tsv");
    std::fs::write(&table, "ID\tLabel\nID\tLABEL\nex:X\tx\n").unwrap();
    let run = bin()
        .args(["template", "-i"])
        .arg(&input)
        .arg("--template")
        .arg(&table)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let said = stderr(&run);
    assert!(!run.status.success() && said.contains("UNKNOWN ENTITY ERROR could not interpret 'ex:X'"), "{said}");

    // `export-prefixes` writes the context itself.
    let json = tmp("cli-curies.json");
    let run = bin()
        .args(["export-prefixes", "--prefix", "ex2: http://example.org/ex2#", "-o"])
        .arg(&json)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(std::fs::read_to_string(&json).unwrap(), fixture_text("export-prefixes.robot.json"));
    for f in [&out, &table, &json] {
        let _ = std::fs::remove_file(f);
    }
}

/// `remove` with no term that names an IRI selects the whole ontology: a bare
/// `remove`, a term nothing binds, an empty term file and a term file of such
/// terms each take every axiom, and with `--axioms annotation` every annotation
/// axiom; a term that names an IRI the ontology never mentions removes nothing.
/// As ROBOT 1.9.11 removes over `remove-terms.ofn` and `remove-complement.ofn`.
#[test]
fn remove_with_no_term_naming_an_iri_selects_the_whole_ontology() {
    let input = robot_fixture("remove-terms.ofn");
    let out = tmp("remove-terms.ofn");
    let empty = tmp("remove-terms-empty.txt");
    std::fs::write(&empty, "").unwrap();
    let unread = tmp("remove-terms-unread.txt");
    std::fs::write(&unread, "ex:A\n").unwrap();
    let (empty, unread) = (empty.to_str().unwrap(), unread.to_str().unwrap());
    for (args, fixture) in [
        (vec![], "remove-terms.all.robot.ofn"),
        (vec!["--term", "ex:A"], "remove-terms.all.robot.ofn"),
        (vec!["--term-file", empty], "remove-terms.all.robot.ofn"),
        (vec!["--term-file", unread], "remove-terms.all.robot.ofn"),
        (vec!["--term", "ex:A", "--axioms", "annotation"], "remove-terms.annotations.robot.ofn"),
        (vec!["--term", "http://example.org/none"], "remove-terms.none.robot.ofn"),
    ] {
        let run = bin().arg("remove").args(&args).arg("-i").arg(&input).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(fixture), "{args:?}");
    }
    // A complement of an entity type is taken over the entities the terms select,
    // so with none it removes nothing — whether no term names an IRI or the
    // ontology has none of them.
    let complement = robot_fixture("remove-complement.ofn");
    let absent = tmp("remove-complement-absent.txt");
    std::fs::write(&absent, "http://example.org/none\n").unwrap();
    let keep_p = tmp("remove-complement-p.txt");
    std::fs::write(&keep_p, "http://example.org/ex#p\n").unwrap();
    let (absent, keep_p) = (absent.to_str().unwrap(), keep_p.to_str().unwrap());
    for (file, kind, fixture) in [
        (empty, "object-properties", "remove-complement.none.robot.ofn"),
        (absent, "object-properties", "remove-complement.none.robot.ofn"),
        (empty, "annotation-properties", "remove-complement.none.robot.ofn"),
        (absent, "annotation-properties", "remove-complement.none.robot.ofn"),
        (keep_p, "object-properties", "remove-complement.keep-p.robot.ofn"),
    ] {
        let run = bin()
            .args(["remove", "--term-file", file, "--select", "complement", "--select", kind, "-i"])
            .arg(&complement)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{file} {kind}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(fixture), "{file} {kind}");
    }
    for f in [&out, std::path::Path::new(empty), std::path::Path::new(unread)] {
        let _ = std::fs::remove_file(f);
    }
    for f in [absent, keep_p] {
        let _ = std::fs::remove_file(f);
    }
}

/// `collapse` removes, pass after pass until none is left, every class that is
/// not `--precious`, has a named superclass other than `owl:Thing`, and is the
/// named superclass of at least one and fewer than `--threshold` (2 when not
/// given) subclasses — with every axiom naming it, its annotation assertions
/// included — and re-asserts the hierarchy among what is left from the input as
/// it was. The document keeps its header and binds `:` to its ontology IRI. A
/// threshold that is not an integer of at least 2 fails. As ROBOT 1.9.11
/// collapses `collapse-chain.ofn`, `collapse-precious.ofn`,
/// `collapse-anonymous.ofn` and `reason-annotate-equivalent.ofn`.
#[test]
fn collapse_removes_intermediate_classes_until_none_qualifies() {
    let ofn = tmp("collapse.ofn");
    let owl = tmp("collapse.owl");
    for (input, args, out, fixture) in [
        ("collapse-chain.ofn", vec![], &ofn, "collapse-chain.robot.ofn"),
        ("collapse-chain.ofn", vec![], &owl, "collapse-chain.robot.owl"),
        ("collapse-chain.ofn", vec!["--precious", "http://example.org/B"], &ofn, "collapse-chain.precious.robot.ofn"),
        ("collapse-precious.ofn", vec![], &ofn, "collapse-precious.robot.ofn"),
        ("collapse-precious.ofn", vec!["--threshold", "3"], &ofn, "collapse-precious.threshold-3.robot.ofn"),
        ("collapse-anonymous.ofn", vec![], &ofn, "collapse-anonymous.robot.ofn"),
        ("reason-annotate-equivalent.ofn", vec![], &ofn, "reason-annotate-equivalent.collapse.robot.ofn"),
    ] {
        let run = bin().arg("collapse").arg("-i").arg(robot_fixture(input)).args(&args).arg("-o").arg(out).output().unwrap();
        assert!(run.status.success(), "{input} {args:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(out).unwrap(), fixture_text(fixture), "{input} {args:?}");
    }
    for (threshold, refusal) in [
        ("1", "THRESHOLD VALUE ERROR threshold ('1') must be 2 or greater."),
        ("-3", "THRESHOLD VALUE ERROR threshold ('-3') must be 2 or greater."),
        ("x", "THRESHOLD ERROR threshold ('x') must be a valid integer."),
        ("2.5", "THRESHOLD ERROR threshold ('2.5') must be a valid integer."),
    ] {
        let run = bin()
            .args(["collapse", "-i"])
            .arg(robot_fixture("collapse-chain.ofn"))
            .args(["--threshold", threshold, "-o"])
            .arg(&ofn)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && said.contains(refusal), "{threshold}: {said}");
    }
    for f in [&ofn, &owl] {
        let _ = std::fs::remove_file(f);
    }
}

/// `remove`, `filter` and `collapse` re-assert the hierarchy among what they
/// keep: every kept class and property is walked up its asserted superclasses
/// and super-properties, stepping over removed ones. A re-link is asserted
/// without annotations, so an annotated edge gains a plain twin, and a walk that
/// comes back to where it started asserts `A ⊑ A`. An object property keeps an
/// inverse super-property whose property is kept, and past a removed object
/// property the walk leaves out the properties asserted equivalent to it. As
/// ROBOT 1.9.11 does over `span-gaps-*.ofn` and `reason-annotate-equivalent.ofn`.
#[test]
fn gap_spanning_reasserts_the_hierarchy_it_keeps() {
    let out = tmp("span-gaps.ofn");
    let terms = |names: &[&str]| -> Vec<String> {
        names.iter().flat_map(|n| ["--term".to_string(), format!("http://example.org/{n}")]).collect()
    };
    for (command, input, args, fixture) in [
        ("remove", "span-gaps-properties.ofn", terms(&["r", "v"]), "span-gaps-properties.remove-r-v.robot.ofn"),
        ("remove", "span-gaps-properties.ofn", terms(&["e", "y"]), "span-gaps-properties.remove-e-y.robot.ofn"),
        ("remove", "span-gaps-properties.ofn", terms(&["q"]), "span-gaps-properties.remove-q.robot.ofn"),
        ("filter", "span-gaps-properties.ofn", terms(&["q", "u", "s"]), "span-gaps-properties.filter-q-u-s.robot.ofn"),
        ("collapse", "span-gaps-twins.ofn", vec![], "span-gaps-twins.collapse.robot.ofn"),
        ("remove", "span-gaps-twins.ofn", terms(&["B"]), "span-gaps-twins.remove-B.robot.ofn"),
        ("remove", "span-gaps-loops.ofn", terms(&["q", "e", "y", "B"]), "span-gaps-loops.remove.robot.ofn"),
        ("filter", "reason-annotate-equivalent.ofn", terms(&["A", "C"]), "reason-annotate-equivalent.filter-A-C.robot.ofn"),
    ] {
        let run = bin().arg(command).arg("-i").arg(robot_fixture(input)).args(&args).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{command} {input} {args:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(fixture), "{command} {input} {args:?}");
    }
    let _ = std::fs::remove_file(&out);
}

/// `filter` and `remove` select as ROBOT does: from the entities the terms name
/// — none for an IRI that names entities of two kinds, unless punning is
/// allowed — or, with no term, from every object of the ontology, anonymous
/// class expressions and individuals among them. Each `--select` selector maps
/// the set it is given, so `classes` keeps the classes of it; an axiom is kept
/// or removed by its objects; `logical` leaves out every annotation axiom; an
/// untyped literal equals the `xsd:string` literal of its text; and a removed
/// individual is no gap in the hierarchy of the class its IRI also names. As
/// ROBOT 1.9.11 does over `select-objects.ofn`.
#[test]
fn filter_and_remove_select_objects_as_robot_does() {
    let out = tmp("select-objects.ofn");
    for (command, tag, args) in [
        ("filter", "classes", &["--select", "classes"][..]),
        ("filter", "C-classes", &["--term", "http://example.org/C", "--select", "classes"]),
        ("filter", "C-self-parents", &["--term", "http://example.org/C", "--select", "self parents"]),
        ("filter", "anonymous", &["--select", "anonymous"]),
        ("filter", "logical", &["--axioms", "logical"]),
        ("filter", "subclass", &["--axioms", "subclass"]),
        ("filter", "label-A", &["--select", "rdfs:label='A'"]),
        ("filter", "iri-pattern", &["--select", "<http://example.org/?>"]),
        ("filter", "A-punning", &["--term", "http://example.org/A", "--allow-punning", "true"]),
        ("filter", "individuals-untrimmed", &["--select", "individuals", "--trim", "false"]),
        ("remove", "individuals", &["--select", "individuals"]),
        ("remove", "classes", &["--select", "classes"]),
        ("remove", "C-equivalents-anonymous", &["--term", "http://example.org/C", "--select", "self equivalents anonymous"]),
        ("remove", "B-signature", &["--term", "http://example.org/B", "--signature", "true"]),
    ] {
        let run = bin()
            .arg(command)
            .arg("-i")
            .arg(robot_fixture("select-objects.ofn"))
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{command} {args:?}: {}", String::from_utf8_lossy(&run.stderr));
        let expected = fixture_text(&format!("select-objects.{command}-{tag}.robot.ofn"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{command} {args:?}");
    }
    let _ = std::fs::remove_file(&out);
}

/// `--drop-axiom-annotations` takes the annotations off the ontology's own
/// axioms as ROBOT 1.9.11 reads it: as often as it is given, `all` for every
/// one, a property for its own, `PROP=VALUE` and `PROP=~REGEX` for those with
/// that value or a value the regex finds, the last value for a property
/// winning, and after a `remove` that removes nothing. An import's axioms are
/// left alone, and a property that names no IRI is refused.
#[test]
fn drop_axiom_annotations_as_robot_reads_it() {
    let out = tmp("drop-annotations.ofn");
    let nothing = "http://example.org/d#Z";
    for (command, tag, args) in [
        ("remove", "r-nothing-all", &["--term", nothing, "-d", "all"][..]),
        ("remove", "r-two-props", &["--term", "http://example.org/d#C", "-d", "rdfs:comment", "-d", "oboInOwl:source"]),
        ("remove", "r-exact", &["--term", nothing, "-d", "rdfs:comment=foo"]),
        ("remove", "r-regex", &["--term", nothing, "-d", "rdfs:comment=~'^f'"]),
        ("remove", "r-iri-value", &["--term", nothing, "-d", "oboInOwl:source=http://example.org/src"]),
        ("remove", "r-last-wins", &["--term", nothing, "-d", "rdfs:comment=foo", "-d", "rdfs:comment"]),
        ("remove", "r-last-wins2", &["--term", nothing, "-d", "rdfs:comment", "-d", "rdfs:comment=foo"]),
        (
            "filter",
            "f-source",
            &["--term", "http://example.org/d#A", "--term", "http://example.org/d#B", "--select", "annotations", "-d", "oboInOwl:source"],
        ),
    ] {
        let run = bin()
            .arg(command)
            .arg("-i")
            .arg(robot_fixture("drop-annotations.ofn"))
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{command} {args:?}: {}", String::from_utf8_lossy(&run.stderr));
        let expected = fixture_text(&format!("drop-annotations.{tag}.robot.ofn"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{command} {args:?}");
    }
    // What the imports lend keeps its annotations and stays theirs.
    let run = bin()
        .args(["remove", "--catalog"])
        .arg(robot_fixture("drop-import-catalog.xml"))
        .arg("-i")
        .arg(robot_fixture("drop-import.ofn"))
        .args(["--term", "http://example.org/p#Z", "-d", "all", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("drop-import.all.robot.ofn"), "with an import");
    for value in ["true", "nope:x"] {
        let run = bin()
            .args(["remove", "-i"])
            .arg(robot_fixture("drop-annotations.ofn"))
            .args(["--term", nothing, "-d", value, "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(!run.status.success(), "-d {value} was not refused");
        assert!(
            String::from_utf8_lossy(&run.stderr)
                .contains(&format!("INVALID IRI ERROR drop-axiom-annotations \"{value}\" is not a valid CURIE or IRI")),
            "-d {value}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    let _ = std::fs::remove_file(&out);
}

/// reduce's switches are on for `true` or `yes` in any case and off for any
/// other value: one keeps a redundant subclass axiom that carries an
/// annotation, the other reduces only the axioms between named classes. As
/// ROBOT 1.9.11 reduces reduce-annotated.ofn with each of these.
#[test]
fn reduce_reads_its_switches_as_robot_does() {
    let out = tmp("reduce-annotated.ofn");
    for (tag, args) in [
        ("plain", &[][..]),
        ("plain", &["--preserve-annotated-axioms", "nope"]),
        ("preserve", &["--preserve-annotated-axioms", "yes"]),
        ("named", &["--named-classes-only", "Yes"]),
    ] {
        let run = bin()
            .args(["reduce", "-i"])
            .arg(robot_fixture("reduce-annotated.ofn"))
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
        let expected = fixture_text(&format!("reduce-annotated.{tag}.robot.ofn"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{args:?}");
    }
    let _ = std::fs::remove_file(&out);
}

/// reduce removes what its reasoner classifies as redundant. Over every class
/// expression, the reasoner sees the `SubClassOf` axioms and property
/// characteristics alone, so an asserted equivalence makes no subclass axiom
/// redundant, and one asserted superclass hides another above it even through
/// a class equivalent to the subclass. A union, a universal restriction or an
/// unsatisfiable superclass hides more under the reasoners that read them.
/// Between named classes only, an axiom is kept where its subclass's node
/// lies directly below its superclass's: under `whelk` one class stands for
/// each node, under `jfact` the walk from the top reaches only the bottom
/// node, and under `structural` every told parent is direct. As ROBOT 1.9.11
/// reduces `reduce-reasoners.ofn` with each reasoner.
#[test]
fn reduce_removes_what_its_reasoner_finds_redundant() {
    let out = tmp("reduce-reasoners.ofn");
    for reasoner in ["elk", "hermit", "jfact", "whelk", "structural"] {
        for (tag, args) in [("plain", &[][..]), ("named", &["--named-classes-only", "true"][..])] {
            let run = bin()
                .args(["reduce", "-i"])
                .arg(robot_fixture("reduce-reasoners.ofn"))
                .args(["--reasoner", reasoner])
                .args(args)
                .arg("-o")
                .arg(&out)
                .output()
                .unwrap();
            assert!(run.status.success(), "{reasoner} {tag}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(
                std::fs::read_to_string(&out).unwrap(),
                fixture_text(&format!("reduce-reasoners.{reasoner}.{tag}.robot.ofn")),
                "{reasoner} {tag}"
            );
        }
    }
    let _ = std::fs::remove_file(&out);
}

/// reduce removes only the root's own axioms, judged by the superclasses the
/// root asserts, over a classification of the whole import closure: an
/// imported superclass hides nothing, an imported subsumption hides an
/// asserted axiom above it. As ROBOT 1.9.11 reduces `reduce-imports.ofn`.
#[test]
fn reduce_judges_the_root_axioms_over_the_closure() {
    let out = tmp("reduce-imports.ofn");
    for (tag, args) in [("plain", &[][..]), ("named", &["--named-classes-only", "true"][..])] {
        let run = bin()
            .args(["reduce", "--catalog"])
            .arg(robot_fixture("reduce-imports-catalog.xml"))
            .arg("-i")
            .arg(robot_fixture("reduce-imports.ofn"))
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{tag}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            fixture_text(&format!("reduce-imports.{tag}.robot.ofn")),
            "{tag}"
        );
    }
    let _ = std::fs::remove_file(&out);
}

/// An inconsistent ontology loses nothing to reduce. Under `whelk` an
/// ontology is inconsistent only where an individual is unsatisfiable, so
/// `owl:Thing ⊑ owl:Nothing` alone is reduced: over every class expression as
/// any other, and between named classes from the top node's representative,
/// `owl:Nothing`, below which nothing lies. As ROBOT 1.9.11 reduces
/// `reduce-inconsistent.ofn`.
#[test]
fn an_inconsistent_ontology_loses_nothing_to_reduce() {
    let out = tmp("reduce-inconsistent.ofn");
    for reasoner in ["elk", "whelk"] {
        for (tag, args) in [("plain", &[][..]), ("named", &["--named-classes-only", "true"][..])] {
            let run = bin()
                .args(["reduce", "-i"])
                .arg(robot_fixture("reduce-inconsistent.ofn"))
                .args(["--reasoner", reasoner])
                .args(args)
                .arg("-o")
                .arg(&out)
                .output()
                .unwrap();
            assert!(run.status.success(), "{reasoner} {tag}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(
                std::fs::read_to_string(&out).unwrap(),
                fixture_text(&format!("reduce-inconsistent.{reasoner}.{tag}.robot.ofn")),
                "{reasoner} {tag}"
            );
        }
    }
    let _ = std::fs::remove_file(&out);
}

/// extract refuses what ROBOT 1.9.11 refuses: a MIREOT option with another
/// method, no term at all, a MIREOT with neither lower nor branch terms — which
/// `--term` is not — or with upper terms and no lower ones, and terms the
/// ontology does not name.
/// `--force`, `true` or `yes` in any case, extracts the module of terms the
/// ontology does not name, as ROBOT does.
#[test]
fn extract_refuses_and_forces_as_robot_does() {
    let out = tmp("extract-missing.ofn");
    let [a, b, c, z] = ["A", "B", "C", "Z"].map(|local| format!("http://example.org/s#{local}"));
    let refusals: [(Vec<&str>, &str); 7] = [
        (vec!["--method", "BOT"], "MISSING TERMS ERROR term(s) are required with --term or --term-file"),
        (vec!["--method", "BOT", "--force", "true"], "MISSING TERMS ERROR term(s) are required with --term or --term-file"),
        (
            vec!["--method", "BOT", "--term", &a, "--lower-term", &b],
            "INVALID OPTION ERROR only --term or --term-file can be used to specify extract term(s) for methods: star, top, bot, subset",
        ),
        (vec!["--method", "BOT", "--term", &z], "EMPTY TERMS ERROR ontology does not contain input terms"),
        (
            vec!["--method", "MIREOT", "--upper-term", &a],
            "MISSING MIREOT TERMS ERROR either lower term(s) or branch term(s) must be specified for MIREOT",
        ),
        (
            vec!["--method", "MIREOT", "--upper-term", &b, "--branch-from-term", &c],
            "MISSING LOWER TERMS ERROR lower term(s) must be specified with upper term(s) for MIREOT",
        ),
        (
            vec!["--method", "MIREOT", "--term", &a],
            "MISSING MIREOT TERMS ERROR either lower term(s) or branch term(s) must be specified for MIREOT",
        ),
    ];
    for (args, message) in refusals {
        let run = bin()
            .args(["extract", "-i"])
            .arg(robot_fixture("selection-options.ofn"))
            .args(&args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(!run.status.success(), "{args:?} was not refused");
        assert!(String::from_utf8_lossy(&run.stderr).contains(message), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
    }
    for force in ["true", "Yes"] {
        let run = bin()
            .args(["extract", "-i"])
            .arg(robot_fixture("selection-options.ofn"))
            .args(["--method", "BOT", "--term", &z, "--force", force, "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "--force {force}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("extract-missing.force.robot.ofn"), "--force {force}");
    }
    let _ = std::fs::remove_file(&out);
}

/// `query --queries` writes its results into the current folder where the name of the
/// output folder is empty, as ROBOT 1.9.11 does.
#[test]
fn query_writes_into_the_current_folder_where_the_folder_has_an_empty_name() {
    let dir = tmp("query-empty-folder");
    for given in [&["--output-dir", ""][..], &["--output-dir="], &["-O", "", "--format", "csv"]] {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = bin()
            .args(["query", "-i"])
            .arg(robot_fixture("selection-options.ofn"))
            .arg("--queries")
            .arg(robot_fixture("select-classes.rq"))
            .args(given)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(run.status.success(), "{given:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert!(dir.join("select-classes.csv").is_file(), "{given:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `query` writes the ontology to its `-o` after an update, and where it only asks
/// queries, each with a file of its own, writes their results alone. As ROBOT 1.9.11
/// does.
#[test]
fn query_writes_the_ontology_only_after_an_update() {
    let dir = tmp("query-output");
    let cases: [(&[&str], &[&str]); 6] = [
        (&["--query", "some.rq", "s.csv"], &["s.csv"]),
        (&["--select", "some.rq", "s.csv", "--query", "some.rq", "t.csv"], &["s.csv", "t.csv"]),
        (&["--construct", "graph.rq", "g.ttl"], &["g.ttl"]),
        (&["--queries", "some.rq"], &["some.csv"]),
        (&["--update", "add.ru"], &["x.ofn"]),
        (&["--query", "some.rq", "s.csv", "convert", "-o", "y.ofn"], &["s.csv", "y.ofn"]),
    ];
    for (args, written) in cases {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in [
            ("a.ofn", "Ontology(<http://e.org/a>\nDeclaration(Class(<http://e.org/A>))\n)\n"),
            ("some.rq", "SELECT ?s WHERE { ?s ?p ?o }"),
            ("graph.rq", "CONSTRUCT { ?s ?p ?o } WHERE { ?s ?p ?o }"),
            ("add.ru", "INSERT DATA { <http://e.org/B> a <http://www.w3.org/2002/07/owl#Class> }"),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let run = bin().args(["query", "-i", "a.ofn", "-o", "x.ofn"]).args(args).current_dir(&dir).output().unwrap();
        assert!(run.status.success(), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
        for file in ["s.csv", "t.csv", "g.ttl", "some.csv", "x.ofn", "y.ofn"] {
            assert_eq!(dir.join(file).exists(), written.contains(&file), "{args:?}: {file}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `query --queries` writes each result into the folder it is given, and fails
/// where the folder is not there, as ROBOT 1.9.10 does.
#[test]
fn query_makes_no_folder_for_its_results() {
    let folder = tmp("query-folder");
    let _ = std::fs::remove_dir_all(&folder);
    let run = || {
        bin()
            .args(["query", "-i"])
            .arg(robot_fixture("selection-options.ofn"))
            .arg("--queries")
            .arg(robot_fixture("select-classes.rq"))
            .arg("--output-dir")
            .arg(&folder)
            .output()
            .unwrap()
    };
    let out = run();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains("select-classes.csv"), "{stderr}");
    assert!(!folder.exists());
    std::fs::create_dir(&folder).unwrap();
    assert!(run().status.success());
    assert!(folder.join("select-classes.csv").is_file());
    let _ = std::fs::remove_dir_all(&folder);
}

/// A command reads its switches as ROBOT 1.9.11 reads them. One read as `true`
/// or `false` exactly is refused with ROBOT's message where ROBOT reads it:
/// `remove` and `filter` read theirs only once something is selected, and
/// `query` reads `--use-graphs` only when it queries in memory. One read
/// leniently is on for `true` or `yes` in any case and off for anything else.
#[test]
fn switches_are_read_as_robot_reads_them() {
    let sel = robot_fixture("selection-options.ofn");
    let red = robot_fixture("reduce-annotated.ofn");
    let out = tmp("switch.ofn");
    let (a, c, z) = ("http://example.org/s#A", "http://example.org/s#C", "http://example.org/s#Z");
    let query = robot_fixture("select-classes.rq");
    let csv = tmp("switch.csv");
    let reports = tmp("switch-reports");
    let refusals: [(Vec<std::ffi::OsString>, &str); 11] = [
        (args(&["remove", "--term", c, "--trim", "TRUE"], &sel, &out), "trim"),
        (args(&["remove", "--term", c, "--allow-punning", "yes"], &sel, &out), "allow-punning"),
        (args(&["filter", "--term", c, "--signature", "yes"], &sel, &out), "signature"),
        (args(&["annotate", "--annotation", "rdfs:comment", "x", "--interpolate", "yes"], &sel, &out), "interpolate"),
        (args(&["merge", "--collapse-import-closure", "TRUE"], &sel, &out), "collapse-import-closure"),
        (args(&["convert", "--check", "FALSE"], &sel, &tmp("switch.obo")), "check"),
        (
            args(&["extract", "--method", "BOT", "--term", a, "--copy-ontology-annotations", "True"], &sel, &out),
            "copy-ontology-annotations",
        ),
        (args(&["relax", "--include-subclass-of", "1"], &red, &out), "include-subclass-of"),
        (args(&["repair", "--invalid-references", "yes"], &sel, &out), "invalid-references"),
        (
            ["query", "--input"].iter().map(Into::into).chain([sel.clone().into_os_string()])
                .chain(["--use-graphs", "TRUE", "--query"].iter().map(Into::into))
                .chain([query.clone().into_os_string(), csv.clone().into_os_string()])
                .collect(),
            "use-graphs",
        ),
        (
            ["verify", "--input"].iter().map(Into::into).chain([sel.clone().into_os_string()])
                .chain(["--fail-on-violation", "none", "--queries"].iter().map(Into::into))
                .chain([robot_fixture("select-nothing.rq").into_os_string(), "--output-dir".into(), reports.clone().into_os_string()])
                .collect(),
            "fail-on-violation",
        ),
    ];
    for (argv, switch) in &refusals {
        let run = bin().args(argv).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success(), "{argv:?} was not refused");
        assert!(
            stderr.contains(&format!("BOOLEAN VALUE ERROR arg for {switch} must be true or false")),
            "{argv:?}: {stderr}"
        );
    }
    // Read where something is selected, and so not read where nothing is.
    for (argv, robot) in [
        (args(&["remove", "--term", z, "--trim", "TRUE"], &sel, &out), "switch-remove-empty.robot.ofn"),
        (args(&["filter", "--term", z, "--preserve-structure", "nope"], &sel, &out), "switch-filter-empty.robot.ofn"),
        // Read leniently.
        (args(&["reason", "--exclude-owl-thing", "Yes"], &red, &out), "reduce-annotated.reason-thing.robot.ofn"),
        (args(&["reason", "--annotate-inferred-axioms", "nope"], &red, &out), "reduce-annotated.reason.robot.ofn"),
        (
            args(&["materialize", "--term", "http://example.org/r#p", "--create-new-ontology", "yes"], &red, &out),
            "reduce-annotated.materialize-new.robot.ofn",
        ),
    ] {
        let run = bin().args(&argv).output().unwrap();
        assert!(run.status.success(), "{argv:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{argv:?}");
    }
    // On disk, `query` does not read `--use-graphs`.
    let run = bin()
        .args(["query", "--input"])
        .arg(robot_fixture("selection-options.owl"))
        .args(["--tdb", "true", "--use-graphs", "nope", "--query"])
        .arg(&query)
        .arg(&csv)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), fixture_text("selection-options.classes.robot.csv"));
    for path in [&out, &csv] {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_dir_all(&reports);

    /// `COMMAND --input INPUT REST… --output OUTPUT`.
    fn args(command: &[&str], input: &std::path::Path, output: &std::path::Path) -> Vec<std::ffi::OsString> {
        let mut argv: Vec<std::ffi::OsString> = vec![command[0].into(), "--input".into(), input.into()];
        argv.extend(command[1..].iter().map(Into::into));
        argv.extend(["--output".into(), output.into()]);
        argv
    }
}

/// A command's own prefix options are its alone: the command after it reads its
/// CURIEs with the options stated before the chain's first command, and declares
/// what those add, but not what its predecessor's own added. As ROBOT 1.9.11
/// refuses `template --prefix "zz: …" … annotate --link-annotation rdfs:seeAlso
/// zz:x` and accepts it with the `--prefix` stated first, and writes
/// `template --add-prefix "zz: …" … annotate …` without `zz:`.
#[test]
fn a_commands_own_prefix_options_are_its_alone() {
    let table = robot_fixture("own-prefix.tsv");
    let out = tmp("own-prefix.ofn");
    let stderr = |o: &std::process::Output| String::from_utf8_lossy(&o.stderr).to_string();
    let zz = "zz: http://example.org/zz#";

    let run = bin()
        .args(["template", "--prefix", zz, "--template"])
        .arg(&table)
        .args(["annotate", "--link-annotation", "rdfs:seeAlso", "zz:x", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    let said = stderr(&run);
    let refusal = "INVALID IRI ERROR value \"zz:x\" is not a valid CURIE or IRI";
    assert!(!run.status.success() && said.contains(refusal), "{said}");

    let run = bin()
        .args(["--prefix", zz, "template", "--template"])
        .arg(&table)
        .args(["annotate", "--link-annotation", "rdfs:seeAlso", "zz:x", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", stderr(&run));
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("Annotation(rdfs:seeAlso <http://example.org/zz#x>)"), "{text}");

    for (leading, own, fixture) in [
        (vec![], vec!["--add-prefix", zz], "own-add-prefix.robot.ofn"),
        (vec!["--add-prefix", zz], vec![], "chain-add-prefix.robot.ofn"),
    ] {
        let run = bin()
            .args(&leading)
            .arg("template")
            .args(&own)
            .arg("--template")
            .arg(&table)
            .args(["annotate", "--annotation", "rdfs:comment", "x", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", stderr(&run));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(fixture), "{fixture}");
    }
    let _ = std::fs::remove_file(&out);
}

/// In Manchester syntax a prefix name standing alone, `idsfor:`, names the
/// prefix's own IRI — as an ID-ranges file names its annotation properties —
/// wherever an entity may stand. As ROBOT 1.9.11 reads
/// `manchester-prefix-names.omn`, in functional syntax, RDF/XML and Turtle.
#[test]
fn a_manchester_prefix_name_standing_alone_names_the_prefix() {
    for ext in ["ofn", "owl", "ttl"] {
        assert_eq!(
            convert_fixture("manchester-prefix-names.omn", &format!("manchester-prefix-names.{ext}"), &[]),
            fixture_text(&format!("manchester-prefix-names.robot.{ext}")),
            "{ext}"
        );
    }
}

/// Line-based RDF is the same bytes on every run: N-Triples, and Turtle for a
/// document the layout cannot state. Each blank node takes its label from the
/// order the mapping first names it, and the triples are sorted.
#[test]
fn line_based_rdf_is_the_same_on_every_run() {
    let src = tmp("blank-nodes.ofn");
    std::fs::write(
        &src,
        "Prefix(:=<http://example.org/a#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/a>\n\
         SameIndividual(Annotation(Annotation(rdfs:comment \"inner\") rdfs:comment \"c\") _:x _:y)\n\
         ObjectPropertyAssertion(:p _:x _:y)\nObjectPropertyAssertion(:p _:y _:x)\n\
         SubClassOf(:A ObjectSomeValuesFrom(:p ObjectIntersectionOf(:B ObjectSomeValuesFrom(:q :C))))\n)\n",
    )
    .unwrap();
    for ext in ["nt", "ttl"] {
        let runs: Vec<Vec<u8>> = (0..3)
            .map(|i| {
                let out = tmp(&format!("blank-nodes-{i}.{ext}"));
                let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
                assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
                let text = std::fs::read(&out).unwrap();
                let _ = std::fs::remove_file(&out);
                text
            })
            .collect();
        assert!(runs.iter().all(|r| *r == runs[0]), "{ext} differs between runs");
        assert!(String::from_utf8_lossy(&runs[0]).contains("_:b0"), "{ext}: {}", String::from_utf8_lossy(&runs[0]));
    }
    let _ = std::fs::remove_file(&src);
}

/// An empty list is `rdf:nil` in line-based RDF: the intersection, union and
/// one-of with no members in `rdf-connective-members.owl` are written as
/// N-Triples, and the document read back holds the same axioms.
#[test]
fn line_based_rdf_writes_an_empty_list_as_rdf_nil() {
    let nt = tmp("rdf-connective-members.nt");
    let run = bin()
        .args(["convert", "-i"])
        .arg(robot_fixture("rdf-connective-members.owl"))
        .arg("-o")
        .arg(&nt)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let diff = tmp("rdf-connective-members.nt.diff");
    let run = bin()
        .args(["diff", "--left"])
        .arg(robot_fixture("rdf-connective-members.owl"))
        .arg("--right")
        .arg(&nt)
        .arg("-o")
        .arg(&diff)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&diff).unwrap().trim_end(), "Ontologies are identical");
    let _ = std::fs::remove_file(&nt);
    let _ = std::fs::remove_file(&diff);
}

/// A rename keeps every annotation of the ontology on the ontology, one with
/// an annotation of its own and the ones after it alike. As ROBOT 1.9.11
/// renames `rename-header.ofn`.
#[test]
fn a_rename_keeps_each_ontology_annotation_on_the_ontology() {
    let out = tmp("rename-header.ofn");
    let run = bin()
        .args(["rename", "-i"])
        .arg(robot_fixture("rename-header.ofn"))
        .arg("--mappings")
        .arg(robot_fixture("rename-header.mappings.tsv"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("rename-header.robot.ofn"));
    let _ = std::fs::remove_file(&out);
}

/// A rename gives an entity its new IRI in every axiom that names it, every
/// annotation assertion about it and every ontology annotation, wherever the IRI
/// stands there; an axiom that holds the IRI only as an annotation value keeps
/// it. A row's label replaces the renamed entity's labels, the ontology
/// annotations keep their own annotations, and the anonymous individuals keep
/// the names the read gave them. As ROBOT 1.9.11 renames `rename-entities.ofn`
/// from a table and a `--mapping` pair, and `obo-header-annotations.ofn`.
#[test]
fn a_rename_rewrites_what_names_the_entity_and_keeps_the_rest() {
    for (src, mappings, pairs, expected) in [
        (
            "rename-entities.ofn",
            "rename-entities.mappings.tsv",
            &["http://example.org/rename-entities#B", "http://example.org/rename-entities#Y"][..],
            "rename-entities.robot.ofn",
        ),
        ("obo-header-annotations.ofn", "rename-obo-header.mappings.tsv", &[][..], "rename-obo-header.robot.ofn"),
    ] {
        let out = tmp(&format!("renamed-{expected}"));
        let mut cmd = bin();
        cmd.args(["rename", "-i"]).arg(robot_fixture(src)).arg("--mappings").arg(robot_fixture(mappings));
        if !pairs.is_empty() {
            cmd.arg("--mapping").args(pairs);
        }
        let run = cmd.arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{src}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(expected), "{src}");
        let _ = std::fs::remove_file(&out);
    }
}

/// Run `om` with `args` on a fixture, to a file whose extension is `out`'s; the
/// run and what it wrote, if anything.
fn run_on_fixture(before: &[&str], fixture: &str, after: &[&str], out: &str) -> (std::process::Output, Option<String>) {
    let path = tmp(out);
    let _ = std::fs::remove_file(&path);
    let run = bin().args(before).arg("-i").arg(robot_fixture(fixture)).args(after).arg(&path).output().unwrap();
    let text = std::fs::read_to_string(&path).ok();
    let _ = std::fs::remove_file(&path);
    (run, text)
}

/// `reason -r jfact` takes an anonymous individual in every axiom, and answers
/// about the named ones only. `-r hermit` refuses one where OWL 2 DL does not
/// allow it, in a rule as in an axiom, naming the axiom. As ROBOT 1.9.11 reasons
/// over `anonymous-individuals.ofn` with JFact, and refuses the rest with HermiT.
#[test]
fn an_anonymous_individual_is_read_as_each_reasoner_reads_it() {
    let generators = ["--axiom-generators", "SubClass EquivalentClass ClassAssertion PropertyAssertion"];
    let reason = |reasoner: &str, fixture: &str| {
        run_on_fixture(&["reason", "-r", reasoner], fixture, &[&generators[..], &["-o"]].concat(), "anonymous.ofn")
    };
    let (run, text) = reason("jfact", "anonymous-individuals.ofn");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(text.unwrap(), fixture_text("anonymous-individuals.jfact.robot.ofn"));

    let rule = "Internal error: Rules with anonymous individuals are not supported.";
    for fixture in ["rdf-dropped-rule.owl", "rdf-rule-nested.owl"] {
        let (run, text) = reason("hermit", fixture);
        assert_eq!((run.status.code(), text), (Some(1), None), "{fixture}");
        let said = String::from_utf8_lossy(&run.stderr).into_owned();
        assert!(said.lines().any(|l| l == format!("Error: {rule}")), "{fixture}: {said}");
    }

    let (individual, expression) = ("The axiom ", "The class expression ");
    for (axiom, start, refused, end) in [
        ("SameIndividual(:i _:x)", individual, "SameIndividual(<http://e.org/#i> _:genid2147483648)", "OWL 2."),
        (
            "DifferentIndividuals(:i _:x)",
            individual,
            "DifferentIndividuals(<http://e.org/#i> _:genid2147483648)",
            "OWL 2.",
        ),
        (
            "NegativeObjectPropertyAssertion(:p :i _:x)",
            individual,
            "NegativeObjectPropertyAssertion(<http://e.org/#p> <http://e.org/#i> _:genid2147483648)",
            "OWL 2 DL.",
        ),
        (
            "NegativeDataPropertyAssertion(:d _:x \"a\")",
            individual,
            "NegativeDataPropertyAssertion(<http://e.org/#d> _:genid2147483648 \"a\")",
            "OWL 2 DL.",
        ),
        (
            "SubClassOf(:A ObjectOneOf(:i _:x))",
            expression,
            "ObjectOneOf(<http://e.org/#i> _:genid2147483648)",
            "OWL 2 (erratum in first OWL 2 spec, to be fixed with next publication of minor corrections).",
        ),
    ] {
        let input = tmp("anonymous-refused.ofn");
        std::fs::write(
            &input,
            format!(
                "Prefix(:=<http://e.org/#>)\nOntology(<http://e.org/o>\nDeclaration(Class(:A))\n\
                 Declaration(ObjectProperty(:p))\nDeclaration(DataProperty(:d))\n\
                 Declaration(NamedIndividual(:i))\n{axiom}\n)\n"
            ),
        )
        .unwrap();
        let run = bin().args(["reason", "-r", "hermit", "-i"]).arg(&input).output().unwrap();
        let _ = std::fs::remove_file(&input);
        assert_eq!(run.status.code(), Some(1), "{axiom}");
        let said = String::from_utf8_lossy(&run.stderr).into_owned();
        let message =
            format!("Error: {start}{refused} contains anonymous individuals, which is not allowed in {end}");
        assert!(said.lines().any(|l| l == message), "{axiom}: {said}");
    }
}

/// `reason -r hermit` reads an `xsd:decimal` with an exponent, digits of another
/// script, an infinity as `xsd:double` spells one that overflows, and an integer
/// outside the range of its datatype, each as the number it is, and writes each
/// as it stands. As ROBOT 1.9.11 reasons over `number-spellings.ofn`.
#[test]
fn hermit_reads_a_number_however_it_is_spelled() {
    let args = ["--axiom-generators", "SubClass ClassAssertion", "-o"];
    let (run, text) = run_on_fixture(&["reason", "-r", "hermit"], "number-spellings.ofn", &args, "numbers.ofn");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(text.unwrap(), fixture_text("number-spellings.hermit.robot.ofn"));
}

/// `explain` answers for an entailment of an inconsistent ontology only with
/// whelk, which answers with what it derived, or where the ontology states the
/// axiom. Any other reasoner that finds the ontology inconsistent fails with
/// `Inconsistent ontology` and writes no report. As ROBOT 1.9.11 explains
/// `explain-refused.ofn` and `explain-refused-stated.ofn`.
#[test]
fn explain_refuses_an_inconsistent_ontology_as_robot_does() {
    let explain = |reasoner: &str, fixture: &str| {
        let after = ["--axiom", "A SubClassOf B", "--explanation"];
        run_on_fixture(&["explain", "-r", reasoner], fixture, &after, "explain-refused.md")
    };
    for reasoner in ["ELK", "hermit", "jfact"] {
        let (run, text) = explain(reasoner, "explain-refused.ofn");
        assert_eq!((run.status.code(), text), (Some(1), None), "{reasoner}");
        let said = String::from_utf8_lossy(&run.stderr).into_owned();
        assert!(said.lines().any(|l| l == "Error: Inconsistent ontology"), "{reasoner}: {said}");
    }
    for (reasoner, fixture, expected) in [
        ("whelk", "explain-refused.ofn", "explain-refused.whelk.robot.md"),
        ("hermit", "explain-refused-stated.ofn", "explain-refused-stated.hermit.robot.md"),
    ] {
        let (run, text) = explain(reasoner, fixture);
        assert!(run.status.success(), "{reasoner}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(text.unwrap(), fixture_text(expected), "{reasoner}");
    }
}

/// An ontology command that cannot read its arguments fails with 1, and names an
/// argument it does not know; so does `robot` of a word that is no command. As
/// ROBOT 1.9.11 does of each line. `make` fails with 2, as GNU Make does, and so
/// does a line whose first word is no command, which is a target to build.
#[test]
fn a_command_line_that_cannot_be_read_fails_with_robots_status() {
    let input = robot_fixture("frame-identity-edges.ofn");
    let input = input.to_str().unwrap();
    for (args, unknown) in [
        (&["convert", "-i", input, "stray", "-o", "x.ofn"][..], Some("stray")),
        (&["convert", "-i", input, "--nosuch", "-o", "x.ofn"], Some("--nosuch")),
        (&["remove", "-i", input, "--term", "A", "B", "-o", "x.ofn"], Some("B")),
        (&["robot", "nosuch", "-i", input], None),
        (&["convert", "-i", input, "-o"], None),
        (&["convert", "-i", input, "--check", "maybe", "-o", "x.ofn"], None),
    ] {
        let run = bin().args(args).output().unwrap();
        assert_eq!(run.status.code(), Some(1), "{args:?}");
        let said = String::from_utf8_lossy(&run.stderr).into_owned();
        if let Some(word) = unknown {
            let message = format!("error: UNKNOWN ARG ERROR unknown command or option: {word}");
            assert!(said.lines().any(|l| l == message), "{args:?}: {said}");
        }
    }
    assert!(!std::path::Path::new("x.ofn").exists());
    for args in [&["make", "--nosuch"][..], &["nosuch", "-i", input]] {
        assert_eq!(bin().args(args).output().unwrap().status.code(), Some(2), "{args:?}");
    }
    for args in [&["--version"][..], &["convert", "--help"]] {
        assert!(bin().args(args).output().unwrap().status.success(), "{args:?}");
    }
}

/// A link to owlmake that is named `robot` is the ontology command and one named
/// `owltools` is `owltools`, called by a path, found on the `PATH` or started by a
/// script: a word that is no command is an error of the command, with its status,
/// and not a target to build. The commands a build starts are owlmake's own.
#[cfg(unix)]
#[test]
fn a_link_named_for_a_command_is_that_command() {
    let dir = tmp("links");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    for name in ["robot", "owltools"] {
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_om"), dir.join("bin").join(name)).unwrap();
    }
    std::fs::write(
        dir.join("in.ofn"),
        "Prefix(:=<http://e.org/#>)\nOntology(<http://e.org/o>\nDeclaration(Class(:A))\n)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Makefile"),
        "all: out.txt\n\nout.txt:\n\techo '{\"v\":42}' | jq .v > $@\n\trobot nosuch > /dev/null 2>&1; echo $$? >> $@\n",
    )
    .unwrap();
    let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap());
    let sh = |line: &str| {
        let run = Command::new("sh").args(["-c", line]).current_dir(&dir).env("PATH", &path).output().unwrap();
        let said = String::from_utf8_lossy(&run.stdout).into_owned() + &String::from_utf8_lossy(&run.stderr);
        (run.status.code(), said)
    };
    for line in [
        "robot nosuch",
        "bin/robot nosuch -i in.ofn",
        "./bin/robot -x",
        "robot --xml-entities",
        "robot convert -i in.ofn --nosuch",
    ] {
        let (status, said) = sh(line);
        assert_eq!(status, Some(1), "{line}: {said}");
    }
    let (status, said) = sh("bin/robot convert -i in.ofn -o robot.owl && owltools in.ofn -o owltools.owl");
    assert_eq!(status, Some(0), "{said}");
    assert!(dir.join("robot.owl").exists() && dir.join("owltools.owl").exists());
    // Alone it says how it is used, and builds nothing.
    let (status, said) = sh("robot");
    assert!(status == Some(0) && !dir.join("out.txt").exists(), "{status:?}: {said}");
    let run = bin().arg("make").current_dir(&dir).env("PATH", &path).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(dir.join("out.txt")).unwrap(), "42\n1\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two axioms that name one blank node by `rdf:nodeID` hold one expression, and
/// the node is written once with both naming it, whichever of the axioms is
/// annotated, whatever the expression's form, and between two classes as within
/// one; two equal nodes stay two. A rename copies the expressions of the axioms
/// it rewrites, so what they shared is written for each of them, and an axiom
/// it leaves alone keeps its node. As ROBOT 1.9.10 (ODK v1.6.1) writes both.
#[test]
fn a_blank_node_two_axioms_name_is_written_as_one_node() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shared-nodes");
    // One class of several that share a node, and an entity that some of a
    // class's axioms name and others do not.
    let one_class = ["--mapping", "http://example.org/across_classes_simple", "http://example.org/Y1"];
    let one_name = ["--mapping", "http://example.org/A", "http://example.org/Y1"];
    let rename = [
        ["--mapping", "http://example.org/X1", "http://example.org/Y1"],
        ["--mapping", "http://example.org/A", "http://example.org/C"],
    ];
    for (command, source, options, name) in [
        ("convert", "shared-nodes", Vec::new(), "shared-nodes"),
        ("rename", "rename-shared-nodes", rename.concat(), "rename-shared-nodes"),
        ("rename", "shared-nodes", one_class.to_vec(), "rename-one-class"),
        ("rename", "shared-nodes", one_name.to_vec(), "rename-one-name"),
    ] {
        let out = tmp(&format!("{name}.written.owl"));
        let run = bin()
            .args(["__emulate-robot-version=1.9.10", "__emulate-odk-version=1.6.1", command, "-i"])
            .arg(fixtures.join(format!("{source}.owl")))
            .args(options)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        let expected = std::fs::read_to_string(fixtures.join(format!("{name}.robot.owl"))).unwrap();
        for (i, (got, want)) in written.lines().zip(expected.lines()).enumerate() {
            assert_eq!(got, want, "{name}, line {}", i + 1);
        }
        assert_eq!(written, expected, "{name}");
    }
}

/// Whatever a document looks like, a blank node that two of its statements have as
/// their object is one node of what is written: in Turtle as in RDF/XML, between
/// classes, properties and individuals, within one of them, inside another
/// expression, and whatever form the expression has. It is defined once, by the
/// first section that names it. As ROBOT 1.9.11 writes `by-hand.owl`, which is not
/// laid out as it lays a document out, and `by-hand.ttl`.
#[test]
fn a_shared_blank_node_is_one_node_however_the_document_is_laid_out() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shared-nodes");
    for (input, expected) in [
        ("by-hand.owl", "by-hand.robot.owl"),
        ("by-hand.ttl", "by-hand.ttl.robot.owl"),
        ("inside-disjointness.owl", "inside-disjointness.robot.owl"),
        ("inside-domain.owl", "inside-domain.robot.owl"),
    ] {
        let out = tmp(&format!("{input}.shared.owl"));
        let run = bin().args(["convert", "-i"]).arg(fixtures.join(input)).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{input}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        let robot = std::fs::read_to_string(fixtures.join(expected)).unwrap();
        for (i, (got, want)) in written.lines().zip(robot.lines()).enumerate() {
            assert_eq!(got, want, "{input}, line {}", i + 1);
        }
        assert_eq!(written, robot, "{input}");
    }
}

/// Which expressions of an updated ontology are one node is what the updated graph
/// says: `share-again.ru` gives each class's anonymous superclass to another class
/// as well. As ROBOT 1.9.11 updates `by-hand.owl`.
#[test]
fn an_updated_graph_says_which_nodes_are_shared() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shared-nodes");
    let out = tmp("by-hand.shared-again.owl");
    let run = bin()
        .args(["query", "-i"])
        .arg(fixtures.join("by-hand.owl"))
        .arg("--update")
        .arg(fixtures.join("share-again.ru"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let robot = std::fs::read_to_string(fixtures.join("by-hand.shared-again.robot.owl")).unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), robot);
    let _ = std::fs::remove_file(&out);
}

/// A class expression a document defines twice in one way, as the graph of an
/// ontology does whose axioms share a list's node, is read by one of the
/// definitions. As ROBOT 1.9.11 converts `defined-twice.ttl`.
#[test]
fn a_node_defined_twice_is_read_by_one_definition() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shared-nodes");
    let out = tmp("defined-twice.ofn");
    let run = bin().args(["convert", "-i"]).arg(fixtures.join("defined-twice.ttl")).arg("-o").arg(&out).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let robot = std::fs::read_to_string(fixtures.join("defined-twice.robot.ofn")).unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), robot);
    let _ = std::fs::remove_file(&out);
}

/// A node that a document gives several forms, or one form twice, is read by one of
/// them: an intersection before a union, and so on down the forms, but by the
/// `owl:allValuesFrom` that completes a restriction where the others come after it. As
/// ROBOT 1.9.11 converts `several-forms.owl`. The statements that say another form are
/// named, one that holds a number among them.
#[test]
fn a_node_of_several_forms_is_read_by_one() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shared-nodes");
    let out = tmp("several-forms.ofn");
    let convert = |input: &std::path::Path| {
        let run = bin().args(["convert", "-i"]).arg(input).arg("-o").arg(&out).output().unwrap();
        let said = String::from_utf8_lossy(&run.stdout).into_owned() + &String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{said}");
        (std::fs::read_to_string(&out).unwrap(), said)
    };
    let (written, said) = convert(&fixtures.join("several-forms.owl"));
    assert_eq!(written, std::fs::read_to_string(fixtures.join("several-forms.robot.ofn")).unwrap());
    assert!(said.contains("contains 5 triple(s) that could not be parsed"), "{said}");
    let counted = tmp("counted.ttl");
    std::fs::write(
        &counted,
        "@prefix : <http://e.org/t#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n\
         <http://e.org/t> a owl:Ontology .\n:p a owl:ObjectProperty .\n:A a owl:Class .\n\
         :B a owl:Class ; rdfs:subClassOf [ a owl:Restriction ; owl:onProperty :p ;\n\
         owl:minCardinality \"2\"^^xsd:nonNegativeInteger ; owl:someValuesFrom :A ] .\n",
    )
    .unwrap();
    let (written, said) = convert(&counted);
    assert!(written.contains("SubClassOf(:B ObjectSomeValuesFrom(:p :A))"), "{written}");
    assert!(said.contains("<http://www.w3.org/2002/07/owl#minCardinality> 2."), "{said}");
    for file in [&out, &counted] {
        let _ = std::fs::remove_file(file);
    }
}

/// An update's graph is read back as a document, in the order the graph is written
/// in: the imports it names are numbered again where it names them, and its own
/// anonymous individuals as it comes to them. As ROBOT 1.9.11 writes each after
/// `label.ru`, with every anonymous individual the value of one named one's
/// property, since it numbers any other by chance.
#[test]
fn an_updated_graph_numbers_its_anonymous_individuals_as_it_is_written() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/update-graph");
    for name in ["alone", "importer"] {
        let out = tmp(&format!("{name}.updated.ofn"));
        let run = bin()
            .args(["query", "-i"])
            .arg(fixtures.join(format!("{name}.ofn")))
            .arg("--update")
            .arg(fixtures.join("label.ru"))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let expected = std::fs::read_to_string(fixtures.join(format!("{name}.robot.ofn"))).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{name}");
        let _ = std::fs::remove_file(&out);
    }
}

/// The imports a Manchester document's header names are a set, and what they hold is
/// numbered in the order a hash set of them is read in. `d.omn` imports `b` and
/// then `c`, which imports `a`. As ROBOT 1.9.11 validates it.
#[test]
fn a_manchester_documents_imports_are_numbered_as_a_set() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/manchester-imports");
    let out = tmp("manchester-imports.txt");
    let run = bin()
        .args(["validate-profile", "--profile", "DL", "-i"])
        .arg(fixtures.join("d.omn"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(1), "{}", String::from_utf8_lossy(&run.stderr));
    let expected = std::fs::read_to_string(fixtures.join("d.robot.txt")).unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), expected);
    let _ = std::fs::remove_file(&out);
}

/// Merging classes copies the expressions of the axioms that name a merged one,
/// so each has a node of its own, and an axiom about the leader keeps the node it
/// shares with another class. Where a merged class's axiom is one the leader has
/// already, the leader's stays; where it differs in its annotations, the leader
/// shares the node of whichever of the two is written first. The expected files
/// are what the merge of UBERON's ROBOT plugin gives, run over ROBOT 1.9.11's
/// own renamer and writer.
#[test]
fn a_merge_of_classes_copies_the_expressions_of_the_axioms_it_rewrites() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for (input, args, expected) in [
        ("owltools-merge-sets/sets.owl", "-s AA=10 -s BB=5", "merged-leader"),
        ("owltools-merge-sets/sets.owl", "-s BB=10 -s AA=5 -l AA=3", "merged-sourced"),
        ("shared-nodes/merged-edges.owl", "-s AA=10", "merged-edges"),
    ] {
        let out = tmp(&format!("{expected}.owl"));
        let run = bin()
            .args(["uberon:merge-equivalent-sets", "-i"])
            .arg(fixtures.join(input))
            .args(args.split(' '))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{expected}: {}", String::from_utf8_lossy(&run.stderr));
        let robot = std::fs::read_to_string(fixtures.join(format!("shared-nodes/{expected}.robot.owl"))).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), robot, "{expected}");
        let _ = std::fs::remove_file(&out);
    }
}

/// `owltools --merge-equivalence-sets` merges each set of equivalent classes into
/// the member whose prefix scores highest under `-s`, and into the first of the
/// set where none does. `-l`, `-c` and `-d` choose the member whose labels,
/// comments and definitions are kept, and `-x` takes the cross-references between
/// annotated classes. Two classes with a prefix `-P` names are not merged: the
/// command fails and writes nothing. The output may be named by a `file://` IRI.
/// `tests/fixtures/owltools-merge-sets` holds what OWLTools writes.
#[test]
fn owltools_merges_sets_of_equivalent_classes() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-merge-sets");
    let run = |options: &str, out: &str| {
        bin()
            .arg("owltools")
            .arg(fixtures.join("sets.owl"))
            .args(["--reasoner", "elk", "--merge-equivalence-sets"])
            .args(options.split_whitespace())
            .args(["-o", out])
            .output()
            .unwrap()
    };
    let out = tmp("merge-sets.owl");
    let path = out.to_str().unwrap();
    for (name, options) in [
        ("leader", "-s AA 10 -s BB 5"),
        ("sourced", "-s BB 10 -s AA 5 -l AA 3 -l BB 2 -c BB 4 -d AA 7"),
        ("xrefs", "-s AA 10 -x"),
        ("unscored", ""),
    ] {
        let ran = run(options, &format!("file://{path}"));
        assert!(ran.status.success(), "{name}: {}", String::from_utf8_lossy(&ran.stderr));
        let expected = std::fs::read_to_string(fixtures.join(format!("{name}.owltools.owl"))).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{name}");
        std::fs::remove_file(&out).unwrap();
    }
    // `http://purl.obolibrary.org/obo/` starts the IRI of both classes.
    let ran = run("-s AA 10 -P http://purl.obolibrary.org/obo/", path);
    assert!(!ran.status.success());
    let said = String::from_utf8_lossy(&ran.stderr).into_owned();
    assert!(said.contains("preserved classes would be merged: http://purl.obolibrary.org/obo/BB_0000001"), "{said}");
    assert!(!out.exists());
}

/// The priorities of `owltools --merge-equivalence-sets` go by what the imports say of a
/// class as well: where a member that only an import labels comes first under `-l`, the
/// ontology drops the labels of the others, and so for `-d` and `-c`. As OWLTools writes
/// them (`scripts/gen_owltools_merge_sets_fixture.sh`).
#[test]
fn owltools_takes_the_annotations_of_a_member_only_an_import_annotates() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-merge-sets");
    for (name, options) in [("all", ""), ("labels", "-l BB 3"), ("each", "-l BB 3 -d BB 3 -c BB 3")] {
        let out = tmp(&format!("merge-sets-imports-{name}.owl"));
        let ran = bin()
            .args(["owltools", "--use-catalog", "edit.ofn", "--reasoner", "elk", "--merge-equivalence-sets", "-s", "AA", "10"])
            .args(options.split_whitespace())
            .arg("-o")
            .arg(&out)
            .current_dir(&fixtures)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{name}: {}", String::from_utf8_lossy(&ran.stderr));
        let expected = std::fs::read_to_string(fixtures.join(format!("imports-{name}.owltools.owl"))).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected, "{name}");
        std::fs::remove_file(&out).unwrap();
    }
}

/// `repair` gives every reference to a deprecated entity with a replacement
/// that replacement, all at once, so a replacement that is itself deprecated is
/// not followed. A class keeps its own axioms and an object property the axioms
/// about it; any other entity keeps only its declarations and its annotation
/// assertions, and those of the properties `-a` and `-A` name move too. A
/// replacement is an IRI or a CURIE written as text. With
/// `--merge-axiom-annotations true` it first merges the annotations of axioms
/// that are otherwise the same, and migrates only if `--invalid-references
/// true` says so. What is deprecated and its replacement may come from an
/// import, whose own axioms are neither migrated nor merged. As ROBOT 1.9.11
/// repairs `repair-deprecated.ofn` under each option, and to RDF/XML, and
/// `repair-import.ofn`.
#[test]
fn repair_migrates_references_to_deprecated_entities_as_robot_does() {
    let catalog = robot_fixture("repair-import-catalog.xml");
    let properties = robot_fixture("repair-deprecated.properties.txt");
    let (catalog, properties) = (catalog.to_str().unwrap(), properties.to_str().unwrap());
    for (src, args, expected) in [
        ("repair-deprecated.ofn", vec![], "repair-deprecated.robot.ofn"),
        ("repair-deprecated.ofn", vec!["-a", "oboInOwl:hasDbXref"], "repair-deprecated.migrate.robot.ofn"),
        ("repair-deprecated.ofn", vec!["-A", properties], "repair-deprecated.file.robot.ofn"),
        ("repair-deprecated.ofn", vec!["-m", "true"], "repair-deprecated.merge.robot.ofn"),
        ("repair-deprecated.ofn", vec!["-r", "true", "-m", "true"], "repair-deprecated.both.robot.ofn"),
        ("repair-deprecated.ofn", vec![], "repair-deprecated.robot.owl"),
        ("repair-import.ofn", vec!["--catalog", catalog], "repair-import.robot.ofn"),
        ("repair-import.ofn", vec!["--catalog", catalog, "-m", "true"], "repair-import.merge.robot.ofn"),
    ] {
        let out = tmp(&format!("repaired-{expected}"));
        let run =
            bin().args(["repair", "-i"]).arg(robot_fixture(src)).args(&args).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{expected}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(expected), "{expected}");
        let _ = std::fs::remove_file(&out);
    }
}

/// A functional-syntax or OWL/XML write declares the entities only an import
/// names and nothing declares while the ontology is as it was read, through a
/// chain too; once a command has changed it, only the entities it names itself.
/// `reason`, `merge` and `repair --merge-axiom-annotations true` count as
/// changes whatever they do, and an update's result is read back. As ROBOT
/// 1.9.11 writes `closure-declarations.ofn` after each command.
#[test]
fn a_changed_ontology_declares_no_entity_only_its_imports_name() {
    let catalog = robot_fixture("closure-declarations-catalog.xml");
    let update = robot_fixture("closure-declarations-update.ru");
    let child = robot_fixture("closure-declarations-child.ofn");
    let (catalog, update, child) = (catalog.to_str().unwrap(), update.to_str().unwrap(), child.to_str().unwrap());
    let a = "http://example.org/c#A";
    for (command, expected) in [
        (vec!["convert"], "closure-declarations.robot.ofn"),
        (vec!["convert"], "closure-declarations.robot.owx"),
        (vec!["remove", "--term", "http://example.org/c#Nothing"], "closure-declarations.robot.ofn"),
        (vec!["annotate", "--annotation", "rdfs:comment", "x"], "closure-declarations.annotate.robot.ofn"),
        (vec!["annotate", "--annotation", "rdfs:comment", "x"], "closure-declarations.annotate.robot.owx"),
        (vec!["remove", "--term", a], "closure-declarations.remove.robot.ofn"),
        (vec!["remove", "--term", a, "convert"], "closure-declarations.remove.robot.ofn"),
        (vec!["reason", "--reasoner", "elk"], "closure-declarations.reason.robot.ofn"),
        (
            vec!["reason", "--reasoner", "elk", "--axiom-generators", "ClassAssertion", "--remove-redundant-subclass-axioms", "false"],
            "closure-declarations.as-changed.robot.ofn",
        ),
        (vec!["repair", "--merge-axiom-annotations", "true"], "closure-declarations.as-changed.robot.ofn"),
        (vec!["merge", "--collapse-import-closure", "false"], "closure-declarations.as-changed.robot.ofn"),
        (vec!["unmerge", "-i", child], "closure-declarations.robot.ofn"),
        (vec!["query", "--update", update], "closure-declarations.update.robot.ofn"),
    ] {
        let tag = format!("{}-{expected}", command.join("-").replace([':', '/', '#'], "_"));
        let out = tmp(&tag);
        let run = bin()
            .arg(command[0])
            .args(["--catalog", catalog, "-i"])
            .arg(robot_fixture("closure-declarations.ofn"))
            .args(&command[1..])
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{command:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(expected), "{command:?} {expected}");
        let _ = std::fs::remove_file(&out);
    }
}

/// `expand` runs the `OMO:0002000` (defined by construct) macros and no other:
/// an `IAO:0000424` template, in any of four forms, expands nothing, with
/// `--expand-term` naming its property too. `--create-new-ontology` drops the
/// ontology's own axioms for the expansions and keeps its ID, annotations and
/// imports; `--annotate-expansion-axioms` gives each expansion, a declaration
/// too, the term whose macro made it. A query that does not parse fails the
/// command, which writes nothing. As ROBOT 1.9.11 expands `expand-macros.ofn`
/// and `expand-import.ofn`.
#[test]
fn expand_runs_construct_macros_alone() {
    let catalog = robot_fixture("expand-import-catalog.xml");
    let catalog = catalog.to_str().unwrap();
    for (src, args, expected) in [
        ("expand-macros.ofn", vec![], "expand-macros.robot.ofn"),
        ("expand-macros.ofn", vec!["--expand-term", "http://example.org/x#m1"], "expand-macros.iao-term.robot.ofn"),
        (
            "expand-macros.ofn",
            vec!["--create-new-ontology", "true", "--annotate-expansion-axioms", "true"],
            "expand-macros.new.robot.ofn",
        ),
        ("expand-import.ofn", vec!["--catalog", catalog, "--create-new-ontology", "true"], "expand-import.new.robot.ofn"),
    ] {
        let out = tmp(expected);
        let run =
            bin().args(["expand", "-i"]).arg(robot_fixture(src)).args(&args).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{expected}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(expected), "{expected}");
        let _ = std::fs::remove_file(&out);
    }
    let out = tmp("expand-bad-query.ofn");
    let _ = std::fs::remove_file(&out);
    let run = bin().args(["expand", "-i"]).arg(robot_fixture("expand-bad-query.ofn")).arg("-o").arg(&out).output().unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success(), "a query that does not parse expanded: {stderr}");
    assert!(stderr.contains("the OMO:0002000 query of <http://purl.obolibrary.org/obo/RO_0002161>"), "{stderr}");
    assert!(!out.exists(), "a failed expand wrote its output");
}

/// A command that reads its input without merging the imports banners each
/// entity with the label the imports give it: `annotate`, alone and chained
/// into `convert`, and `query --update` write `diff-imports.ofn`'s `:A` as
/// `(import label of A)`, which only its import states. As ROBOT 1.9.11 writes
/// them.
#[test]
fn a_command_reading_without_its_imports_banners_with_their_labels() {
    let catalog = robot_fixture("diff-imports-catalog.xml");
    let update = robot_fixture("diff-imports-update.ru");
    let (catalog, update) = (catalog.to_str().unwrap(), update.to_str().unwrap());
    for (command, expected) in [
        (vec!["annotate", "--annotation", "rdfs:comment", "x"], "diff-imports.annotate.robot.ofn"),
        (vec!["annotate", "--annotation", "rdfs:comment", "x", "convert"], "diff-imports.annotate.robot.ofn"),
        (vec!["query", "--update", update], "diff-imports.update.robot.ofn"),
    ] {
        let out = tmp(&format!("{}-{expected}", command.len()));
        let run = bin()
            .arg(command[0])
            .args(["--catalog", catalog, "-i"])
            .arg(robot_fixture("diff-imports.ofn"))
            .args(&command[1..])
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{command:?}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(expected), "{command:?}");
        let _ = std::fs::remove_file(&out);
    }
}

/// `template --merge-before` adds the generated axioms to its input, which
/// keeps its IRIs, annotations, imports and prefixes, and counts as changed
/// whatever they add; `--merge-after` writes the generated axioms alone and
/// goes on with that merge. Under either, `-O` and `-V` name nothing, and
/// `--collapse-import-closure true` takes the input's imports out of it. As
/// ROBOT 1.9.11 writes each over `template-merge.ofn` and
/// `closure-declarations.ofn`. The two switches together, and a merge with no
/// input, fail as ROBOT's do; `--merge-after` has written the generated axioms
/// by then.
#[test]
fn template_merges_its_axioms_as_robot_does() {
    let dir = tmp("template-merge");
    std::fs::create_dir_all(&dir).unwrap();
    let out = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let fixture = |name: &str| robot_fixture(name).to_str().unwrap().to_string();
    let merge = [
        "template".to_string(),
        "--catalog".to_string(),
        fixture("diff-imports-catalog.xml"),
        "-i".to_string(),
        fixture("template-merge.ofn"),
        "-t".to_string(),
        fixture("template-merge.tsv"),
    ];
    let declarations = [
        "template".to_string(),
        "--catalog".to_string(),
        fixture("closure-declarations-catalog.xml"),
        "-i".to_string(),
        fixture("closure-declarations.ofn"),
        "-t".to_string(),
    ];
    // A command line, and each file it writes with the ROBOT output it must equal.
    type Run<'a> = (Vec<String>, Vec<(String, &'a str)>);
    let runs: Vec<Run> = vec![
        (
            [&merge[..], &["--merge-before".into(), "-o".into(), out("before.ofn")]].concat(),
            vec![(out("before.ofn"), "template-merge.before.robot.ofn")],
        ),
        (
            [
                &merge[..],
                &[
                    "-m".into(),
                    "-O".into(),
                    "http://example.org/new".into(),
                    "-V".into(),
                    "http://example.org/new/v2".into(),
                    "--include-annotations".into(),
                    "true".into(),
                    "-o".into(),
                    out("named.ofn"),
                ],
            ]
            .concat(),
            vec![(out("named.ofn"), "template-merge.before.robot.ofn")],
        ),
        (
            [&merge[..], &["--merge-after".into(), "-o".into(), out("after.ofn"), "convert".into(), "-o".into(), out("chain.ofn")]]
                .concat(),
            vec![(out("after.ofn"), "template-merge.after.robot.ofn"), (out("chain.ofn"), "template-merge.before.robot.ofn")],
        ),
        (
            [&merge[..], &["-M".into(), "-V".into(), "http://example.org/new/v2".into(), "-o".into(), out("after-v.ofn")]].concat(),
            vec![(out("after-v.ofn"), "template-merge.after.robot.ofn")],
        ),
        (
            [&merge[..], &["--merge-before".into(), "--collapse-import-closure".into(), "true".into(), "-o".into(), out("collapse.ofn")]]
                .concat(),
            vec![(out("collapse.ofn"), "template-merge.collapse.robot.ofn")],
        ),
        // The same after a command that read the imports: ROBOT 1.9.10.
        (
            [
                &["relax".to_string()],
                &merge[1..5],
                &["template".into()],
                &merge[5..],
                &["--merge-before".into(), "--collapse-import-closure".into(), "true".into()],
                &["-o".into(), out("collapse-chain.ofn")],
            ]
            .concat(),
            vec![(out("collapse-chain.ofn"), "template-merge.collapse.robot.ofn")],
        ),
        (
            [&declarations[..], &[fixture("closure-declarations-template.tsv"), "--merge-before".into(), "-o".into(), out("cd.ofn")]]
                .concat(),
            vec![(out("cd.ofn"), "closure-declarations.template.robot.ofn")],
        ),
        (
            [&declarations[..], &[fixture("closure-declarations-template-same.tsv"), "-m".into(), "-o".into(), out("cd-same.ofn")]]
                .concat(),
            vec![(out("cd-same.ofn"), "closure-declarations.as-changed.robot.ofn")],
        ),
    ];
    for (args, expected) in &runs {
        let run = bin().args(args).output().unwrap();
        assert!(run.status.success(), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
        for (file, robot) in expected {
            assert_eq!(std::fs::read_to_string(file).unwrap(), fixture_text(robot), "{args:?}: {file}");
        }
    }
    let table = fixture("template-merge.tsv");
    for (args, message, written) in [
        (
            [&merge[..], &["--merge-before".into(), "--merge-after".into(), "-o".into(), out("both.ofn")]].concat(),
            "MERGE ERROR merge-before and merge-after cannot be combined",
            None,
        ),
        (
            vec!["template".into(), "-t".into(), table.clone(), "--merge-before".into(), "-o".into(), out("alone.ofn")],
            "--merge-before has no input ontology to merge into",
            None,
        ),
        (
            vec!["template".into(), "-t".into(), table.clone(), "--merge-after".into(), "-o".into(), out("alone-after.ofn")],
            "--merge-after has no input ontology to merge into",
            Some(out("alone-after.ofn")),
        ),
    ] {
        let run = bin().args(&args).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && stderr.contains(message), "{args:?}: {stderr}");
        let output = args.last().unwrap();
        match written {
            Some(file) => assert_eq!(std::fs::read_to_string(file).unwrap(), fixture_text("template-merge.after.robot.ofn")),
            None => assert!(!std::path::Path::new(output).exists(), "{args:?} wrote {output}"),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `owltools … --run-reasoner -u` lists, after the unsatisfiable count, every
/// direct superclass the reasoner infers that no `SubClassOf` asserts, and every
/// named equivalence — each class as its id and quoted label, or its id twice
/// when it has none. The classes come in the order owltools 2020-04-06
/// (OWLAPI 4.5.6, Trove 3.0.3) lists them, the same three times over: not
/// IRI order.
#[test]
fn owltools_run_reasoner_lists_inferences_in_hash_set_order() {
    let inp = tmp("run-reasoner.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://purl.obolibrary.org/obo/>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://purl.obolibrary.org/obo/x.owl>\n\
         Declaration(Class(:X_1))\n\
         Declaration(Class(:X_2))\n\
         Declaration(Class(:X_3))\n\
         Declaration(Class(:X_4))\n\
         Declaration(Class(:X_5))\n\
         Declaration(Class(:X_6))\n\
         Declaration(Class(:X_8))\n\
         Declaration(Class(:X_9))\n\
         Declaration(ObjectProperty(:BFO_0000050))\n\
         AnnotationAssertion(rdfs:label :X_1 \"one\")\n\
         AnnotationAssertion(rdfs:label :X_2 \"two\")\n\
         AnnotationAssertion(rdfs:label :X_3 \"three\")\n\
         AnnotationAssertion(rdfs:label :X_4 \"four\")\n\
         AnnotationAssertion(rdfs:label :X_5 \"five\")\n\
         AnnotationAssertion(rdfs:label :X_6 \"six\")\n\
         AnnotationAssertion(rdfs:label :X_8 \"eight\")\n\
         EquivalentClasses(:X_1 ObjectIntersectionOf(:X_2 ObjectSomeValuesFrom(:BFO_0000050 :X_3)))\n\
         SubClassOf(:X_4 :X_2)\n\
         EquivalentClasses(:X_5 :X_6)\n\
         SubClassOf(:X_8 :X_2)\n\
         SubClassOf(:X_8 ObjectSomeValuesFrom(:BFO_0000050 :X_3))\n\
         SubClassOf(:X_9 :X_2)\n\
         SubClassOf(:X_9 ObjectSomeValuesFrom(:BFO_0000050 :X_3))\n\
         )\n",
    )
    .unwrap();
    let out = bin()
        .args(["owltools", "--no-debug", inp.to_str().unwrap(), "--silence-elk", "--run-reasoner", "-r", "elk", "-u"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "NUMBER_OF_UNSATISFIABLE_CLASSES: 0\n\
         all inferences\n\
         Consistent? true\n\
         INFERENCE: X:9 X:9 SubClassOf X:1 'one'\n\
         INFERENCE: X:8 'eight' SubClassOf X:1 'one'\n\
         INFERENCE: X:6 'six' EquivalentTo X:5 'five'\n\
         INFERENCE: X:5 'five' EquivalentTo X:6 'six'\n\
         INFERENCE: X:1 'one' SubClassOf X:2 'two'\n"
    );
}

/// A `SELECT DISTINCT` over one pattern with only its predicate bound, and one
/// over a UNION of single-pattern groups, come out in the order the graph
/// answers them: each branch in turn from the index its bound terms select,
/// each value at its first appearance. A literal and an IRI with the same text
/// are two rows. The expected tables are ROBOT 1.9.10's (ODK v1.6.1), the same
/// three times over.
#[test]
fn query_answers_predicate_scans_and_unions_in_index_order() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-order");
    for (query, expected) in [("contributors.sparql", "contributors.robot.csv"), ("seed.sparql", "seed.robot.csv")] {
        let out = tmp(expected);
        let run = bin()
            .args(["query", "-f", "csv", "-i"])
            .arg(fixtures.join("contributors.ofn"))
            .arg("--query")
            .arg(fixtures.join(query))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(expected)).unwrap(),
            "{query}"
        );
    }
}

/// `ORDER BY`, `MIN` and `MAX` put terms in one order: an unbound value, then
/// IRIs, then literals; two plain strings by text, two numbers by value, two
/// tagged strings by tag and then text; and literals of different kinds as they
/// are written — by lexical form, a plain string before a tagged one before a
/// typed one. Each table is ROBOT 1.9.10's (ODK v1.6.1), the same three times
/// over.
#[test]
fn query_sorts_terms_by_value_within_a_kind_and_as_written_across_kinds() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-order");
    for name in [
        "plain", "plain-desc", "tagged", "tagged-desc", "numbers", "numbers-desc", "kinds", "kinds-desc", "grouped",
        "unbound", "extremes",
    ] {
        let out = tmp(&format!("sorted-{name}.tsv"));
        let run = bin()
            .args(["query", "-i"])
            .arg(fixtures.join("sorted.ofn"))
            .arg("--query")
            .arg(fixtures.join(format!("sorted-{name}.sparql")))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(format!("sorted-{name}.robot.tsv"))).unwrap(),
            "{name}"
        );
    }
}

/// The rows of a query nothing sorts come out in the order the graph finds its
/// solutions in, through every shape of a pattern: the most selective pattern
/// first, a filter cutting its block, `IN` and `VALUES` taking their nodes in
/// turn, optionals, unions, paths, and what `OFFSET` and `LIMIT` keep. A group
/// puts its values together in that order, and a constructed graph is built in it.
/// `ORDER BY` puts blank nodes in the order of their names, which are numbered as
/// the ontology's RDF numbers them. Each table is ROBOT 1.9.11's, the same four
/// times over; its blank nodes, whose labels are new on each run, are named by the
/// place they first appear at.
#[test]
fn query_gives_rows_in_the_order_the_graph_finds_them() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-rows");
    let mut names: Vec<String> = std::fs::read_dir(&fixtures)
        .unwrap()
        .filter_map(|f| f.unwrap().file_name().to_str().unwrap().strip_suffix(".sparql").map(str::to_string))
        .collect();
    names.sort();
    assert_eq!(names.len(), 26);
    let mut differ = Vec::new();
    for name in &names {
        let (stem, format) = name.strip_suffix(".ttl").map_or((name.as_str(), "tsv"), |stem| (stem, "ttl"));
        let out = tmp(&format!("rows-{name}.{format}"));
        let run = bin()
            .args(["query", "--format", format, "--input"])
            .arg(fixtures.join(stem.split('.').next().unwrap()).with_extension("ofn"))
            .arg("--query")
            .arg(fixtures.join(format!("{name}.sparql")))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let want = std::fs::read_to_string(fixtures.join(format!("{stem}.robot.{format}"))).unwrap();
        if std::fs::read_to_string(&out).unwrap() != want {
            differ.push(name);
        }
        let _ = std::fs::remove_file(&out);
    }
    assert!(differ.is_empty(), "rows in another order, or other rows: {differ:?}");
}

/// The graph a query reads states what the ontology's RDF states, each blank node
/// numbered as the RDF numbers it: sorted, every statement of a document with
/// rules, annotations of annotations, axioms over properties and over many
/// members, and twin axioms, is ROBOT 1.9.11's row for row, the same three times
/// over (its blank nodes named by the place they first appear at).
#[test]
fn query_numbers_the_blank_nodes_of_a_graph_as_the_ontology_s_rdf_does() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for document in [
        "swrl-rules.ofn",
        "rdf-nested-annotations.ofn",
        "rdf-property-axioms.ofn",
        "rdf-nary-axioms.ofn",
        "axiom-twins.ofn",
        "explain-literals.ofn",
    ] {
        let out = tmp(&format!("graph-{document}.tsv"));
        let run = bin()
            .args(["query", "--input"])
            .arg(fixtures.join("robot-1.9.11").join(document))
            .arg("--query")
            .arg(fixtures.join("query-rows/union.sorted.sparql"))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{document}: {}", String::from_utf8_lossy(&run.stderr));
        let want = fixtures.join(format!("query-rows/graphs/{document}.robot.tsv"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), std::fs::read_to_string(want).unwrap(), "{document}");
        let _ = std::fs::remove_file(&out);
    }
}

/// A CONSTRUCT whose block opens with a path to a fixed node (`?sub
/// rdfs:subClassOf* <C>`) takes its solutions in the order that path is walked
/// back from the node, whichever variable the template's subject is, and
/// `--format ttl` writes the subjects in the order the graph built that way
/// holds them. The fixture is 20 human proteins of PRO with their ancestors,
/// and the expected file is ROBOT 1.9.10's (ODK v1.6.1), the same three times
/// over.
#[test]
fn query_writes_a_constructed_graph_as_turtle_in_the_order_its_leading_path_is_walked() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-order");
    let out = tmp("construct-path.ttl");
    let run = bin()
        .args(["query", "--format", "ttl", "--input"])
        .arg(fixtures.join("construct-path.ofn"))
        .arg("--query")
        .arg(fixtures.join("construct-path.sparql"))
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let (got, want) = (
        std::fs::read_to_string(&out).unwrap(),
        std::fs::read_to_string(fixtures.join("construct-path.robot.ttl")).unwrap(),
    );
    let _ = std::fs::remove_file(&out);
    let subjects = |text: &str| -> Vec<String> {
        text.lines().filter(|l| l.starts_with("PR:")).map(|l| l.split_whitespace().next().unwrap().to_string()).collect()
    };
    assert_eq!(subjects(&got), subjects(&want), "the subjects are written in another order");
    assert_eq!(got, want);
}

/// A local name or a prefix of one character is a name like any other: written
/// after its prefix where the character may start a name (`:B`, `:1`, `:_`,
/// `o:a`), and as a whole IRI where it may not (`<…/->`). The expected bytes are
/// ROBOT 1.9.10's (ODK v1.6.1).
#[test]
fn query_writes_names_and_prefixes_of_one_character_as_turtle() {
    let input = tmp("one-character-names.ttl");
    std::fs::write(
        &input,
        "@prefix : <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://example.org/o> a owl:Ontology .
:B a owl:Class ; rdfs:label \"X amount\" ; rdfs:seeAlso <http://example.org/_> , <http://example.org/1> , <http://example.org/-> , <http://example.org/é> , <http://example.org/.>, <http://example.org/a.>, <http://example.org/> , <http://example.org/ab> , <http://other.org/a>, <http://other.org/->  .
:AB a owl:Class ; rdfs:label \"two\" .
",
    )
    .unwrap();
    let prologue = "PREFIX : <http://example.org/>
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX o: <http://other.org/>
";
    let prefixes = "@prefix :      <http://example.org/> .
@prefix rdfs:  <http://www.w3.org/2000/01/rdf-schema#> .
@prefix o:     <http://other.org/> .
";
    for (name, query, graph) in [
        (
            "literal",
            "CONSTRUCT { ?c :m ?l } WHERE { ?c rdfs:label ?l . FILTER(?c = :B) }",
            ":B      :m      \"X amount\" .",
        ),
        (
            "iris",
            "CONSTRUCT { ?c rdfs:seeAlso ?l } WHERE { ?c rdfs:seeAlso ?l }",
            ":B      rdfs:seeAlso  <http://example.org/.> , :1 , : , <http://example.org/-> , o:a , <http://other.org/-> , :ab , :_ , :é , <http://example.org/a.> .",
        ),
    ] {
        let (rq, out) = (tmp(&format!("one-character-{name}.rq")), tmp(&format!("one-character-{name}.ttl")));
        std::fs::write(&rq, format!("{prologue}{query}\n")).unwrap();
        let run = bin().args(["query", "-i"]).arg(&input).arg("--query").arg(&rq).arg(&out).output().unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), format!("{prefixes}\n{graph}\n"), "{name}");
    }
}

/// Which terms of two sides of a query join. A side that is looked up in the graph finds
/// the literals of a number's value and a language tag in any letters, and has the term it
/// was looked up by. Two sides that are compared, as two `VALUES` blocks, a subquery with
/// a `LIMIT`, and what an `OPTIONAL` or an `EXISTS` holds of its own, join by the same
/// term alone: `1` is not `01`. scripts/gen_query_joins_fixture.sh records the solutions.
#[test]
fn query_joins_terms_by_value_only_where_it_looks_one_up() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-joins");
    let read = |name: &str| std::fs::read_to_string(fixtures.join(name)).unwrap();
    let (prefixes, queries, answers) = (read("prefixes.sparql"), read("queries.txt"), read("answers.out"));
    let answers: Vec<&str> = answers.split("==> ").skip(1).map(|a| a.split_once('\n').unwrap().1).collect();
    assert_eq!(answers.len(), queries.lines().count());
    let ask = |at: usize, query: &str| -> Option<String> {
        let (asked, written) = (tmp(&format!("join-{at}.rq")), tmp(&format!("join-{at}.tsv")));
        std::fs::write(&asked, format!("{prefixes}{query}\n")).unwrap();
        let mut om = bin();
        om.args(["query", "-i"]).arg(fixtures.join("values.ttl")).arg("--query").args([&asked, &written]);
        let out = om.output().unwrap();
        assert!(out.status.success(), "{query}\n{}", String::from_utf8_lossy(&out.stderr));
        let given = std::fs::read_to_string(&written).unwrap();
        // The solutions in the order of their text, below their header.
        let mut lines: Vec<&str> = given.lines().collect();
        if let Some(solutions) = lines.get_mut(1..) {
            solutions.sort_unstable();
        }
        let given: String = lines.iter().map(|line| format!("{line}\n")).collect();
        (given != answers[at]).then(|| format!("{}: {query}\n--- recorded\n{}--- given\n{given}", at + 1, answers[at]))
    };
    let asked: Vec<(usize, &str)> = queries.lines().enumerate().collect();
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let ask = &ask;
        let parts: Vec<_> = asked
            .chunks(asked.len().div_ceil(4))
            .map(|part| scope.spawn(move || part.iter().filter_map(|&(at, q)| ask(at, q)).collect::<Vec<_>>()))
            .collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong.join("\n"));
}

/// A `GROUP BY` query with no `ORDER BY` writes its groups in the order the
/// grouping hash table hands them back in: by the slot of the key's hash, and
/// within a slot in the order the groups were first reached in, whatever the key
/// is, or that of a tree over their hashes where many share it (`crowded-slots`). The
/// groups a `HAVING` leaves out count towards the table's size, and
/// `DISTINCT`, `LIMIT` and `OFFSET` are of the rows in that order. A key without a
/// name is hashed under the one the query numbers it by, and a subquery's groups
/// come out of a table of their own, wherever the subquery stands. A subquery that
/// does not group (`plain-subquery…`) is asked for each solution before it, a filter
/// on what it shows tried inside it, and a `DISTINCT` one gives each solution once. One
/// with an `ORDER BY` (`sorted-subquery…`) is answered first, and the solutions beside it
/// are looked up for each of its rows. The
/// expected files are ROBOT 1.9.10's (ODK v1.6.1), and from `large-integers` on and of
/// `crowded-slots` ROBOT 1.9.11's, the same three times over.
#[test]
fn query_writes_groups_in_the_order_the_grouping_table_holds_them() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-groups");
    for name in [
        "types",
        "crowded-slots",
        "parents",
        "joined",
        "of-classes",
        "filtered",
        "having",
        "limited",
        "hidden-key",
        "hidden-distinct",
        "union",
        "integers",
        "decimals",
        "dates",
        "large-integers",
        "quotients",
        "values-after",
        "unnamed-key",
        "unnamed-key-having",
        "subquery",
        "subquery-alone",
        "subquery-filtered",
        "subquery-first",
        "subquery-last",
        "subquery-having",
        "subquery-limited",
        "subquery-minus",
        "subquery-nested",
        "subquery-optional",
        "subqueries",
        "over-subquery",
        "plain-subquery",
        "plain-subquery-distinct",
        "plain-subquery-filtered",
        "plain-subquery-one-of",
        "plain-subquery-nested",
        "plain-subquery-hides",
        "plain-subquery-optional",
        "plain-subquery-union",
        "plain-subquery-whole",
        "plain-subquery-computed",
        "plain-subquery-over-groups",
        "plain-subquery-grouped",
        "sorted-subquery",
        "sorted-subquery-alone",
        "sorted-subquery-distinct",
        "sorted-subquery-filtered",
        "sorted-subquery-first",
        "sorted-subquery-grouped",
        "sorted-subquery-groups",
        "sorted-subquery-hides",
        "sorted-subquery-limited",
        "sorted-subquery-optional",
        "sorted-subquery-tied",
        "sorted-subquery-union",
    ] {
        let out = tmp(&format!("groups-{name}.tsv"));
        let run = bin()
            .args(["query", "-i"])
            .arg(fixtures.join("groups.ofn"))
            .arg("--query")
            .arg(fixtures.join(format!("{name}.sparql")))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(format!("{name}.robot.tsv"))).unwrap(),
            "{name}"
        );
    }
}

/// A CONSTRUCT's graph as RDF/XML and as JSON-LD: which nodes are written inside
/// others, which are announced and written on their own, in what order, under what
/// prefixes and terms. The `.robot.*` files are ROBOT 1.9.11's, the same eight
/// times over.
#[test]
fn query_lays_out_a_graph_as_rdf_xml_and_as_json_ld() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-graphs");
    for name in [
        "blank-node-loop",
        "cycles",
        "default-prefix",
        "kinds",
        "labels",
        "list-of-numbers",
        "lists",
        "long-names",
        "members",
        "more-xml-literals",
        "numbers",
        "other-namespaces",
        "own-prefixes",
        "terms",
        "text",
        "typed-blank-node",
        "types",
        "xml-literals",
    ] {
        for format in ["xml", "jsonld"] {
            let out = tmp(&format!("graphs-{name}.{format}"));
            let run = bin()
                .args(["query", "--format", format, "-i"])
                .arg(fixtures.join("graph.ofn"))
                .arg("--query")
                .arg(fixtures.join(format!("{name}.sparql")))
                .arg(&out)
                .output()
                .unwrap();
            assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(
                std::fs::read_to_string(&out).unwrap(),
                std::fs::read_to_string(fixtures.join(format!("{name}.robot.{format}"))).unwrap(),
                "{name} as {format}"
            );
        }
    }
}

/// A constructed graph is written with the prefixes the query declares, resolved
/// against its `BASE` and in the order a map of them has: not one in a comment or a
/// text, and each one whatever words its name or IRI holds. `CONSTRUCT WHERE { … }`
/// has its pattern for a template. The `.robot.*` files are ROBOT 1.9.11's, the same
/// three times over.
#[test]
fn query_writes_a_graph_with_the_prefixes_the_query_declares() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-graphs");
    for name in ["declared-prefixes", "pattern-for-template", "many-prefixes"] {
        for format in ["ttl", "xml", "jsonld"] {
            let out = tmp(&format!("prefixes-{name}.{format}"));
            let run = bin()
                .args(["query", "--format", format, "-i"])
                .arg(fixtures.join("graph.ofn"))
                .arg("--query")
                .arg(fixtures.join(format!("{name}.sparql")))
                .arg(&out)
                .output()
                .unwrap();
            assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(
                std::fs::read_to_string(&out).unwrap(),
                std::fs::read_to_string(fixtures.join(format!("{name}.robot.{format}"))).unwrap(),
                "{name} as {format}"
            );
        }
    }
}

/// A language tag is written with the letters the query has. Two spellings of one tag
/// are two terms: two rows, two groups, two to `DISTINCT` and to `MINUS`. An operator
/// takes them for one language, and so does a triple pattern, which finds a text of the
/// ontology, whose tags are in lower case, by any spelling. The `.robot.*` files are
/// ROBOT 1.9.11's, the same three times over.
#[test]
fn query_writes_a_language_tag_as_the_query_spells_it() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-languages");
    let mut answers: Vec<String> = std::fs::read_dir(&fixtures)
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().to_str().filter(|n| n.contains(".robot.")).map(str::to_owned))
        .collect();
    answers.sort();
    assert_eq!(answers.len(), 14);
    for answer in answers {
        let (name, format) = answer.split_once(".robot.").unwrap();
        let out = tmp(&format!("languages-{name}.{format}"));
        let run = bin()
            .args(["query", "-i"])
            .arg(fixtures.join("languages.ofn"))
            .arg("--query")
            .arg(fixtures.join(format!("{name}.sparql")))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let robot = std::fs::read_to_string(fixtures.join(&answer)).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), robot, "{name}");
    }
}

/// A graph is written with the same bytes on every run in each format, whatever
/// blank nodes the template makes: the ones it does not name have no name of their
/// own for the order to rest on.
#[test]
fn query_writes_a_template_s_blank_nodes_with_the_same_bytes_on_every_run() {
    let graph = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-graphs/graph.ofn");
    let query = tmp("template-nodes.sparql");
    std::fs::write(
        &query,
        "PREFIX : <http://x.org/> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> CONSTRUCT { \
         ?s :q [ :r ?l ; :s [ :t ?s ] ] . [ :u ?l ] :v ( ?s ( ?l ) ) } WHERE { ?s rdfs:label ?l }",
    )
    .unwrap();
    for format in ["ttl", "nt", "xml", "jsonld"] {
        let out = tmp(&format!("template-nodes.{format}"));
        let run = || {
            let run =
                bin().args(["query", "--format", format, "-i"]).arg(&graph).arg("--query").arg(&query).arg(&out).output();
            assert!(run.unwrap().status.success());
            std::fs::read_to_string(&out).unwrap()
        };
        let first = run();
        for i in 1..6 {
            assert_eq!(run(), first, "{format}, run {i}");
        }
    }
}

/// `om arq --results tsv` writes the variables whether or not there is a row, and
/// a number or a boolean bare where Turtle has it so. The expected tables are Jena
/// `arq` 6.2.0's.
#[test]
fn arq_writes_a_table_of_solutions() {
    let data = tmp("arq-table.ttl");
    std::fs::write(
        &data,
        "@prefix : <http://example.org/> .\n\
         @prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n\
         :L :n 42 ; :d 1.50 ; :e 1e0 ; :b true ; :w \"2\"^^xsd:decimal ; :f \"1.5\"^^xsd:float ;\n\
         :g \"3\"^^xsd:int ; :h \"1\"^^xsd:boolean ; :t \"tab\\there \" ; :c \"colour\"@en .\n",
    )
    .unwrap();
    const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
    let long = format!(
        "?w\t?f\t?g\t?h\n\"2\"^^<{XSD}decimal>\t\"1.5\"^^<{XSD}float>\t\"3\"^^<{XSD}int>\t\"1\"^^<{XSD}boolean>\n"
    );
    for (name, query, expected) in [
        ("bare", "SELECT ?n ?d ?e ?b WHERE { :L :n ?n ; :d ?d ; :e ?e ; :b ?b }", "?n\t?d\t?e\t?b\n42\t1.50\t1e0\ttrue\n"),
        ("long", "SELECT ?w ?f ?g ?h WHERE { :L :w ?w ; :f ?f ; :g ?g ; :h ?h }", &long),
        ("text", "SELECT ?t ?c ?u WHERE { :L :t ?t ; :c ?c }", "?t\t?c\t?u\n\"tab\\there \"\t\"colour\"@en\t\n"),
        ("none", "SELECT ?c ?l WHERE { ?c :nosuch ?l }", "?c\t?l\n"),
        ("ask", "ASK { :L :n 42 }", "?_askResult\ntrue\n"),
    ] {
        let file = tmp(&format!("arq-{name}.rq"));
        std::fs::write(&file, format!("PREFIX : <http://example.org/>\n{query}\n")).unwrap();
        let file = file.to_str().unwrap();
        for results in [
            &["--query", file, "--results", "tsv"][..],
            &["--results=tsv", "--query", file],
            &["--results", "tsv", file],
        ] {
            let run = bin().arg("arq").arg("--data").arg(&data).args(results).output().unwrap();
            assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(String::from_utf8_lossy(&run.stdout), expected, "{name} {results:?}");
        }
    }
}

/// `om arq` writes an answer in the form `--results` names, and as text where it names
/// none: a table with every kind of term in it, IRIs with the query's prefixes in the
/// text form, one without rows, one without columns, and an `ASK`. A language tag is
/// written as it usually is, in the data and in the query. The `.jena.*` files are Jena
/// `arq` 6.2.0's.
#[test]
fn arq_writes_an_answer_in_the_form_it_is_asked_for() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/arq-results");
    let mut answers: Vec<String> = std::fs::read_dir(&fixtures)
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().to_str().filter(|n| n.contains(".jena.")).map(str::to_owned))
        .collect();
    answers.sort();
    assert_eq!(answers.len(), 53);
    let run = |name: &str, results: &[&str]| {
        let query = fixtures.join(format!("{name}.sparql"));
        let run = bin().args(["arq", "--data"]).arg(fixtures.join("data.ttl")).arg("--query").arg(query).args(results).output();
        run.unwrap()
    };
    for answer in &answers {
        let (name, form) = answer.split_once(".jena.").unwrap();
        let jena = std::fs::read_to_string(fixtures.join(answer)).unwrap();
        let mut spelled = vec![vec!["--results", form]];
        match form {
            "text" => spelled.push(vec![]),
            "json" => spelled.push(vec!["--results=SRJ"]),
            _ => {}
        }
        for results in spelled {
            let run = run(name, &results);
            assert!(run.status.success(), "{answer}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(String::from_utf8_lossy(&run.stdout), jena, "{answer} {results:?}");
        }
    }
    for (name, results, message) in [
        ("terms", "table", "Unrecognized output format: table"),
        ("holds", "table", "Unrecognized output format: table"),
        ("terms", "ttl", "written as text, csv, tsv, json or xml, and not as ttl"),
        ("holds", "ttl", "written as text, csv, tsv, json or xml, and not as ttl"),
        ("holds", "count", "an ASK has no solutions to count"),
    ] {
        let run = run(name, &["--results", results]);
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && said.contains(message), "{name} {results}: {said}");
        assert!(run.stdout.is_empty(), "{name} {results} wrote an answer");
    }
}

/// The same query over the same files gives the same bytes from `om arq`: a blank node
/// has no name of its own, and is numbered where the answer first mentions it. Two files
/// that use one label for a node have two nodes.
#[test]
fn arq_names_blank_nodes_alike_on_every_run() {
    let (one, two) = (tmp("arq-nodes-1.ttl"), tmp("arq-nodes-2.nt"));
    std::fs::write(
        &one,
        "@prefix : <http://x.org/> .\n:a :p [ :r 1 ] , [ :r 2 ] , _:n . _:n :r 3 .\n:b :p [ :r 4 ] , [ :r 5 ] , _:n .\n",
    )
    .unwrap();
    std::fs::write(&two, "<http://x.org/c> <http://x.org/p> _:n .\n").unwrap();
    let prefix = "PREFIX : <http://x.org/>";
    let sorted = "?s\t?x\n<http://x.org/a>\t_:b0\n<http://x.org/a>\t_:b1\n<http://x.org/a>\t_:b2\n\
                  <http://x.org/b>\t_:b2\n<http://x.org/b>\t_:b3\n<http://x.org/b>\t_:b4\n<http://x.org/c>\t_:b5\n";
    for (query, want) in [
        ("SELECT ?s ?x WHERE { ?s :p ?x } ORDER BY ?s ?x", Some(sorted)),
        ("SELECT ?x WHERE { ?s :p ?x }", None),
        ("SELECT ?x (COUNT(?s) AS ?n) WHERE { ?s :p ?x } GROUP BY ?x", None),
        ("SELECT DISTINCT ?x WHERE { ?s :p ?x . ?x :r ?n }", None),
        ("CONSTRUCT { ?s :made [ :from ?x ; :as _:t ] } WHERE { ?s :p ?x }", None),
        ("CONSTRUCT { ?x :of ?s } WHERE { ?s :p ?x }", None),
    ] {
        let run = || {
            let query = format!("{prefix} {query}");
            let run = bin().args(["arq", "--results=tsv", "--data"]).arg(&one).arg("--data").arg(&two).args(["-e", &query]).output();
            let run = run.unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            String::from_utf8(run.stdout).unwrap()
        };
        let first = run();
        assert!(first.contains("_:b0") && !first.contains("genid"), "{query}:\n{first}");
        if let Some(want) = want {
            assert_eq!(first, want, "{query}");
        }
        for i in 1..5 {
            assert_eq!(run(), first, "{query}, run {i}");
        }
    }
}

/// RDF/XML has no way to write a property whose IRI ends in no XML name, or a
/// character XML does not have, so a graph with one is refused by name.
#[test]
fn query_refuses_a_graph_rdf_xml_cannot_hold() {
    let graph = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-graphs/graph.ofn");
    for (name, triple, message) in [
        ("property", "<http://x.org/a> <http://x.org/123> 1", "<http://x.org/123> cannot be written in RDF/XML"),
        ("character", "<http://x.org/a> <http://x.org/b> \"\\u0001\"", "the character U+0001 cannot be written in XML"),
    ] {
        let query = tmp(&format!("refused-{name}.sparql"));
        std::fs::write(&query, format!("CONSTRUCT {{ {triple} }} WHERE {{ }}")).unwrap();
        let out = tmp(&format!("refused-{name}.xml"));
        let run =
            bin().args(["query", "--format", "xml", "-i"]).arg(&graph).arg("--query").arg(&query).arg(&out).output();
        let run = run.unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && said.contains(message), "{name}: {said}");
    }
}

/// A subject's triples are all written however many it has, one whose value has no
/// place of its own among them included.
#[test]
fn query_writes_every_triple_of_a_subject_that_has_many() {
    let graph = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-graphs/graph.ofn");
    let query = tmp("many-triples.sparql");
    std::fs::write(
        &query,
        "PREFIX : <http://x.org/> PREFIX xsd: <http://www.w3.org/2001/XMLSchema#> \
         CONSTRUCT { :a :v 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, \"2020\"^^xsd:gYear, \"few\"^^xsd:integer } WHERE { }",
    )
    .unwrap();
    for format in ["ttl", "nt", "xml", "jsonld"] {
        let out = tmp(&format!("many-triples.{format}"));
        let run =
            bin().args(["query", "--format", format, "-i"]).arg(&graph).arg("--query").arg(&query).arg(&out).output();
        assert!(run.unwrap().status.success());
        let written = std::fs::read_to_string(&out).unwrap();
        assert!(written.contains("2020") && written.contains("few"), "{format}:\n{written}");
    }
}

/// A literal keeps the spelling and the datatype it has in the document, and two
/// spellings of one number or time are two terms: two rows, two groups, two to
/// `DISTINCT` and to `MINUS`, and in a `VALUES` or a subquery's join. An operator
/// compares their value, and so does a triple pattern whose object is known, be it
/// written in the query or bound by the pattern before it. The expected files are
/// ROBOT 1.9.10's (ODK v1.6.1), the same three times over.
#[test]
fn query_keeps_the_spelling_of_a_number_and_matches_its_value() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-spellings");
    for name in [
        "rows",
        "counts",
        "distinct",
        "grouped",
        "sorted",
        "handed-on",
        "aggregated",
        "compared",
        "constant",
        "constants",
        "joined",
        "joined-back",
        "optional",
        "not-exists",
        "minus",
        "values",
        "subquery",
    ] {
        let out = tmp(&format!("spellings-{name}.tsv"));
        let run = bin()
            .args(["query", "-i"])
            .arg(fixtures.join("spellings.ofn"))
            .arg("--query")
            .arg(fixtures.join(format!("{name}.sparql")))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(format!("{name}.robot.tsv"))).unwrap(),
            "{name}"
        );
    }
}

/// How a query writes the numbers it computes: a decimal with a fraction whether it
/// is whole or not and with every digit it has, a quotient that does not end to 24
/// digits, a double with an exponent, and a float with a fraction. What is cast from
/// text keeps its spelling, what is handed on keeps the one it has, a sum of one
/// number among it, and a part of a date is as the date has it. A sign right ahead of
/// a number is part of it, operators of one kind are worked out from the left, and
/// `SUBSTR` counts places before the first character. As ROBOT 1.9.11 answers each
/// query over `numbers.ttl`.
#[test]
fn a_computed_number_is_written_with_its_fraction_and_exponent() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/computed-numbers");
    let mut queries: Vec<String> = std::fs::read_dir(&fixtures)
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().to_str()?.strip_suffix(".sparql").map(str::to_owned))
        .collect();
    queries.sort();
    assert_eq!(queries.len(), 32);
    let mut wrong = Vec::new();
    for name in queries {
        let ext = if name == "constructed" { "ttl" } else { "tsv" };
        let out = tmp(&format!("computed-{name}.{ext}"));
        let run = bin()
            .args(["query", "-i"])
            .arg(fixtures.join("numbers.ttl"))
            .arg("--query")
            .arg(fixtures.join(format!("{name}.sparql")))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let robot = std::fs::read_to_string(fixtures.join(format!("{name}.robot.{ext}"))).unwrap();
        if std::fs::read_to_string(&out).unwrap() != robot {
            wrong.push(format!("compare {name}.robot.{ext} and {}", out.display()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// An update reads a number by its value however the document writes it, and
/// writes every literal it leaves alone as it was, as ROBOT 1.9.10 does.
#[test]
fn an_update_reads_the_value_of_a_spelled_number() {
    let (input, out) = (tmp("spelled-update.ofn"), tmp("spelled-update.out.ofn"));
    std::fs::write(
        &input,
        r#"Prefix(:=<http://example.org/>)
Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
Ontology(<http://example.org/n.owl>
Declaration(Class(:T))
AnnotationAssertion(:r :T "007"^^xsd:integer)
AnnotationAssertion(:r :T "1.50"^^xsd:decimal)
AnnotationAssertion(:r :T "2"^^xsd:short)
)"#,
    )
    .unwrap();
    let update = tmp("spelled-update.ru");
    std::fs::write(
        &update,
        "PREFIX : <http://example.org/> INSERT { ?s :next ?w } WHERE { ?s :r ?v FILTER(?v = 7) BIND(?v + 1 AS ?w) }",
    )
    .unwrap();
    let run = bin().args(["query", "-i"]).arg(&input).arg("--update").arg(&update).arg("-o").arg(&out).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&out).unwrap();
    for (property, value) in [
        ("next", r#""8"^^xsd:integer"#),
        ("r", r#""007"^^xsd:integer"#),
        ("r", r#""1.50"^^xsd:decimal"#),
        ("r", r#""2"^^xsd:short"#),
    ] {
        let axiom = format!("AnnotationAssertion(<http://example.org/{property}> <http://example.org/T> {value})");
        assert!(text.contains(&axiom), "no {axiom} in\n{text}");
    }
}

/// `arq` keeps the spelling of a number and compares its value, and its triple
/// patterns match terms: `1` in one finds `1` alone. As Jena arq 4.9.0 does.
#[test]
fn arq_keeps_the_spelling_of_a_number_and_matches_the_term() {
    let data = tmp("spelled-arq.nt");
    let triple = |s: &str, v: &str| {
        format!("<http://example.org/{s}> <http://example.org/{}> \"{v}\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n", s.to_lowercase())
    };
    std::fs::write(&data, format!("{}{}{}", triple("S", "01"), triple("S", "1"), triple("T", "001"))).unwrap();
    for (pattern, want) in [
        ("?s :s ?v", "\"01\"\n\"1\"\n"),
        ("?s :s ?v FILTER(?v = 1)", "\"01\"\n\"1\"\n"),
        ("?s :s 1 , ?v", "\"01\"\n\"1\"\n"),
        ("?s :s ?v VALUES ?v { 1 001 }", "\"1\"\n"),
    ] {
        let query = format!("PREFIX : <http://example.org/> SELECT (STR(?v) AS ?text) WHERE {{ {pattern} }} ORDER BY ?text");
        let run = bin().args(["arq", "--results=tsv", "--data"]).arg(&data).args(["-e", &query]).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout), format!("?text\n{want}"), "{pattern}");
    }
}

/// Solutions an `ORDER BY` leaves equal go by every variable of the solution, in the
/// order of the variables' names: the ones the query does not show, a blank node of
/// its pattern and what an aggregate comes to among them. With `DISTINCT` and
/// conditions on what is shown alone, only what is shown is left to go by. Each
/// table is ROBOT 1.9.11's, the same three times over.
#[test]
fn query_orders_the_rows_an_order_by_leaves_equal() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-order");
    for name in [
        "aggregate", "blank-node", "distinct", "distinct-hidden", "expression", "group", "hidden-key",
        "hidden-variable", "limit", "numbers", "optional", "path", "unbound-key",
    ] {
        let out = tmp(&format!("ties-{name}.tsv"));
        let run = bin()
            .args(["query", "-i"])
            .arg(fixtures.join("ties.ttl"))
            .arg("--query")
            .arg(fixtures.join(format!("ties-{name}.sparql")))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(format!("ties-{name}.robot.tsv"))).unwrap(),
            "{name}"
        );
    }
}

/// `verify` and `report` give a query's rows in the order `query` does, and a report
/// writes a number with its datatype. Each file is ROBOT 1.9.11's, the same three
/// times over.
#[test]
fn verify_and_report_give_a_querys_rows_in_its_order() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-order");
    let dir = tmp("verified-rows");
    let run = bin()
        .args(["verify", "--fail-on-violation", "false", "-i"])
        .arg(fixtures.join("ties.ttl"))
        .arg("--queries")
        .args([fixtures.join("verified-rows.sparql"), fixtures.join("verified-groups.sparql")])
        .arg("--output-dir")
        .arg(&dir)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    for name in ["verified-rows", "verified-groups"] {
        assert_eq!(
            std::fs::read_to_string(dir.join(format!("{name}.csv"))).unwrap(),
            std::fs::read_to_string(fixtures.join(format!("{name}.robot.csv"))).unwrap(),
            "{name}"
        );
    }

    let (profile, report) = (tmp("reported-profile.txt"), tmp("reported.tsv"));
    std::fs::write(&profile, format!("ERROR\tfile:{}\n", fixtures.join("reported.sparql").display())).unwrap();
    let run = bin()
        .args(["report", "--fail-on", "none", "-i"])
        .arg(fixtures.join("ties.ttl"))
        .arg("--profile")
        .arg(&profile)
        .arg("--output")
        .arg(&report)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&report).unwrap(),
        std::fs::read_to_string(fixtures.join("reported.robot.tsv")).unwrap()
    );
}

/// `verify` writes what each failing query found to a file named after the query, in
/// the current folder where no output folder is named or its name is empty, whether or
/// not what it found fails the command. A query that finds nothing leaves its file as it
/// was, and one that cannot be run leaves those of the queries before it. The files are
/// ROBOT 1.9.11's.
#[test]
fn verify_leaves_what_a_query_found_in_the_current_folder() {
    const FOUND: &str = "s,o\r\nhttp://e.org/a,http://e.org/b\r\n";
    let dir = tmp("verify-found");
    let cases: [(&[&str], bool, &[&str]); 6] = [
        (&["--queries", "parents.rq"], false, &["parents.csv"]),
        (&["--queries", "parents.rq", "--fail-on-violation", "false"], true, &["parents.csv"]),
        (&["--queries", "none.rq", "parents.rq", "sub/a.b.sparql"], false, &["parents.csv", "a.b.csv"]),
        (&["--queries", "parents.rq", "ask.rq"], false, &["parents.csv"]),
        (&["--output-dir", "", "--queries", "parents.rq"], false, &["parents.csv"]),
        (&["--output-dir", "sub", "--queries", "parents.rq"], false, &["sub/parents.csv"]),
    ];
    for (args, passes, found) in cases {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("x.ofn"), "Ontology(\nSubClassOf(<http://e.org/a> <http://e.org/b>)\n)\n").unwrap();
        let parents = "SELECT ?s ?o WHERE { ?s <http://www.w3.org/2000/01/rdf-schema#subClassOf> ?o }";
        for (name, text) in [
            ("parents.rq", parents),
            ("sub/a.b.sparql", parents),
            ("none.rq", "SELECT ?s WHERE { ?s a <http://nowhere> }"),
            ("ask.rq", "ASK { ?s ?p ?o }"),
            ("none.csv", "as it was\n"),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let run = bin().args(["verify", "-i", "x.ofn"]).args(args).current_dir(&dir).output().unwrap();
        assert_eq!(run.status.success(), passes, "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
        for file in ["parents.csv", "a.b.csv", "sub/parents.csv"] {
            let written = std::fs::read_to_string(dir.join(file)).ok();
            assert_eq!(written.as_deref(), found.contains(&file).then_some(FOUND), "{args:?}: {file}");
        }
        assert_eq!(std::fs::read_to_string(dir.join("none.csv")).unwrap(), "as it was\n", "{args:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `verify` counts the rows of a query, which only a `SELECT` gives: any other query
/// stops it, whether or not it finds anything, with what the queries before it
/// said. A `report` rule that is no `SELECT` stops the report. The messages are
/// ROBOT 1.9.11's.
#[test]
fn a_check_that_gives_no_rows_stops_verify_and_report() {
    let dir = tmp("no-rows");
    std::fs::create_dir_all(&dir).unwrap();
    let input = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-order/ties.ttl");
    std::fs::copy(input, dir.join("x.ttl")).unwrap();
    for (name, query) in [
        ("passes", "SELECT ?s WHERE { ?s a <http://nowhere> }"),
        ("CONSTRUCT", "CONSTRUCT { ?s ?p ?o } WHERE { ?s ?p ?o . ?s a <http://nowhere> }"),
        ("ASK", "ASK { ?s ?p ?o }"),
        ("DESCRIBE", "DESCRIBE <http://nowhere>"),
    ] {
        std::fs::write(dir.join(format!("{name}.rq")), query).unwrap();
        std::fs::write(dir.join(format!("{name}.txt")), format!("ERROR\tfile:{}/{name}.rq\n", dir.display())).unwrap();
    }
    for form in ["CONSTRUCT", "ASK", "DESCRIBE"] {
        let query = format!("{form}.rq");
        let run = bin().args(["verify", "-i", "x.ttl", "--queries", "passes.rq", &query]).current_dir(&dir).output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
        assert!(!run.status.success(), "{form}: {said}");
        assert!(said.contains("PASS Rule passes.rq: 0 violation(s)"), "{form}: {said}");
        assert!(said.contains(&format!("Attempt to have ResultSet from a {form} query")), "{form}: {said}");
        assert!(!said.contains(&format!("Rule {query}")), "{form}: {said}");

        let profile = format!("{form}.txt");
        let run = bin()
            .args(["report", "-i", "x.ttl", "--fail-on", "none", "--output", "out.tsv", "--profile", &profile])
            .current_dir(&dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && !dir.join("out.tsv").exists(), "{form}: {said}");
        assert!(said.contains(&format!("MISSING ENTITY BINDING query '{form}'")), "{form}: {said}");
    }
}

/// Numbers sort by value among themselves and as written against a string, so
/// over values of several kinds the comparison is no total order: `2` comes
/// before `10`, `10` before `"1x"`, and `"1x"` before `2`. Such a query is
/// answered all the same, every row once, and the same way each time.
#[test]
fn query_sorts_values_whose_comparison_is_no_total_order() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-order");
    let rq = tmp("mixed-sorted.rq");
    std::fs::write(&rq, "PREFIX : <http://example.org/>\nSELECT ?s ?v WHERE { ?s :p ?v } ORDER BY ?v\n").unwrap();
    let answer = |n: usize| {
        let out = tmp(&format!("mixed-sorted-{n}.tsv"));
        let run = bin()
            .args(["query", "-i"])
            .arg(fixtures.join("mixed.ofn"))
            .arg("--query")
            .arg(&rq)
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        std::fs::read_to_string(&out).unwrap()
    };
    let first = answer(1);
    assert_eq!(first.lines().count(), 38, "a header and a row for each of the 37 values:\n{first}");
    assert_eq!(first, answer(2));
}

/// A query reads an inverse property expression that several statements name
/// as one node: `:q`'s super-property `ObjectInverseOf(:u)`, which an
/// annotated axiom's reification also names, is the node stating its inverse.
/// As ROBOT 1.9.11 answers over `span-gaps-properties`.
#[test]
fn a_query_joins_through_a_node_several_statements_name() {
    for (name, query) in [
        (
            "inverse-supers",
            "SELECT ?sub ?inverse WHERE { ?sub rdfs:subPropertyOf ?super . ?super owl:inverseOf ?inverse } \
             ORDER BY ?sub ?inverse",
        ),
        (
            "inverse-targets",
            "SELECT ?source ?inverse WHERE { ?axiom owl:annotatedSource ?source ; owl:annotatedTarget ?target . \
             ?target owl:inverseOf ?inverse } ORDER BY ?source ?inverse",
        ),
    ] {
        let rq = tmp(&format!("{name}.rq"));
        std::fs::write(
            &rq,
            format!(
                "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nPREFIX owl: <http://www.w3.org/2002/07/owl#>\n{query}\n"
            ),
        )
        .unwrap();
        let out = tmp(&format!("{name}.csv"));
        let run = bin()
            .args(["query", "-i"])
            .arg(robot_fixture("span-gaps-properties.ofn"))
            .arg("--query")
            .arg(&rq)
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            fixture_text(&format!("span-gaps-properties.{name}.robot.csv")),
            "{name}"
        );
    }
}

/// The list of an annotated property chain is one node in the graph a query
/// reads: the object of the `owl:propertyChainAxiom` statement and the
/// `owl:annotatedTarget` of each of its reifications, twins included, though an
/// RDF/XML file writes it in both places. As ROBOT 1.9.10 (ODK v1.6.1) answers,
/// the same twice.
#[test]
fn a_query_reads_an_annotated_chains_list_as_one_node() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-graph");
    for name in ["chain-targets", "graph-size"] {
        let out = tmp(&format!("annotated-chains.{name}.csv"));
        let run = bin()
            .args(["query", "-i"])
            .arg(fixtures.join("annotated-chains.ofn"))
            .arg("--query")
            .arg(fixtures.join(format!("{name}.sparql")))
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let answer = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(answer, std::fs::read_to_string(fixtures.join(format!("{name}.robot.csv"))).unwrap(), "{name}");
    }
}

/// A query reads the ontology's RDF rendering, the document a file of it holds.
/// The rendering types an entity the ontology names without declaring unless
/// an ontology it imports has it: `:q`, declared nowhere, is an object
/// property, and the chain's members, which the import declares, are not. Each
/// cell of a list is an `rdf:List`, and a document with an empty list is read.
/// As ROBOT 1.9.11 answers.
#[test]
fn a_query_reads_the_ontology_as_a_file_of_it_states_it() {
    let dir = tmp("query-rendering");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("imp.ofn"),
        "Prefix(:=<http://example.org/c#>)\nOntology(<http://example.org/imp.owl>\n\
         Declaration(ObjectProperty(:bfo50))\nDeclaration(ObjectProperty(:bfo51))\n)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("root.ofn"),
        "Prefix(:=<http://example.org/c#>)\nOntology(<http://example.org/root.owl>\n\
         Import(<http://example.org/imp.owl>)\nDeclaration(Class(:A))\nDeclaration(ObjectProperty(:p))\n\
         SubObjectPropertyOf(ObjectPropertyChain(:bfo50 :bfo51) :p)\nSubClassOf(:A ObjectSomeValuesFrom(:q :A))\n)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         \x20   <uri name=\"http://example.org/imp.owl\" uri=\"imp.ofn\"/>\n</catalog>\n",
    )
    .unwrap();
    let query = |input: &std::path::Path, sparql: &str, name: &str| -> String {
        let rq = dir.join(format!("{name}.rq"));
        std::fs::write(&rq, sparql).unwrap();
        let out = dir.join(format!("{name}.csv"));
        let run = bin().args(["query", "-i"]).arg(input).arg("--query").arg(&rq).arg(&out).output().unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        std::fs::read_to_string(&out).unwrap()
    };
    assert_eq!(
        query(
            &dir.join("root.ofn"),
            "PREFIX owl: <http://www.w3.org/2002/07/owl#>\nSELECT ?p WHERE { ?p a owl:ObjectProperty } ORDER BY ?p\n",
            "properties"
        ),
        "p\r\nhttp://example.org/c#p\r\nhttp://example.org/c#q\r\n"
    );
    assert_eq!(
        query(
            &robot_fixture("select-objects.ofn"),
            "PREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>\n\
             SELECT ?first WHERE { ?cell a rdf:List ; rdf:first ?first . FILTER(isIRI(?first)) } ORDER BY ?first\n",
            "lists"
        ),
        "first\r\nhttp://example.org/B\r\nhttp://example.org/B\r\nhttp://example.org/C\r\n"
    );
    assert_eq!(
        query(
            &robot_fixture("rdf-connective-members.owl"),
            "SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> } ORDER BY ?s\n",
            "classes"
        ),
        fixture_text("rdf-connective-members.classes.robot.csv")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A functional write banners an entity with two labels by the one its
/// annotation-assertion set yields first, and that set is sized by what the
/// entity holds as written. `label4` precedes `label10` in a 16-slot table and
/// follows it in a 32-slot one: merging twelve comments in takes E from 4
/// assertions to 16, and extracting a module and stripping its comments takes
/// it from 16 to 2. The expected documents are ROBOT 1.9.10's (ODK v1.6.1),
/// the same three times over.
#[test]
fn banner_labels_follow_the_document_as_written() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/banner-labels");
    let f = |name: &str| fixtures.join(name).to_str().unwrap().to_string();
    let merged = tmp("banner-merged.ofn");
    let run = bin()
        .args(["merge", "-i", &f("two-labels.ofn"), "-i", &f("more-comments.ofn"), "convert", "-f", "ofn", "-o"])
        .arg(&merged)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&merged).unwrap(),
        std::fs::read_to_string(fixtures.join("merged.robot.ofn")).unwrap()
    );

    let extracted = tmp("banner-extracted.ofn");
    let run = bin()
        .args(["merge", "-i", &f("many-comments.ofn")])
        .args(["extract", "--method", "BOT", "--term", "http://example.org/E", "--force", "true"])
        .args(["--copy-ontology-annotations", "false"])
        .args(["remove", "--term", "rdfs:label", "--term", "http://example.org/E"])
        .args(["--select", "complement", "--select", "annotation-properties"])
        .args(["convert", "-f", "ofn", "-o"])
        .arg(&extracted)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&extracted).unwrap(),
        std::fs::read_to_string(fixtures.join("extracted.robot.ofn")).unwrap()
    );
}

/// `explain --output` saves the ontology the command was given; what it hands
/// the next command is the ontology of its justifications. The expected
/// document is ROBOT 1.9.10's (ODK v1.6.1) for the same command line: `D ⊑ E`
/// explains nothing and is saved all the same.
#[test]
fn explain_output_saves_the_ontology_it_was_given() {
    let inp = tmp("explain-output-in.ofn");
    std::fs::write(
        &inp,
        "Prefix(:=<http://example.org/>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/inc.owl>\n\
         Declaration(Class(:A))\n\
         Declaration(Class(:B))\n\
         Declaration(Class(:C))\n\
         Declaration(Class(:D))\n\
         Declaration(Class(:E))\n\
         AnnotationAssertion(rdfs:label :A \"a\")\n\
         SubClassOf(:A :B)\n\
         SubClassOf(:A :C)\n\
         DisjointClasses(:B :C)\n\
         SubClassOf(:D :E)\n\
         )\n",
    )
    .unwrap();
    let out = tmp("explain-output-out.ofn");
    let run = bin()
        .args(["explain", "-i"])
        .arg(&inp)
        .args(["-M", "unsatisfiability", "-u", "all", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "Prefix(:=<http://example.org/inc.owl#>)\n\
         Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\n\
         Prefix(rdf:=<http://www.w3.org/1999/02/22-rdf-syntax-ns#>)\n\
         Prefix(xml:=<http://www.w3.org/XML/1998/namespace>)\n\
         Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         \n\
         \n\
         Ontology(<http://example.org/inc.owl>\n\
         \n\
         Declaration(Class(<http://example.org/A>))\n\
         Declaration(Class(<http://example.org/B>))\n\
         Declaration(Class(<http://example.org/C>))\n\
         Declaration(Class(<http://example.org/D>))\n\
         Declaration(Class(<http://example.org/E>))\n\
         \n\
         \n\
         ############################\n\
         #   Classes\n\
         ############################\n\
         \n\
         # Class: <http://example.org/A> (a)\n\
         \n\
         AnnotationAssertion(rdfs:label <http://example.org/A> \"a\")\n\
         SubClassOf(<http://example.org/A> <http://example.org/B>)\n\
         SubClassOf(<http://example.org/A> <http://example.org/C>)\n\
         \n\
         # Class: <http://example.org/B> (<http://example.org/B>)\n\
         \n\
         DisjointClasses(<http://example.org/B> <http://example.org/C>)\n\
         \n\
         # Class: <http://example.org/D> (<http://example.org/D>)\n\
         \n\
         SubClassOf(<http://example.org/D> <http://example.org/E>)\n\
         \n\
         \n\
         )"
    );
}

/// A markdown diff writes a literal as ROBOT 1.9.10's owl-diff renderer does
/// (ODK v1.6.1): `xsd:decimal`, `xsd:integer` and `xsd:boolean` values bare,
/// `xsd:float` with an `f`, every other value quoted with its text
/// HTML-escaped — newlines, tabs and backslashes as they stand. Only the
/// `Loaded from` lines, which name where each side was read, are not compared.
#[test]
fn markdown_diff_writes_literals_as_robot_does() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/markdown-literals");
    let out = tmp("markdown-literals.md");
    let run = bin()
        .args(["diff", "--labels", "true", "--left"])
        .arg(fixtures.join("left.ofn"))
        .arg("--right")
        .arg(fixtures.join("right.ofn"))
        .args(["-f", "markdown", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let comparable = |text: String| -> String {
        text.lines().filter(|l| !l.starts_with("- Loaded from: ")).map(|l| format!("{l}\n")).collect()
    };
    assert_eq!(
        comparable(std::fs::read_to_string(&out).unwrap()),
        comparable(std::fs::read_to_string(fixtures.join("diff.robot.md")).unwrap())
    );
}

/// `merge` reads every `--input` file, then every `-I/--input-iri`, and an IRI
/// the catalog maps is read from the file it maps it to — `robot --catalog
/// catalog-v001.xml merge -i uberon.owl -I <cl PURL>` merges the repo's own
/// CL module, never a download. A command that reads one input refuses two.
#[test]
fn merge_reads_input_iris_after_its_files_through_the_catalog() {
    let dir = tmp("mergeiri");
    std::fs::create_dir_all(dir.join("imports")).unwrap();
    std::fs::write(
        dir.join("a.ofn"),
        "Prefix(:=<http://x.org/>)\nOntology(<http://x.org/a>\nDeclaration(Class(<http://x.org/A>))\n)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("imports/b.ofn"),
        "Prefix(:=<http://x.org/>)\nOntology(<http://x.org/b>\nDeclaration(Class(<http://x.org/B>))\n)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://example.invalid/b.owl\" uri=\"imports/b.ofn\"/>\n\
         </catalog>\n",
    )
    .unwrap();
    let out = dir.join("merged.ofn");
    let status = bin()
        .current_dir(&dir)
        .args(["merge", "--catalog", "catalog-v001.xml", "-i", "a.ofn", "-I", "http://example.invalid/b.owl", "-o"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(status.success(), "merge with a catalog-mapped -I failed");
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("Ontology(<http://x.org/a>"), "the first --input is the primary:\n{text}");
    assert!(text.contains("Declaration(Class(<http://x.org/A>))"), "the --input file was not merged:\n{text}");
    assert!(text.contains("Declaration(Class(<http://x.org/B>))"), "the -I input was not merged:\n{text}");

    // A mapped file that is missing is an error, never a download.
    std::fs::remove_file(dir.join("imports/b.ofn")).unwrap();
    let status = bin()
        .current_dir(&dir)
        .args(["merge", "--catalog", "catalog-v001.xml", "-i", "a.ofn", "-I", "http://example.invalid/b.owl", "-o"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(!status.success(), "a catalog entry naming a missing file must fail");

    // One input only, for a command that reads one.
    let status = bin()
        .current_dir(&dir)
        .args(["convert", "-i", "a.ofn", "-I", "http://example.invalid/b.owl", "-o"])
        .arg(dir.join("c.ofn"))
        .status()
        .unwrap();
    assert!(!status.success(), "convert accepted both --input and --input-iri");
}

/// Two axioms the same but for their annotations are written in the order of
/// those annotations, an IRI value by namespace and then by the rest, as ROBOT
/// 1.9.11 writes them: declarations, an entity's annotation assertions and its
/// other axioms alike.
#[test]
fn axioms_that_differ_only_in_annotations_are_ordered_by_them() {
    assert_eq!(
        convert_fixture("annotation-twins.ofn", "annotation-twins.ofn", &[]),
        fixture_text("annotation-twins.robot.ofn")
    );
}

/// `merge` attributes entities and axioms to the ontologies they come from as
/// ROBOT 1.9.11 does: through each input's imports closure in turn, an entity
/// in an import defined by the import rather than by its importer, and without
/// collapsing the closure, only the first input keeping its imports. Every
/// expected file is ROBOT's output for the same command.
#[test]
fn merge_attributes_provenance_as_robot_does() {
    let catalog = robot_fixture("merge-prov-catalog.xml");
    let (p, s) = ("merge-prov-p.ofn", "merge-prov-s.ofn");
    let cases: &[(&str, &[&str], &[&str])] = &[
        ("defined-by", &[p, s], &["--annotate-defined-by", "true"]),
        ("derived-from", &[p, s], &["--annotate-derived-from", "true"]),
        ("both", &[p, s], &["--annotate-defined-by", "true", "--annotate-derived-from", "true"]),
        ("keep-imports.defined-by", &[p, s], &["--collapse-import-closure", "false", "--annotate-defined-by", "true"]),
        ("keep-imports.derived-from", &[p, s], &["--collapse-import-closure", "false", "--annotate-derived-from", "true"]),
        ("keep-imports.annotations", &[p, s], &["--collapse-import-closure", "false", "--include-annotations", "true"]),
        ("one.defined-by", &[p], &["--annotate-defined-by", "true"]),
        ("one.derived-from", &[p], &["--annotate-derived-from", "true"]),
        ("secondary-first.defined-by", &[s, p], &["--annotate-defined-by", "true"]),
        ("anonymous-first.defined-by", &["merge-prov-anon.ofn", p], &["--annotate-defined-by", "true"]),
    ];
    for (name, inputs, options) in cases {
        let out = tmp(&format!("merge-prov.{name}.ofn"));
        let mut cmd = bin();
        cmd.arg("merge").arg("--catalog").arg(&catalog);
        for input in *inputs {
            cmd.arg("-i").arg(robot_fixture(input));
        }
        let run = cmd.args(*options).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            fixture_text(&format!("merge-prov.{name}.robot.ofn")),
            "{name}"
        );
        let _ = std::fs::remove_file(&out);
    }
    // An ontology with no IRI has nothing its axioms could be derived from.
    let run = bin()
        .arg("merge")
        .arg("--catalog")
        .arg(&catalog)
        .arg("-i")
        .arg(robot_fixture(p))
        .arg("-i")
        .arg(robot_fixture("merge-prov-anon.ofn"))
        .args(["--annotate-derived-from", "true", "-o"])
        .arg(tmp("merge-prov.anonymous.ofn"))
        .output()
        .unwrap();
    assert!(!run.status.success(), "derived-from over an ontology with no IRI succeeded");
    assert!(
        String::from_utf8_lossy(&run.stderr).contains("use Optional.orNull() instead of Optional.or(null)"),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    // `--inputs` takes a wildcard pattern, and a merge whose pattern matches
    // nothing has nothing to merge.
    for (pattern, message) in [
        (robot_fixture(p), "WILDCARD ERROR --inputs argument must be a quoted wildcard pattern"),
        (robot_fixture("merge-prov-*.none"), "MISSING INPUT ERROR at least one --input is required"),
    ] {
        let run = bin()
            .arg("merge")
            .arg("--inputs")
            .arg(&pattern)
            .arg("-o")
            .arg(tmp("merge-prov.pattern.ofn"))
            .output()
            .unwrap();
        assert!(!run.status.success(), "{}", pattern.display());
        assert!(String::from_utf8_lossy(&run.stderr).contains(message), "{}", String::from_utf8_lossy(&run.stderr));
    }
}

/// Every command reads its input with the input's imports closure, so an import
/// that resolves nowhere fails it, naming the import, as ROBOT 1.9.11 fails
/// every load with `UnloadableImportException`. `template` reads its input as
/// optional: one it cannot read is no input, so the table alone is written, and
/// only a merge with it fails.
#[test]
fn an_import_that_resolves_nowhere_fails_the_load() {
    let import = "file:///nonexistent-owlmake-fixture/unresolvable-import.owl";
    let input = robot_fixture("import-unresolvable.ofn");
    let other = robot_fixture("annotation-twins.ofn");
    let dir = tmp("unresolvable-import");
    std::fs::create_dir_all(&dir).unwrap();
    let query = dir.join("q.rq");
    std::fs::write(&query, "SELECT ?s WHERE { ?s ?p ?o }\n").unwrap();
    let (i, o, q) = (input.to_str().unwrap(), other.to_str().unwrap(), query.to_str().unwrap());
    let out = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let table = robot_fixture("literal-template.tsv");
    let t = table.to_str().unwrap();
    let mint_ranges = ["--temp-id-prefix", "http://example.org/TEMP_", "--id-range-name", "x"];
    let runs: Vec<Vec<String>> = [
        vec!["convert", "-i", i, "-o", &out("c.ofn")],
        vec!["annotate", "-i", i, "--annotation", "rdfs:comment", "x", "-o", &out("a.ofn")],
        vec!["report", "-i", i, "-o", &out("r.tsv")],
        vec!["query", "-i", i, "--query", q, &out("q.csv")],
        vec!["verify", "-i", i, "--queries", q, "-O", &out("verify")],
        vec!["diff", "--left", i, "--right", o],
        vec!["diff", "--left", o, "--right", i],
        vec!["unmerge", "-i", o, "-i", i, "-o", &out("u.ofn")],
        vec!["merge", "-i", i, "-o", &out("m.ofn")],
        vec!["remove", "-i", i, "--term", "http://example.org/x", "-o", &out("rm.ofn")],
        [&["mint", "-i", i][..], &mint_ranges[..], &["-o", &out("mint.ofn")][..]].concat(),
        vec!["template", "-i", i, "--merge-before", "--prefix", "ex: http://example.org/t#", "-t", t, "-o", &out("tm.ofn")],
    ]
    .into_iter()
    .map(|args| args.into_iter().map(String::from).collect())
    .collect();
    for args in &runs {
        let run = bin().args(args).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && stderr.contains(import), "{args:?}: {stderr}");
    }
    let run = bin()
        .args(["template", "-i", i, "--prefix", "ex: http://example.org/t#", "-t", t, "-o", &out("t.ofn")])
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(out("t.ofn")).unwrap(),
        fixture_text("import-unresolvable.template.robot.ofn")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// An import named by a `file:` IRI is read from the file it names, as ROBOT
/// 1.9.11 reads it, whatever command loads the importer.
#[test]
fn a_file_iri_import_is_read_from_its_file() {
    let dir = tmp("file-iri-import");
    std::fs::create_dir_all(dir.join("in sub")).unwrap();
    std::fs::write(
        dir.join("in sub/imported.ofn"),
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/imported>\n\
         Declaration(Class(<http://example.org/imported#S>))\n\
         AnnotationAssertion(rdfs:label <http://example.org/imported#S> \"from a file IRI\")\n)\n",
    )
    .unwrap();
    let importer = dir.join("importer.ofn");
    std::fs::write(
        &importer,
        format!(
            "Ontology(<http://example.org/importer>\n\
             Import(<file://{}/in%20sub/imported.ofn>)\n\
             SubClassOf(<http://example.org/imported#S> <http://example.org/importer#A>)\n)\n",
            dir.display()
        ),
    )
    .unwrap();
    // The label the import gives `S` heads its section in the importer…
    let converted = dir.join("converted.ofn");
    let run = bin().arg("convert").arg("-i").arg(&importer).arg("-o").arg(&converted).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&converted).unwrap();
    assert!(text.contains("# Class: <http://example.org/imported#S> (from a file IRI)"), "{text}");
    // …and a merge takes the import's axioms in.
    let merged = dir.join("merged.ofn");
    let run = bin().arg("merge").arg("-i").arg(&importer).arg("-o").arg(&merged).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&merged).unwrap();
    assert!(
        text.contains("AnnotationAssertion(rdfs:label <http://example.org/imported#S> \"from a file IRI\")"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}


/// `--explanation` writes the markdown report: the justification as a tree grown
/// from the entailment's subject, each axiom in Manchester syntax with every
/// entity a `[label](IRI)` link, then the axiom impact summary tagging each
/// axiom with the ontology it comes from. The expected text is ROBOT 1.9.10's
/// report for the same command.
#[test]
fn explain_writes_the_markdown_report() {
    let root = plant_import_fixture("plant-md");
    let catalog = root.with_file_name("catalog-v001.xml");
    let md = root.with_file_name("tepal.md");
    let status = bin()
        .args(["explain", "-i"])
        .arg(&root)
        .arg("--catalog")
        .arg(&catalog)
        .args(["--prefix", "po: http://x.org/po#", "--prefix", "rs: http://x.org/root#"])
        .args(["--axiom", "po:Tepal SubClassOf rs:ReproSystem", "--explanation"])
        .arg(&md)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read_to_string(&md).unwrap(), "## [Tepal](http://x.org/po#Tepal) SubClassOf [ReproSystem](http://x.org/root#ReproSystem) ##

  - [Tepal](http://x.org/po#Tepal) SubClassOf [Perianth](http://x.org/po#Perianth)
    - [Perianth](http://x.org/po#Perianth) EquivalentTo [Organ](http://x.org/po#Organ) and ([part_of](http://x.org/po#part_of) some [Flower](http://x.org/po#Flower))
      - [Flower](http://x.org/po#Flower) SubClassOf [part_of](http://x.org/po#part_of) some [ReproSystem](http://x.org/root#ReproSystem)
        - [ReproSystem](http://x.org/root#ReproSystem) EquivalentTo [Structure](http://x.org/po#Structure) and ([part_of](http://x.org/po#part_of) some [ReproSystem](http://x.org/root#ReproSystem))
      - [Organ](http://x.org/po#Organ) SubClassOf [Structure](http://x.org/po#Structure)
      - [Flower](http://x.org/po#Flower) SubClassOf [Structure](http://x.org/po#Structure)

# Axiom Impact 
## Axioms used 1 times
- [Perianth](http://x.org/po#Perianth) EquivalentTo [Organ](http://x.org/po#Organ) and ([part_of](http://x.org/po#part_of) some [Flower](http://x.org/po#Flower)) [po]
- [ReproSystem](http://x.org/root#ReproSystem) EquivalentTo [Structure](http://x.org/po#Structure) and ([part_of](http://x.org/po#part_of) some [ReproSystem](http://x.org/root#ReproSystem)) [root]
- [Flower](http://x.org/po#Flower) SubClassOf [Structure](http://x.org/po#Structure) [po]
- [Flower](http://x.org/po#Flower) SubClassOf [part_of](http://x.org/po#part_of) some [ReproSystem](http://x.org/root#ReproSystem) [root]
- [Organ](http://x.org/po#Organ) SubClassOf [Structure](http://x.org/po#Structure) [po]
- [Tepal](http://x.org/po#Tepal) SubClassOf [Perianth](http://x.org/po#Perianth) [po]



# Ontologies used: 
- root (http://x.org/root)
- po (http://x.org/po)
");
}

/// A class unsatisfiable through a nominal and a same- or different-individual
/// axiom gets its justification: the module the search runs over holds every
/// same- and different-individual axiom naming an individual of its signature.
/// ROBOT 1.9.11 explains all nine classes of `explain-individuals.ofn`.
#[test]
fn explain_justifies_an_unsatisfiability_that_needs_same_or_different_individuals() {
    let run = bin()
        .args(["explain", "-r", "hermit", "-i"])
        .arg(robot_fixture("explain-individuals.ofn"))
        .args(["-M", "unsatisfiability", "-u", "all"])
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let report = String::from_utf8_lossy(&run.stdout);
    for n in 1..=9 {
        let line = format!(
            "1 justification(s) for http://example.org/explain-individuals#A{n} ⊑ http://www.w3.org/2002/07/owl#Nothing:"
        );
        assert!(report.contains(&line), "A{n}:\n{report}");
    }
}

/// Asking elk, emr, hermit or jfact for the unsatisfiable classes of an
/// ontology it finds inconsistent is an error, "Inconsistent ontology"; whelk
/// answers with what it derived, and the told hierarchy finds no unsatisfiable
/// class. As ROBOT 1.9.11 runs `explain -M unsatisfiability -u all` over
/// `explain-inconsistent.ofn`.
#[test]
fn explain_refuses_unsatisfiability_where_the_reasoner_finds_the_ontology_inconsistent() {
    for (r, refuses) in
        [("elk", true), ("emr", true), ("hermit", true), ("jfact", true), ("whelk", false), ("structural", false)]
    {
        let md = tmp(&format!("explain-inconsistent.{r}.md"));
        let _ = std::fs::remove_file(&md);
        let run = bin()
            .args(["explain", "-r", r, "-i"])
            .arg(robot_fixture("explain-inconsistent.ofn"))
            .args(["-M", "unsatisfiability", "-u", "all", "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        if refuses {
            assert_eq!(run.status.code(), Some(1), "{r}: {stderr}");
            assert!(stderr.contains("Inconsistent ontology"), "{r}: {stderr}");
            assert!(!md.exists(), "{r}");
        } else {
            assert!(run.status.success(), "{r}: {stderr}");
            assert!(md.exists(), "{r}");
        }
        if r == "structural" {
            assert_eq!(std::fs::read_to_string(&md).unwrap(), "No explanations found.");
        }
        let _ = std::fs::remove_file(&md);
    }
}


/// The markdown report writes data restrictions, data ranges, literals, and the
/// data property, property-set and individual axioms in Manchester syntax, a
/// self restriction with a space after `Self`, and orders explanations, their
/// axioms and the impact list by the hashes and the order of those
/// expressions. The expected reports are ROBOT 1.9.11's for the same commands.
#[test]
fn explain_writes_data_expressions_and_individual_axioms_in_the_markdown_report() {
    for name in ["explain-data", "explain-data-facets", "explain-literals", "explain-individuals", "explain-self"] {
        let md = tmp(&format!("{name}.md"));
        let run = bin()
            .args(["explain", "-r", "hermit", "-i"])
            .arg(robot_fixture(&format!("{name}.ofn")))
            .args(["-M", "unsatisfiability", "-u", "all", "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&md).unwrap(), fixture_text(&format!("{name}.robot.md")), "{name}");
        let _ = std::fs::remove_file(&md);
    }
}

/// A justification axiom that is the entailment itself stands at the root of
/// its explanation, so the tree under the root leaves it out; the axiom impact
/// summary still counts it. As ROBOT 1.9.11 writes the report for an asserted
/// subsumption and, under whelk, for a class asserted unsatisfiable.
#[test]
fn explain_leaves_the_entailment_itself_out_of_its_explanation_tree() {
    for r in ["elk", "hermit"] {
        let md = tmp(&format!("explain-asserted.{r}.md"));
        let run = bin()
            .args(["explain", "-r", r, "-i"])
            .arg(robot_fixture("explain-asserted.ofn"))
            .args(["--prefix", "ex: http://example.org/explain-asserted#", "--axiom", "ex:A SubClassOf ex:B"])
            .args(["-m", "2", "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(run.status.success(), "{r}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&md).unwrap(), fixture_text("explain-asserted.robot.md"), "{r}");
        let _ = std::fs::remove_file(&md);
    }
    let md = tmp("explain-inconsistent.whelk-tree.md");
    let run = bin()
        .args(["explain", "-r", "whelk", "-i"])
        .arg(robot_fixture("explain-inconsistent.ofn"))
        .args(["-M", "unsatisfiability", "-u", "all", "--explanation"])
        .arg(&md)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&md).unwrap(), fixture_text("explain-inconsistent.whelk.robot.md"));
    let _ = std::fs::remove_file(&md);
}

/// `--axiom` reads its axiom as ROBOT reads it. A class goes by the short form
/// of its IRI and by each label it has, and `X_1`, one class's short form and
/// another's label, is the name of the class later in the order a hash set of
/// the ontology's entities iterates in; a name may be quoted with `'` or `"`,
/// and a CURIE of the built-in context or a bare IRI names its class too. The
/// keyword takes any case and its colon, a class may stand in parentheses, and
/// `#` starts a comment. An axiom the ontology states without annotations is
/// its own justification, a tautology and an axiom of an inconsistent
/// ontology among them; one the ontology does not entail, or about a class it
/// does not have, has no explanation. A class with no NCName at the end of its
/// IRI is written by what follows its last `/`, or by the whole IRI in angle
/// brackets. The expected reports are ROBOT 1.9.11's.
#[test]
fn explain_reads_the_axiom_as_robot_reads_it() {
    let none = "No explanations found.";
    for (i, (fixture, axiom, expected)) in [
        ("explain-names.ofn", "X_1 SubClassOf X_4", "explain-names.X_3-X_4.robot.md"),
        ("explain-names.ofn", "X_3 SubClassOf X_4", "explain-names.X_3-X_4.robot.md"),
        ("explain-names.ofn", "'X_1' SubClassOf X_4", "explain-names.X_3-X_4.robot.md"),
        ("explain-names.ofn", "X_1 subclassof X_4", "explain-names.X_3-X_4.robot.md"),
        ("explain-names.ofn", "X_1 SUBCLASSOF: X_4", "explain-names.X_3-X_4.robot.md"),
        ("explain-names.ofn", "(X_1) SubClassOf X_4", "explain-names.X_3-X_4.robot.md"),
        ("explain-names.ofn", "X_1 SubClassOf ((X_4))", "explain-names.X_3-X_4.robot.md"),
        ("explain-names.ofn", "X_1 SubClassOf X_4 # comment", "explain-names.X_3-X_4.robot.md"),
        ("explain-names.ofn", "'alpha one' SubClassOf beta", "explain-names.X_1-X_2.robot.md"),
        ("explain-names.ofn", "\"alpha one\" SubClassOf beta", "explain-names.X_1-X_2.robot.md"),
        ("explain-names.ofn", "' alpha one ' SubClassOf beta", "explain-names.X_1-X_2.robot.md"),
        ("explain-names.ofn", "obo:X_1 SubClassOf obo:X_4", "explain-names.X_1-X_4.robot.md"),
        ("explain-names.ofn", "'alpha one' SubClassOf 'X_4'", "explain-names.X_1-X_4.robot.md"),
        ("explain-names.ofn", "http://purl.obolibrary.org/obo/X_1 SubClassOf X_4", "explain-names.X_1-X_4.robot.md"),
        ("materialize-reasoners.reason-structural.robot.ofn", "'A' SubClassOf 'Thing'", "explain-stated.A-Thing.robot.md"),
        ("reduce-inconsistent.ofn", "'A' SubClassOf 'B'", "explain-stated.inconsistent-A-B.robot.md"),
        ("explain-names.ofn", "X_2 SubClassOf X_1", none),
        ("explain-names.ofn", "obo:X_99 SubClassOf X_4", none),
        ("explain-names.ofn", "GO SubClassOf X_4", none),
        ("explain-short-forms.ofn", "'a#1' SubClassOf 'd#'", "explain-short-forms.a1-d.robot.md"),
        ("explain-short-forms.ofn", "<http://example.org/b/> SubClassOf eff", "explain-short-forms.b-f.robot.md"),
    ]
    .into_iter()
    .enumerate()
    {
        let md = tmp(&format!("explain-axiom-{i}.md"));
        let out = bin()
            .args(["explain", "-i"])
            .arg(robot_fixture(fixture))
            .args(["--axiom", axiom, "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(out.status.success(), "{axiom}: {}", String::from_utf8_lossy(&out.stderr));
        let want = if expected == none { none.to_string() } else { fixture_text(expected) };
        assert_eq!(std::fs::read_to_string(&md).unwrap(), want, "{axiom}");
        let _ = std::fs::remove_file(&md);
    }
    // Text that names no class where one is wanted, or goes on after the
    // superclass, is no axiom.
    for (i, axiom) in [
        "<http://purl.obolibrary.org/obo/X_1> SubClassOf X_4",
        "alpha SubClassOf beta",
        "X_1SubClassOf X_4",
        "X_1 SubClassOf X_99",
        "X_1 SubClassOf <abc",
        "X_1 SubClassOf X_4 garbage",
        "'alpha one' SubClassOf beta)",
    ]
    .into_iter()
    .enumerate()
    {
        let md = tmp(&format!("explain-axiom-refused-{i}.md"));
        let out = bin()
            .args(["explain", "-i"])
            .arg(robot_fixture("explain-names.ofn"))
            .args(["--axiom", axiom, "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{axiom} was read");
        assert!(!md.exists(), "{axiom} wrote a report");
    }
}

/// `-M inconsistency` explains `owl:Thing ⊑ owl:Nothing` when the reasoner
/// finds the ontology inconsistent, with a justification drawn from all of its
/// logical axioms: here through property sets, negative assertions, sameness
/// and difference of individuals, a data range and an anonymous individual,
/// which the report writes by its node ID. The expected reports are ROBOT
/// 1.9.11's for the same commands.
#[test]
fn explain_justifies_the_inconsistency_of_an_ontology() {
    for (name, ext) in [
        ("nary", "ofn"),
        ("negdata", "ofn"),
        ("negobj", "ofn"),
        ("objnary", "ofn"),
        ("range", "ofn"),
        ("same", "ofn"),
        ("same2", "ofn"),
        ("anon", "owl"),
    ] {
        let md = tmp(&format!("explain-inc-{name}.md"));
        let run = bin()
            .args(["explain", "-r", "hermit", "-i"])
            .arg(robot_fixture(&format!("explain-inc-{name}.{ext}")))
            .args(["-M", "inconsistency", "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&md).unwrap(),
            fixture_text(&format!("explain-inc-{name}.robot.md")),
            "{name}"
        );
        let _ = std::fs::remove_file(&md);
    }
}

/// Under whelk every unsatisfiable class is justified, the classes made
/// unsatisfiable through an existential restriction among them, and the same
/// report comes out of every run. The expected report is ROBOT 1.9.11's.
#[test]
fn explain_justifies_every_unsatisfiable_class_under_whelk() {
    for run in 0..5 {
        let md = tmp(&format!("explain-unsat-graph-whelk-{run}.md"));
        let out = bin()
            .args(["explain", "-r", "whelk", "-i"])
            .arg(robot_fixture("explain-unsat-graph.ofn"))
            .args(["-M", "unsatisfiability", "-u", "all", "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(
            std::fs::read_to_string(&md).unwrap(),
            fixture_text("explain-unsat-graph.whelk.robot.md"),
            "run {run}"
        );
        let _ = std::fs::remove_file(&md);
    }
}

/// `owl:Thing` is justified unsatisfiable through axioms none of which is
/// about it: the search takes in the axioms that refer to the entailment's
/// own classes, here an unqualified cardinality whose filler is `owl:Thing`,
/// and grows from them to a reflexive property's range. The expected report
/// is ROBOT 1.9.11's.
#[test]
fn explain_justifies_an_unsatisfiable_owl_thing() {
    let md = tmp("explain-unsat-top.whelk.md");
    let out = bin()
        .args(["explain", "-r", "whelk", "-i"])
        .arg(robot_fixture("explain-unsat-top.ofn"))
        .args(["-M", "unsatisfiability", "-u", "all", "--explanation"])
        .arg(&md)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::fs::read_to_string(&md).unwrap(), fixture_text("explain-unsat-top.whelk.robot.md"));
    let _ = std::fs::remove_file(&md);
}

/// `explain -M unsatisfiability` explains the classes `--unsatisfiable`
/// selects as ROBOT selects them: `root`, the classes no other unsatisfiable
/// class's told definition explains, those of a cycle of dependencies among
/// them; `most_general`, those with no unsatisfiable told superclass;
/// `random:2`, the first two by IRI; and, without the option, none. The
/// expected reports are ROBOT 1.9.11's.
#[test]
fn explain_selects_the_unsatisfiable_classes_robot_selects() {
    for (fixture, reasoner, selector, expected) in [
        ("explain-unsat-graph2.ofn", "hermit", Some("root"), "explain-unsat-graph2.hermit-root.robot.md"),
        ("explain-unsat-graph2.ofn", "hermit", Some("random:2"), "explain-unsat-graph2.hermit-random2.robot.md"),
        ("explain-unsat-graph2.ofn", "elk", Some("most_general"), "explain-unsat-graph2.elk-most_general.robot.md"),
        ("explain-unsat-cycle.ofn", "hermit", Some("root"), "explain-unsat-cycle.hermit-root.robot.md"),
        ("explain-unsat-graph2.ofn", "hermit", None, ""),
        ("explain-unsat-incons.ofn", "elk", None, ""),
    ] {
        let md = tmp(&format!("{fixture}.{reasoner}.{}.md", selector.unwrap_or("none").replace(':', "_")));
        let mut cmd = bin();
        cmd.args(["explain", "-r", reasoner, "-i"]).arg(robot_fixture(fixture)).args(["-M", "unsatisfiability"]);
        if let Some(s) = selector {
            cmd.args(["-u", s]);
        }
        let out = cmd.arg("--explanation").arg(&md).output().unwrap();
        assert!(out.status.success(), "{fixture} {reasoner} {selector:?}: {}", String::from_utf8_lossy(&out.stderr));
        let want = if expected.is_empty() { "No explanations found.".to_string() } else { fixture_text(expected) };
        assert_eq!(std::fs::read_to_string(&md).unwrap(), want, "{fixture} {reasoner} {selector:?}");
        let _ = std::fs::remove_file(&md);
    }
}

/// `--unsatisfiable list` explains nothing and writes each unsatisfiable
/// class's CURIE in the built-in OBO context, or its IRI where no prefix
/// fits, sorted, a line each. The expected list is ROBOT 1.9.11's.
#[test]
fn explain_lists_the_unsatisfiable_classes_as_curies() {
    let txt = tmp("explain-unsat-graph2.list.txt");
    let out = bin()
        .args(["explain", "-r", "hermit", "-i"])
        .arg(robot_fixture("explain-unsat-graph2.ofn"))
        .args(["-M", "unsatisfiability", "-u", "list", "--explanation"])
        .arg(&txt)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::fs::read_to_string(&txt).unwrap(), fixture_text("explain-unsat-graph2.hermit-list.robot.txt"));
    let _ = std::fs::remove_file(&txt);
}

/// Where `--unsatisfiable` cannot be followed the command fails, as ROBOT's
/// does: `most_general` over a class told to be below owl:Nothing, whose
/// climb through its superclasses never ends; `all` over an ontology the
/// reasoner finds inconsistent; and a value that is no keyword, no
/// `random:` with an integer, and no class.
#[test]
fn explain_fails_where_the_unsatisfiable_selection_cannot_be_made() {
    for (fixture, reasoner, selector, message) in [
        ("explain-unsat-graph.ofn", "hermit", "most_general", "never ends"),
        ("explain-unsat-incons.ofn", "elk", "all", "Inconsistent ontology"),
        ("explain-unsat-graph2.ofn", "hermit", "ALL", "ILLEGAL UNSATISFIABLE ARGUMENT ERROR: ALL."),
        ("explain-unsat-graph2.ofn", "hermit", "random:x", "ILLEGAL UNSATISFIABLE ARGUMENT ERROR: random:x."),
    ] {
        let md = tmp(&format!("explain-unsat-fails.{reasoner}.md"));
        let out = bin()
            .args(["explain", "-r", reasoner, "-i"])
            .arg(robot_fixture(fixture))
            .args(["-M", "unsatisfiability", "-u", selector, "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{fixture} {selector} succeeded");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(message), "{fixture} {selector}: {err}");
        assert!(!md.exists(), "{fixture} {selector} wrote a report");
    }
}

/// An axiom annotated with an anonymous individual hashes that individual by
/// its node ID, and the hash places the axiom in the search for a
/// justification. The expected reports are ROBOT 1.9.11's, for the functional
/// and the RDF/XML document, whose node IDs differ.
#[test]
fn explain_places_axioms_annotated_with_anonymous_individuals_by_their_node_ids() {
    for ext in ["ofn", "owl"] {
        for reasoner in ["elk", "hermit"] {
            let md = tmp(&format!("rdf-nested-anonymous.{ext}.{reasoner}.md"));
            let run = bin()
                .args(["explain", "-r", reasoner, "-i"])
                .arg(robot_fixture(&format!("rdf-nested-anonymous.{ext}")))
                .args(["-M", "inconsistency", "--explanation"])
                .arg(&md)
                .output()
                .unwrap();
            assert!(run.status.success(), "{ext} {reasoner}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(
                std::fs::read_to_string(&md).unwrap(),
                fixture_text(&format!("rdf-nested-anonymous.{ext}.{reasoner}.robot.md")),
                "{ext} {reasoner}"
            );
            let _ = std::fs::remove_file(&md);
        }
    }
}

/// The markdown report writes a disjoint union, a key and a SWRL rule as
/// ROBOT's renderer does: the union's members and the key's property lists
/// sorted, the key's object and data properties run together, and the rule's
/// atoms in the order it lists them, a complex class atom in parentheses. The
/// expected reports are ROBOT 1.9.11's on Java 21; the key's place in its explanation
/// follows the key's hash, which leaves its annotations out.
#[test]
fn explain_writes_disjoint_unions_keys_and_rules_in_the_markdown_report() {
    for name in ["union", "key", "rule"] {
        let md = tmp(&format!("explain-inc-{name}.md"));
        let run = bin()
            .args(["explain", "-r", "hermit", "-i"])
            .arg(robot_fixture(&format!("explain-inc-{name}.ofn")))
            .args(["-M", "inconsistency", "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&md).unwrap(),
            fixture_text(&format!("explain-inc-{name}.robot.md")),
            "{name}"
        );
        let _ = std::fs::remove_file(&md);
    }
}

/// Further justifications of an inconsistency come from the hitting-set tree,
/// whose order of branches, reuse of justifications and order of the search's
/// axioms decide which ones `--max` admits and how each is written. The
/// expected reports are ROBOT 1.9.11's, identical over at least six runs each;
/// in `explain-inc-reuse` (a generated probe) which justification a branch
/// reuses decides the report.
#[test]
fn explain_finds_further_justifications_of_an_inconsistency() {
    for (name, m) in [
        ("explain-inc-multi", "1"),
        ("explain-inc-multi", "2"),
        ("explain-inc-multi", "3"),
        ("explain-inc-multi", "10"),
        ("explain-inc-reuse", "10"),
    ] {
        let md = tmp(&format!("{name}.m{m}.md"));
        let run = bin()
            .args(["explain", "-r", "hermit", "-i"])
            .arg(robot_fixture(&format!("{name}.ofn")))
            .args(["-M", "inconsistency", "-m", m, "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name} -m {m}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&md).unwrap(),
            fixture_text(&format!("{name}.m{m}.robot.md")),
            "{name} -m {m}"
        );
        let _ = std::fs::remove_file(&md);
    }
}

/// An ontology the reasoner finds consistent has no inconsistency to explain,
/// and the structural reasoner finds every ontology consistent.
#[test]
fn explain_finds_nothing_to_explain_in_a_consistent_ontology() {
    for (r, input) in [
        ("hermit", "explain-inc-consistent.ofn"),
        ("elk", "explain-inc-consistent.ofn"),
        ("whelk", "explain-inc-consistent.ofn"),
        ("structural", "explain-inc-multi.ofn"),
    ] {
        let md = tmp(&format!("explain-inc-none.{r}.md"));
        let run = bin()
            .args(["explain", "-r", r, "-i"])
            .arg(robot_fixture(input))
            .args(["-M", "inconsistency", "--explanation"])
            .arg(&md)
            .output()
            .unwrap();
        assert!(run.status.success(), "{r}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&md).unwrap(), "No explanations found.", "{r}");
        let _ = std::fs::remove_file(&md);
    }
}


/// Under `--use-graphs` the root and the ontology it imports are named graphs,
/// and the query's default graph is their union: a pattern is answered graph by
/// graph, in the order the union holds the graphs, and a triple both graphs
/// assert is counted where it is first found. The expected rows are ROBOT
/// 1.9.10's (three runs, identical).
#[test]
fn query_use_graphs_answers_graph_by_graph() {
    let dir = tmp("usegraphs");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("root.ofn"), "Prefix(:=<http://x.org/root#>)
Prefix(o:=<http://www.geneontology.org/formats/oboInOwl#>)
Ontology(<http://x.org/root>
Import(<http://x.org/imp>)
Declaration(Class(:L))
Declaration(Class(:M))
Declaration(Class(:C))
Declaration(Class(:D))
Declaration(AnnotationProperty(o:hasDbXref))
SubClassOf(:C :L)
SubClassOf(:D :M)
AnnotationAssertion(o:hasDbXref :L \"R:L1\")
AnnotationAssertion(o:hasDbXref :L \"R:L2\")
AnnotationAssertion(o:hasDbXref :C \"R:C1\")
AnnotationAssertion(o:hasDbXref :C \"R:C2\")
AnnotationAssertion(o:hasDbXref :D \"R:D1\")
)
").unwrap();
    std::fs::write(dir.join("imp.ofn"), "Prefix(:=<http://x.org/root#>)
Prefix(o:=<http://www.geneontology.org/formats/oboInOwl#>)
Ontology(<http://x.org/imp>
Declaration(AnnotationProperty(o:hasDbXref))
AnnotationAssertion(o:hasDbXref :L \"I:L1\")
AnnotationAssertion(o:hasDbXref :C \"I:C1\")
AnnotationAssertion(o:hasDbXref :C \"R:C2\")
AnnotationAssertion(o:hasDbXref :D \"I:D1\")
)
").unwrap();
    std::fs::write(
        dir.join("catalog-v001.xml"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://x.org/imp\" uri=\"imp.ofn\"/>\n\
         </catalog>\n",
    )
    .unwrap();
    std::fs::write(dir.join("q.sparql"), "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX oboInOwl: <http://www.geneontology.org/formats/oboInOwl#>
SELECT DISTINCT ?xref WHERE {
  { ?sub rdfs:subClassOf* <http://x.org/root#L> . }
  UNION
  { ?sub rdfs:subClassOf* <http://x.org/root#M> . }
  ?sub oboInOwl:hasDbXref ?xref .
}
").unwrap();
    let status = bin()
        .current_dir(&dir)
        .args(["--catalog", "catalog-v001.xml", "query", "-i", "root.ofn", "--use-graphs", "true", "--query", "q.sparql", "out.tsv"])
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read_to_string(dir.join("out.tsv")).unwrap(), "?xref
\"I:L1\"
\"R:L2\"
\"R:L1\"
\"R:C2\"
\"I:C1\"
\"R:C1\"
\"I:D1\"
\"R:D1\"
");
}

/// The ontology a chain works on is the one its first command names: `--input` on
/// a command after it fails, and nothing that command would write is written.
/// `merge` and `unmerge` take the ontologies they name besides, on any command.
#[test]
fn an_input_names_the_ontology_of_the_first_command_alone() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/chains");
    let dir = tmp("chained-input");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for file in ["x.ofn", "shapes.ofn", "imp.ofn", "deep.ofn"] {
        std::fs::copy(fixtures.join(file), dir.join(file)).unwrap();
    }
    std::fs::copy(fixtures.join("closure.xml"), dir.join("catalog-v001.xml")).unwrap();
    for then in ["annotate --ontology-iri http://e.org/q", "relax", "reason -r ELK", "convert", "reduce -r ELK"] {
        let run = bin()
            .current_dir(&dir)
            .args(["relax", "-i", "x.ofn"])
            .args(then.split(' '))
            .args(["-i", "imp.ofn", "-o", "out.ofn"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success(), "{then}");
        assert!(said.contains("CHAINED INPUT ERROR do not use an --input option for chained commands"), "{then}: {said}");
        assert!(!dir.join("out.ofn").exists(), "{then}");
    }
    for then in ["merge", "unmerge"] {
        let run = bin()
            .current_dir(&dir)
            .args(["relax", "-i", "x.ofn", then, "-i", "imp.ofn", "-o", "out.ofn"])
            .output()
            .unwrap();
        assert!(run.status.success(), "{then}: {}", String::from_utf8_lossy(&run.stderr));
        std::fs::remove_file(dir.join("out.ofn")).unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `--catalog` that names no file is no catalog: an import whose own IRI says
/// where it is, is read from there, and the command goes on.
#[test]
fn a_catalog_that_is_not_there_maps_nothing() {
    let dir = tmp("no-catalog");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let imported = dir.join("imp.ofn");
    std::fs::write(
        &imported,
        "Prefix(:=<http://e.org/i#>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://e.org/imp.ofn>\nDeclaration(Class(:I))\nAnnotationAssertion(rdfs:label :I \"i\")\n)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("x.ofn"),
        format!(
            "Prefix(:=<http://e.org/x#>)\nOntology(<http://e.org/x>\nImport(<file://{}>)\n\
             Declaration(Class(:A))\nSubClassOf(:A <http://e.org/i#I>)\n)\n",
            imported.display()
        ),
    )
    .unwrap();
    for command in ["relax", "merge", "reason -r ELK"] {
        for (catalog, out) in [(&["--catalog", "missing.xml"][..], "with.ofn"), (&[], "without.ofn")] {
            let run = bin()
                .current_dir(&dir)
                .args(command.split(' '))
                .args(catalog)
                .args(["-i", "x.ofn", "-o", out])
                .output()
                .unwrap();
            assert!(run.status.success(), "{command}: {}", String::from_utf8_lossy(&run.stderr));
        }
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        // A merge writes what the import states.
        assert_eq!(read("with.ofn").contains("\"i\""), command == "merge", "{command}:\n{}", read("with.ofn"));
        assert_eq!(read("with.ofn"), read("without.ofn"), "{command}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What `query` answers where a path has no step to take, where a query names the
/// ontology's graph or, under `--use-graphs`, those of the ontologies it imports,
/// where a `GROUP BY` names what nothing binds, where an `OPTIONAL` comes first, and
/// for `SELECT *`, whose columns are the variables in the order the query names
/// them. An empty text is written as one in CSV. `expected.txt` holds, for each
/// query, the ontology, `--use-graphs`, `--format` and the query, then what ROBOT
/// 1.9.11 writes for it in each of three runs.
#[test]
fn a_query_is_answered_from_its_paths_graphs_groups_and_optionals() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/queries");
    let dir = tmp("queries");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for file in ["paths.ofn", "values.ofn", "graphs.ofn", "imp.ofn", "catalog-v001.xml"] {
        std::fs::copy(fixtures.join(file), dir.join(file)).unwrap();
    }
    let expected = std::fs::read_to_string(fixtures.join("expected.txt")).unwrap();
    let mut runs: std::collections::BTreeMap<[&str; 3], Vec<(usize, &str, &str)>> = Default::default();
    for (at, block) in expected.split("### ").skip(1).enumerate() {
        let (head, answer) = block.split_once('\n').unwrap();
        let mut head = head.split('\t');
        let [ontology, graphs, format, query] = std::array::from_fn(|_| head.next().unwrap());
        runs.entry([ontology, graphs, format]).or_default().push((at, query, answer));
    }
    for ([ontology, graphs, format], queries) in runs {
        let mut args = vec!["query".into(), "-i".into(), format!("{ontology}.ofn"), "--use-graphs".into(), graphs.into()];
        if !format.is_empty() {
            args.extend(["--format".into(), format.into()]);
        }
        for (at, query, _) in &queries {
            let own = if ontology == "graphs" { "r" } else { "x" };
            let query = format!(
                "PREFIX : <http://e.org/{own}#>\nPREFIX i: <http://e.org/i#>\n\
                 PREFIX owl: <http://www.w3.org/2002/07/owl#>\n\
                 PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n{query}\n"
            );
            std::fs::write(dir.join(format!("{at}.rq")), query).unwrap();
            args.extend(["--query".into(), format!("{at}.rq"), format!("{at}.out")]);
        }
        let run = bin().current_dir(&dir).args(&args).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        for (at, query, answer) in queries {
            let mut made = std::fs::read_to_string(dir.join(format!("{at}.out"))).unwrap().replace("\r\n", "\n");
            if !made.is_empty() && !made.ends_with('\n') {
                made.push('\n');
            }
            assert_eq!(made, answer, "{ontology} --use-graphs {graphs} --format {format:?}: {query}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `reason` lists unsatisfiable classes in the order the reasoner's bottom node
/// iterates them. The node is a concurrent hash table keyed on each IRI's string
/// hash and filled in the order the classes were queued, and the listing copies
/// it through three hash sets of classes. `bottom-order.ofn` has 263
/// unsatisfiable classes, 159 of them in groups that collide in both tables, so
/// the listing turns on the queue order and on how the table's doublings
/// reorder its chains. The expected listing is ROBOT 1.9.10's (ODK v1.6.1) on
/// one CPU, the same three times over.
#[test]
fn reason_lists_unsatisfiable_classes_in_bottom_node_order() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/elk-order");
    let run = bin()
        .args(["reason", "-r", "ELK", "-i"])
        .arg(fixtures.join("bottom-order.ofn"))
        .output()
        .unwrap();
    assert!(!run.status.success());
    let listed = |text: &str| -> Vec<String> {
        text.lines()
            .filter_map(|l| l.split_once("unsatisfiable: ").map(|(_, iri)| iri.trim().to_string()))
            .collect()
    };
    let ours = listed(&String::from_utf8_lossy(&run.stdout));
    let robot = listed(&std::fs::read_to_string(fixtures.join("bottom-order.robot.txt")).unwrap());
    assert_eq!(robot.len(), 263);
    assert_eq!(ours, robot);
}

/// `owltools --export-parents` lists a cell's parents in the order of the sets
/// they pass through, the first being every superclass of the row's class with
/// owl:Thing among them. X:0000900 has twelve superclasses besides owl:Thing,
/// so owl:Thing takes that set from 16 buckets to 32; the two parents' classes
/// share a bucket at 16 and at every later step, and at 32 the second whole
/// comes first. The expected table is owltools 2020-04-06's (ODK v1.6.1), the
/// same three times over.
#[test]
fn export_parents_sizes_the_superclass_set_with_owl_thing() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/export-parents");
    let out = tmp("thing-sizes.tsv");
    let run = bin()
        .arg("owltools")
        .arg(fixtures.join("thing-sizes.ofn"))
        .args(["--reasoner", "mexr", "--export-parents", "-p", "BFO:0000050", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        std::fs::read_to_string(fixtures.join("thing-sizes.owltools.tsv")).unwrap()
    );
}

/// `owltools FILE -o -f FORMAT` writes a document with prefixes of its own, and
/// only functional syntax has those of the file it read. An `owl-axioms:` clause
/// names each entity by its label, and by its IRI under `--no-check`. As OWLTools
/// 2020-04-06 writes `owltools-formats/root.ofn`.
#[test]
fn owltools_writes_each_format_with_its_own_prefixes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-formats");
    let mut wrong = Vec::new();
    for (options, ending) in [
        ("-o -f obo", "obo"),
        ("-o -f obo --no-check", "no-check.obo"),
        ("-o", "owl"),
        ("-o -f ofn", "ofn"),
        ("-o -f ttl", "ttl"),
        ("-o -f owx", "owx"),
    ] {
        let out = tmp(&format!("owltools-formats.{ending}"));
        let run =
            bin().arg("owltools").arg(dir.join("root.ofn")).args(options.split(' ')).arg(&out).output().unwrap();
        assert!(run.status.success(), "{options}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        if written == std::fs::read_to_string(dir.join(format!("root.owltools.{ending}"))).unwrap() {
            let _ = std::fs::remove_file(&out);
        } else {
            wrong.push(format!("{options}: compare root.owltools.{ending} and {}", out.display()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `owltools --merge-imports-closure` makes the imports' axioms the ontology's
/// own, drops the import and names what it merged in a comment;
/// `--merge-axiom-annotations` then makes one axiom of the two that state one
/// xref. The expected document is owltools 2020-04-06's (ODK v1.6), the same
/// twice.
#[test]
fn owltools_merges_the_imports_closure_and_axiom_annotations() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-merge-imports");
    let out = tmp("merged-imports.obo");
    let run = bin()
        .arg("owltools")
        .arg("--use-catalog")
        .arg(fixtures.join("main.obo"))
        .args(["--merge-imports-closure", "--merge-axiom-annotations", "-o", "-f", "obo"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        std::fs::read_to_string(fixtures.join("merged.owltools.obo")).unwrap()
    );
}

/// `owltools --remove-axiom-annotations` takes the annotations off the axioms of
/// the ontology and changes nothing else: it still imports what it did, holds
/// none of it and declares no prefix it did not. The expected documents are
/// owltools 2020-04-06's.
#[test]
fn owltools_takes_axiom_annotations_off_an_ontology_that_imports() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-merge-imports");
    for (ext, format) in [("obo", ["-f", "obo"].as_slice()), ("owl", &[])] {
        let out = tmp(&format!("unannotated-imports.{ext}"));
        let run = bin()
            .arg("owltools")
            .arg("--use-catalog")
            .arg(fixtures.join("main.obo"))
            .args(["--remove-axiom-annotations", "-o"])
            .args(format)
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(format!("unannotated.owltools.{ext}"))).unwrap(),
            "{ext}"
        );
        let _ = std::fs::remove_file(&out);
    }
}

/// `owltools --remove-axiom-annotations` clears the annotations of the
/// ontology's own axioms, and the ontology still imports what it imported: the
/// document holds none of the import's axioms, whose annotations are the
/// import's. The expected document is owltools 2020-04-06's (ODK v1.6.1), the
/// same twice.
#[test]
fn owltools_removes_the_axiom_annotations_of_an_ontology_that_imports() {
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-remove-axiom-annotations");
    let out = tmp("no-axiom-annotations.owl");
    let run = bin()
        .args(["owltools", "--use-catalog"])
        .arg(fixtures.join("root.ofn"))
        .args(["--remove-axiom-annotations", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        std::fs::read_to_string(fixtures.join("root.owltools.owl")).unwrap()
    );
}

/// What an ontology imports is still in it after a command that works over it
/// and what its imports lend it, whether the command is the first of a chain,
/// follows one that has the closure lent to it, or follows one that has written
/// the ontology. The commands are those that hand back the ontology they were
/// given; the text of each document is held to a reference elsewhere.
#[test]
fn a_command_keeps_what_its_ontology_imports() {
    let catalog = robot_fixture("expand-import-catalog.xml");
    let update = robot_fixture("diff-imports-update.ru");
    let (catalog, update) = (catalog.to_str().unwrap(), update.to_str().unwrap());
    let input = robot_fixture("expand-import.ofn");
    let input = input.to_str().unwrap();
    let a = "http://example.org/x#A";
    let commands: Vec<Vec<&str>> = vec![
        vec!["annotate", "--annotation", "rdfs:comment", "x"],
        vec!["collapse"],
        vec!["convert"],
        vec!["expand"],
        vec!["expand", "--create-new-ontology", "true"],
        vec!["filter", "--term", a, "--select", "self imports"],
        vec!["materialize", "--reasoner", "ELK"],
        // A merge, and an unmerge, read an ontology that imports for themselves.
        vec!["merge", "--catalog", catalog, "--collapse-import-closure", "false"],
        vec!["query", "--update", update],
        vec!["reason", "--reasoner", "ELK"],
        vec!["reduce", "--reasoner", "ELK"],
        vec!["relax"],
        vec!["remove", "--term", a],
        vec!["remove-axiom-annotations"],
        vec!["rename", "--mapping", a, "http://example.org/x#Z"],
        vec!["repair"],
        vec!["unmerge", "--catalog", catalog, "-i", input],
    ];
    let first = tmp("keeps-imports-first.ofn");
    let first = first.to_str().unwrap();
    let mut dropped = Vec::new();
    for command in &commands {
        let read = match command.contains(&"--catalog") {
            true => vec!["-i", input],
            false => vec!["--catalog", catalog, "-i", input],
        };
        let chains = [
            [&command[..1], &read, &command[1..]].concat(),
            [&["relax", "--catalog", catalog, "-i", input][..], command].concat(),
            [&["annotate", "--catalog", catalog, "-i", input, "--annotation", "rdfs:comment", "y", "-o", first][..], command].concat(),
        ];
        for chain in chains {
            let out = tmp("keeps-imports.ofn");
            let _ = std::fs::remove_file(&out);
            let run = bin().args(&chain).arg("-o").arg(&out).output().unwrap();
            assert!(run.status.success(), "{chain:?}: {}", String::from_utf8_lossy(&run.stderr));
            let written = std::fs::read_to_string(&out).unwrap();
            if !written.contains("Import(<http://example.org/x/expand-import-child.owl>)") {
                dropped.push(chain.join(" "));
            }
        }
    }
    assert!(dropped.is_empty(), "commands that dropped the import:\n{}", dropped.join("\n"));
}

/// A class frame that states one xref twice — as a plain literal from an
/// imported mapping, with provenance, and as `xsd:string` from the OBO edit file
/// — writes it once, where the first of the two sorts. The frame's order is a
/// red-black tree's listing sorted by a run-merging sort. Under the frame's
/// comparison each of the two copies follows the other, so which comes first
/// turns on the frame's other axioms. With the full stanza
/// (`twin.obo`) the MESH xref stands in its alphabetical place after FMA; cut
/// down to its xrefs (`twin-cut.obo`) it stands first. The expected documents
/// are ROBOT 1.9.10's (ODK v1.6.1), the same three times over each.
#[test]
fn a_twice_stated_xref_stands_where_the_frame_sorts_its_first_copy() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/xref-twins");
    for variant in ["twin", "twin-cut"] {
        let out = tmp(&format!("{variant}.owl"));
        let run = bin()
            .arg("merge")
            .arg("--catalog")
            .arg(fixtures.join("catalog-v001.xml"))
            .arg("-i")
            .arg(fixtures.join(format!("{variant}.obo")))
            .args(["expand", "--no-expand-term", "http://purl.obolibrary.org/obo/RO_0002175", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(format!("{variant}.robot.owl"))).unwrap(),
            "{variant}"
        );
    }
}

/// `extract --method MIREOT` as ROBOT 1.9.11 writes it over `mireot.ofn` and
/// the ontology it imports: lower terms of every kind with their ancestors, a
/// term the input does not name, upper terms a climb stops at, branch terms of
/// each kind with their descendants, both trimmings of the intermediates, the
/// options a locality module reads and MIREOT does not, and a terms file.
#[test]
fn extract_mireot_as_robot_does() {
    let dir = tmp("extract-mireot");
    std::fs::create_dir_all(&dir).unwrap();
    let term = |local: &str| format!("http://example.org/mireot#{local}");
    let each = |option: &str, locals: &[&str]| -> Vec<String> {
        locals.iter().flat_map(|l| [option.to_string(), term(l)]).collect()
    };
    let lower = each(
        "--lower-term",
        &["X", "Q", "E", "K", "C", "Pun", "p", "pi", "inv", "d", "ap", "i1", "dt", "Mid", "Nope"],
    );
    let branches = each("--branch-from-term", &["Br", "p", "dup", "apb"]);
    let runs: Vec<(Vec<String>, &str)> = vec![
        (lower.clone(), "mireot.lower.robot.ofn"),
        (lower, "mireot.lower.robot.owl"),
        (
            [each("--lower-term", &["X", "C", "p"]), each("--upper-term", &["Z", "Up", "p3", "E"])].concat(),
            "mireot.upper.robot.ofn",
        ),
        (branches, "mireot.branch.robot.ofn"),
        (
            [
                each("--lower-term", &["X", "H"]),
                each("--upper-term", &["Z"]),
                each("--branch-from-term", &["Br"]),
                vec!["--intermediates".into(), "minimal".into()],
            ]
            .concat(),
            "mireot.minimal.robot.ofn",
        ),
        (
            [
                each("--lower-term", &["X", "H"]),
                each("--upper-term", &["Z", "Br"]),
                each("--branch-from-term", &["Br", "p3", "dup", "apb"]),
                vec!["--intermediates".into(), "none".into()],
            ]
            .concat(),
            "mireot.none.robot.ofn",
        ),
        (
            [
                "--lower-terms",
                robot_fixture("mireot-lower.txt").to_str().unwrap(),
                "--copy-ontology-annotations",
                "true",
                "-O",
                "http://example.org/other",
                "--annotate-with-source",
                "true",
                "--individuals",
                "exclude",
                "--imports",
                "exclude",
            ]
            .map(String::from)
            .to_vec(),
            "mireot.copy.robot.ofn",
        ),
    ];
    for (args, robot) in runs {
        let out = dir.join(format!("out.{}", robot.rsplit('.').next().unwrap()));
        let run = bin()
            .args(["extract", "--catalog"])
            .arg(robot_fixture("mireot-catalog.xml"))
            .arg("-i")
            .arg(robot_fixture("mireot.ofn"))
            .args(["--method", "MIREOT"])
            .args(&args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{robot}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A MIREOT module declares a built-in annotation property only when nothing
/// it brought before names that property, so what it declares follows the
/// order it brings its terms in, and each term's annotation assertions:
/// ROBOT 1.9.11's, the order its hash sets hold them, which is neither the
/// order they are given in nor IRI order.
#[test]
fn extract_mireot_brings_terms_and_assertions_in_robots_order() {
    let dir = tmp("extract-mireot-order");
    std::fs::create_dir_all(&dir).unwrap();
    let term = |local: &str| format!("http://example.org/mireot-order#{local}");
    for (locals, robot) in
        [(&["A", "H"][..], "mireot-order.terms.robot.ofn"), (&["T"][..], "mireot-order.assertions.robot.ofn")]
    {
        let out = dir.join("out.ofn");
        let run = bin()
            .args(["extract", "-i"])
            .arg(robot_fixture("mireot-order.ofn"))
            .args(["--method", "MIREOT"])
            .args(locals.iter().flat_map(|l| ["--lower-term".to_string(), term(l)]))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{robot}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A MIREOT walk that meets a cycle it cannot leave never ends, and ROBOT
/// 1.9.11 fails on it: annotation properties told each other's
/// super-property above a climb, and any asserted cycle below a branch term,
/// of every kind and under `--intermediates none`. A cycle of classes, object
/// or data properties above a climb is one node, and the climb ends.
#[test]
fn extract_mireot_fails_on_a_walk_without_end() {
    let out = tmp("mireot-cycles.ofn");
    let term = |local: &str| format!("http://example.org/mireot-cycles#{local}");
    let extract = |args: &[String]| {
        bin()
            .args(["extract", "-i"])
            .arg(robot_fixture("mireot-cycles.ofn"))
            .args(["--method", "MIREOT"])
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap()
    };
    for args in [
        vec!["--lower-term".to_string(), term("a1")],
        vec!["--branch-from-term".to_string(), term("R1")],
        vec!["--branch-from-term".to_string(), term("o1")],
        vec!["--branch-from-term".to_string(), term("d1")],
        vec!["--branch-from-term".to_string(), term("a1")],
        vec!["--branch-from-term".to_string(), term("R1"), "--intermediates".to_string(), "none".to_string()],
    ] {
        let run = extract(&args);
        assert!(!run.status.success(), "{args:?} ended");
        assert!(String::from_utf8_lossy(&run.stderr).contains("a cycle through"), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
    }
    let lower: Vec<String> = ["K", "R1", "o1", "d1"].iter().flat_map(|l| ["--lower-term".to_string(), term(l)]).collect();
    let run = extract(&lower);
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("mireot-cycles.lower.robot.ofn"));
    let _ = std::fs::remove_file(&out);
}

/// `--intermediates` on a locality module as ROBOT 1.9.11 trims it: `minimal`
/// collapses the module at threshold 2, keeping the terms; `none` keeps the
/// terms and their asserted named superclasses, drops every other class with
/// what names it, and bridges nothing.
#[test]
fn extract_trims_intermediates_as_robot_does() {
    let out = tmp("slme-intermediates.ofn");
    let term = |local: &str| format!("http://example.org/slme-intermediates#{local}");
    for (method, mode, robot) in [
        ("BOT", "minimal", "slme-intermediates.bot-minimal.robot.ofn"),
        ("BOT", "none", "slme-intermediates.bot-none.robot.ofn"),
        ("TOP", "minimal", "slme-intermediates.top-minimal.robot.ofn"),
    ] {
        let run = bin()
            .args(["extract", "-i"])
            .arg(robot_fixture("slme-intermediates.ofn"))
            .args(["--method", method, "--term", &term("X"), "--term", &term("S"), "--intermediates", mode, "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{robot}");
    }
    let _ = std::fs::remove_file(&out);
}

/// `--intermediates minimal` goes over a module once, as ROBOT 1.9.11 does: `Two`
/// has one subclass once `Between` is out, and stays. `collapse` goes on until no
/// class qualifies, and takes it out.
#[test]
fn minimal_intermediates_are_taken_out_in_one_pass() {
    let out = tmp("collapse-once.ofn");
    for (name, args) in [
        ("climbed", "extract -m MIREOT --lower-term #Leaf --intermediates minimal"),
        ("descended", "extract -m MIREOT --branch-from-term #Two --intermediates minimal"),
        ("module", "extract -m BOT --term #Leaf --intermediates minimal"),
        ("collapsed", "collapse --precious #Leaf"),
    ] {
        let run = bin()
            .args(args.replace('#', "http://example.org/collapse-once#").split(' '))
            .arg("-i")
            .arg(robot_fixture("collapse-once.ofn"))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let robot = fixture_text(&format!("collapse-once.{name}.robot.ofn"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), robot, "{name}");
    }
    let _ = std::fs::remove_file(&out);
}

/// A class told only that it is its own subclass has no class above it, `owl:Thing`
/// neither, and no more has a property: an extracted module, the structural reasoner
/// and what is under such a class have it so. What the structural reasoner has
/// asserted it is told, and none of it is redundant. As ROBOT 1.9.11 has it.
#[test]
fn a_class_told_only_itself_has_nothing_above_it() {
    let out = tmp("told-itself.ofn");
    for (name, args) in [
        ("module", "extract -m MIREOT --lower-term #Below --lower-term #Loop --lower-term #part --lower-term #size"),
        ("reasoned", "reason -r structural --equivalent-classes-allowed all"),
        ("indirect", "reason -r structural --equivalent-classes-allowed all --include-indirect true"),
        (
            "types",
            "reason -r structural --equivalent-classes-allowed all --include-indirect true \
             --axiom-generators ClassAssertion",
        ),
        ("reduced", "reduce -r structural"),
    ] {
        let run = bin()
            .args(args.replace('#', "http://example.org/told-itself#").split(' '))
            .arg("-i")
            .arg(robot_fixture("told-itself.ofn"))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let robot = fixture_text(&format!("told-itself.{name}.robot.ofn"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), robot, "{name}");
    }
    let _ = std::fs::remove_file(&out);
}

/// Classes linked to one expression of a class `collapse` takes out hold one node,
/// whichever pass links them: `Early` is linked to that of `Mid` in the first, `Under`
/// and `Low` in the second, once `Late` is out. As ROBOT 1.9.11 numbers them.
#[test]
fn classes_linked_to_one_expression_in_two_passes_share_its_node() {
    let out = tmp("collapse-late.owl");
    let run = bin()
        .args(["collapse", "--threshold", "3", "-i"])
        .arg(robot_fixture("collapse-late.ofn"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text("collapse-late.robot.owl"));
    let _ = std::fs::remove_file(&out);
}

/// `--intermediates minimal` and `none` take out of a module the classes an import
/// states as they do the ontology's own, as ROBOT 1.9.11 does: `A`, a subclass of
/// `B` here, is one of `E`, the import's topmost class, once those between are out.
#[test]
fn intermediates_an_import_states_are_taken_out() {
    let out = tmp("intermediates-import.ofn");
    for mode in ["minimal", "none"] {
        let run = bin()
            .args(["extract", "-m", "BOT", "--term", "http://example.org/intermediates#A", "--intermediates", mode])
            .arg("--catalog")
            .arg(robot_fixture("intermediates-catalog.xml"))
            .arg("-i")
            .arg(robot_fixture("intermediates.ofn"))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{mode}: {}", String::from_utf8_lossy(&run.stderr));
        let robot = fixture_text(&format!("intermediates.{mode}.robot.ofn"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), robot, "{mode}");
    }
    let _ = std::fs::remove_file(&out);
}

/// `template --ancestors` as ROBOT 1.9.11 writes it over `mireot.ofn`: each
/// term of the generated axioms the input names comes with the ancestors the
/// input gives it and their labels, before any merge. A value after the switch
/// is refused.
#[test]
fn template_brings_ancestors_as_robot_does() {
    let out = tmp("template-ancestors.ofn");
    let template = |args: &[&str]| {
        bin()
            .args(["template", "--catalog"])
            .arg(robot_fixture("mireot-catalog.xml"))
            .arg("-i")
            .arg(robot_fixture("mireot.ofn"))
            .arg("-t")
            .arg(robot_fixture("mireot-template.tsv"))
            .args(args)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap()
    };
    for (args, robot) in [
        (&["--ancestors"][..], "mireot.template.robot.ofn"),
        (&["--ancestors", "--merge-before"][..], "mireot.template-merge.robot.ofn"),
    ] {
        let run = template(args);
        assert!(run.status.success(), "{robot}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_text(robot), "{robot}");
    }
    assert!(!template(&["--ancestors", "true"]).status.success(), "--ancestors true was read");
    let _ = std::fs::remove_file(&out);
}

/// Write a parquet of string columns and an `embedding` column, a vector a row.
/// `large`: the strings in polars' layout (LargeUtf8), which OLS's embedder
/// writes; duckdb and OLS's published files use Utf8. om reads both.
fn embedding_parquet(
    path: &std::path::Path,
    strings: &[(&str, Vec<&str>)],
    vectors: &[Vec<f32>],
    large: bool,
) {
    use arrow_array::builder::{Float32Builder, ListBuilder};
    use arrow_array::{ArrayRef, LargeStringArray, RecordBatch, StringArray};
    use arrow_schema::{DataType, Field, Schema};
    use std::sync::Arc;

    let text_type = if large { DataType::LargeUtf8 } else { DataType::Utf8 };
    let mut fields: Vec<Field> =
        strings.iter().map(|(name, _)| Field::new(*name, text_type.clone(), true)).collect();
    fields.push(Field::new(
        "embedding",
        DataType::List(Arc::new(Field::new("item", DataType::Float32, true))),
        true,
    ));
    let mut columns: Vec<ArrayRef> = strings
        .iter()
        .map(|(_, values)| -> ArrayRef {
            if large {
                Arc::new(LargeStringArray::from(values.clone()))
            } else {
                Arc::new(StringArray::from(values.clone()))
            }
        })
        .collect();
    let mut emb = ListBuilder::new(Float32Builder::new());
    for v in vectors {
        emb.values().append_slice(v);
        emb.append(true);
    }
    columns.push(Arc::new(emb.finish()));
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(schema.clone(), columns).unwrap();
    let file = std::fs::File::create(path).unwrap();
    let mut w = parquet::arrow::ArrowWriter::try_new(file, schema, None).unwrap();
    w.write(&batch).unwrap();
    w.close().unwrap();
}

/// `map --query-embeddings` takes the query vectors from a parquet instead of
/// an API, `--pca-model` projects them the way OLS does, and the two must then
/// agree in width with the term vectors. The terms are written in OLS's reduced
/// space (2-d), the queries full width (3-d).
#[test]
fn map_searches_precomputed_query_vectors_through_a_pca_model() {
    // Two terms, reduced to 2-d: A along the first axis, B along the second.
    let terms = tmp("map-terms.parquet");
    embedding_parquet(
        &terms,
        &[
            ("pk", vec!["1", "2"]),
            ("ontology_id", vec!["o", "o"]),
            ("entity_type", vec!["class", "class"]),
            ("iri", vec!["http://x.org/A", "http://x.org/B"]),
            ("label", vec!["alpha", "beta"]),
            ("hash", vec!["ha", "hb"]),
            ("text_to_embed", vec!["alpha", "beta"]),
            ("string_type", vec!["LABEL", "LABEL"]),
        ],
        &[vec![1.0, 0.0], vec![0.0, 1.0]],
        false,
    );
    // The queries, full width (3-d): the PCA drops the middle dimension.
    let queries_pq = tmp("map-queries.parquet");
    embedding_parquet(
        &queries_pq,
        &[("text_to_embed", vec!["an alpha thing", "beta-ish"])],
        &[vec![2.0, 5.0, 0.1], vec![0.0, 5.0, 3.0]],
        true,
    );
    let pca = tmp("map-pca2.json");
    std::fs::write(&pca, r#"{"mean":[0,0,0],"components":[[1,0],[0,0],[0,1]]}"#).unwrap();
    let queries = tmp("map-queries.txt");
    std::fs::write(&queries, "an alpha thing\nbeta-ish\n").unwrap();

    let out = bin()
        .args(["map", "--format", "json", "--queries"]).arg(&queries)
        .arg("--embeddings").arg(&terms)
        .arg("--query-embeddings").arg(&queries_pq)
        .arg("--pca-model").arg(&pca)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let top = |i: usize| json[i]["candidates"][0]["iri"].as_str().unwrap().to_string();
    assert_eq!(top(0), "http://x.org/A");
    assert_eq!(top(1), "http://x.org/B");
    assert_eq!(json[0]["candidates"][0]["channel"], "semantic");
    // No API key was needed or consulted.
    assert!(!String::from_utf8_lossy(&out.stderr).contains("API key"));

    // Without the projection the widths disagree, and it says so.
    let out = bin()
        .args(["map", "--queries"]).arg(&queries)
        .arg("--embeddings").arg(&terms)
        .arg("--query-embeddings").arg(&queries_pq)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("3 dimensions") && err.contains("--pca-model"), "{err}");

    // A query the parquet lacks is an error naming it.
    std::fs::write(&queries, "an alpha thing\nunknown query\n").unwrap();
    let out = bin()
        .args(["map", "--queries"]).arg(&queries)
        .arg("--embeddings").arg(&terms)
        .arg("--query-embeddings").arg(&queries_pq)
        .arg("--pca-model").arg(&pca)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("1 of 2 queries") && err.contains("unknown query"), "{err}");

    // The flags without a term parquet are refused.
    let out = bin()
        .args(["map", "--queries"]).arg(&queries)
        .arg("--query-embeddings").arg(&queries_pq)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("need an --embeddings parquet"));
}

/// `map` gives each query its own answer, the queries in the order asked, and
/// the same bytes on one thread as on several: with more queries than it
/// compares in one pass over the vectors, and with a term's two vectors (its
/// label's, its synonym's) far apart in the table.
#[test]
fn map_answers_each_query_alike_on_one_thread_and_on_several() {
    let at = |degrees: f32| vec![degrees.to_radians().cos(), degrees.to_radians().sin()];
    // 40 terms round a circle, 9 degrees apart; each one's synonym is on the far
    // side, between two other terms' labels. Labels first, then the synonyms.
    let terms = 40;
    let label_at = |k: usize| k as f32 * 9.0;
    let synonym_at = |k: usize| k as f32 * 9.0 + 184.5;
    let pks: Vec<String> = (0..terms).chain(0..terms).map(|k| format!("o+class+{k}")).collect();
    let iris: Vec<String> = (0..terms).chain(0..terms).map(|k| format!("http://x.org/T{k}")).collect();
    let labels: Vec<String> = (0..terms).chain(0..terms).map(|k| format!("term {k}")).collect();
    let texts: Vec<String> = (0..terms)
        .map(|k| format!("term {k}"))
        .chain((0..terms).map(|k| format!("synonym of {k}")))
        .collect();
    let kinds: Vec<&str> = (0..terms).map(|_| "LABEL").chain((0..terms).map(|_| "SYNONYM")).collect();
    let vectors: Vec<Vec<f32>> =
        (0..terms).map(|k| at(label_at(k))).chain((0..terms).map(|k| at(synonym_at(k)))).collect();
    fn column(values: &[String]) -> Vec<&str> {
        values.iter().map(|s| s.as_str()).collect()
    }
    let table = tmp("map-threads-terms.parquet");
    embedding_parquet(
        &table,
        &[
            ("pk", column(&pks)),
            ("ontology_id", vec!["o"; 2 * terms]),
            ("entity_type", vec!["class"; 2 * terms]),
            ("iri", column(&iris)),
            ("label", column(&labels)),
            ("hash", column(&texts)),
            ("text_to_embed", column(&texts)),
            ("string_type", kinds),
        ],
        &vectors,
        false,
    );

    // 45 queries, 8 degrees apart and off every vector: each has one nearest.
    let asked: Vec<String> = (0..45).map(|i| format!("query {i}")).collect();
    let query_at = |i: usize| i as f32 * 8.0 + 2.0;
    let queries_pq = tmp("map-threads-queries.parquet");
    embedding_parquet(
        &queries_pq,
        &[("text_to_embed", column(&asked))],
        &(0..asked.len()).map(|i| at(query_at(i))).collect::<Vec<_>>(),
        true,
    );
    let queries = tmp("map-threads-queries.txt");
    std::fs::write(&queries, asked.join("\n") + "\n").unwrap();

    // The nearest vector to a query, by the angle between them.
    let apart = |a: f32, b: f32| {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    };
    let nearest = |i: usize| -> (usize, bool) {
        let mut found: Vec<(f32, usize, bool)> = (0..terms)
            .flat_map(|k| {
                [
                    (apart(query_at(i), label_at(k)), k, false),
                    (apart(query_at(i), synonym_at(k)), k, true),
                ]
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(found[1].0 - found[0].0 > 0.4, "query {i} has two nearest");
        (found[0].1, found[0].2)
    };

    let run = |threads: &str, extra: &[&str]| {
        let out = bin()
            .env("RAYON_NUM_THREADS", threads)
            .args(["map", "--queries"]).arg(&queries)
            .arg("--embeddings").arg(&table)
            .arg("--query-embeddings").arg(&queries_pq)
            .args(extra)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(&format!("on {threads} threads")),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };

    // A shortlist of three.
    let one = run("1", &["--format", "json", "--top-n", "3"]);
    assert_eq!(one, run("4", &["--format", "json", "--top-n", "3"]));
    let json: serde_json::Value = serde_json::from_str(&one).unwrap();
    let answers = json.as_array().unwrap();
    assert_eq!(answers.len(), asked.len());
    let mut by_synonym = 0;
    for (i, answer) in answers.iter().enumerate() {
        assert_eq!(answer["query"], asked[i].as_str());
        let candidates = answer["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), 3, "{answer}");
        let (term, synonym) = nearest(i);
        assert_eq!(candidates[0]["iri"], format!("http://x.org/T{term}").as_str(), "query {i}");
        let matched = if synonym { format!("synonym of {term}") } else { format!("term {term}") };
        assert_eq!(candidates[0]["matched"], matched.as_str(), "query {i}");
        by_synonym += synonym as usize;
        let iris: std::collections::HashSet<&str> =
            candidates.iter().map(|c| c["iri"].as_str().unwrap()).collect();
        assert_eq!(iris.len(), 3, "an IRI twice: {answer}");
    }
    assert!(by_synonym > 10 && by_synonym < 35, "{by_synonym} answered by a synonym");

    // The single best of the ontology, as a table: a line a query, in the order
    // asked.
    let one = run("1", &["--target-ontology", "o"]);
    assert_eq!(one, run("3", &["--target-ontology", "o"]));
    let lines: Vec<&str> = one.lines().collect();
    assert_eq!(lines.len(), asked.len(), "{one}");
    for (i, line) in lines.iter().enumerate() {
        let cells: Vec<&str> = line.split('\t').collect();
        assert_eq!(cells[0], asked[i]);
        assert_eq!(cells[2], format!("http://x.org/T{}", nearest(i).0));
    }
}

/// An unprefixed qualifier key or custom tag that names a `[Typedef]` whose
/// `xref` renames it is that xref's property, as OWL API's relation-shorthand
/// rule reads it: UBERON's `{seeAlso="…"}` is `rdfs:seeAlso`, the xref of its
/// `seeAlso` typedef, declared once. Without such a typedef the key is in the
/// oboInOwl namespace. ROBOT 1.9.10 writes both so.
#[test]
fn obo_qualifier_key_named_by_a_typedef_xref() {
    let body = "format-version: 1.2\nontology: q\n\n[Term]\nid: Q:1\nname: one\n\
                xref: E:1 {seeAlso=\"https://x.org/i\", source=\"s\"}\n\
                property_value: taxon_notes \"n\" xsd:string {seeAlso=\"Q:2\"}\n\n\
                [Typedef]\nid: taxon_notes\nname: taxon notes\nis_metadata_tag: true\n";
    let typedef = "\n[Typedef]\nid: seeAlso\nname: see also\n\
                   xref: http://www.w3.org/2000/01/rdf-schema#seeAlso\nis_metadata_tag: true\n";
    for (with_typedef, property, other) in [
        (true, "rdfs:seeAlso", "oboInOwl#seeAlso"),
        (false, "<http://www.geneontology.org/formats/oboInOwl#seeAlso>", "rdf-schema#seeAlso"),
    ] {
        let src = tmp("typedef-qualifier.obo");
        std::fs::write(&src, format!("{body}{}", if with_typedef { typedef } else { "" })).unwrap();
        let out = tmp("typedef-qualifier.ofn");
        let run = bin().args(["convert", "-i"]).arg(&src).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(!text.contains(other), "{with_typedef}: {text}");
        assert_eq!(text.matches(&format!("Annotation({property} ")).count(), 2, "{with_typedef}: {text}");
        assert_eq!(text.matches(&format!("Declaration(AnnotationProperty({property}))")).count(), 1, "{with_typedef}: {text}");
        let _ = std::fs::remove_file(&src);
        let _ = std::fs::remove_file(&out);
    }
}

/// A MIREOT module brings each annotation property an assertion uses as
/// ROBOT's `OntologyHelper.copy` does: with the property's own frame the first
/// time, and the properties that frame uses with theirs. ROBOT 1.9.10 brings
/// the label and definition of `end_dpf`, its `has_unit`, and the labels of
/// `has_unit` and of the definition property, and declares `has_unit`, which
/// no term's assertion uses.
#[test]
fn extract_mireot_brings_annotation_property_frames() {
    let src = tmp("mireot-frames.ofn");
    std::fs::write(
        &src,
        "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
         Prefix(obo:=<http://purl.obolibrary.org/obo/>)\n\
         Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)\n\
         Ontology(<http://example.org/p/src.owl>\n\
         Declaration(Class(obo:EX_0000000))\n\
         Declaration(Class(obo:EX_0000001))\n\
         Declaration(Class(obo:EX_0000009))\n\
         Declaration(AnnotationProperty(obo:ex#end_dpf))\n\
         Declaration(AnnotationProperty(obo:ex#has_unit))\n\
         Declaration(AnnotationProperty(obo:IAO_0000115))\n\
         Declaration(AnnotationProperty(oio:hasDbXref))\n\
         AnnotationAssertion(rdfs:label obo:ex#end_dpf \"end, days post fertilization\")\n\
         AnnotationAssertion(obo:IAO_0000115 obo:ex#end_dpf \"a definition of the property\")\n\
         AnnotationAssertion(obo:ex#has_unit obo:ex#end_dpf obo:UO_0000033)\n\
         AnnotationAssertion(rdfs:label obo:ex#has_unit \"has unit\")\n\
         AnnotationAssertion(rdfs:label obo:IAO_0000115 \"definition\")\n\
         AnnotationAssertion(rdfs:label obo:EX_0000000 \"root\")\n\
         AnnotationAssertion(rdfs:label obo:EX_0000001 \"child one\")\n\
         AnnotationAssertion(Annotation(oio:hasDbXref \"PMID:1\") obo:IAO_0000115 obo:EX_0000001 \"def of child one\")\n\
         AnnotationAssertion(obo:ex#end_dpf obo:EX_0000001 \"3\"^^xsd:integer)\n\
         AnnotationAssertion(rdfs:label obo:EX_0000009 \"unrelated\")\n\
         SubClassOf(obo:EX_0000001 obo:EX_0000000)\n\
         )\n",
    )
    .unwrap();
    let out = tmp("mireot-frames.out.ofn");
    let run = bin()
        .args(["extract", "-i"])
        .arg(&src)
        .args(["--method", "MIREOT", "--branch-from-term", "http://purl.obolibrary.org/obo/EX_0000000"])
        .args(["--copy-ontology-annotations", "false", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let text = std::fs::read_to_string(&out).unwrap();
    for brought in [
        "<http://purl.obolibrary.org/obo/ex#end_dpf> \"end, days post fertilization\"",
        "<http://purl.obolibrary.org/obo/ex#end_dpf> \"a definition of the property\"",
        "<http://purl.obolibrary.org/obo/ex#end_dpf> <http://purl.obolibrary.org/obo/UO_0000033>",
        "<http://purl.obolibrary.org/obo/ex#has_unit> \"has unit\"",
        "<http://purl.obolibrary.org/obo/IAO_0000115> \"definition\"",
        "Declaration(AnnotationProperty(<http://purl.obolibrary.org/obo/ex#has_unit>))",
        "\"def of child one\"",
    ] {
        assert!(text.contains(brought), "{brought}: {text}");
    }
    assert!(!text.contains("unrelated"), "{text}");
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&out);
}

/// `extract-strings --names` lists every name of every scope beside the strings
/// table, which stays what it is without the option: labels and exact synonyms.
#[test]
fn extract_strings_names_lists_every_scope_and_leaves_the_strings_alone() {
    let src = tmp("names.ofn");
    std::fs::write(
        &src,
        "Prefix(obo:=<http://purl.obolibrary.org/obo/>)\n\
         Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)\n\
         Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
         Ontology(<http://purl.obolibrary.org/obo/ex.owl>\n\
         Declaration(Class(obo:EX_0000001))\n\
         Declaration(Class(obo:EX_0000002))\n\
         Declaration(Class(obo:OTHER_0000001))\n\
         AnnotationAssertion(rdfs:label obo:EX_0000001 \"bis(2-ethylhexyl) phthalate\"@en)\n\
         AnnotationAssertion(oio:hasExactSynonym obo:EX_0000001 \"di(2-ethylhexyl) phthalate\")\n\
         AnnotationAssertion(Annotation(oio:hasSynonymType obo:OMO_0003000) oio:hasRelatedSynonym obo:EX_0000001 \"DEHP\")\n\
         AnnotationAssertion(oio:hasRelatedSynonym obo:EX_0000001 \"DEHP\")\n\
         AnnotationAssertion(oio:hasBroadSynonym obo:EX_0000001 \"phthalate ester\")\n\
         AnnotationAssertion(oio:hasNarrowSynonym obo:EX_0000001 \"DEHP isomer\")\n\
         AnnotationAssertion(rdfs:label obo:EX_0000002 \"old term\")\n\
         AnnotationAssertion(owl:deprecated obo:EX_0000002 \"true\"^^xsd:boolean)\n\
         AnnotationAssertion(rdfs:label obo:OTHER_0000001 \"another ontology's term\")\n\
         AnnotationAssertion(oio:hasRelatedSynonym obo:OTHER_0000001 \"not ours\")\n\
         )\n",
    )
    .unwrap();
    let extract = |strings: &std::path::Path, names: Option<&std::path::Path>| {
        let mut cmd = bin();
        cmd.args(["extract-strings", "-i"]).arg(&src);
        cmd.args(["--ontology-id", "ex", "--preferred-prefix", "EX", "-o"]).arg(strings);
        if let Some(names) = names {
            cmd.arg("--names").arg(names);
        }
        let run = cmd.output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    };
    let (plain, strings, names) = (tmp("names.plain.tsv"), tmp("names.strings.tsv"), tmp("names.names.tsv"));
    extract(&plain, None);
    extract(&strings, Some(&names));

    let ex1 = "ex\tclass\thttp://purl.obolibrary.org/obo/EX_0000001";
    let expected = format!(
        "ontology_id\tentity_type\tiri\tname\tscope\tsynonym_type\tlang\tis_obsolete\n\
         {ex1}\tbis(2-ethylhexyl) phthalate\tlabel\t\ten\t\n\
         {ex1}\tdi(2-ethylhexyl) phthalate\texact\t\t\t\n\
         {ex1}\tDEHP\trelated\t\t\t\n\
         {ex1}\tDEHP\trelated\thttp://purl.obolibrary.org/obo/OMO_0003000\t\t\n\
         {ex1}\tphthalate ester\tbroad\t\t\t\n\
         {ex1}\tDEHP isomer\tnarrow\t\t\t\n\
         ex\tclass\thttp://purl.obolibrary.org/obo/EX_0000002\told term\tlabel\t\t\ttrue\n"
    );
    assert_eq!(std::fs::read_to_string(&names).unwrap(), expected);

    // The strings table is the same bytes with and without the names beside it,
    // and holds none of the other scopes.
    let table = std::fs::read_to_string(&strings).unwrap();
    assert_eq!(table, std::fs::read_to_string(&plain).unwrap());
    assert_eq!(table.lines().count(), 4, "{table}");
    for absent in ["DEHP", "phthalate ester", "not ours"] {
        assert!(!table.contains(&format!("\t{absent}\t")), "{absent}: {table}");
    }
    for f in [&src, &plain, &strings, &names] {
        let _ = std::fs::remove_file(f);
    }
}

/// `extract-strings --facts` writes what the document states about each entity
/// besides declaring it, and about itself, one JSON object a line, sorted:
/// annotations, superclasses and types that are expressions (named ones are
/// parents, and a general axiom is about no entity), equivalents, disjoints and
/// disjoint unions, a property's domain, range, inverse, characteristics, chain
/// and inverse superproperty, and what an individual is or is not related to,
/// an inverse assertion as a fact of the individual it goes from. A fact from
/// an annotated axiom has the axiom's annotations as its qualifiers, and a
/// named parent whose axiom is annotated is a fact, of each kind of parent.
/// A typed literal has its datatype, a fact's or a qualifier's, but one of
/// `xsd:string`, and a disjointness of three members has their number. The
/// ontology has its annotations, version and imports; what the import states
/// is left out, and the strings table is the same bytes as without the option.
#[test]
fn extract_strings_facts_lists_what_the_document_states_about_each_entity() {
    let (src, imported) = (tmp("facts.ofn"), tmp("facts-import.ofn"));
    std::fs::write(
        &imported,
        "Prefix(obo:=<http://purl.obolibrary.org/obo/>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://purl.obolibrary.org/obo/imp.owl>\n\
         Declaration(Class(obo:IMP_1))\n\
         AnnotationAssertion(rdfs:comment obo:IMP_1 \"imported\")\n\
         )\n",
    )
    .unwrap();
    let import = format!("file://{}", imported.display());
    std::fs::write(
        &src,
        format!(
            "Prefix(obo:=<http://purl.obolibrary.org/obo/>)\n\
             Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)\n\
             Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
             Prefix(dcterms:=<http://purl.org/dc/terms/>)\n\
             Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
             Ontology(<http://purl.obolibrary.org/obo/ex.owl> <http://purl.obolibrary.org/obo/ex/releases/1/ex.owl>\n\
             Import(<{import}>)\n\
             Annotation(dcterms:title \"Example\"@en)\n\
             Annotation(dcterms:license <https://creativecommons.org/licenses/by/4.0/>)\n\
             Declaration(Class(obo:EX_1))\n\
             Declaration(Class(obo:EX_2))\n\
             Declaration(Class(obo:EX_3))\n\
             Declaration(Class(obo:EX_4))\n\
             Declaration(ObjectProperty(obo:RO_1))\n\
             Declaration(ObjectProperty(obo:RO_2))\n\
             Declaration(DataProperty(obo:EX_dp))\n\
             Declaration(AnnotationProperty(obo:EX_ap))\n\
             Declaration(NamedIndividual(obo:EX_10))\n\
             Declaration(NamedIndividual(obo:EX_11))\n\
             Declaration(ObjectProperty(obo:RO_3))\n\
             Declaration(DataProperty(obo:EX_dp2))\n\
             AnnotationAssertion(rdfs:label obo:EX_1 \"one\"@en)\n\
             AnnotationAssertion(oio:hasDbXref obo:EX_1 \"MESH:D1\")\n\
             AnnotationAssertion(obo:IAO_0100001 obo:EX_2 obo:EX_1)\n\
             AnnotationAssertion(Annotation(oio:hasDbXref \"PMID:2\") Annotation(oio:hasDbXref \"PMID:1\") obo:IAO_0000115 obo:EX_1 \"The first.\"@en)\n\
             SubClassOf(obo:EX_1 obo:EX_4)\n\
             SubClassOf(Annotation(oio:source <https://example.org/s>) obo:EX_1 ObjectAllValuesFrom(obo:RO_1 obo:EX_3))\n\
             EquivalentClasses(obo:EX_3 ObjectIntersectionOf(obo:EX_4 ObjectSomeValuesFrom(obo:RO_1 obo:EX_1)))\n\
             EquivalentClasses(obo:EX_2 obo:EX_4)\n\
             DisjointClasses(obo:EX_1 obo:EX_2)\n\
             DisjointUnion(obo:EX_4 obo:EX_1 obo:EX_3)\n\
             SubObjectPropertyOf(ObjectPropertyChain(obo:RO_1 obo:RO_2) obo:RO_1)\n\
             SubObjectPropertyOf(obo:RO_2 ObjectInverseOf(obo:RO_1))\n\
             InverseObjectProperties(obo:RO_1 obo:RO_2)\n\
             TransitiveObjectProperty(obo:RO_1)\n\
             ObjectPropertyDomain(obo:RO_1 obo:EX_4)\n\
             ObjectPropertyRange(obo:RO_1 ObjectUnionOf(obo:EX_1 obo:EX_3))\n\
             FunctionalDataProperty(obo:EX_dp)\n\
             DataPropertyRange(obo:EX_dp xsd:integer)\n\
             AnnotationPropertyRange(obo:EX_ap xsd:string)\n\
             ClassAssertion(obo:EX_1 obo:EX_10)\n\
             ClassAssertion(ObjectSomeValuesFrom(obo:RO_1 obo:EX_3) obo:EX_10)\n\
             ObjectPropertyAssertion(obo:RO_1 obo:EX_10 obo:EX_11)\n\
             ObjectPropertyAssertion(ObjectInverseOf(obo:RO_2) obo:EX_10 obo:EX_11)\n\
             DataPropertyAssertion(obo:EX_dp obo:EX_10 \"3\"^^xsd:integer)\n\
             NegativeObjectPropertyAssertion(obo:RO_2 obo:EX_10 obo:EX_11)\n\
             DifferentIndividuals(obo:EX_10 obo:EX_11)\n\
             SubClassOf(ObjectSomeValuesFrom(obo:RO_1 obo:EX_1) obo:EX_4)\n\
             AnnotationAssertion(<http://www.w3.org/2002/07/owl#deprecated> obo:EX_2 \"true\"^^xsd:boolean)\n\
             AnnotationAssertion(rdfs:comment obo:EX_3 \"plain\"^^xsd:string)\n\
             AnnotationAssertion(Annotation(obo:EX_ap \"1\"^^xsd:integer) rdfs:comment obo:EX_4 \"four\")\n\
             DisjointClasses(obo:EX_1 obo:EX_3 ObjectSomeValuesFrom(obo:RO_1 obo:EX_2))\n\
             SubClassOf(Annotation(oio:source \"EX:s\") obo:EX_3 obo:EX_4)\n\
             SubObjectPropertyOf(Annotation(oio:source \"EX:s\") obo:RO_3 obo:RO_1)\n\
             SubDataPropertyOf(Annotation(oio:source \"EX:s\") obo:EX_dp2 obo:EX_dp)\n\
             SubAnnotationPropertyOf(Annotation(oio:source \"EX:s\") obo:EX_ap rdfs:comment)\n\
             ClassAssertion(Annotation(oio:source \"EX:s\") obo:EX_2 obo:EX_11)\n\
             )\n"
        ),
    )
    .unwrap();
    let (plain, strings, facts) = (tmp("facts.plain.tsv"), tmp("facts.strings.tsv"), tmp("facts.jsonl"));
    for (out, with_facts) in [(&plain, false), (&strings, true)] {
        let mut cmd = bin();
        cmd.args(["extract-strings", "-i"]).arg(&src);
        cmd.args(["--ontology-id", "ex", "--preferred-prefix", "EX", "-o"]).arg(out);
        if with_facts {
            cmd.arg("--facts").arg(&facts);
        }
        let run = cmd.output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    }
    assert_eq!(std::fs::read_to_string(&strings).unwrap(), std::fs::read_to_string(&plain).unwrap());

    let obo = |s: &str| {
        s.replace("obo:", "http://purl.obolibrary.org/obo/")
            .replace("oio:", "http://www.geneontology.org/formats/oboInOwl#")
    };
    let xsd = "http://www.w3.org/2001/XMLSchema#";
    let (rdfs, owl) = ("http://www.w3.org/2000/01/rdf-schema#", "http://www.w3.org/2002/07/owl#");
    // A fact is its fields, `members` as text, and its qualifiers as
    // `property|value|lang|datatype|kind` joined by `;`.
    let expected: Vec<[String; 9]> = [
        ["obo:EX_1", "annotation", "obo:IAO_0000115", "The first.", "en", "", "literal", "", "oio:hasDbXref|PMID:1|||literal;oio:hasDbXref|PMID:2|||literal"],
        ["obo:EX_1", "annotation", "oio:hasDbXref", "MESH:D1", "", "", "literal", "", ""],
        ["obo:EX_1", "annotation", &format!("{rdfs}label"), "one", "en", "", "literal", "", ""],
        ["obo:EX_1", "disjoint", "", "obo:EX_2", "", "", "iri", "", ""],
        ["obo:EX_1", "disjoint", "", "obo:EX_3", "", "", "iri", "3", ""],
        ["obo:EX_1", "disjoint", "", "obo:RO_1 some obo:EX_2", "", "", "expression", "3", ""],
        ["obo:EX_1", "subclass", "", "obo:RO_1 only obo:EX_3", "", "", "expression", "", "oio:source|https://example.org/s|||iri"],
        ["obo:EX_10", "different", "", "obo:EX_11", "", "", "iri", "", ""],
        ["obo:EX_10", "fact", "obo:EX_dp", "3", "", &format!("{xsd}integer"), "literal", "", ""],
        ["obo:EX_10", "fact", "obo:RO_1", "obo:EX_11", "", "", "iri", "", ""],
        ["obo:EX_10", "negative_fact", "obo:RO_2", "obo:EX_11", "", "", "iri", "", ""],
        ["obo:EX_10", "type", "", "obo:RO_1 some obo:EX_3", "", "", "expression", "", ""],
        ["obo:EX_11", "different", "", "obo:EX_10", "", "", "iri", "", ""],
        ["obo:EX_11", "fact", "obo:RO_2", "obo:EX_10", "", "", "iri", "", ""],
        ["obo:EX_11", "parent", "http://www.w3.org/1999/02/22-rdf-syntax-ns#type", "obo:EX_2", "", "", "iri", "", "oio:source|EX:s|||literal"],
        ["obo:EX_2", "annotation", "obo:IAO_0100001", "obo:EX_1", "", "", "iri", "", ""],
        ["obo:EX_2", "annotation", &format!("{owl}deprecated"), "true", "", &format!("{xsd}boolean"), "literal", "", ""],
        ["obo:EX_2", "disjoint", "", "obo:EX_1", "", "", "iri", "", ""],
        ["obo:EX_2", "equivalent", "", "obo:EX_4", "", "", "iri", "", ""],
        ["obo:EX_3", "annotation", &format!("{rdfs}comment"), "plain", "", "", "literal", "", ""],
        ["obo:EX_3", "disjoint", "", "obo:EX_1", "", "", "iri", "3", ""],
        ["obo:EX_3", "disjoint", "", "obo:RO_1 some obo:EX_2", "", "", "expression", "3", ""],
        ["obo:EX_3", "equivalent", "", "obo:EX_4 and (obo:RO_1 some obo:EX_1)", "", "", "expression", "", ""],
        ["obo:EX_3", "parent", &format!("{rdfs}subClassOf"), "obo:EX_4", "", "", "iri", "", "oio:source|EX:s|||literal"],
        ["obo:EX_4", "annotation", &format!("{rdfs}comment"), "four", "", "", "literal", "", &format!("obo:EX_ap|1||{xsd}integer|literal")],
        ["obo:EX_4", "disjoint_union", "", "obo:EX_1 or obo:EX_3", "", "", "expression", "", ""],
        ["obo:EX_4", "equivalent", "", "obo:EX_2", "", "", "iri", "", ""],
        ["obo:EX_ap", "parent", &format!("{rdfs}subPropertyOf"), &format!("{rdfs}comment"), "", "", "iri", "", "oio:source|EX:s|||literal"],
        ["obo:EX_ap", "range", "", &format!("{xsd}string"), "", "", "iri", "", ""],
        ["obo:EX_dp", "characteristic", "", "functional", "", "", "keyword", "", ""],
        ["obo:EX_dp", "range", "", &format!("{xsd}integer"), "", "", "iri", "", ""],
        ["obo:EX_dp2", "parent", &format!("{rdfs}subPropertyOf"), "obo:EX_dp", "", "", "iri", "", "oio:source|EX:s|||literal"],
        ["obo:RO_1", "chain", "", "obo:RO_1 o obo:RO_2", "", "", "expression", "", ""],
        ["obo:RO_1", "characteristic", "", "transitive", "", "", "keyword", "", ""],
        ["obo:RO_1", "domain", "", "obo:EX_4", "", "", "iri", "", ""],
        ["obo:RO_1", "inverse", "", "obo:RO_2", "", "", "iri", "", ""],
        ["obo:RO_1", "range", "", "obo:EX_1 or obo:EX_3", "", "", "expression", "", ""],
        ["obo:RO_2", "inverse", "", "obo:RO_1", "", "", "iri", "", ""],
        ["obo:RO_2", "subproperty", "", "inverse (obo:RO_1)", "", "", "expression", "", ""],
        ["obo:RO_3", "parent", &format!("{rdfs}subPropertyOf"), "obo:RO_1", "", "", "iri", "", "oio:source|EX:s|||literal"],
        ["obo:ex.owl", "import", "", &import, "", "", "iri", "", ""],
        ["obo:ex.owl", "ontology", "http://purl.org/dc/terms/license", "https://creativecommons.org/licenses/by/4.0/", "", "", "iri", "", ""],
        ["obo:ex.owl", "ontology", "http://purl.org/dc/terms/title", "Example", "en", "", "literal", "", ""],
        ["obo:ex.owl", "version", "", "obo:ex/releases/1/ex.owl", "", "", "iri", "", ""],
    ]
    .iter()
    .map(|fact| fact.map(|field| if field == import { field.to_string() } else { obo(field) }))
    .collect();
    let written: Vec<[String; 9]> = std::fs::read_to_string(&facts)
        .unwrap()
        .lines()
        .map(|line| {
            let fact: serde_json::Value = serde_json::from_str(line).unwrap();
            let field = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap().to_string();
            // A literal of no datatype has no datatype key, not an empty one.
            let datatype = |v: &serde_json::Value| match v.get("datatype") {
                None => String::new(),
                Some(d) if d.as_str() == Some("") => "\"\"".to_string(),
                Some(d) => d.as_str().unwrap().to_string(),
            };
            // An unannotated fact has no qualifiers key, not an empty list.
            let qualifiers = match fact.get("qualifiers") {
                None => String::new(),
                Some(q) if q.as_array().unwrap().is_empty() => "[]".to_string(),
                Some(q) => q
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|q| [field(q, "property"), field(q, "value"), field(q, "lang"), datatype(q), field(q, "kind")].join("|"))
                    .collect::<Vec<_>>()
                    .join(";"),
            };
            let [iri, section, property, value, lang, kind] =
                ["iri", "section", "property", "value", "lang", "kind"].map(|k| field(&fact, k));
            // Two members or none: no key, not 0.
            let members = fact.get("members").map(|m| m.to_string()).unwrap_or_default();
            [iri, section, property, value, lang, datatype(&fact), kind, members, qualifiers]
        })
        .collect();
    assert_eq!(written, expected);
    for f in [&src, &imported, &plain, &strings, &facts] {
        let _ = std::fs::remove_file(f);
    }
}

/// `query --update` reads a `REPLACE` replacement as every query does: OBA's
/// `postprocess-definitions.ru` derives the level form of each amount trait's
/// label with `"$1level$2"`, which is group 1, the text `level`, then group 2.
/// A malformed replacement fails the command, which writes nothing. As ROBOT
/// 1.9.8 (Jena ARQ 3.17.0) updates them.
#[test]
fn an_update_reads_a_replacement_group_by_group() {
    let input = tmp("replace-update.ofn");
    std::fs::write(
        &input,
        r#"Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://example.org/u>
AnnotationAssertion(rdfs:label <http://example.org/A> "amount of X in Y")
AnnotationAssertion(rdfs:label <http://example.org/B> "X amount")
)"#,
    )
    .unwrap();
    let update = |name: &str, replacement: &str| {
        let path = tmp(name);
        let text = format!(
            r#"PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX oboInOwl: <http://www.geneontology.org/formats/oboInOwl#>
INSERT {{ ?c oboInOwl:hasExactSynonym ?s }}
WHERE {{ ?c rdfs:label ?l BIND(REPLACE(STR(?l), "(^| )amount( |$)", "{replacement}") AS ?s) }}"#
        );
        std::fs::write(&path, text).unwrap();
        path
    };
    let out = tmp("replace-update.out.ofn");
    let _ = std::fs::remove_file(&out);
    let run = bin()
        .args(["query", "-i"])
        .arg(&input)
        .arg("--update")
        .arg(update("replace-level.ru", "$1level$2"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let written = std::fs::read_to_string(&out).unwrap();
    for synonym in [r#"<http://example.org/A> "level of X in Y")"#, r#"<http://example.org/B> "X level")"#] {
        assert!(written.contains(synonym), "{synonym} in:\n{written}");
    }
    std::fs::remove_file(&out).unwrap();
    let run = bin()
        .args(["query", "-i"])
        .arg(&input)
        .arg("--update")
        .arg(update("replace-malformed.ru", "$1$level"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success(), "a malformed replacement updated: {stderr}");
    assert!(stderr.contains("replace-malformed.ru") && stderr.contains("`$l`"), "{stderr}");
    assert!(!out.exists(), "a failed update wrote its output");
}

/// `query --update` that inserts `?y rdfs:subPropertyOf P` between two
/// properties the ontology uses nowhere as properties makes both annotation
/// properties, whatever else they are typed: an individual, a class, an
/// annotation property. Only a type that makes one of them an object or a data
/// property, or an inverse, makes the other one too, wherever the updated graph
/// holds its statements. pro_obo_slim's `inject-synonymtype-declaration.ru` is
/// this update, over the values of `oboInOwl:hasSynonymType`. As ROBOT 1.9.11
/// updates each.
#[test]
fn an_update_inserting_a_sub_property_makes_annotation_properties_unless_one_is_typed_otherwise() {
    const SUB: &str = "<http://purl.obolibrary.org/obo/pr#Gene-based>";
    const SUP: &str = "<http://www.geneontology.org/formats/oboInOwl#SynonymTypeProperty>";
    let update = tmp("synonym-type.ru");
    std::fs::write(
        &update,
        format!(
            r#"PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
INSERT {{ ?y rdfs:subPropertyOf {SUP} . }}
WHERE {{
  ?x <http://www.geneontology.org/formats/oboInOwl#hasSynonymType> ?y .
  FILTER(isIRI(?y))
}}"#
        ),
    )
    .unwrap();
    let cases = [
        ("untyped", String::new(), "Annotation"),
        ("sub-individual", format!("{SUB} a owl:NamedIndividual ."), "Annotation"),
        ("sub-instance", format!("{SUB} a owl:NamedIndividual, <http://purl.obolibrary.org/obo/PR_1> ."), "Annotation"),
        ("sub-class", format!("{SUB} a owl:Class ."), "Annotation"),
        ("sub-annotation", format!("{SUB} a owl:AnnotationProperty ."), "Annotation"),
        ("sup-class", format!("{SUP} a owl:Class ."), "Annotation"),
        ("sup-thing", format!("{SUP} a owl:Thing ."), "Annotation"),
        ("sup-annotation", format!("{SUP} a owl:AnnotationProperty ."), "Annotation"),
        ("sup-object", format!("{SUP} a owl:ObjectProperty ."), "Object"),
        ("sup-transitive", format!("{SUP} a owl:TransitiveProperty ."), "Object"),
        ("sup-data", format!("{SUP} a owl:DatatypeProperty ."), "Data"),
        ("sub-object", format!("{SUB} a owl:ObjectProperty ."), "Object"),
        ("sub-data", format!("{SUB} a owl:DatatypeProperty ."), "Data"),
        ("sub-inverse", format!("{SUB} owl:inverseOf <http://example.org/inverse> ."), "Object"),
        ("sub-class-sup-object", format!("{SUB} a owl:Class . {SUP} a owl:ObjectProperty ."), "Object"),
    ];
    for (name, typed, kind) in cases {
        let input = tmp(&format!("synonym-type-{name}.ttl"));
        std::fs::write(
            &input,
            format!(
                r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://example.org/t.owl> a owl:Ontology .
<http://www.geneontology.org/formats/oboInOwl#hasSynonymType> a owl:AnnotationProperty .
<http://purl.obolibrary.org/obo/PR_1> a owl:Class ;
    <http://www.geneontology.org/formats/oboInOwl#hasSynonymType> {SUB} .
{typed}
"#
            ),
        )
        .unwrap();
        let out = tmp(&format!("synonym-type-{name}.ofn"));
        let run = bin()
            .args(["query", "-i"])
            .arg(&input)
            .arg("--update")
            .arg(&update)
            .args(["convert", "-f", "ofn", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let written = std::fs::read_to_string(&out).unwrap();
        let stated: Vec<&str> = written
            .lines()
            .filter(|l| l.starts_with("Sub") || (l.starts_with("Declaration(") && l.contains("Property(")))
            .filter(|l| l.contains(SUB) || l.contains(SUP))
            .collect();
        let expected = [
            format!("Declaration({kind}Property({SUB}))"),
            format!("Declaration({kind}Property({SUP}))"),
            format!("Sub{kind}PropertyOf({SUB} {SUP})"),
        ];
        assert_eq!(stated, expected, "{name}");
        for f in [&input, &out] {
            let _ = std::fs::remove_file(f);
        }
    }
    let _ = std::fs::remove_file(&update);
}

/// `query`, `query --update` and `arq` read a `REGEX` or `REPLACE` pattern
/// alike: a lookahead is evaluated, and the flag `x` fails the command, which
/// writes nothing. As ROBOT 1.9.8 (Jena ARQ 3.17.0) runs them.
#[test]
fn every_way_of_running_sparql_reads_a_lookahead_and_refuses_the_flag_x() {
    const RDFS: &str = "PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>";
    let input = tmp("regex-lookahead.ofn");
    std::fs::write(
        &input,
        r#"Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://example.org/u>
AnnotationAssertion(rdfs:label <http://example.org/A> "amount of X in Y")
AnnotationAssertion(rdfs:label <http://example.org/B> "X amount")
)"#,
    )
    .unwrap();
    let data = tmp("regex-lookahead.nt");
    std::fs::write(
        &data,
        "<http://example.org/A> <http://www.w3.org/2000/01/rdf-schema#label> \"amount of X in Y\" .\n\
         <http://example.org/B> <http://www.w3.org/2000/01/rdf-schema#label> \"X amount\" .\n",
    )
    .unwrap();
    let file = |name: &str, text: String| {
        let path = tmp(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let select = |filter: &str, replaced: &str| {
        format!("{RDFS}\nSELECT ?c ?r WHERE {{ ?c rdfs:label ?l FILTER({filter}) BIND({replaced} AS ?r) }}")
    };
    let lookahead = select(r#"REGEX(?l, "^(?!a)")"#, r#"REPLACE(?l, "(?=m)", "-")"#);
    let rows = "<http://example.org/B>\t\"X a-mount\"\n";

    // query
    let out = tmp("regex-lookahead.tsv");
    let run = bin()
        .args(["query", "-i"])
        .arg(&input)
        .arg("--query")
        .arg(file("regex-lookahead.rq", lookahead.clone()))
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), format!("?c\t?r\n{rows}"));
    for (name, filter, replaced) in [
        ("regex-x.rq", r#"REGEX(?l, "a m o", "x")"#, "?l"),
        ("replace-x.rq", "true", r#"REPLACE(?l, "a m o", "-", "x")"#),
    ] {
        std::fs::remove_file(&out).unwrap_or_default();
        let run = bin()
            .args(["query", "-i"])
            .arg(&input)
            .arg("--query")
            .arg(file(name, select(filter, replaced)))
            .arg(&out)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success(), "{name} ran: {stderr}");
        assert!(stderr.contains("`x` is not a flag"), "{stderr}");
        assert!(!out.exists(), "{name} failed and wrote its output");
    }

    // query --update
    let update = |filter: &str, replaced: &str| {
        format!(
            "{RDFS}\nDELETE {{ ?c rdfs:label ?l }} INSERT {{ ?c rdfs:label ?r }}\n\
             WHERE {{ ?c rdfs:label ?l FILTER({filter}) BIND({replaced} AS ?r) }}"
        )
    };
    let out = tmp("regex-lookahead.out.ofn");
    let run = bin()
        .args(["query", "-i"])
        .arg(&input)
        .arg("--update")
        .arg(file("regex-lookahead.ru", update(r#"REGEX(?l, "^(?!a)")"#, r#"REPLACE(?l, "(?=m)", "-")"#)))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let written = std::fs::read_to_string(&out).unwrap();
    for label in [r#"<http://example.org/A> "amount of X in Y")"#, r#"<http://example.org/B> "X a-mount")"#] {
        assert!(written.contains(label), "{label} in:\n{written}");
    }
    assert!(!written.contains(r#""X amount""#), "{written}");
    for (name, filter, replaced) in [
        ("regex-x.ru", r#"REGEX(?l, "a m o", "x")"#, "?l"),
        ("replace-x.ru", "true", r#"REPLACE(?l, "a m o", "-", "x")"#),
    ] {
        std::fs::remove_file(&out).unwrap_or_default();
        let run = bin()
            .args(["query", "-i"])
            .arg(&input)
            .arg("--update")
            .arg(file(name, update(filter, replaced)))
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success(), "{name} ran: {stderr}");
        assert!(stderr.contains("`x` is not a flag"), "{stderr}");
        assert!(!out.exists(), "{name} failed and wrote its output");
    }

    // arq
    let run = bin().args(["arq", "--results=tsv", "--data"]).arg(&data).args(["-e", &lookahead]).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), format!("?c\t?r\n{rows}"));
    for (filter, replaced) in [(r#"REGEX(?l, "a m o", "x")"#, "?l"), ("true", r#"REPLACE(?l, "a m o", "-", "x")"#)] {
        let run = bin().args(["arq", "--data"]).arg(&data).args(["-e", &select(filter, replaced)]).output().unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success(), "{filter} {replaced} ran: {stderr}");
        assert!(stderr.contains("`x` is not a flag"), "{stderr}");
        assert!(run.stdout.is_empty(), "{}", String::from_utf8_lossy(&run.stdout));
    }
}

/// `arq` reads a `REPLACE` replacement as `query` does.
#[test]
fn arq_reads_a_replacement_group_by_group() {
    let data = tmp("replace-arq.nt");
    std::fs::write(&data, "<http://example.org/A> <http://www.w3.org/2000/01/rdf-schema#label> \"amount of X in Y\" .\n")
        .unwrap();
    let run = bin()
        .args(["arq", "--results", "tsv", "--data"])
        .arg(&data)
        .args([
            "-e",
            r#"SELECT ?s WHERE { ?c <http://www.w3.org/2000/01/rdf-schema#label> ?l
               BIND(REPLACE(?l, "(^| )amount( |$)", "$1level$2") AS ?s) }"#,
        ])
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "?s\n\"level of X in Y\"\n");
}

/// `arq` writes one cell for each variable in every row, empty where the row
/// leaves the variable unbound, so a value stays under its own heading. The
/// expected bytes are Jena arq 4.9.0's.
#[test]
fn arq_writes_an_empty_cell_for_an_unbound_variable() {
    let (data, rq) = (tmp("arq-unbound.ttl"), tmp("arq-unbound.rq"));
    std::fs::write(&data, "@prefix : <http://example.org/> .\n:A :label \"a\" .\n:L :label \"l\" ; :n \"n\" .\n").unwrap();
    for (query, want) in [
        (
            "SELECT ?c ?x ?l WHERE { ?c :label ?l OPTIONAL { ?c :n ?x } } ORDER BY ?c",
            "?c\t?x\t?l\n<http://example.org/A>\t\t\"a\"\n<http://example.org/L>\t\"n\"\t\"l\"\n",
        ),
        (
            "SELECT ?never ?c ?x WHERE { ?c :label ?l OPTIONAL { ?c :n ?x } } ORDER BY ?c",
            "?never\t?c\t?x\n\t<http://example.org/A>\t\n\t<http://example.org/L>\t\"n\"\n",
        ),
    ] {
        std::fs::write(&rq, format!("PREFIX : <http://example.org/> {query}\n")).unwrap();
        let run = bin()
            .args(["arq", "--data"])
            .arg(&data)
            .arg("--query")
            .arg(&rq)
            .args(["--results", "tsv"])
            .output()
            .unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(String::from_utf8_lossy(&run.stdout), want, "{query}");
    }
}

/// `gzip`, `gunzip` and `zcat` take their options combined in one word, and
/// `-f` acts: with `-d` and `-c` it copies input that is not gzip, and without
/// `-c` it replaces an output file that exists. As GNU gzip 1.12 does.
#[test]
fn gzip_reads_combined_options_and_acts_on_force() {
    let dir = tmp("gzip-options");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let plain = b"<?xml version=\"1.0\"?>\n<rdf:RDF/>\n".to_vec();
    std::fs::write(dir.join("plain.owl"), &plain).unwrap();
    let run = |args: &[&str]| {
        let out = bin().current_dir(&dir).args(args).stdin(std::process::Stdio::null()).output().unwrap();
        (out.status.code().unwrap(), out.stdout, String::from_utf8(out.stderr).unwrap())
    };
    let (status, packed, _) = run(&["gzip", "-nc", "plain.owl"]);
    assert_eq!(status, 0);
    std::fs::write(dir.join("real.owl.gz"), &packed).unwrap();

    for args in [
        &["gzip", "-dc", "real.owl.gz"][..],
        &["gzip", "-d", "-c", "real.owl.gz"],
        &["gzip", "-cdk", "real.owl.gz"],
        &["gzip", "--dec", "--stdout", "real.owl.gz"],
        &["zcat", "real.owl.gz"],
        &["zcat", "real.owl"],
        &["gunzip", "-c", "real.owl.gz"],
        &["zcat", "-f", "plain.owl"],
        &["gzip", "-dcf", "plain.owl"],
        &["gzip", "-d", "-c", "-f", "plain.owl"],
    ] {
        let (status, out, err) = run(args);
        assert_eq!((status, &out, err.as_str()), (0, &plain, ""), "{args:?}");
    }
    // Members and plain bytes, one after another.
    let (status, out, _) = run(&["zcat", "-f", "real.owl.gz", "plain.owl"]);
    assert_eq!((status, out), (0, [&plain[..], &plain[..]].concat()));

    // Without `-f`, input that is not gzip is an error, and the operands
    // after it are still read.
    let (status, out, err) = run(&["zcat", "plain.owl", "real.owl.gz"]);
    assert_eq!((status, &out), (1, &plain), "{err}");
    assert!(err.contains("gzip: plain.owl: not in gzip format"), "{err}");
    // `-f` does not make a name without a compressed suffix expandable in place.
    let (status, _, err) = run(&["gunzip", "-f", "plain.owl"]);
    assert_eq!((status, err.as_str()), (2, "gzip: plain.owl: unknown suffix -- ignored\n"));

    // An output that exists is left alone without `-f` and replaced with it.
    std::fs::write(dir.join("both.txt"), "new\n").unwrap();
    std::fs::write(dir.join("both.txt.gz"), "old").unwrap();
    let (status, _, err) = run(&["gzip", "-n", "both.txt"]);
    assert_eq!((status, err.as_str()), (2, "gzip: both.txt.gz already exists;\tnot overwritten\n"));
    assert_eq!(std::fs::read(dir.join("both.txt.gz")).unwrap(), b"old");
    assert!(dir.join("both.txt").exists());
    let (status, _, err) = run(&["gzip", "-fn", "both.txt"]);
    assert_eq!((status, err.as_str()), (0, ""));
    assert!(!dir.join("both.txt").exists());
    let (status, out, _) = run(&["gunzip", "-kc", "both.txt.gz"]);
    assert_eq!((status, out), (0, b"new\n".to_vec()));
    std::fs::write(dir.join("both.txt"), "in the way\n").unwrap();
    let (status, _, _) = run(&["gunzip", "both.txt.gz"]);
    assert_eq!(status, 2);
    assert_eq!(std::fs::read(dir.join("both.txt")).unwrap(), b"in the way\n");
    let (status, _, _) = run(&["gunzip", "-f", "both.txt.gz"]);
    assert_eq!(status, 0);
    assert_eq!(std::fs::read(dir.join("both.txt")).unwrap(), b"new\n");
    assert!(!dir.join("both.txt.gz").exists());

    // A missing operand is an error that does not stop the next one.
    let (status, out, err) = run(&["gzip", "-nc", "missing.txt", "plain.owl"]);
    assert_eq!((status, &out, err.as_str()), (1, &packed, "gzip: missing.txt: No such file or directory\n"));

    // The level is the caller's: the header records the fastest and the best.
    let (_, fast, _) = run(&["gzip", "-1nc", "plain.owl"]);
    let (_, best, _) = run(&["gzip", "-nc9", "plain.owl"]);
    assert_eq!((fast[8], packed[8], best[8]), (4, 0, 2));

    // An option that does not exist, or is not implemented, fails by name.
    let (status, out, err) = run(&["gzip", "-dcx", "real.owl.gz"]);
    assert_eq!((status, out.len()), (1, 0));
    assert!(err.starts_with("gzip: invalid option -- 'x'\n"), "{err}");
    let (status, _, err) = run(&["gzip", "-l", "real.owl.gz"]);
    assert_eq!((status, err.as_str()), (1, "gzip: option -l, --list is not implemented\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `--update` file that is not there fails the command naming the file, as
/// ROBOT's `MISSING FILE ERROR file '…' does not exist` does: EFO's
/// `remove-fbbt-self-xref` names `../sparql/remove-fbbt-xrefs.ru`, which the
/// repository does not have.
#[test]
fn a_missing_update_file_is_named() {
    let input = tmp("missing-update.ofn");
    std::fs::write(&input, "Prefix(:=<http://example.org/>)\nOntology(<http://example.org/o>\nDeclaration(Class(:A))\n)\n").unwrap();
    let missing = tmp("no-such-update.ru");
    let _ = std::fs::remove_file(&missing);
    let out = tmp("missing-update.out.ofn");
    let run = bin()
        .args(["query", "-i"])
        .arg(&input)
        .arg("--update")
        .arg(&missing)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success(), "a missing update file was taken:\n{stderr}");
    assert!(
        stderr.contains(&missing.display().to_string()),
        "the error does not name the missing update file:\n{stderr}"
    );
    assert!(!out.exists(), "an output was written");
    let _ = std::fs::remove_file(&input);
}

/// `validate-id-ranges --json` prints a policy that passes as one line of JSON
/// on standard output, the ranges in file order with inclusive bounds (a `<`
/// facet is one less), and nothing there for a policy that fails.
#[test]
fn validate_id_ranges_prints_the_policy_as_json() {
    let good = tmp("xx-idranges.owl");
    std::fs::write(
        &good,
        "Prefix: idrange: <http://purl.obolibrary.org/obo/xx/idrange/>\n\
         Prefix: allocatedto: <http://purl.obolibrary.org/obo/IAO_0000597>\n\
         Prefix: iddigits: <http://purl.obolibrary.org/obo/IAO_0000596>\n\
         Prefix: idprefix: <http://purl.obolibrary.org/obo/IAO_0000599>\n\
         Prefix: idsfor: <http://purl.obolibrary.org/obo/IAO_0000598>\n\
         \n\
         Ontology: <http://purl.obolibrary.org/obo/xx/xx-idranges.owl>\n\
         \n\
         Annotations:\n\
         \x20   idprefix: \"http://purl.obolibrary.org/obo/XX_\",\n\
         \x20   iddigits: 7,\n\
         \x20   idsfor: \"XX\"\n\
         \n\
         AnnotationProperty: allocatedto:\n\
         AnnotationProperty: iddigits:\n\
         AnnotationProperty: idprefix:\n\
         AnnotationProperty: idsfor:\n\
         \n\
         Datatype: idrange:1\n\
         \x20   Annotations:\n\
         \x20       allocatedto: \"Alice\"\n\
         \x20   EquivalentTo:\n\
         \x20       xsd:integer[>= 1, < 2000]\n\
         \n\
         Datatype: idrange:2\n\
         \x20   Annotations:\n\
         \x20       allocatedto: \"AI Agent\"\n\
         \x20   EquivalentTo:\n\
         \x20       xsd:integer[>= 2100000 , <= 2109999]\n",
    )
    .unwrap();
    let out = bin().args(["validate-id-ranges", "--json"]).arg(&good).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let printed = String::from_utf8(out.stdout).unwrap();
    assert_eq!(printed.lines().count(), 1, "one line for the one file:\n{printed}");
    let policy: serde_json::Value = serde_json::from_str(&printed).unwrap();
    assert_eq!(policy["file"], good.display().to_string());
    assert_eq!(policy["idsfor"], "XX");
    assert_eq!(policy["idprefix"], "http://purl.obolibrary.org/obo/XX_");
    assert_eq!(policy["iddigits"], 7);
    assert_eq!(
        policy["ranges"],
        serde_json::json!([
            {"id": "1", "owner": "Alice", "low": 1, "high": 1999},
            {"id": "2", "owner": "AI Agent", "low": 2100000, "high": 2109999},
        ])
    );

    // Without the option nothing is on standard output.
    let plain = bin().arg("validate-id-ranges").arg(&good).output().unwrap();
    assert!(plain.status.success() && plain.stdout.is_empty());

    // Two ranges that share numbers fail the policy: an error, and no JSON to
    // act on.
    let bad = tmp("bad-idranges.owl");
    let text = std::fs::read_to_string(&good).unwrap().replace(">= 2100000", ">= 1999");
    std::fs::write(&bad, text).unwrap();
    let out = bin().args(["validate-id-ranges", "--json"]).arg(&bad).output().unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty(), "{}", String::from_utf8_lossy(&out.stdout));
}

/// Run `om ubergraph` over an ontology of tests/fixtures/relation-graph and hold the
/// redundant graph it writes to the one recorded for it, which
/// scripts/gen_relation_graph_fixture.sh writes. Gives the folder of the run's output.
fn ubergraph_writes_the_relation_graph_of(name: &str) -> std::path::PathBuf {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/relation-graph");
    let out = tmp(&format!("ubergraph-{name}"));
    let input = fixtures.join(format!("{name}.ofn"));
    let ran = bin().args(["ubergraph", "--offline", "-i"]).arg(&input).arg("-o").arg(&out).output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let graph = std::fs::read_to_string(out.join("properties-redundant.nt")).unwrap();
    let expected = std::fs::read_to_string(fixtures.join(format!("{name}.nt"))).unwrap();
    let missing: Vec<&str> = expected.lines().filter(|l| !graph.lines().any(|g| g == *l)).collect();
    let extra: Vec<&str> = graph.lines().filter(|l| !expected.lines().any(|e| e == *l)).collect();
    assert!(missing.is_empty() && extra.is_empty(), "{name}: missing {missing:#?}, extra {extra:#?}");
    assert_eq!(graph, expected, "{name}");
    out
}

/// As [`ubergraph_writes_the_relation_graph_of`], and the information content of each
/// term as well.
fn ubergraph_matches_the_relation_graph_of(name: &str) -> std::path::PathBuf {
    let out = ubergraph_writes_the_relation_graph_of(name);
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/relation-graph");
    let scores = std::fs::read_to_string(out.join("information-content.nt")).unwrap();
    let mut written: std::collections::BTreeMap<&str, [&str; 3]> = Default::default();
    for line in scores.lines() {
        let (term, rest) = line.split_once(' ').unwrap();
        let at = ["/referenceCount>", "/normalizedInformationContent>", "/normalizedSubClassInformationContent>"]
            .iter()
            .position(|property| rest.contains(property))
            .unwrap();
        written.entry(term).or_default()[at] = rest.split('"').nth(1).unwrap();
    }
    let written: Vec<String> = written.iter().map(|(term, scores)| format!("{term}\t{}", scores.join("\t"))).collect();
    let expected = std::fs::read_to_string(fixtures.join(format!("{name}.ic.tsv"))).unwrap();
    let expected: Vec<&str> = expected.lines().collect();
    assert_eq!(written, expected, "{name}: term, reference count, information content, that of the subclass links");
    out
}

/// `om semsql make` writes the rows of `statements` and of `entailed_edge` that SemSQL
/// writes. Each class of the ontology is below itself there, one that only a declaration
/// or a disjointness names and one with no instances as well (`each`). What a property
/// leads to is of the class that is its range, or of both that are; of a range that is one
/// class or another nothing follows (`ranges`). Recorded by scripts/gen_semsql_fixture.sh.
#[test]
fn semsql_make_writes_the_rows_semsql_writes() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/semsql");
    let blank = regex::Regex::new("_:[A-Za-z0-9]+").unwrap();
    for name in ["each", "ranges"] {
        let folder = scratch::dir();
        std::fs::copy(fixtures.join(format!("{name}.owl")), folder.join(format!("{name}.owl"))).unwrap();
        let out = bin().args(["semsql", "make", &format!("{name}.db")]).current_dir(&folder).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let database = rusqlite::Connection::open(folder.join(format!("{name}.db"))).unwrap();
        for table in ["entailed_edge", "statements"] {
            let mut query = database.prepare(&format!("select * from {table}")).unwrap();
            let columns = query.column_count();
            let row = |row: &rusqlite::Row| -> rusqlite::Result<String> {
                let values: rusqlite::Result<Vec<Option<String>>> = (0..columns).map(|i| row.get(i)).collect();
                Ok(values?.into_iter().map(Option::unwrap_or_default).collect::<Vec<_>>().join("\t"))
            };
            let rows = query.query_map([], row).unwrap().map(|row| blank.replace_all(&row.unwrap(), "_:").into_owned());
            let mut rows: Vec<String> = rows.collect();
            rows.sort();
            let recorded = std::fs::read_to_string(fixtures.join(format!("{name}.{table}.tsv"))).unwrap();
            assert_eq!(rows, recorded.lines().collect::<Vec<_>>(), "{name}: {table}");
        }
    }
}

/// The redundant graph `om ubergraph` writes is the relation graph of the ontology,
/// each link of a class to itself in it: from a restriction on the class, a cycle, a
/// property chain, a filler below the class, a range, a self restriction, an
/// unsatisfiable class, and a reflexive property, which gives none to a class no axiom
/// names.
#[test]
fn ubergraph_writes_the_links_of_a_class_to_itself() {
    for name in ["self-links", "reflexive"] {
        ubergraph_matches_the_relation_graph_of(name);
    }
}

/// An `only` or an at-most-one restriction is a class of its own in the relation graph: a
/// class stated with the one another is defined by is below it. It is below no restriction
/// to a wider class, and no output names it. The merged ontology states nothing of it.
#[test]
fn ubergraph_reads_an_only_restriction_as_a_class_of_its_own() {
    let out = ubergraph_matches_the_relation_graph_of("only");
    let merged = std::fs::read_to_string(out.join("ontologies-merged.ofn")).unwrap();
    assert!(!merged.contains("SubClassOf(<http://example.org/salad> <http://example.org/vegan-meal>)"), "{merged}");
    for file in std::fs::read_dir(&out).unwrap().filter_map(|f| f.ok()).filter(|f| f.path().is_file()) {
        let written = std::fs::read(file.path()).unwrap();
        assert!(!String::from_utf8_lossy(&written).contains("urn:owlmake:"), "{}", file.path().display());
    }
}

/// The relation graph follows a union to a restriction the ontology asks about: one that
/// defines a class, is on the left of an axiom or is in a union. It does not follow one to
/// a restriction that is only in what another leads to, in a domain, in a range or in a
/// complement, nor a range's own union to what its members are.
#[test]
fn ubergraph_follows_a_union_to_the_restrictions_the_ontology_asks_about() {
    ubergraph_matches_the_relation_graph_of("nested");
}

/// A class that contradicts itself has every link that follows from what is said of it, in
/// the relation graph: it is below what the classes above it are below, and is linked to
/// what they are linked to. So does a class below it or with a link to it.
#[test]
fn ubergraph_writes_every_link_of_a_class_that_contradicts_itself() {
    ubergraph_matches_the_relation_graph_of("contradiction");
}

/// A class that `owl:Nothing` is part of has the links that follow from the rest of what
/// defines it, in the relation graph, and one with a link to `owl:Nothing` has that link to
/// each class an axiom names. The merged ontology has no axiom that names `owl:Nothing`,
/// and the graph takes nothing from one that `--unmerge` takes away.
#[test]
fn ubergraph_writes_the_links_of_a_class_that_nothing_is_part_of() {
    let out = ubergraph_writes_the_relation_graph_of("nothing");
    let merged = std::fs::read_to_string(out.join("ontologies-merged.ofn")).unwrap();
    assert!(!merged.contains("owl:Nothing") && !merged.contains("owl#Nothing>"), "{merged}");

    let patch = tmp("ubergraph-nothing.patch.ofn");
    let axiom = "EquivalentClasses(:unicorn ObjectIntersectionOf(:animal owl:Nothing))";
    let input = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/relation-graph/nothing.ofn");
    let head: Vec<String> = std::fs::read_to_string(input).unwrap().lines().take(3).map(String::from).collect();
    std::fs::write(&patch, format!("{}\n{axiom}\n)\n", head.join("\n"))).unwrap();
    let ran = bin().args(["ubergraph", "--offline", "-i", input, "--unmerge"]).arg(&patch).arg("-o").arg(&out).output();
    let ran = ran.unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let graph = std::fs::read_to_string(out.join("properties-redundant.nt")).unwrap();
    let animal = "<http://example.org/unicorn> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <http://example.org/animal>";
    assert!(graph.contains("<http://example.org/hermit> <http://example.org/has_guest>"), "{graph}");
    assert!(!graph.contains(animal), "{graph}");
}

/// What an `only` or an at-most-one restriction has inside is asked about where the
/// restriction is, in the relation graph: a union is followed to it from a definition, the
/// left of an axiom and another restriction, and not from a restriction a class is only
/// stated to be or one in a range. A union inside one asks about its members.
#[test]
fn ubergraph_follows_a_union_to_what_an_only_restriction_asks_about() {
    ubergraph_matches_the_relation_graph_of("only-asks");
}

/// The reference count of a term is the number of classes that refer to it, itself among
/// them, each once however many properties link it to the term: by a property and the
/// ones above it, by two that have nothing to do with each other, or as a subclass too.
#[test]
fn ubergraph_counts_each_class_that_refers_to_a_term_once() {
    ubergraph_matches_the_relation_graph_of("counts");
}

/// What every member of a union is, the union is in the relation graph, and so is a
/// class defined as the union or stated below it. An axiom with a minimum or an exact
/// cardinality or an inverse property in it gives the graph nothing, not even by its
/// other parts. The merged ontology states none of what the graph takes from a union,
/// and `om information-content --relations` scores each class over the same graph.
#[test]
fn ubergraph_follows_a_union_to_what_its_members_are() {
    let out = ubergraph_matches_the_relation_graph_of("unions");
    let merged = std::fs::read_to_string(out.join("ontologies-merged.ofn")).unwrap();
    let stated = |sub: &str, sup: &str| {
        merged.contains(&format!("SubClassOf(<http://example.org/{sub}> <http://example.org/{sup}>)"))
    };
    assert!(stated("arm", "limb"), "{merged}");
    assert!(!stated("limb", "appendage"), "{merged}");

    let input = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/relation-graph/unions.ofn");
    let scored = tmp("ubergraph-unions.scored.ofn");
    let ran = bin().args(["information-content", "--relations", "-i", input, "-o"]).arg(&scored).output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let scored = std::fs::read_to_string(&scored).unwrap();
    let scores = std::fs::read_to_string(out.join("information-content.nt")).unwrap();
    let scores: Vec<(&str, &str)> = scores
        .lines()
        .filter(|l| l.contains("/normalizedInformationContent>"))
        .map(|l| (l.split(' ').next().unwrap(), l.split('"').nth(1).unwrap()))
        .collect();
    assert!(!scores.is_empty());
    for (class, score) in scores {
        assert!(scored.contains(&format!("{class} \"{score}\"^^")), "{class} {score}\n{scored}");
    }
}

/// `om ubergraph` over one input writes the same bytes every time: a blank node
/// has a label of its own document's making, and the dataset states when it was
/// made only where `--created` says so.
#[test]
fn ubergraph_writes_the_same_dataset_from_the_same_input() {
    let input = tmp("ubergraph.ofn");
    std::fs::write(
        &input,
        "Prefix(e:=<http://example.org/>)\n\
         Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\n\
         Ontology(<http://example.org/o>\n\
         Declaration(Class(e:A))\n\
         Declaration(Class(e:B))\n\
         Declaration(ObjectProperty(e:p))\n\
         AnnotationAssertion(Annotation(rdfs:comment \"c\") rdfs:label e:A \"a\")\n\
         SubClassOf(e:A ObjectSomeValuesFrom(e:p e:B))\n\
         EquivalentClasses(e:B ObjectIntersectionOf(e:A ObjectSomeValuesFrom(e:p e:A)))\n\
         )\n",
    )
    .unwrap();
    let dataset = |run: &str, options: &[&str]| {
        let out = tmp(&format!("ubergraph-{run}"));
        let ran = bin().args(["ubergraph", "--offline", "-i"]).arg(&input).arg("-o").arg(&out).args(options).output().unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        std::fs::read_to_string(out.join("ubergraph.nq")).unwrap()
    };
    let first = dataset("first", &[]);
    assert!(first.contains(" _:b0 "), "the restrictions are blank nodes:\n{first}");
    assert_eq!(first, dataset("second", &[]));
    assert!(!first.contains("http://purl.org/dc/terms/created"), "{first}");

    let dated = dataset("dated", &["--created", "2026-01-31T09:00:00Z"]);
    let created: Vec<&str> = dated.lines().filter(|l| !first.lines().any(|f| f == *l)).collect();
    let graph = "<https://www.ebi.ac.uk/spot/owlmake/ubergraph/ontology>";
    assert_eq!(
        created,
        [format!(
            "{graph} <http://purl.org/dc/terms/created> \
             \"2026-01-31T09:00:00Z\"^^<http://www.w3.org/2001/XMLSchema#dateTime> {graph} ."
        )]
    );
    // A value that is no date and time is refused.
    let refused = bin().args(["ubergraph", "--offline", "--created", "2026-01-31", "-i"]).arg(&input).output().unwrap();
    assert!(!refused.status.success());
}

/// A recipe's ontology command that names no input fails, named, and writes
/// nothing, as ROBOT 1.9.10 fails it under GNU Make: the rule's prerequisite and
/// the ontology the line before it made are not its input. `template` makes its
/// ontology from its rows. A target of the plan file whose steps are given no
/// ontology fails the same way, a command that writes a report among them.
#[test]
fn an_ontology_command_with_no_input_fails_and_writes_nothing() {
    let root = tmp("no-input");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.ofn"), "Ontology(<http://example.org/a>\nDeclaration(Class(<http://example.org/A>))\n)\n")
        .unwrap();
    std::fs::write(root.join("t.tsv"), "ID\tLABEL\nID\tLABEL\nhttp://example.org/T\tt\n").unwrap();
    std::fs::write(
        root.join("Makefile"),
        "convert.owl:\n\trobot convert -o $@\n\
         merge.owl:\n\trobot merge -o $@\n\
         annotate.owl:\n\trobot annotate --ontology-iri http://example.org/x -o $@\n\
         reason.owl:\n\trobot reason -o $@\n\
         prerequisite.owl: a.ofn\n\trobot convert -o $@\n\
         second.owl: a.ofn\n\trobot annotate -i $< --ontology-iri http://example.org/x -o first.owl\n\trobot convert -o $@\n\
         template.owl: t.tsv\n\trobot template --template $< -o $@\n",
    )
    .unwrap();
    let make = |target: &str| {
        let out = bin().args(["make", target, "-C"]).arg(&root).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string())
    };
    for (target, message) in [
        ("convert.owl", "convert: MISSING INPUT ERROR an --input is required"),
        ("merge.owl", "merge: MISSING INPUT ERROR at least one --input is required"),
        ("annotate.owl", "annotate: MISSING INPUT ERROR an --input is required"),
        ("reason.owl", "reason: MISSING INPUT ERROR an --input is required"),
        ("prerequisite.owl", "convert: MISSING INPUT ERROR an --input is required"),
        ("second.owl", "convert: MISSING INPUT ERROR an --input is required"),
    ] {
        let (built, said) = make(target);
        assert!(!built && said.contains(message), "{target}:\n{said}");
        assert!(!root.join(target).exists(), "{target} was written");
    }
    let (built, said) = make("template.owl");
    assert!(built, "{said}");
    assert!(std::fs::read_to_string(root.join("template.owl")).unwrap().contains("http://example.org/T"));

    // The same of a build stated in the plan file, with no Makefile.
    std::fs::remove_file(root.join("Makefile")).unwrap();
    std::fs::remove_file(root.join("template.owl")).unwrap();
    std::fs::write(
        root.join("owlmake.yaml"),
        "use_builtin_rules: false\nid: tiny\nversion: '1'\n\
         targets:\n\
         - target: convert.owl\n  steps:\n  - op: convert\n\
         - target: relaxed.owl\n  steps:\n  - op: relax\n  - {op: write, output: side.owl}\n\
         - target: merge.owl\n  steps:\n  - op: merge\n\
         - target: report.tsv\n  steps:\n  - {op: owlmake-cli, command: report, args: [-o, report.tsv]}\n\
         - target: template.owl\n  steps:\n  - {op: template, templates: [t.tsv]}\n\
         - target: merged.owl\n  steps:\n  - {op: merge, inputs: [a.ofn]}\n",
    )
    .unwrap();
    for (target, message) in [
        ("convert.owl", "`convert[owl]` has no ontology to work on"),
        ("relaxed.owl", "`relax` has no ontology to work on"),
        ("merge.owl", "has no ontology to work on"),
        ("report.tsv", "missing input"),
    ] {
        let (built, said) = make(target);
        assert!(!built && said.contains(message), "{target}:\n{said}");
        assert!(!root.join(target).exists(), "{target} was written");
    }
    assert!(!root.join("side.owl").exists());
    for (target, holds) in [("template.owl", "http://example.org/T"), ("merged.owl", "http://example.org/A")] {
        let (built, said) = make(target);
        assert!(built, "{target}:\n{said}");
        assert!(std::fs::read_to_string(root.join(target)).unwrap().contains(holds), "{target}");
    }
    std::fs::remove_dir_all(&root).unwrap();
}

/// A recipe's `merge --inputs` is the command `om merge --inputs` is, with the
/// Makefile and from the plan file alone. A pattern nothing matches, or whose
/// directory is not there, is reported and the merge goes on with its other
/// inputs; with none it fails, as it does for a pattern with no wildcard. A line
/// that opens with a pattern works on the files of it, not on the rule's
/// prerequisite or the line before. Each outcome is ROBOT 1.9.10's under GNU
/// Make.
#[test]
fn a_recipes_merge_reads_the_files_of_its_pattern() {
    let root = tmp("merge-inputs");
    std::fs::create_dir_all(root.join("parts")).unwrap();
    let class = |name: &str| {
        format!("Ontology(<http://example.org/{name}.owl>\nDeclaration(Class(<http://example.org/{name}>))\n)\n")
    };
    std::fs::write(root.join("a.ofn"), class("a")).unwrap();
    for part in ["p1", "p2", "p10"] {
        std::fs::write(root.join("parts").join(format!("{part}.ofn")), class(part)).unwrap();
    }
    let makefile = root.join("Makefile");
    std::fs::write(
        &makefile,
        "any.ofn: a.ofn\n\trobot merge -i $< --inputs \"parts/p*.ofn\" -o $@\n\
         one.ofn: a.ofn\n\trobot merge -i $< --inputs \"parts/p?.ofn\" -o $@\n\
         first.ofn: a.ofn\n\trobot merge -i $< --inputs \"parts/p1.*\" --inputs \"parts/p2.*\" -o $@\n\
         later.ofn: a.ofn\n\trobot convert -i $< -o side.owl\n\trobot merge --inputs \"parts/p2*.ofn\" -o $@\n\
         piped.ofn: a.ofn\n\trobot merge -i $< merge --inputs \"parts/p2*.ofn\" -o $@\n\
         none.ofn: a.ofn\n\trobot merge -i $< --inputs \"none*.ofn\" -o $@\n\
         nodir.ofn: a.ofn\n\trobot merge -i $< --inputs \"nodir/*.ofn\" -o $@\n\
         only-none.ofn: a.ofn\n\trobot merge --inputs \"none*.ofn\" -o $@\n\
         plain.ofn: a.ofn\n\trobot merge -i $< --inputs \"parts/p1.ofn\" -o $@\n",
    )
    .unwrap();
    let make = |args: &[&str]| {
        let out = bin().arg("make").args(args).arg("-C").arg(&root).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string())
    };
    let (planned, said) = make(&["--plan-only", "--regenerate"]);
    assert!(planned, "{said}");
    for how in ["with the Makefile", "from the plan alone"] {
        for (target, iri, classes, reported) in [
            ("any.ofn", "a", &["a", "p1", "p10", "p2"][..], ""),
            ("one.ofn", "a", &["a", "p1", "p2"], ""),
            ("first.ofn", "a", &["a", "p1"], ""),
            ("later.ofn", "p2", &["p2"], ""),
            ("piped.ofn", "a", &["a", "p2"], ""),
            ("none.ofn", "a", &["a"], "No files match pattern: none*.ofn"),
            ("nodir.ofn", "a", &["a"], "'nodir' is not a valid directory for --inputs pattern"),
        ] {
            let (built, said) = make(&[target]);
            assert!(built && said.contains(reported), "{target} {how}:\n{said}");
            let text = std::fs::read_to_string(root.join(target)).unwrap();
            assert!(text.contains(&format!("Ontology(<http://example.org/{iri}.owl>")), "{target} {how}:\n{text}");
            let declared: Vec<&str> = text
                .lines()
                .filter_map(|l| l.strip_prefix("Declaration(Class(<http://example.org/")?.strip_suffix(">))"))
                .collect();
            assert_eq!(declared, classes, "{target} {how}");
            std::fs::remove_file(root.join(target)).unwrap();
        }
        for (target, message) in [
            ("only-none.ofn", "MISSING INPUT ERROR at least one --input is required"),
            ("plain.ofn", "WILDCARD ERROR --inputs argument must be a quoted wildcard pattern"),
        ] {
            let (built, said) = make(&[target]);
            assert!(!built && said.contains(message), "{target} {how}:\n{said}");
            assert!(!root.join(target).exists(), "{target} was written {how}");
        }
        let _ = std::fs::remove_file(&makefile);
    }
    std::fs::remove_dir_all(&root).unwrap();
}

/// A query that names no order writes the same bytes on every run, blank nodes and
/// a `UNION` among what it matches.
#[test]
fn a_query_writes_the_same_bytes_on_every_run() {
    let (source, query, out) = (tmp("same-bytes.ofn"), tmp("same-bytes.rq"), tmp("same-bytes.tsv"));
    let mut text = String::from(
        "Prefix(:=<http://e.org/x#>)\nPrefix(owl:=<http://www.w3.org/2002/07/owl#>)\n\
         Ontology(<http://e.org/x.owl>\nDeclaration(ObjectProperty(:p))\nDeclaration(ObjectProperty(:q))\n",
    );
    for i in 0..60 {
        let (one, other) = ((i * 7 + 1) % 60, (i * 11 + 3) % 60);
        text += &format!("Declaration(Class(:C{i}))\nSubClassOf(:C{i} ObjectSomeValuesFrom(:p :C{one}))\n");
        text += &format!("SubClassOf(:C{i} ObjectSomeValuesFrom(:q :C{other}))\nSubClassOf(:C{i} :C{})\n", i / 2);
    }
    std::fs::write(&source, text + ")\n").unwrap();
    std::fs::write(
        &query,
        "PREFIX owl: <http://www.w3.org/2002/07/owl#>\nPREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n\
         SELECT ?x ?p ?y WHERE {\n\
         { ?x rdfs:subClassOf [ a owl:Restriction ; owl:onProperty ?p ; owl:someValuesFrom ?y ] }\n\
         UNION { ?x rdfs:subClassOf ?y . BIND(rdfs:subClassOf AS ?p) }\n\
         ?x a owl:Class . ?y a owl:Class . }\n",
    )
    .unwrap();
    let run = || {
        let run = bin().args(["query", "-i"]).arg(&source).arg("--query").arg(&query).arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        std::fs::read_to_string(&out).unwrap()
    };
    let first = run();
    assert_eq!(first.lines().count(), 181);
    for i in 1..20 {
        assert_eq!(run(), first, "run {i}");
    }
    for file in [&source, &query, &out] {
        let _ = std::fs::remove_file(file);
    }
}

/// A module holds the axioms that are not local to its terms, by the rule each
/// form of axiom and expression has under each method, with the individuals and
/// the intermediate classes `--individuals` and `--intermediates` leave in it.
/// Each line of `modules.tsv` names what ROBOT 1.9.11 writes, the ontology it
/// reads and the options it is given.
#[test]
fn extract_takes_the_axioms_that_are_not_local_to_the_terms() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/extract-modules");
    let out = tmp("module.ofn");
    let mut compared = 0;
    for line in std::fs::read_to_string(fixtures.join("modules.tsv")).unwrap().lines() {
        let mut fields = line.split('\t');
        let (want, source) = (fields.next().unwrap(), fields.next().unwrap());
        let run =
            bin().args(["extract", "-i"]).arg(fixtures.join(source)).args(fields).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{want}: {}", String::from_utf8_lossy(&run.stderr));
        let want_text = std::fs::read_to_string(fixtures.join(want)).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), want_text, "{want}");
        compared += 1;
    }
    assert_eq!(compared, 24);
    let _ = std::fs::remove_file(&out);
}

/// In a Manchester document a facet's value written without quotes is of the
/// datatype it restricts, as it is written: `xsd:integer[<= 0099999]` keeps its
/// zeros. Elsewhere such a number is an integer, and a decimal where it has more
/// than 32 bits. The expected file is ROBOT 1.9.11's.
#[test]
fn a_facet_s_value_is_of_the_datatype_it_restricts() {
    assert_eq!(convert_fixture("numbers.omn", "numbers.ofn", &[]), fixture_text("numbers.robot.ofn"));
}

/// OBO graphs JSON holds what an axiom's annotations say with the definition,
/// cross-reference, synonym or property value the axiom states, for one that is
/// also stated without any as for another. The expected file is ROBOT 1.9.11's.
#[test]
fn obo_graphs_json_holds_the_annotations_of_what_it_states() {
    assert_eq!(
        convert_fixture("annotated-twice.ofn", "annotated-twice.json", &[]),
        fixture_text("annotated-twice.robot.json")
    );
}

/// Every file in `dir` and below it, by its path from there.
fn tree(dir: &std::path::Path) -> std::collections::BTreeMap<String, String> {
    fn walk(at: &std::path::Path, root: &std::path::Path, out: &mut std::collections::BTreeMap<String, String>) {
        for entry in std::fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let name = path.strip_prefix(root).unwrap().to_str().unwrap().to_string();
                out.insert(name, std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// Each command of a chain works on what it would read itself: `query`, `report`, `relax`,
/// `annotate`, `rename` and `collapse` on the ontology without its imports,
/// `reason`, `merge`, `extract`, `validate-profile`, `export` and
/// `query --use-graphs` on the whole closure, whichever of the two the command
/// before worked on, and whether or not that one wrote the ontology. The
/// catalog the ontology was read with finds its imports for all of them. Each
/// line of `chains.txt` is a chain, run with that catalog on its first command;
/// `robot/` holds every file ROBOT 1.9.11 writes for them.
#[test]
fn a_chain_gives_each_command_the_ontology_or_its_closure() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/chains");
    let dir = tmp("chains");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sources = ["x.ofn", "shapes.ofn", "imp.ofn", "deep.ofn", "up.ru", "none.ru", "labels.rq", "closure.xml"];
    for file in sources {
        std::fs::copy(fixtures.join(file), dir.join(file)).unwrap();
    }
    for chain in std::fs::read_to_string(fixtures.join("chains.txt")).unwrap().lines() {
        // What stands between double quotes is one argument.
        let mut args: Vec<&str> = Vec::new();
        for (i, part) in chain.split('"').enumerate() {
            if i % 2 == 1 {
                args.push(part);
            } else {
                args.extend(part.split_whitespace());
            }
        }
        args.splice(1..1, ["--catalog", "closure.xml"]);
        let run = bin().current_dir(&dir).args(&args).output().unwrap();
        // A profile report that finds violations fails the command.
        assert!(
            run.status.success() || chain.contains("validate-profile"),
            "{chain}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    for file in sources {
        std::fs::remove_file(dir.join(file)).unwrap();
    }
    let (made, want) = (tree(&dir), tree(&fixtures.join("robot")));
    assert_eq!(made.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>());
    for (name, text) in &want {
        assert_eq!(&made[name], text, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// An option ahead of the first command of a chain is each command's: the catalog there
/// finds what the document of a later command imports, whatever the commands before it
/// read, and is read where that command names one of its own as well. Each line of
/// `chains.txt` is a chain, and `robot/` holds the ontologies ROBOT 1.9.11 writes for
/// them.
#[test]
fn a_catalog_ahead_of_a_chain_is_every_commands() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/leading-catalog");
    let dir = tmp("leading-catalog");
    for (name, text) in tree(&fixtures) {
        std::fs::create_dir_all(dir.join(&name).parent().unwrap()).unwrap();
        std::fs::write(dir.join(&name), text).unwrap();
    }
    for chain in std::fs::read_to_string(fixtures.join("chains.txt")).unwrap().lines() {
        let args = chain.split_whitespace();
        let run = bin().current_dir(&dir).args(["--catalog", "there.xml"]).args(args).output().unwrap();
        assert!(run.status.success(), "{chain}: {}", String::from_utf8_lossy(&run.stderr));
    }
    for (name, want) in tree(&fixtures.join("robot")) {
        assert_eq!(std::fs::read_to_string(dir.join(&name)).unwrap(), want, "{name}");
    }
}

/// An OBO document comments an entity that an ontology it imports labels, where
/// the entity's id says which it is (`frag` does not say `obo:yy#frag` in
/// ontology `xx`), and a cleaned one comments its own entities only. A command
/// before the write changes nothing of that. The files are ROBOT 1.9.11's.
#[test]
fn an_obo_document_comments_the_entities_its_imports_label() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/obo-import-labels");
    for (name, args) in [
        ("plain", ["convert", "-i", "x.ofn"].as_slice()),
        ("chained", &["relax", "-i", "x.ofn"]),
        ("cleaned", &["convert", "-i", "x.ofn", "--clean-obo", "simple"]),
    ] {
        let out = tmp(&format!("import-labels-{name}.obo"));
        let run = bin().current_dir(&fixtures).args(args).arg("-o").arg(&out).output().unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        let want = std::fs::read_to_string(fixtures.join(format!("{name}.robot.obo"))).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), want, "{name}");
        let _ = std::fs::remove_file(&out);
    }
}

/// `mirror` writes the ontology and each ontology of its imports closure, read
/// where the catalog finds it, in the syntax and with the default namespace of
/// its document, at the path its IRI gives, and a catalog naming each copy.
/// `robot/` is what ROBOT 1.9.11 writes.
#[test]
fn mirror_writes_the_ontology_and_everything_it_imports() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mirror");
    let dir = tmp("mirror");
    let _ = std::fs::remove_dir_all(&dir);
    let mirror = |catalog: &std::path::Path, input: &std::path::Path, to: &std::path::Path| {
        let run = bin().args(["mirror", "--catalog"]).arg(catalog).arg("-i").arg(input).arg("-d").arg(to).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        tree(to)
    };
    let made = mirror(&fixtures.join("closure.xml"), &fixtures.join("x.ofn"), &dir.join("first"));
    assert_eq!(made, tree(&fixtures.join("robot")));
    // The catalog it writes finds everything it wrote.
    let root = dir.join("first/e.org/x.owl");
    assert_eq!(mirror(&dir.join("first/catalog-v001.xml"), &root, &dir.join("second")), made);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A mirror's catalog names a copy by the IRI it is imported by as well as by the
/// ontology's own, so the mirrored ontology finds it: an import of a version IRI,
/// and one of a document with no ontology IRI. An ontology whose IRI leads out of
/// the directory is refused.
#[test]
fn a_mirror_names_a_copy_by_the_iri_that_imports_it() {
    let dir = tmp("mirror-names");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ontology = |iris: &str, content: &str| {
        format!("Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\nOntology({iris}\n{content}\n)\n")
    };
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write("x.ofn", &ontology("<http://e.org/x.owl>", "Import(<http://e.org/v1/y.owl>)\nImport(<http://e.org/z.owl>)"));
    write("y.ofn", &ontology("<http://e.org/y.owl> <http://e.org/v1/y.owl>", "Declaration(Class(<http://e.org/Y>))"));
    write("z.ofn", &ontology("", "Declaration(Class(<http://e.org/Z>))"));
    write("out.ofn", &ontology("<http://e.org/../../out.owl>", "Declaration(Class(<http://e.org/O>))"));
    write(
        "c.xml",
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n\
         <uri name=\"http://e.org/v1/y.owl\" uri=\"y.ofn\"/>\n<uri name=\"http://e.org/z.owl\" uri=\"z.ofn\"/>\n</catalog>\n",
    );
    let run = |args: &[&str]| bin().current_dir(&dir).args(args).output().unwrap();
    let made = run(&["mirror", "--catalog", "c.xml", "-i", "x.ofn", "-d", "m"]);
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let copies = tree(&dir.join("m"));
    assert_eq!(copies.keys().collect::<Vec<_>>(), ["catalog-v001.xml", "e.org/x.owl", "e.org/y.owl", "e.org/z.owl"]);
    for (iri, path) in [("http://e.org/y.owl", "y"), ("http://e.org/v1/y.owl", "y"), ("http://e.org/z.owl", "z")] {
        let entry = format!("<uri name=\"{iri}\" uri=\"e.org/{path}.owl\"/>");
        assert!(copies["catalog-v001.xml"].contains(&entry), "{entry}: {}", copies["catalog-v001.xml"]);
    }
    let merged = run(&["merge", "--catalog", "m/catalog-v001.xml", "-i", "m/e.org/x.owl", "-o", "merged.ofn"]);
    assert!(merged.status.success(), "{}", String::from_utf8_lossy(&merged.stderr));
    let refused = run(&["mirror", "-i", "out.ofn", "-d", "m/deep"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("no place under the directory"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A query's result is written in the format its name says, whichever option
/// names it: a SELECT as a table, one of no solutions as an empty file; a
/// CONSTRUCT and a DESCRIBE as triples, in Turtle's columns with blank nodes and
/// lists written where they stand; and an ASK as `true` or `false` and nothing
/// more. A name that is no format is a result's own. Each file is ROBOT 1.9.11's,
/// and where it orders blank nodes anew on each run, one of its answers.
#[test]
fn a_query_result_is_written_in_the_format_it_names() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/query-results");
    let dir = tmp("query-results");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut compared = 0;
    for file in std::fs::read_dir(&fixtures).unwrap() {
        let file = file.unwrap().path();
        let name = file.file_name().unwrap().to_str().unwrap();
        let Some((of, format)) = name.split_once(".robot.") else { continue };
        let (document, query) = of.split_once('.').unwrap();
        let document = fixtures.join(format!("{document}.ofn"));
        let query_file = fixtures.join(format!("{query}.sparql"));
        let want = std::fs::read_to_string(&file).unwrap();
        // Named by the file it goes to, and by `--format`, under which the file
        // is named for the query.
        let run = bin().args(["query", "-i"]).arg(&document).arg("--query").arg(&query_file).arg(dir.join(name)).output().unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), want, "{name}");
        let run = bin()
            .args(["query", "--format", format, "--output-dir"])
            .arg(&dir)
            .arg("-i")
            .arg(&document)
            .arg("--queries")
            .arg(&query_file)
            .output()
            .unwrap();
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(std::fs::read_to_string(dir.join(format!("{query}.{format}"))).unwrap(), want, "{name} by --format");
        compared += 1;
    }
    assert_eq!(compared, 18);

    // A format that cannot hold the result fails, and says which it is.
    let terms = fixtures.join("terms.ofn");
    for (query, format, why) in [
        ("things", "tsv", "No output format for Lang:TSV"),
        ("things", "csv", "No output format for Lang:CSV"),
        ("describe", "sxml", "No output format for Lang:SPARQL-Results-XML"),
        ("labels", "ttl", "Not registered as a SPARQL result set output syntax: Lang:Turtle"),
        ("labels", "nt", "Not registered as a SPARQL result set output syntax: Lang:N-Triples"),
    ] {
        let run = bin()
            .args(["query", "--format", format, "-i"])
            .arg(&terms)
            .arg("--queries")
            .arg(fixtures.join(format!("{query}.sparql")))
            .args(["--output-dir", dir.join("refused").to_str().unwrap()])
            .output()
            .unwrap();
        assert!(!run.status.success(), "{query} as {format}");
        assert!(String::from_utf8_lossy(&run.stderr).contains(why), "{}", String::from_utf8_lossy(&run.stderr));
    }

    // With no folder named, a result goes into the working directory.
    let here = dir.join("here");
    std::fs::create_dir_all(&here).unwrap();
    let run = bin()
        .current_dir(&here)
        .args(["query", "-i"])
        .arg(&terms)
        .arg("--queries")
        .arg(fixtures.join("labels.sparql"))
        .arg(fixtures.join("things.sparql"))
        .arg(fixtures.join("ask.sparql"))
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    for (written, want) in [
        ("labels.csv", "terms.labels.robot.csv"),
        ("things.ttl", "terms.things.robot.ttl"),
        ("ask.txt", "terms.ask.robot.txt"),
    ] {
        assert_eq!(std::fs::read(here.join(written)).unwrap(), std::fs::read(fixtures.join(want)).unwrap(), "{written}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A profile report names each violation, the axiom it is in and the ontology
/// that states the axiom, an imported one among them, and ends the run with a
/// failure; on standard output an empty line follows it. Each report is ROBOT
/// 1.9.11's, line for line and in its order, but for `roles.ofn`, whose lines
/// ROBOT puts in another order on each run.
#[test]
fn validate_profile_reports_each_violation_with_its_axiom() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/profiles");
    let mut compared = 0;
    for document in ["mixed-1", "mixed-2", "mixed-3", "mixed-4", "mixed-5", "facets", "roles", "importing", "unnamed"] {
        for profile in ["DL", "EL", "QL", "RL", "Full"] {
            let out = tmp(&format!("profile-{document}-{profile}.txt"));
            let run = bin()
                .args(["validate-profile", "--profile", profile, "-i"])
                .arg(fixtures.join(document).with_extension("ofn"))
                .arg("-o")
                .arg(&out)
                .output()
                .unwrap();
            let want = std::fs::read_to_string(fixtures.join(format!("{document}.{profile}.robot.txt"))).unwrap();
            let in_profile = want.contains("[Ontology and imports closure in profile]");
            assert_eq!(run.status.success(), in_profile, "{document} {profile}");
            let sorted = |report: &str| {
                let mut lines: Vec<String> = report.lines().map(str::to_string).collect();
                lines.sort();
                lines
            };
            let got = std::fs::read_to_string(&out).unwrap();
            if document == "roles" {
                assert_eq!(sorted(&got), sorted(&want), "{document} {profile}");
            } else {
                assert_eq!(got, want, "{document} {profile}");
            }
            let _ = std::fs::remove_file(&out);
            compared += 1;
        }
    }
    assert_eq!(compared, 45);

    let run = bin()
        .args(["validate-profile", "--profile", "dl", "-i"])
        .arg(fixtures.join("facets.ofn"))
        .output()
        .unwrap();
    let want = std::fs::read_to_string(fixtures.join("facets.DL.robot.txt")).unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), format!("{want}\n"));
    assert!(String::from_utf8_lossy(&run.stderr)
        .contains("PROFILE VIOLATION ERROR http://example.org/facets.owl violates profile DL"));
}

/// An ontology that imports another writes a block for each entity it states an
/// axiom of, a property it states only chains of among them. The block of an
/// entity only the import declares does not say what kind it is, whatever kind
/// that is, and its nodes are numbered where it stands.
#[test]
fn a_block_of_an_entity_only_an_import_declares_does_not_name_its_kind() {
    let catalog = robot_fixture("imported-entities-catalog.xml");
    let args = ["--catalog", catalog.to_str().unwrap()];
    assert_eq!(
        convert_fixture("imported-entities.ofn", "imported-entities.owl", &args),
        fixture_text("imported-entities.robot.owl")
    );
}

/// The declarations OWL/XML writes for what a document only names come in the order
/// of a hash table, which holds ninety-six entities in 128 places and no more.
#[test]
fn declarations_of_undeclared_entities_come_in_the_order_of_a_table_filled_to_its_load() {
    assert_eq!(
        convert_fixture("undeclared-at-full-load.ofn", "undeclared-at-full-load.owx", &[]),
        fixture_text("undeclared-at-full-load.robot.owx")
    );
}

/// An OBO file names its ontology without the OBO base, wherever in the IRI the
/// base stands, and an annotation property that has no frame may have two
/// comments: neither is written.
#[test]
fn an_obo_file_names_its_ontology_without_the_obo_base_and_checks_only_frames() {
    assert_eq!(convert_fixture("obo-names.ofn", "obo-names.obo", &[]), fixture_text("obo-names.robot.obo"));
}

/// `owltools` reads an OBO document and writes RDF/XML and OBO in the profile
/// of its own: an id a document replaces a term by is a string, an `idspace:`
/// line binds nothing, a qualifier is in the oboInOwl namespace, a string is
/// typed, and neither has a prefix of the source's.
/// `tests/fixtures/owltools-profile` holds what the real `owltools` of the ODK
/// image writes of each document there (`owltools FILE -o OUT` and
/// `owltools FILE -o -f obo OUT`).
#[test]
fn owltools_reads_and_writes_in_its_own_profile() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-profile");
    for (source, name) in [("ids.obo", "ids"), ("strings.ofn", "strings"), ("prefixes.ofn", "prefixes")] {
        for (format, extension) in [(&[][..], "owl"), (&["-f", "obo"], "obo")] {
            let out = tmp(&format!("owltools-profile-{name}.{extension}"));
            let run = bin().arg("owltools").arg(fixtures.join(source)).arg("-o").args(format).arg(&out).output().unwrap();
            assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(
                std::fs::read_to_string(&out).unwrap(),
                std::fs::read_to_string(fixtures.join(format!("{name}.owltools.{extension}"))).unwrap(),
                "{source} as {extension}"
            );
            let _ = std::fs::remove_file(&out);
        }
    }
}

/// The module `owltools --run-reasoner -u -m FILE` writes of an ontology's
/// unsatisfiable classes has none of the ontology's prefixes either: its `oio:` is
/// `oboInOwl:`. It imports nothing, and declares no prefix for a property that only
/// what the ontology imports has. The files are the real `owltools`'s.
#[test]
fn owltools_names_a_modules_elements_with_prefixes_of_its_own() {
    let module = "unsatisfiable-with-import.module.owltools.owl";
    let source = "unsatisfiable-with-import.ofn";
    assert_eq!(
        owltools_in(
            "owltools-merge",
            &["--use-catalog", source, "--run-reasoner", "-r", "elk", "-u", "-m", module]
        ),
        fixture_in("owltools-merge", module)
    );
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-profile");
    let out = tmp("owltools-module.owl");
    let run = bin()
        .arg("owltools")
        .arg(fixtures.join("unsatisfiable.ofn"))
        .args(["--run-reasoner", "-r", "elk", "-u", "-m"])
        .arg(&out)
        .output()
        .unwrap();
    let written = std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&run.stderr)));
    assert_eq!(written, std::fs::read_to_string(fixtures.join("unsatisfiable.module.owltools.owl")).unwrap());
    let _ = std::fs::remove_file(&out);
}

/// `owltools` writes the datatype of a literal that states `xsd:string` and of none
/// that states no datatype, a Turtle document's included, and every syntax orders
/// literals by their text, then by their datatype, then by their language. The plain
/// literal of a text and the `xsd:string` one sort alike, and a section of a Manchester
/// frame has what is stated with either once. The files are the real `owltools`'s
/// (`owltools FILE -o -f FORMAT OUT`).
#[test]
fn owltools_tells_a_plain_literal_from_a_string() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-profile");
    for (source, format) in [
        ("literals.ofn", "ofn"),
        ("literals.ofn", "owl"),
        ("literals.ofn", "owx"),
        ("literals.ofn", "ttl"),
        ("literals.ofn", "omn"),
        ("literals.ofn", "obo"),
        ("typings.ofn", "omn"),
        ("operands.ofn", "ofn"),
        ("turtle.ttl", "ofn"),
        ("turtle.ttl", "owl"),
        ("turtle.ttl", "obo"),
    ] {
        let out = tmp(&format!("owltools-literals-{source}.{format}"));
        let run =
            bin().arg("owltools").arg(fixtures.join(source)).args(["-o", "-f", format]).arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let expected = fixtures.join(source).with_extension(format!("owltools.{format}"));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(expected).unwrap(),
            "{source} as {format}"
        );
        let _ = std::fs::remove_file(&out);
    }
}

/// What `owltools` writes with `args`, run in `tests/fixtures/FOLDER`, the name of the
/// file it writes being the last of them.
fn owltools_in(folder: &str, args: &[&str]) -> String {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(folder);
    let out = tmp(&format!("{folder}-{}", args.last().unwrap()));
    let run = bin()
        .current_dir(fixtures)
        .arg("owltools")
        .args(&args[..args.len() - 1])
        .arg(&out)
        .output()
        .unwrap();
    let written = std::fs::read_to_string(&out);
    let _ = std::fs::remove_file(&out);
    written.unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&run.stderr)))
}

/// The text of the file `name` in `tests/fixtures/FOLDER`.
fn fixture_in(folder: &str, name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(folder).join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `owltools` writes a built-in entity in the section of its kind where something is
/// stated of it, but a datatype that only the ontology's own annotations name is no
/// entity to it, and is among the IRIs that are none. The file is the real
/// `owltools`'s (`owltools FILE -o OUT`).
#[test]
fn owltools_writes_a_built_in_entity_in_the_section_of_its_kind() {
    let written = "built-in.owltools.owl";
    assert_eq!(owltools_in("owltools-profile", &["built-in.ofn", "-o", written]), fixture_in("owltools-profile", written));
}

/// `owltools` orders the `owl:Axiom` blocks of an entity's frame by the number of
/// each one's node, as text: the block numbered 100 comes before the one numbered
/// 99. Every anonymous expression counts, in each axiom and in each frame that
/// states it, and an annotated axiom about two entities has a block in the frame of
/// each. The files are the real `owltools`'s (`owltools FILE -o OUT`), the last of
/// what it reads of the first it wrote.
#[test]
fn owltools_orders_the_blocks_of_a_frame_by_their_nodes() {
    for (source, written) in [
        ("frames.ofn", "frames.owltools.owl"),
        ("pairs.ofn", "pairs.owltools.owl"),
        ("frames.owltools.owl", "frames-again.owltools.owl"),
    ] {
        assert_eq!(
            owltools_in("owltools-profile", &[source, "-o", written]),
            fixture_in("owltools-profile", written),
            "{source}"
        );
    }
}

/// The blocks of two axioms that differ only in their annotations are in the order of
/// those annotations, whichever of them the source states first. The file is ROBOT's
/// (`robot convert`).
#[test]
fn blocks_of_axioms_that_differ_in_their_annotations_are_in_the_order_of_those() {
    let out = tmp("frames.robot.owl");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-profile");
    let run = bin().args(["convert", "-i"]).arg(fixtures.join("frames.ofn")).arg("-o").arg(&out).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_in("owltools-profile", "frames.robot.owl"));
    let _ = std::fs::remove_file(&out);
}

/// In functional syntax `owltools` gives the default prefix the namespace the source
/// states, as it states it: the `xmlns` of RDF/XML; the base of OWL/XML, with no `#`
/// added to it, or the document's own IRI where it has no base. The files are the real
/// `owltools`'s (`owltools FILE -o -f ofn OUT`), `DOCUMENT` in the last standing for
/// that IRI.
#[test]
fn owltools_keeps_the_default_namespace_of_its_source() {
    for source in ["default-prefix.owx", "default-prefix.owl", "no-base.owx"] {
        let written = format!("{}.owltools.ofn", source.strip_suffix("base.owx").map_or(source, |_| "no-base"));
        let document = format!("file:{}/tests/fixtures/owltools-profile/{source}", env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            owltools_in("owltools-profile", &[source, "-o", "-f", "ofn", &written]),
            fixture_in("owltools-profile", &written).replace("DOCUMENT", &document),
            "{source}"
        );
    }
}

/// `owltools --merge-support-ontologies` adds the axioms and the imports of each
/// support ontology, and a comment on the ontology that names each and counts its
/// axioms: by its IRI and version IRI, or by a number where it has no IRI. An axiom
/// both state stays as the source states it, a string of it plain or `xsd:string`.
/// With `-l`, what the source labels has no other label. The files are the real
/// `owltools`'s.
#[test]
fn owltools_names_each_support_ontology_it_merges() {
    let all = ["--use-catalog", "main.ofn", "support.ofn", "anonymous.ofn", "anonymous.omn", "--merge-support-ontologies"];
    let labels = ["--use-catalog", "main.ofn", "support.ofn", "--merge-support-ontologies", "-l"];
    for (args, written) in [
        ([&all[..], &["-o", "-f", "ofn"]].concat(), "merged.owltools.ofn"),
        ([&all[..], &["-o"]].concat(), "merged.owltools.owl"),
        ([&labels[..], &["-o", "-f", "ofn"]].concat(), "merged-labels.owltools.ofn"),
    ] {
        assert_eq!(
            owltools_in("owltools-merge", &[&args[..], &[written]].concat()),
            fixture_in("owltools-merge", written),
            "{written}"
        );
    }
}

/// `owltools` states individuals that are the same, or that differ, in RDF/XML as the
/// real one does (`owltools individuals.ofn -o OUT`): a difference is an
/// `owl:AllDifferent` among the general axioms, however many it names and without its
/// annotations; a sameness is an `owl:sameAs` for each pair of its members, and an
/// annotated one is one block in the frame of each.
#[test]
fn owltools_states_which_individuals_are_the_same_and_which_differ() {
    assert_eq!(
        owltools_in("owltools-profile", &["individuals.ofn", "-o", "individuals.owltools.owl"]),
        fixture_in("owltools-profile", "individuals.owltools.owl")
    );
}

/// An expression that a source names once for several annotated axioms is one
/// statement of the frame, and each of their blocks names it. `one-target.owl` and
/// `one-target.ttl` are ROBOT's of one ontology; the other is what the real `owltools`
/// writes of either (`owltools FILE -o OUT`).
#[test]
fn owltools_states_once_what_several_annotated_axioms_name_as_one_node() {
    for source in ["one-target.owl", "one-target.ttl"] {
        assert_eq!(
            owltools_in("owltools-profile", &[source, "-o", "one-target.owltools.owl"]),
            fixture_in("owltools-profile", "one-target.owltools.owl"),
            "{source}"
        );
    }
}

/// Each `-o FILE` of an `owltools` command line writes the ontology as the operations
/// before it leave it, in the format it names; a support ontology is loaded where the
/// command line names it. The files are the real `owltools`'s, of this command line.
#[test]
fn owltools_writes_each_file_where_the_command_line_names_it() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-outputs");
    let out = tmp("owltools-outputs");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let files = ["first.owltools.owl", "before.owltools.ofn", "merged.owltools.obo", "last.owltools.ofn"];
    let run = bin()
        .current_dir(&dir)
        .args(["owltools", "main.ofn", "-o"])
        .arg(out.join(files[0]))
        .args(["support.ofn", "-o", "-f", "ofn"])
        .arg(out.join(files[1]))
        .args(["--merge-support-ontologies", "-o", "-f", "obo", "--no-check"])
        .arg(out.join(files[2]))
        .args(["--remove-axiom-annotations", "--output", "-f", "ofn"])
        .arg(out.join(files[3]))
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    for file in files {
        let written = std::fs::read_to_string(out.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(written, fixture_in("owltools-outputs", file), "{file}");
    }
    let _ = std::fs::remove_dir_all(&out);
}

/// An `-o` that names no file, and an option `owltools` does not have, fail the
/// command.
#[test]
fn owltools_refuses_an_output_without_a_file_and_an_unknown_option() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-outputs");
    let out = tmp("owltools-refused.owl");
    let _ = std::fs::remove_file(&out);
    let of = |args: &[&str]| {
        let run = bin().current_dir(&dir).args(["owltools", "main.ofn"]).args(args).output().unwrap();
        (run.status.success(), String::from_utf8_lossy(&run.stderr).into_owned())
    };
    let file = out.to_str().unwrap();
    for (args, named) in [
        (&["-o"][..], "-o"),
        (&["-o", "-f", "ofn"], "-o"),
        (&["-z", "-o", file], "-z"),
        (&["-o", "-f", "nosuch", file], "nosuch"),
    ] {
        let (done, said) = of(args);
        assert!(!done, "{args:?} passed");
        assert!(said.contains(named), "{args:?}: {said}");
    }
    assert!(!out.exists());
}

/// In Manchester syntax `owltools` states a sameness of any size and a difference of
/// two individuals in the frame of each, has no place for a general class axiom or for
/// what annotates a declaration, a sameness or a difference, and declares no default
/// prefix. The file is the real `owltools`'s (`owltools FILE -o -f omn OUT`).
#[test]
fn owltools_writes_manchester_syntax_in_its_own_profile() {
    assert_eq!(
        owltools_in("owltools-profile", &["manchester.ofn", "-o", "-f", "omn", "manchester.owltools.omn"]),
        fixture_in("owltools-profile", "manchester.owltools.omn")
    );
}

/// `owltools` writes the prefix `dc:` in functional syntax for any Manchester source.
/// The file is the real `owltools`'s (`owltools FILE -o -f ofn OUT`).
#[test]
fn owltools_binds_dc_for_a_manchester_source() {
    let written = "manchester-prefixes.owltools.ofn";
    assert_eq!(
        owltools_in("owltools-profile", &["manchester-prefixes.omn", "-o", "-f", "ofn", written]),
        fixture_in("owltools-profile", written)
    );
}

/// An OBO document has a header `property_value:` for each annotation, however many
/// come to the same text; clauses of one text are in the order of the hashes of their
/// axioms, to which the language of a literal belongs; a `union_of:` is qualified by
/// what annotates its axiom; and the qualifiers of a property chain are in the order of
/// their hashes. The files are ROBOT's (`robot convert --check false`) and the real
/// `owltools`'s (`owltools FILE -o -f obo --no-check OUT`).
#[test]
fn an_obo_file_orders_and_qualifies_the_clauses_of_one_text() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-profile");
    let out = tmp("clauses.robot.obo");
    let run = bin()
        .args(["convert", "--check", "false", "-i"])
        .arg(fixtures.join("clauses.ofn"))
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), fixture_in("owltools-profile", "clauses.robot.obo"));
    let _ = std::fs::remove_file(&out);
    assert_eq!(
        owltools_in("owltools-profile", &["clauses.ofn", "-o", "-f", "obo", "--no-check", "clauses.owltools.obo"]),
        fixture_in("owltools-profile", "clauses.owltools.obo")
    );
}

/// A property with several shorthands has the first of them as its OBO id, in the
/// order its annotations are held: the same one in its frame and wherever a
/// clause names it. As ROBOT 1.9.11 converts `obo-several-shorthands.ofn`.
#[test]
fn an_obo_file_names_a_property_by_the_first_of_its_shorthands() {
    assert_eq!(
        convert_fixture("obo-several-shorthands.ofn", "obo-several-shorthands.obo", &["--check", "false"]),
        fixture_text("obo-several-shorthands.robot.obo")
    );
}

/// An OBO file of an ontology that imports others comments a clause's target
/// with the name its own frame gives it, and one without such a name by the
/// label of the first ontology that has a literal one, the ontologies taken in
/// the order of their IRIs, whatever order they are imported in and however
/// deep. An IRI as a label names nothing. A relation's shorthand stands for
/// the entity its frame's `xref:` names, and with no such clause for none.
#[test]
fn an_obo_file_names_what_only_its_imports_label() {
    let catalog = robot_fixture("closure-names-catalog.xml");
    let args = ["--catalog", catalog.to_str().unwrap()];
    assert_eq!(convert_fixture("closure-names.ofn", "closure-names.obo", &args), fixture_text("closure-names.robot.obo"));
}

/// `owltools --ontology-to-markdown` writes a page for each class and property of the
/// ontology and an index, in one folder, in one for each ID space, or in folders below
/// those, which is where a run that names no level puts them. RO's own `markdown` target
/// runs it. `tests/fixtures/owltools-markdown` holds what the `owltools` of the ODK 1.6
/// image writes of an axiom of every kind (`scripts/gen_owltools_markdown_fixture.sh`).
#[test]
fn owltools_writes_an_ontology_as_markdown() {
    fn pages(dir: &std::path::Path, below: &std::path::Path, out: &mut std::collections::BTreeMap<String, String>) {
        for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pages(&path, below, out);
            } else {
                let name = path.strip_prefix(below).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(name, std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    let read = |dir: &std::path::Path| {
        let mut out = Default::default();
        pages(dir, dir, &mut out);
        out
    };
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-markdown");
    for (level, options) in [("level-0", &["-l", "0"][..]), ("level-1", &["--level", "1"]), ("level-2", &[])] {
        let out = tmp(&format!("markdown-{level}"));
        let _ = std::fs::remove_dir_all(&out);
        let ran = bin()
            .arg("owltools")
            .arg(fixture.join("every.ofn"))
            .arg("--ontology-to-markdown")
            .args(options)
            .arg(&out)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{level}: {}", String::from_utf8_lossy(&ran.stderr));
        let (wrote, wanted) = (read(&out), read(&fixture.join(level)));
        assert_eq!(wrote.keys().collect::<Vec<_>>(), wanted.keys().collect::<Vec<_>>(), "{level}");
        assert_eq!(wrote.len(), 35, "{level}");
        for (name, text) in &wanted {
            assert_eq!(&wrote[name], text, "{level}/{name}");
        }
        let _ = std::fs::remove_dir_all(&out);
    }
}

/// `owltools --extract-properties` makes an ontology of the properties it is
/// given and every property they are described with, and `--set-ontology-id`
/// names it. `tests/fixtures/owltools-extract-properties` holds what the
/// `owltools` of the ODK 1.6.1 image writes for each of these command lines. A
/// name no property has fails, but for an identifier in a list.
#[test]
fn owltools_extracts_properties() {
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-extract-properties");
    let base = "http://purl.obolibrary.org/obo/x";
    let run = |options: &[&str], out: &std::path::Path| {
        bin()
            .args(["owltools", "--use-catalog"])
            .arg(fixtures.join("relations.ofn"))
            .arg("--extract-properties")
            .args(options)
            .arg("-o")
            .arg(out)
            .output()
            .unwrap()
    };
    let (subproperties, bare) = (format!("{base}/subproperties.owl"), format!("{base}/bare.owl"));
    let (listed, version) = (format!("{base}/listed.owl"), format!("{base}/1/listed.owl"));
    for (name, options) in [
        ("subproperties", &["-s", "--list", "a rel", "//", "--set-ontology-id", &subproperties][..]),
        (
            "listed",
            &["--list", "e rel", "X:plainfirst", "imported rel", "//", "--set-ontology-id", "-v", &version, &listed],
        ),
        ("bare", &["--no-shorthand", "-p", "b_rel", "-p", "X:d", "--set-ontology-id", &bare]),
    ] {
        let out = tmp(&format!("extracted-{name}.owl"));
        let ran = run(options, &out);
        assert!(ran.status.success(), "{name}: {}", String::from_utf8_lossy(&ran.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(format!("{name}.owltools.owl"))).unwrap(),
            "{name}"
        );
        let _ = std::fs::remove_file(&out);
    }
    let out = tmp("extracted-none.owl");
    for (options, status) in [
        (&["-p", "a rel"][..], 0),
        (&["-p", "a_rel"], 1),
        (&["-p", "X:K"], 1),
        (&["-p", "http://purl.obolibrary.org/obo/X_zzz"], 0),
        (&["--list", "X:K", "//"], 0),
        (&["--list", "a  rel", "//"], 1),
        (&["--list", "//"], 0),
        (&[], 1),
    ] {
        let ran = run(options, &out);
        assert_eq!(ran.status.code(), Some(status), "{options:?}: {}", String::from_utf8_lossy(&ran.stderr));
        assert_eq!(out.exists(), status == 0, "{options:?}");
        let _ = std::fs::remove_file(&out);
    }
}

/// A property that has a label is given it as a shorthand, `_` for each space,
/// beside a shorthand it has, and its identifier as an xref, unless the ontology
/// states that very one. As OWLTools writes `shorthands.ofn`.
#[test]
fn owltools_gives_an_extracted_property_its_label_as_a_shorthand() {
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-extract-properties");
    let out = tmp("extracted-shorthands.owl");
    let ran = bin()
        .arg("owltools")
        .arg(fixtures.join("shorthands.ofn"))
        .args(["--extract-properties", "-p", "X:1", "-p", "http://purl.obolibrary.org/obo/two#rel"])
        .args(["-p", "http://e.org/other/p", "--set-ontology-id", "http://e.org/out", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        std::fs::read_to_string(fixtures.join("shorthands.owltools.owl")).unwrap()
    );
    let _ = std::fs::remove_file(&out);
}

/// `owltools --extract-mingraph` makes a new ontology of the class graph: the
/// subclass and equivalence axioms, the labels, and the object properties those
/// axioms use. `--idspace` keeps the classes of one id space and those above
/// them, `-a` the ontology's own annotations. `tests/fixtures/owltools-mingraph`
/// holds what OWLTools writes for each command line. OBO has no clause for a
/// restriction on the inverse of a property, and a graph with one is no OBO file.
#[test]
fn owltools_extracts_the_class_graph() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-mingraph");
    let run = |options: &str, out: &std::path::Path| {
        bin()
            .args(["owltools", "--use-catalog"])
            .arg(fixtures.join("root.ofn"))
            .args(options.split_whitespace())
            .arg(out)
            .output()
            .unwrap()
    };
    let part_of = "--extract-mingraph --remove-axiom-annotations --make-subset-by-properties -f R:1 // \
                   --set-ontology-id http://purl.obolibrary.org/obo/mg/part-of.obo -o -f obo --no-check";
    for (name, options) in [
        ("graph.owltools.owl", "--extract-mingraph -o"),
        ("graph.owltools.ttl", "--extract-mingraph -o -f ttl"),
        ("idspace.owltools.owl", "--extract-mingraph --idspace M -o"),
        ("annotated.owltools.owl", "--extract-mingraph -a -o"),
        (
            "annotated.owltools.obo",
            "--extract-mingraph --idspace N --preserve-ontology-annotations -o -f obo --no-check",
        ),
        ("part-of.owltools.obo", part_of),
    ] {
        let out = tmp(&format!("mingraph-{name}"));
        let ran = run(options, &out);
        assert!(ran.status.success(), "{name}: {}", String::from_utf8_lossy(&ran.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(name)).unwrap(),
            "{name}"
        );
        let _ = std::fs::remove_file(&out);
    }
    // The id space of a class outside the OBO base is that of the id the ontology
    // states for it, and not of anything else it is annotated with.
    let out = tmp("mingraph-stated-ids.owl");
    let ran = bin()
        .arg("owltools")
        .arg(fixtures.join("stated-ids.ofn"))
        .args(["--extract-mingraph", "--idspace", "N", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        std::fs::read_to_string(fixtures.join("stated-ids.owltools.owl")).unwrap()
    );
    let _ = std::fs::remove_file(&out);
    let out = tmp("mingraph-refused.obo");
    let ran = run("--extract-mingraph -o -f obo --no-check", &out);
    assert!(!ran.status.success());
    assert!(String::from_utf8_lossy(&ran.stderr).contains("ObjectInverseOf"));
}

/// `owltools --remove-tbox` takes the classes out of an ontology and
/// `--remove-annotation-assertions -r` every annotation of an entity but the ones
/// the options after it name, and that it is obsolete. An ontology that imports
/// nothing has no closure to merge. `tests/fixtures/owltools-remove-tbox` holds
/// what the `owltools` of the ODK 1.6.1 image writes for each command line.
#[test]
fn owltools_removes_the_classes_and_the_annotations_of_an_ontology() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owltools-remove-tbox");
    let run = |source: &str, options: &[&str], out: &std::path::Path| {
        bin().arg("owltools").arg(fixtures.join(source)).args(options).arg(out).output().unwrap()
    };
    let chado = "--merge-imports-closure --remove-tbox --remove-annotation-assertions -r -l -s -d \
                 --remove-dangling --set-ontology-id http://purl.obolibrary.org/obo/x/chado.obo -o -f obo";
    for (source, options, expected) in [
        ("chado.obo", chado, "chado.owltools.obo"),
        ("relations.ofn", "--remove-tbox -o", "tbox.owltools.owl"),
        ("relations.ofn", "--remove-annotation-assertions -r -o", "bare.owltools.owl"),
    ] {
        let out = tmp(expected);
        let ran = run(source, &options.split_whitespace().collect::<Vec<_>>(), &out);
        assert!(ran.status.success(), "{expected}: {}", String::from_utf8_lossy(&ran.stderr));
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            std::fs::read_to_string(fixtures.join(expected)).unwrap(),
            "{expected}"
        );
        let _ = std::fs::remove_file(&out);
    }
    // What it does without `-r`, and with `-p`, owlmake does not do and says so.
    let out = tmp("tbox-refused.owl");
    for options in [&["--remove-annotation-assertions", "-l", "-o"][..], &["--remove-annotation-assertions", "-r", "-p", "X:a", "-o"]] {
        let ran = run("relations.ofn", options, &out);
        assert_eq!(ran.status.code(), Some(1), "{options:?}");
        assert!(String::from_utf8_lossy(&ran.stderr).contains("--remove-annotation-assertions"), "{options:?}");
        assert!(!out.exists(), "{options:?}");
    }
}

/// The bar of the reasoner's first pass counts the axioms it has read.
#[test]
fn the_reasoners_normalize_bar_counts_axioms() {
    let (input, output) = (tmp("normalize_bar.ofn"), tmp("normalize_bar.owl"));
    std::fs::write(
        &input,
        "Ontology(<http://example.org/o.owl>\nDeclaration(Class(<http://example.org/A>))\n\
         Declaration(Class(<http://example.org/B>))\nSubClassOf(<http://example.org/A> <http://example.org/B>)\n)\n",
    )
    .unwrap();
    let out = bin().args(["reason", "--reasoner", "ELK", "-i"]).arg(&input).arg("-o").arg(&output).env_remove("OWLMAKE_PROGRESS").output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    let bar: Vec<&str> = said.lines().filter(|line| line.contains("normalize: [")).collect();
    let last = bar.last().unwrap_or_else(|| panic!("no bar:\n{said}"));
    assert!(last.contains("100%  4/4 axioms") && !last.contains("MB"), "{last}");
    let _ = (std::fs::remove_file(&input), std::fs::remove_file(&output));
}

/// `measure --metrics all` gives the table ROBOT 1.9.11 gives: of an ontology with
/// every kind of axiom; of one that imports, whose entities are counted with those of
/// its imports; of one where the class most superclasses name is not the one an
/// axiom names last, and where an individual is said to be one of those listed, which
/// is no tautology; and of three whose entities' IRIs have the characters of a
/// pattern, by which an axiom's length and the most frequent class are counted.
#[test]
fn measure_gives_every_metric() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/measure");
    for name in ["full", "x", "counts", "pattern-dot", "pattern-brackets", "pattern-repeats"] {
        let out = bin()
            .args(["measure", "-i", &format!("{name}.ofn"), "--metrics", "all"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let robot = std::fs::read_to_string(dir.join(format!("{name}.tsv"))).unwrap();
        let ours = String::from_utf8(out.stdout).unwrap();
        assert_eq!(ours.lines().collect::<Vec<_>>(), robot.lines().collect::<Vec<_>>(), "{name}");
    }
}

/// `measure --metrics all` refuses an ontology with an entity whose IRI is no pattern, as
/// ROBOT 1.9.11 does; the metrics that count no names are given.
#[test]
fn measure_refuses_an_iri_that_is_no_pattern() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/measure");
    let measure = |metrics: &str| {
        bin().args(["measure", "-i", "pattern-refused.ofn", "--metrics", metrics]).current_dir(&dir).output().unwrap()
    };
    let out = measure("all");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("<http://example.org/a(b>"), "{said}");
    assert!(measure("extended").status.success());
}

/// `sssom:inject` reads the axioms of a ruleset as the Manchester syntax has them:
/// every kind of axiom, whatever letters its keywords are in, of the entities the
/// ontology has, the ruleset declares and a mapping relates, with the annotations and
/// the text the rule gives. tests/fixtures/plugin-axioms is what the plugins of ODK's
/// ROBOT 1.9.11 write (`scripts/gen_plugin_axioms_fixture.sh`).
#[test]
fn a_ruleset_creates_every_kind_of_axiom() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plugin-axioms");
    let (rules, written) = (fixture.join("axioms.rules"), tmp("plugin-axioms.ofn"));
    let inject = |rules: &std::path::Path| {
        std::process::Command::new(env!("CARGO_BIN_EXE_om"))
            .args(["sssom:inject", "-i"])
            .arg(fixture.join("terms.ofn"))
            .arg("--sssom")
            .arg(fixture.join("terms.sssom.tsv"))
            .arg("--ruleset")
            .arg(rules)
            .arg("-o")
            .arg(&written)
            .output()
            .unwrap()
    };
    let out = inject(&rules);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let expected = std::fs::read_to_string(fixture.join("axioms.out.ofn")).unwrap();
    assert_eq!(std::fs::read_to_string(&written).unwrap(), expected);

    // One it cannot read is refused by the text of the axiom, never left out.
    let prefixes: String =
        std::fs::read_to_string(&rules).unwrap().lines().filter(|l| l.starts_with("prefix")).map(|l| format!("{l}\n")).collect();
    let mut refused = std::fs::read_to_string(fixture.join("refused.txt")).unwrap();
    refused.push_str("EX:part_of SubPropertyOf: EX:q EX:q\n");
    for axiom in refused.lines() {
        let rules = tmp("plugin-axioms-refused.rules");
        std::fs::write(&rules, format!("{prefixes}predicate==* -> create_axiom(\"{axiom}\");\n")).unwrap();
        let out = inject(&rules);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!out.status.success() && said.contains("Error: axiom `"), "{axiom}: {said}");
    }
    let rules = tmp("plugin-axioms-argument.rules");
    std::fs::write(&rules, format!("{prefixes}predicate==* -> create_axiom(\"EX:1 SubClassOf: EX:2\", \"EX:3\");\n")).unwrap();
    let said = inject(&rules);
    assert!(!said.status.success() && String::from_utf8_lossy(&said.stderr).contains("Invalid call for function create_axiom"));
}

/// `subset --query` names an entity by its label, in quotes of either kind or in none,
/// or by a CURIE; a query that is a class has that class in its result; and a subset
/// holds what its classes refer to only under `--fill-gaps true`. The answers are those
/// of `odk:subset` in ODK's ROBOT 1.9.11, which refuses the three lines that have none
/// (`scripts/gen_plugin_axioms_fixture.sh`).
#[test]
fn subset_answers_a_query_by_the_names_it_has() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plugin-axioms");
    let options = std::fs::read_to_string(fixture.join("subsets.txt")).unwrap();
    let mut answered = 0;
    for (line, options) in options.lines().enumerate().map(|(i, l)| (i + 1, l)) {
        let written = tmp(&format!("plugin-subset-{line}.ofn"));
        let command = format!("\"$OM\" odk:subset -i terms.ofn {options} -o \"$OUT\"");
        let out = std::process::Command::new("bash")
            .args(["-c", &command])
            .env("OM", env!("CARGO_BIN_EXE_om"))
            .env("OUT", &written)
            .current_dir(&fixture)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        match std::fs::read_to_string(fixture.join(format!("subsets/{line}.ofn"))) {
            Ok(expected) => {
                assert!(out.status.success(), "{options}: {said}");
                assert_eq!(std::fs::read_to_string(&written).unwrap(), expected, "{options}");
                answered += 1;
            }
            Err(_) => assert!(!out.status.success() && said.contains("Error: subset --query"), "{options}: {said}"),
        }
    }
    assert_eq!(answered, 14);
}
