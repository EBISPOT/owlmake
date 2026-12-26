# Two annotated equivalences that share properties are written in another order than ROBOT writes them, in RDF/XML

Suggested priority: low

## What happens

When two annotated `EquivalentDataProperties` axioms name some of the same properties, RDF/XML output has an `owl:Axiom` block for each pair of properties and each annotation. owlmake writes the same blocks as ROBOT, but two of them change places. The content is the same.

## What should happen

The blocks should come in ROBOT's order, so that the files are identical.

## Who is affected

An ontology with two or more annotated equivalence axioms over overlapping sets of properties, written as RDF/XML. This is rare. Nothing is lost, but a diff of the released file shows the moved lines.

## How to reproduce

`pairs.ofn`:

    Prefix(:=<http://ex.org/>)
    Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
    Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
    Ontology(<http://ex.org/pairs.owl>
    Declaration(DataProperty(:d))
    Declaration(DataProperty(:e))
    Declaration(DataProperty(:f))
    EquivalentDataProperties(Annotation(rdfs:comment "a") :d :e :f)
    EquivalentDataProperties(Annotation(rdfs:comment "a") Annotation(rdfs:comment "1"^^xsd:integer) :d :f)
    )

Then:

    om convert -i pairs.ofn -o pairs.owl

ROBOT 1.9.11 writes the block about `:e` and `:f` before the one about `:d` and `:f`. owlmake writes them the other way round, in each of the three places they appear.
