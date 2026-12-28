# The values of a data range read from Turtle are written in another order in functional syntax

Suggested priority: low
Found while fixing #722.

## What happens

A Turtle file lists the values `"a"` and `1` as a data range. owlmake writes `DataOneOf("a" "1"^^xsd:integer)`.

## What should happen

ROBOT 1.9.11 writes `DataOneOf("1"^^xsd:integer "a")`. A string read from Turtle has the type `xsd:string`, which sorts after `xsd:integer`. owlmake has the right order in RDF/XML, Turtle and Manchester syntax.

## Who is affected

Files converted from Turtle to functional syntax with a list that mixes strings and values of another type. Only the order differs.

## How to reproduce

`in.ttl`:

    @prefix : <http://ex.org/#> .
    @prefix owl: <http://www.w3.org/2002/07/owl#> .
    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
    @prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
    <http://ex.org/o> a owl:Ontology .
    :d a owl:DatatypeProperty ; rdfs:range [ a rdfs:Datatype ; owl:oneOf ( "a" "1"^^xsd:integer ) ] .

Then `om convert -i in.ttl -o out.ofn`, and the same with `robot`.
