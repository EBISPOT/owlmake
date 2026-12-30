`om owltools -o -f omn` drops the annotation of a statement that two individuals are the same, or different

## What happens

Over an ontology with

```
SameIndividual(Annotation(rdfs:comment "same") :j :k)
DifferentIndividuals(Annotation(rdfs:comment "two") :i :j)
DifferentIndividuals(Annotation(rdfs:comment "three") :i :j :k)
```

`om owltools d.ofn -o -f omn d.omn` writes the first two statements without their comments. It prints "Manchester syntax cannot hold the annotations of 2 axiom(s); the axioms are written without them". The third keeps its comment. `SameIndividual` loses its annotation however many individuals it names, and three that are the same come back from the file as three statements about two.

The message is not right: Manchester syntax can hold them. `om convert -i d.ofn -o d.omn` writes all three with their comments, in a section of their own, and reads them back.

## What should happen

`om owltools` writes them as `om convert` does. What it writes today is OWLTools' own fault, so it belongs in the list of emulated behaviour (`src/emulation/list.rs`), for a build that emulates an ODK release. The place is the `SameAs` and `DifferentFrom` part of the frames of individuals in `src/io/manchester_write.rs`.

#1245 (point 15) has the same loss in the RDF files of `owltools`, and #1242 (point 8) other annotations that Manchester files lose.

## Who is affected

Anyone who writes Manchester syntax with `om owltools` from an ontology with annotated statements about individuals. That is rare: no repository is known to do it.

Suggested priority: low

## Compared with

OWLTools of `obolibrary/odkfull:v1.7`, whose files over the ontology above and over one with three individuals that are the same are identical to those of `om owltools`.
