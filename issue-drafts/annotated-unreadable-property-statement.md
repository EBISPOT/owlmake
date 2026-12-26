# ROBOT deletes an unrelated axiom when an annotated statement between two annotation properties cannot be read; owlmake keeps it

Suggested priority: low

## What happens

No axiom says that two annotation properties are equivalent or disjoint, so both tools leave such a statement out (#704). If the statement also carries an annotation, in an `owl:Axiom` block, ROBOT 1.9.11 does more:

- It deletes the axiom it had read just before, whatever that was. In the example below, the label of class `A` is gone from the output.
- For `owl:propertyDisjointWith`, it also moves the annotation to the next axiom it reads: in a file that goes on to say that `r` and `s` are equivalent object properties, that axiom gets the comment.

owlmake leaves out the statement and its annotation, and nothing else.

## What should happen

This is the owner's decision. ROBOT loses content here that has nothing to do with the statement. Following it would mean deleting a correct axiom on purpose; not following it leaves a difference between the two outputs.

## Who is affected

Files with an annotated `owl:equivalentProperty` or `owl:propertyDisjointWith` between two annotation properties. None is known.

## How to reproduce

Convert this file to functional syntax with both tools:

```xml
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
  <owl:Ontology rdf:about="http://ex.org/o"/>
  <owl:AnnotationProperty rdf:about="http://ex.org/#p">
    <owl:equivalentProperty rdf:resource="http://ex.org/#q"/>
  </owl:AnnotationProperty>
  <owl:AnnotationProperty rdf:about="http://ex.org/#q"/>
  <owl:Class rdf:about="http://ex.org/#A"><rdfs:label>a</rdfs:label></owl:Class>
  <owl:Class rdf:about="http://ex.org/#B"><rdfs:label>b</rdfs:label></owl:Class>
  <owl:Axiom>
    <owl:annotatedSource rdf:resource="http://ex.org/#p"/>
    <owl:annotatedProperty rdf:resource="http://www.w3.org/2002/07/owl#equivalentProperty"/>
    <owl:annotatedTarget rdf:resource="http://ex.org/#q"/>
    <rdfs:comment>why</rdfs:comment>
  </owl:Axiom>
</rdf:RDF>
```

ROBOT's output has the label of `B` and not that of `A`. owlmake's has both.
