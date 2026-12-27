# Decide: after ROBOT's `repair`, the replacement of an obsolete term is obsolete itself in the imports

Suggested priority: low

Found while fixing #845.

## What happens

`repair` finds an obsolete term in an import and puts its replacement in the ontology's own axioms. owlmake does that and leaves the imports alone. ROBOT also puts the replacement in every axiom of the imports it has in memory, and there it spares nothing: the import then says that the *replacement* is obsolete, and that it is replaced by itself.

The files of the imports do not change. The difference shows in two ways:

1. A command after `repair` in the same line works with the imports as `repair` left them. After `repair merge`, ROBOT's file has `owl:deprecated true` on the replacement and no longer mentions the obsolete term. owlmake's has the import as its author wrote it.
2. In functional syntax, OWL/XML, RDF/XML and Turtle, an ontology declares the terms it uses that no import declares. If the import declares only the obsolete term, owlmake declares the replacement and ROBOT does not.

It is the same by hand and in a recipe.

## What should happen

This needs a decision. Following ROBOT gives the same bytes, and marks terms in current use as obsolete in anything merged after a `repair`. Keeping what owlmake does gives an ontology that is right and differs from ROBOT's.

If ROBOT is followed only for the second point, a plain `repair` gives the same file as ROBOT's.

## Who is affected

A repository that runs `repair` on an ontology with imports. No real one is known; the standard build runs it only on import modules, which import nothing.

With six axioms on obsolete terms of BioAssay's GO and PATO modules, the output of a plain `repair` has three declarations more than ROBOT's, since the GO module has the obsolete terms and not their replacements.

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
    Declaration(Class(:Other))
    SubClassOf(:Other :Old)
    AnnotationAssertion(owl:deprecated :Old "true"^^xsd:boolean)
    AnnotationAssertion(obo:IAO_0100001 :Old :New)
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/part.owl" uri="part.ofn"/>
    </catalog>

Then:

    om repair -i edit.ofn merge -o merged.ofn
    om repair -i edit.ofn -o plain.ofn

ROBOT 1.9.11 writes `SubClassOf(<http://example.org/Other> <http://example.org/New>)` and `AnnotationAssertion(owl:deprecated <http://example.org/New> "true"^^xsd:boolean)` in `merged.ofn`; owlmake writes both of `Old`. In `plain.ofn` owlmake has the line `Declaration(Class(<http://example.org/New>))` and ROBOT has not.
