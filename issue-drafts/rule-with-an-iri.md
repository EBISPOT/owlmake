# A SWRL rule that has an IRI of its own is dropped without a message

Suggested priority: low

Found while fixing #802.

## What happens

In RDF a SWRL rule is usually a node without a name. Where the rule is given an IRI (`ex:r a swrl:Imp ; …`), owlmake leaves it out when it reads the file, with everything the file says of it, and prints nothing.

## What should happen

ROBOT 1.9.11 does not read such a rule well either, but it leaves a trace of it. It writes a rule with nothing on either side, `DLSafeRule(Body()Head())`, and keeps the parts as annotations: `AnnotationAssertion(swrl:body ex:r _:genid2147483649)`, the same for `swrl:head`, and `swrl:classPredicate` and `swrl:argument1` on the nodes of the atoms. It also declares those four as annotation properties. owlmake should write the same.

## Who is affected

Anyone whose ontology names its rules. ROBOT writes a rule without a name, so a file it wrote is not affected.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix swrl: <http://www.w3.org/2003/11/swrl#> .
ex:o a owl:Ontology .
ex:A a owl:Class .
ex:B a owl:Class .
<urn:x> a swrl:Variable .
ex:r a swrl:Imp ;
  swrl:body [ a swrl:AtomList ;
    rdf:first [ a swrl:ClassAtom ; swrl:classPredicate ex:A ; swrl:argument1 <urn:x> ] ;
    rdf:rest () ] ;
  swrl:head [ a swrl:AtomList ;
    rdf:first [ a swrl:ClassAtom ; swrl:classPredicate ex:B ; swrl:argument1 <urn:x> ] ;
    rdf:rest () ] .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```

owlmake's file has the two class declarations and nothing else.
