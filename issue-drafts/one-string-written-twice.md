# A string given once with a type and once without is written twice where ROBOT writes it once

Suggested priority: low

## What happens

`"a"` and `"a"^^xsd:string` are the same string. When one axiom has both, as members of one set or as two annotations with the same property, owlmake keeps both and writes `"a"` twice.

## What should happen

ROBOT writes the string once.

## Who is affected

A file in functional syntax that uses both spellings of one string inside one axiom. Files written by tools use one spelling throughout, so this mostly needs a file edited by hand. Two axioms that differ only in this way are already treated as one.

## How to reproduce

`str.ofn`:

    Prefix(:=<http://ex.org/>)
    Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
    Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
    Ontology(<http://ex.org/str.owl>
    DataPropertyRange(:d DataOneOf("a" "a"^^xsd:string "1"^^xsd:integer))
    SubClassOf(Annotation(rdfs:comment "a") Annotation(rdfs:comment "a"^^xsd:string) :A :B)
    )

Then:

    om convert -i str.ofn -o out.ofn

ROBOT 1.9.11 writes `DataOneOf("a" "1"^^xsd:integer)` and one `Annotation(rdfs:comment "a")`. owlmake writes `DataOneOf("a" "1"^^xsd:integer "a")` and the annotation twice.
