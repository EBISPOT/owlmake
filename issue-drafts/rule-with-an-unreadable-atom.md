# A SWRL rule with an atom that cannot be read is dropped without a message

Suggested priority: low

Found while fixing #802.

## What happens

Where a member of a rule's `swrl:body` or `swrl:head` is not an atom, owlmake leaves the whole rule out when it reads the file, prints nothing and ends with exit status 0.

## What should happen

ROBOT 1.9.11 stops with an error that names the member and writes no file: `Don't know how to translate SWRL Atom: http://example.org/nothing`.

## Who is affected

Anyone with a damaged rule in a file: a mistyped IRI, or an atom whose statements were lost in a merge. The rule is gone from what owlmake writes, and nothing says so.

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
  swrl:body [ a swrl:AtomList ; rdf:first ex:nothing ; rdf:rest () ] ;
  swrl:head [ a swrl:AtomList ;
    rdf:first [ a swrl:ClassAtom ; swrl:classPredicate ex:A ; swrl:argument1 <urn:x> ] ;
    rdf:rest () ] .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
