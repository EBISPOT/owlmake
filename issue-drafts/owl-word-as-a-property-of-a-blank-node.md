# What is said of an unnamed individual is lost when one of its properties is a word OWL uses for something else

Suggested priority: low

Found while fixing #790, which is the same fault for `rdf:value` and the other words that have no use in OWL.

## What happens

An individual can have no address and still be described. When owlmake reads one from RDF/XML or Turtle and one of its properties is a word that OWL uses to build an ontology, such as `owl:Class` or `rdf:nil`, it leaves out everything said of the individual. With some words, such as `rdfs:domain`, only the one statement is lost. No message is given.

It also happens with `owl:topDataProperty` and `owl:topObjectProperty`. They relate any individual to any value, so using them is proper OWL.

## What should happen

ROBOT 1.9.11 keeps the statements: for the file below it writes these lines, which owlmake leaves out:

```
DataPropertyAssertion(owl:topDataProperty _:genid2147483648 "text")
AnnotationAssertion(dc:date _:genid2147483648 "2024")
```

## Who is affected

No published ontology is known to do this. Of 147 words tried on an unnamed individual, once with a text and once with an address as the value, 153 of the 294 files still come out different from ROBOT's.

## How to reproduce

Save this as `in.ttl`:

```
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix dc: <http://purl.org/dc/elements/1.1/> .
ex:o a owl:Ontology .
ex:A a owl:Class ; ex:note [ dc:date "2024" ; owl:topDataProperty "text" ] .
```

```bash
om convert -i in.ttl -o out.ofn
```

```bash
robot convert -i in.ttl -o out.ofn
```
