# In a recipe, `reason --create-new-ontology true merge` leaves out what the imports say

Suggested priority: medium

## What happens

A recipe runs `reason --create-new-ontology true` on an ontology with imports and then `merge` in one chain. The file that the build writes has what the reasoner inferred, and nothing of the imports: their labels, their definitions and their own axioms are missing. Nothing is reported.

The new ontology has no import statement. The build's merge finds what to merge by those statements, so it finds nothing. `reason --create-new-ontology-with-annotations true` does the same.

## What should happen

ROBOT merges the imports of the ontology that was reasoned over. So does owlmake when the same command is run by hand.

## Who is affected

A repository with such a chain in a recipe. Whether one has it has not been looked at. Content is lost without a message.

## How to reproduce

`edit.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/edit.owl>
    Import(<http://ex.org/part.owl>)
    Declaration(Class(:A))
    SubClassOf(:A :B)
    )

`part.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/part.owl>
    Declaration(Class(:B))
    SubClassOf(:B :C)
    AnnotationAssertion(:note :B "x")
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://ex.org/part.owl" uri="part.ofn"/>
    </catalog>

`Makefile`:

    out.ofn:
    	robot reason -i edit.ofn --create-new-ontology true merge -o $@

Then:

    om make --plan-only --regenerate
    om make out.ofn
    om reason -i edit.ofn --create-new-ontology true merge -o by-hand.ofn

`by-hand.ofn` and the file ROBOT 1.9.11 writes have `AnnotationAssertion(<http://ex.org/note> <http://ex.org/B> "x")`. `out.ofn` does not.
