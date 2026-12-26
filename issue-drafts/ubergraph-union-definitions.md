# `om ubergraph` leaves out what follows from a class defined as "A or B"

Suggested priority: medium

## What happens

When a class is defined as a union, `om ubergraph` leaves out the links that follow from
all the members of the union. If a limb is an arm or a leg, and arms and legs are both
part of a body, the graph does not say that a limb is part of a body. If arms and legs are
both appendages, it does not say that a limb is an appendage.

The `relation-graph` program (2.3.4, in the ODK image) writes those links. Over the
published base files, with the same options Ubergraph's build uses:

- `cl-base.owl`: 5 of 137,014 links are missing.
- `uberon-base.owl`: 293 of 1,071,279 are missing. 25 of them are subclass links and 4 are
  links of a class to itself, such as UBERON:0001377 part of itself.

Nothing extra is written.

The reasoner already has a rule for unions, which it applies when it is asked to
(`eliminate_unions`), and `om ubergraph` does not ask. Switching it on is half of the fix.
In a trial, the missing links went from 5 to 1 for `cl-base.owl` and from 293 to 71 for
`uberon-base.owl`. In the example below the rule finds that a limb is an appendage, and
still not that a limb is part of a body: it finds classes that all the members are under,
and not links that all of them have. The one left in `cl-base.owl` is of that kind, and in
`uberon-base.owl` 61 of the 71 start at a class defined as a union. The other 10 have not
been looked into.

## What should happen

The graph holds the same links `relation-graph` writes for the same ontology.

## Who is affected

Anyone who builds a graph with `om ubergraph` from an ontology that defines classes as
unions. CL and Uberon do. `om information-content --relations` is computed from the same
graph.

Issue #697 is the same gap in `extract --method subset`.

## How to reproduce

`union.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/union.owl>
Declaration(Class(:limb))
Declaration(Class(:arm))
Declaration(Class(:leg))
Declaration(Class(:body))
Declaration(Class(:appendage))
Declaration(ObjectProperty(:part_of))
EquivalentClasses(:limb ObjectUnionOf(:arm :leg))
SubClassOf(:arm :appendage)
SubClassOf(:leg :appendage)
SubClassOf(:arm ObjectSomeValuesFrom(:part_of :body))
SubClassOf(:leg ObjectSomeValuesFrom(:part_of :body))
)
```

```
om ubergraph --offline -i union.ofn -o out
grep limb out/properties-redundant.nt
```

In the ODK image:

```
robot convert -i union.ofn -o union.ttl
relation-graph --ontology-file union.ttl --output-subclasses true --disable-owl-nothing true --output-file union.nt
grep limb union.nt
```

`relation-graph` also writes `limb part_of body` and `limb rdfs:subClassOf appendage`.
