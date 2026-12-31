`om owltools` writes RDF in which one of two axioms loses the note on its annotation

## What happens

An annotation of an axiom can have an annotation itself, such as the reason for a comment. Where two axioms of one class have the same annotation with the same note on it, `om owltools FILE -o OUT.owl` writes the note once, and only the first axiom has it when the file is read again:

```
SubClassOf(Annotation(Annotation(rdfs:comment "why") rdfs:comment "said") X:1 X:2)
SubClassOf(Annotation(Annotation(rdfs:comment "why") rdfs:comment "said") X:1 owl:Thing)
```

is read back as

```
SubClassOf(Annotation(Annotation(rdfs:comment "why") rdfs:comment "said") X:1 X:2)
SubClassOf(Annotation(rdfs:comment "said") X:1 owl:Thing)
```

In the file both axioms point to one nameless node for the note. ROBOT and owlmake both take such a node for the first axiom that names it.

## What should happen

Without emulation each axiom has a node of its own for the note, as `om convert` writes it, so that the file says what the ontology says. A build that emulates ODK 1.6, 1.6.1 or 1.7 keeps OWLTools' layout, by an entry in `src/emulation/list.rs`.

## Who is affected

A repository that writes RDF/XML or Turtle with `owltools` and has two axioms of one class with an equal annotation that has an equal note. None is known. In the edit files of UBERON, MONDO and HPO and in the base files of HPO and EFO, #1245 changed nothing `om owltools` writes, but none was searched for this case.

Suggested priority: low

Compared with: OWLTools of the images of ODK 1.5.4 to 1.7, which write the same shared node, and ROBOT 1.9.11, which reads the file with the note on one axiom only.
