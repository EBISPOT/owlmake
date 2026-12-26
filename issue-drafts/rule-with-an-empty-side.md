# A rule with nothing on one side is dropped without a message

Suggested priority: low

Found while fixing #758.

## What happens

A SWRL rule in RDF may have an empty list of conditions (`swrl:body`), which says that its conclusion always holds, or an empty conclusion (`swrl:head`), which says that its conditions never hold together. owlmake leaves out both when it reads RDF, and prints nothing.

## What should happen

ROBOT 1.9.11 keeps them. For the file below it writes `DLSafeRule(Body()Head(ClassAtom(ex:A Variable(<urn:x>))))`.

## Who is affected

Anyone whose rules state a constraint this way. A rule with something on both sides is read as ROBOT reads it.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix swrl: <http://www.w3.org/2003/11/swrl#> .
ex:o a owl:Ontology .
ex:A a owl:Class .
<urn:x> a swrl:Variable .
[] a swrl:Imp ;
  swrl:body () ;
  swrl:head [ a swrl:AtomList ;
    rdf:first [ a swrl:ClassAtom ; swrl:classPredicate ex:A ; swrl:argument1 <urn:x> ] ;
    rdf:rest () ] .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```

With `swrl:body` and `swrl:head` exchanged, ROBOT writes `DLSafeRule(Body(ClassAtom(ex:A Variable(<urn:x>)))Head())`, and owlmake nothing.
