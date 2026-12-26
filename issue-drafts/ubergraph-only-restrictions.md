# `om ubergraph` leaves out subclass links that follow from an `only` restriction

Suggested priority: medium

## What happens

`relation-graph` treats an `only` restriction as a class of its own. Two classes that are
stated with the same `only` restriction are both below that class, so it can tell that one
is a subclass of the other. `om ubergraph` reads nothing from such a restriction, so it
leaves the link out, and every link that follows from it.

Over published base files, against `relation-graph` 2.3.4 with the options Ubergraph's
build uses, counted after the fix of #713:

- `eco-base.owl`: 18 of 22,878 links are missing.
- `obi-base.owl`: 97 of 69,308 are missing.
- `envo-base.owl`: 1 of 74,670 is missing.

In a trial that gave the reasoner each axiom as `relation-graph` reads it (`as_read` in
`src/reason/whelk.rs`), and dropped the classes that stand for restrictions from the
result, no link was missing in any of the three. The place for it is `axioms_read` in the
same file, which `om ubergraph` already calls.

## What should happen

The graph holds the links `relation-graph` writes for the same ontology.

## Who is affected

Anyone who builds a graph from an ontology that uses `only` in its definitions. ECO, OBI
and ENVO do, and all three are part of Ubergraph. The information content of these classes
is off for the same reason.

## How to reproduce

`only.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/only.owl>
Declaration(Class(:meal))
Declaration(Class(:plant))
Declaration(Class(:vegan-meal))
Declaration(Class(:salad))
Declaration(ObjectProperty(:has_part))
EquivalentClasses(:vegan-meal ObjectIntersectionOf(:meal ObjectAllValuesFrom(:has_part :plant)))
SubClassOf(:salad ObjectIntersectionOf(:meal ObjectAllValuesFrom(:has_part :plant)))
)
```

```
om ubergraph --offline -i only.ofn -o out
grep salad out/properties-redundant.nt
```

In the ODK image:

```
robot convert -i only.ofn -o only.ttl
relation-graph --ontology-file only.ttl --output-subclasses true --disable-owl-nothing true --output-file only.nt
grep salad only.nt
```

`relation-graph` also writes `salad rdfs:subClassOf vegan-meal`.
