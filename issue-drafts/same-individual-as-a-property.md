# An individual that is also a property is followed by a second block of the individual it is the same as

Suggested priority: low

Found while fixing #757.

## What happens

Where one name is used for an individual and for a property, and the individual is stated to be the same as another one, owlmake writes the block of that other individual twice in RDF/XML and in Turtle: once after the property's block and once where the individuals are. The extra block says only that it is an individual, so the meaning is the same.

In Turtle one more line differs. In the individual's block ROBOT writes `rdf:type owl:ObjectProperty` after the other statements, and owlmake with the first types.

## What should happen

ROBOT 1.9.11 writes the other individual's block once, among the individuals.

## Who is affected

Only an ontology that uses one name for a property and an individual, and states that the individual is the same as another.

## How to reproduce

Save this as `in.ofn`:

```
Prefix(ex:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/o>
SameIndividual(ex:p ex:q)
ObjectPropertyAssertion(ex:p ex:p ex:y)
)
```

```
om convert -i in.ofn -o out.owl
robot convert -i in.ofn -o out.owl
```

owlmake's file has an extra `<owl:NamedIndividual rdf:about="http://example.org/q"/>` under "Object Properties". Write to `out.ttl` for the Turtle case.

The likely place is `root_blocks` in `src/io/owlrdf.rs`: it keeps the blocks that follow an entity by the entity's name alone, not by its name and kind.
