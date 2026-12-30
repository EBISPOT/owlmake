# Annotations of the ontology that are annotated two levels deep are written in another order than ROBOT's

Suggested priority: low

## What happens

Where an ontology has two annotations, and what annotates them is annotated in turn, owlmake writes the `owl:Annotation` blocks in RDF/XML and Turtle in another order than ROBOT. With

```
Ontology(<http://example.org/t>
Annotation(Annotation(Annotation(:r "4") :s "b") Annotation(Annotation(:r "3") :s "b") :s "o0")
Annotation(Annotation(Annotation(:r "3") :s "b") Annotation(Annotation(:r "5") :s "b") :s "o1")
Declaration(AnnotationProperty(:s))
Declaration(AnnotationProperty(:r))
)
```

four lines differ: each of the four innermost values (`4`, `3`, `3`, `5`) stands in another block's place. One such annotation alone is written as ROBOT writes it.

ROBOT also loses statements in some of these. With `Annotation(Annotation(:r "3") :s "o1")` for the second annotation, its RDF/XML has no block that says `"o1"` is annotated with `:r "3"`. owlmake writes it, which is to stay so.

## What should happen

The blocks stand in ROBOT's order wherever ROBOT writes them all.

## Who is affected

An ontology whose own annotations are annotated two levels deep. None is known.

## Compared with

ROBOT 1.9.11, `convert` from functional syntax to RDF/XML and Turtle. 6 of 60 random documents differ, the same six in both formats: 4 in the order alone, and 2 in which ROBOT loses blocks.
