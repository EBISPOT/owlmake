# `merge` after another command can write an entity's labels in another order than ROBOT

Suggested priority: low

## What happens

Two imports give an entity the same label, one as `"definition"` and one as `"definition"^^xsd:string`. These are one string, so a merge keeps one of the two. Which one it keeps decides where the label stands among the entity's other labels.

`om merge` on its own keeps the one ROBOT keeps: that of the import whose ontology IRI comes first. When a command that reads the imports runs before `merge` in the same chain, owlmake keeps the one of the import it read first.

## What should happen

The same order as ROBOT. ROBOT writes the same file for `merge` alone and for `merge` after a command that changes nothing.

The content of the imports is put together in `lend_import` (`src/cmd/mod.rs`). It already chooses by the order of the ontology IRIs for SWRL rules, but not for other axioms.

## Who is affected

A recipe that runs a command such as `reason` or `materialize` before `merge`, on an ontology whose imports spell one label both ways. Only the order of lines changes. In the BioAssay Ontology it moves five labels.

## How to reproduce

`root.ofn`:

    Ontology(<http://ex.org/root.owl>
    Import(<http://ex.org/la.owl>)
    Import(<http://ex.org/lb.owl>)
    )

`la.ofn`:

    Prefix(:=<http://ex.org/>)
    Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
    Ontology(<http://ex.org/la.owl>
    Declaration(AnnotationProperty(:p))
    AnnotationAssertion(rdfs:label :p "definition")
    AnnotationAssertion(rdfs:label :p "definition"@en)
    AnnotationAssertion(rdfs:label :p "textual definition")
    )

`lb.ofn`:

    Prefix(:=<http://ex.org/>)
    Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
    Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
    Ontology(<http://ex.org/lb.owl>
    Declaration(AnnotationProperty(:p))
    AnnotationAssertion(rdfs:label :p "definition"^^xsd:string)
    AnnotationAssertion(rdfs:label :p "definition"@en)
    )

`catalog-v001.xml` maps `http://ex.org/la.owl` to `la.ofn` and `http://ex.org/lb.owl` to `lb.ofn`.

    om merge -i root.ofn -o plain.owl
    om materialize -i root.ofn --create-new-ontology true merge -o chain.owl

ROBOT 1.9.11 writes the labels in the same order in both files. owlmake writes them in ROBOT's order in `plain.owl` and in another order in `chain.owl`.
