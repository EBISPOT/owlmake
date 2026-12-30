# A class stated disjoint with itself loses that statement when owlmake writes the ontology

Suggested priority: medium. Nothing says that an axiom is gone, and the ontology comes out coherent where it was not.

## What happens

`:S owl:disjointWith :S` makes `:S` unsatisfiable. owlmake reads it, and `om reason` refuses the ontology for it, as it should. But `om convert` to functional syntax, Manchester syntax or OBO writes a file without the axiom and prints nothing, and `om reason` accepts that file. RDF/XML, Turtle and OWL/XML keep the axiom.

```
@prefix : <http://x.org/> . @prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://x.org/o> a owl:Ontology . :S a owl:Class ; owl:disjointWith :S .
```

The same happens to `DisjointClasses(:S :S)` read from functional syntax, and with `om owltools … -o -f ofn`.

## What should happen

The axiom is written. ROBOT writes it as `DisjointClasses(owl:Thing :S)`, with an annotation that says what it replaced, and in it the time of the run. The bytes can't be matched because of that time, so owlmake can write the axiom without the annotation or as it was stated.

## Who is affected

Any ontology with such a statement. It is a mistake to make by hand or by a rename that merges two disjoint classes, which is when a person most needs to see it. No released ontology is known to have one.

## Compared with

ROBOT 1.9.11 and the OWLTools of `obolibrary/odkfull:v1.7`. Present on dev before this branch.
