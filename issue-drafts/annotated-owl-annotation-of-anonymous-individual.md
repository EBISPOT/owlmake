# A comment on "owl:deprecated" of an anonymous individual is lost when RDF is read

Suggested priority: medium

## What happens

In an RDF file, an anonymous individual can be marked `owl:deprecated`, and an `owl:Axiom` block can put a comment on that mark. owlmake reads the mark and loses the comment, without a message.

The same holds for the other annotation properties OWL itself defines (`owl:versionInfo` and so on), and for a cardinality that annotates an anonymous individual, which is what the reader makes of a cardinality on an annotation property (#704).

## What should happen

ROBOT 1.9.11 keeps the comment:

```
AnnotationAssertion(Annotation(rdfs:comment "why") owl:deprecated _:genid2147483649 "true")
```

owlmake writes:

```
AnnotationAssertion(owl:deprecated _:genid2147483649 "true")
```

## Who is affected

Files that annotate an annotation of an anonymous individual under one of OWL's own properties. Found with a constructed file; no real ontology is known to hold one.

## How to reproduce

Convert this file with `om convert -i in.owl -o out.ofn`:

```xml
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
  <owl:Ontology rdf:about="http://ex.org/o"/>
  <rdf:Description rdf:nodeID="n1"><owl:deprecated>true</owl:deprecated></rdf:Description>
  <owl:Axiom>
    <owl:annotatedSource rdf:nodeID="n1"/>
    <owl:annotatedProperty rdf:resource="http://www.w3.org/2002/07/owl#deprecated"/>
    <owl:annotatedTarget>true</owl:annotatedTarget>
    <rdfs:comment>why</rdfs:comment>
  </owl:Axiom>
</rdf:RDF>
```

The likely place is `individual_annotation` in `src/io/mod.rs`, which makes these annotations one statement at a time and does not look for a block about them.
