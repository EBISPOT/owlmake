# `repair` loses an axiom when an import already states its replacement

Suggested priority: medium

Found while fixing #813.

## What happens

`repair` replaces an obsolete class by the one that takes its place. When an import states the repaired axiom already, owlmake writes neither the old axiom nor the new one, so the ontology loses a superclass. Nothing is reported. It is the same by hand and in a recipe.

## What should happen

ROBOT writes the repaired axiom in the ontology itself, whatever its imports state.

`Model::assert_own` (added with #813) does this for `reason` and `remove`. `repair` inserts the axiom without it.

## Who is affected

A repository that runs `repair` on an edit file whose imports state some of the same axioms about its own terms. That is uncommon: an import module usually leaves the ontology's own terms out.

## How to reproduce

`edit.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/edit.owl>
    Import(<http://example.org/part.owl>)
    Declaration(Class(:P))
    SubClassOf(:P :Old)
    )

`part.ofn`:

    Prefix(:=<http://example.org/>)
    Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
    Prefix(obo:=<http://purl.obolibrary.org/obo/>)
    Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
    Ontology(<http://example.org/part.owl>
    Declaration(Class(:Old))
    Declaration(Class(:New))
    SubClassOf(:P :New)
    AnnotationAssertion(owl:deprecated :Old "true"^^xsd:boolean)
    AnnotationAssertion(obo:IAO_0100001 :Old :New)
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/part.owl" uri="part.ofn"/>
    </catalog>

Then:

    om repair -i edit.ofn -o out.ofn

ROBOT 1.9.11 writes `SubClassOf(<http://example.org/P> <http://example.org/New>)`. owlmake writes no `SubClassOf` at all.
