# `filter` on an ontology with imports names the imported terms without saying what they are

Suggested priority: medium

## What happens

`om filter` reads an ontology that has imports and writes RDF/XML or Turtle. The result has no imports any more. A term that it names and that only an import declares has no type in the file.

The same happens in a recipe where `filter` follows `reason` or another command that reads the imports. A recipe with `filter` alone is right.

`filter` makes a new ontology and hands it the record of what the old one's imports hold (`out.imports_closure = model.imports_closure` in `src/cmd/filter.rs`). The writer then leaves the types to imports that are not there.

## What should happen

ROBOT states the type of every such term, because the file it writes imports nothing.

## Who is affected

Anyone who runs `filter` on an ontology with imports without merging them first, and writes RDF/XML or Turtle. A program that reads the file does not know that the term is a class.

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

Then:

    om filter -i edit.ofn --term http://ex.org/A --select "self parents" -o out.ttl

ROBOT 1.9.11 writes `<http://ex.org/B> rdf:type owl:Class .` and owlmake does not.
