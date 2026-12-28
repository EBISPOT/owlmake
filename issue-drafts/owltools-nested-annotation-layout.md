# `om owltools` writes RDF/XML in a different layout where an annotation is itself annotated

Suggested priority: low

Found while fixing #757.

## What happens

Where an annotation in the ontology has an annotation of its own, `om owltools` writes the whole RDF/XML file in a layout unlike OWLTools': all prefixes on one line, no section headings, and values as attributes (`<owl:Axiom ex:s="a">`). The command succeeds and says nothing about it. One such annotation anywhere is enough.

## What should happen

The layout OWLTools writes, with its headings and one element to a line, as `om owltools` does where no annotation is annotated.

## Who is affected

Anyone whose build runs `owltools` and writes RDF/XML from an ontology that has annotations of annotations. The meaning looks the same, but every line of the file differs, so a comparison with the last release shows nothing useful.

## How to reproduce

Save this as `in.ofn`:

```
Prefix(ex:=<http://example.org/>)
Ontology(<http://example.org/o>
SubClassOf(Annotation(Annotation(ex:r "n") ex:s "a") ex:A ex:B)
)
```

```
om owltools in.ofn -o out.owl
owltools in.ofn -o out.owl
```

owlmake's file starts `<?xml version="1.0" encoding="UTF-8"?>` with every prefix on the next line. An annotated annotation on a `DataPropertyAssertion` or an `AnnotationAssertion` does the same; with one level of annotation the files have the same bytes.
