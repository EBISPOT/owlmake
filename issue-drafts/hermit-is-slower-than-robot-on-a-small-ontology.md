`om reason -r hermit` takes 8 seconds on an ontology of about 30 axioms, where ROBOT takes 3

## What happens

The ontology below was generated, with property chains, inverse properties and cardinalities. `om reason -i in.ofn -r hermit -o out.ofn` takes 7.8 to 8.2 seconds, in three runs. ROBOT 1.9.7 takes 3.0 to 3.4 seconds, the start of Java included. Both write the same bytes.

In a build that emulates ROBOT owlmake takes 3.5 to 4.0 seconds. There the property chains are written as classes before the reasoner reads them (#1262), which suggests that the time goes into the chains.

This is the only one of 1,744 generated ontologies known to be slower than with ROBOT, but only three of them were timed. The other two take owlmake 0.6 to 1.9 seconds and ROBOT 3.0 to 5.0.

```
Prefix(:=<http://x/c#>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://x/o.owl>
SubObjectPropertyOf(<http://purl.obolibrary.org/obo/BFO_0000038> <http://x/vtd>)
SubObjectPropertyOf(<http://purl.obolibrary.org/obo/BFO_0000040> <http://purl.obolibrary.org/obo/BFO_0000038>)
SubObjectPropertyOf(ObjectPropertyChain(<http://x/vtd> <http://purl.obolibrary.org/obo/BFO_0000038>) <http://x/vtd>)
SubObjectPropertyOf(ObjectPropertyChain(<http://purl.obolibrary.org/obo/BFO_0000055> <http://purl.obolibrary.org/obo/BFO_0000055>) <http://x/vtd>)
InverseObjectProperties(<http://purl.obolibrary.org/obo/BFO_0000040> <http://purl.obolibrary.org/obo/BFO_0000055>)
SubClassOf(:A ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000040> :D))
SubClassOf(:B ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000038> :E))
SubClassOf(:C ObjectSomeValuesFrom(<http://x/vtd> :L))
SubClassOf(:D ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000055> :L))
SubClassOf(:E ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000038> :G))
SubClassOf(:F ObjectSomeValuesFrom(<http://x/iu> :L))
SubClassOf(:G ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000038> :L))
SubClassOf(:H ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000055> :J))
SubClassOf(:I ObjectSomeValuesFrom(<http://x/vtd> :J))
SubClassOf(:I ObjectSomeValuesFrom(<http://x/iu> :K))
SubClassOf(:J ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000038> :L))
SubClassOf(:J ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000040> :K))
SubClassOf(:K ObjectSomeValuesFrom(<http://x/iu> :L))
EquivalentClasses(:Def0 ObjectIntersectionOf(:A ObjectSomeValuesFrom(<http://x/vtd> :B)))
EquivalentClasses(:Def1 ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000055> :G))
EquivalentClasses(:Def2 ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000055> :J))
EquivalentClasses(:Def3 ObjectSomeValuesFrom(<http://x/vtd> :I))
EquivalentClasses(:Def4 ObjectSomeValuesFrom(<http://x/iu> :G))
EquivalentClasses(:Def5 ObjectSomeValuesFrom(<http://x/iu> :E))
SubClassOf(ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000055> ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000038> :D)) :Def6)
ObjectPropertyDomain(<http://purl.obolibrary.org/obo/BFO_0000038> :Dom)
ObjectPropertyRange(<http://purl.obolibrary.org/obo/BFO_0000040> :Ran)
DisjointClasses(:D ObjectMaxCardinality(1 <http://purl.obolibrary.org/obo/BFO_0000040> :J))
DisjointUnion(:X1 :I ObjectAllValuesFrom(<http://purl.obolibrary.org/obo/BFO_0000038> ObjectMinCardinality(1 <http://purl.obolibrary.org/obo/BFO_0000038> :Def6)))
SubClassOf(ObjectAllValuesFrom(<http://x/iu> ObjectMaxCardinality(0 <http://purl.obolibrary.org/obo/BFO_0000055> :H)) :X2)
SubClassOf(ObjectComplementOf(ObjectIntersectionOf(:J :J)) :X3)
)
```

## What should happen

owlmake answers as fast as ROBOT.

## Who is affected

Nobody is known. EFO's `hermit_check`, over a large ontology with chains, took owlmake 8:16 and make 18:55 on 30 December, with other work on the machine both times.

Suggested priority: low

Compared with: ROBOT 1.9.7, `reason -r hermit`. owlmake was built with `cargo build --profile fast`, and each run had the machine to itself.
