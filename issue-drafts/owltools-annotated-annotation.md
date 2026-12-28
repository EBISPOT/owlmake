# `om owltools` writes another RDF/XML layout than OWLTools for an annotation of an annotation

Suggested priority: low
Found while fixing #803.

## What happens

If the annotation of a declaration has an annotation itself, `om owltools` writes RDF/XML in a different layout: no section headings, all prefixes on one line, and values as attributes. The content is the same.

A smaller case of the same command: where `:p` and `:q` are equivalent as object properties and as data properties, the empty blocks for `:q` are missing.

## What should happen

OWLTools (OWL API 4.5.6) keeps its usual layout, with a heading for each section and an element for each value. It writes a block for `:q` in the object property section and one in the data property section. `om convert` gets both right against ROBOT.

## Who is affected

Repositories whose recipes call `owltools` on files with annotated annotations. The files compare as different line by line.

## How to reproduce

`nest.ofn`:

    Prefix(:=<http://ex.org/>)
    Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
    Ontology(<http://ex.org/o>
    Declaration(Annotation(Annotation(rdfs:label "n") rdfs:comment "c") Class(:A))
    )

`twokinds.ofn`: the same header with

    EquivalentObjectProperties(:p :q)
    EquivalentDataProperties(:p :q)

Then `om owltools nest.ofn -o out.owl`, and the same with `owltools`.
