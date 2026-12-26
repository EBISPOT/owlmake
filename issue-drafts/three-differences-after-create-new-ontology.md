# Three small differences from ROBOT after `reason --create-new-ontology true` on an ontology with imports

Suggested priority: low

## What happens

`reason --create-new-ontology true` makes an ontology of what the reasoner inferred. When the ontology it read has imports, three things differ from ROBOT:

1. Written as RDF/XML or Turtle, a class that no ontology declares and only an import names has no type.
2. With `remove --select imports` after it, functional syntax declares the classes that the imports declare. ROBOT does not declare them.
3. With `merge --annotate-defined-by true` after it, the terms of the imports are said to be defined by the import. ROBOT says that the new ontology defines them.

They are the same when run by hand and in a recipe, except that a recipe has another fault with `merge` there, which has a draft of its own (`recipe-merge-after-a-new-ontology-loses-the-imports`).

## What should happen

The file ROBOT writes in each case.

## Who is affected

A repository that uses `--create-new-ontology true` on an ontology whose imports are not merged yet.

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

    om reason -i edit.ofn --create-new-ontology true -o 1.ttl
    om reason -i edit.ofn --create-new-ontology true remove --select imports -o 2.ofn
    om reason -i edit.ofn --create-new-ontology true merge --annotate-defined-by true -o 3.ofn

ROBOT 1.9.11 differs in these places:

- `1.ttl`: `<http://ex.org/C> rdf:type owl:Class`, which owlmake leaves out.
- `2.ofn`: no `Declaration(Class(<http://ex.org/B>))`, which owlmake writes.
- `3.ofn`: `rdfs:isDefinedBy` of B and C is `<http://ex.org/edit.owl>`, where owlmake writes `<http://ex.org/part.owl>`. ROBOT also states none for `<http://ex.org/note>`, and owlmake does.
