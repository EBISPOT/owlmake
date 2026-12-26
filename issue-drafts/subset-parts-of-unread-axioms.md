# `extract --method subset` adds subclass axioms ROBOT does not, from axioms with an "at least" or "exactly" restriction

Suggested priority: medium

## What happens

ROBOT's reasoner for the subset method cannot read an "at least two" or "exactly two"
restriction, or the inverse of a property. It ignores an axiom that has one, all of it.
owlmake uses the parts of the axiom it can read. So where a pair is defined as "a group
with at least two members", owlmake adds `SubClassOf(pair group)` and ROBOT adds nothing.

Over `pco-base.owl` with all 107 of its classes and properties as terms, against ROBOT
1.9.11: owlmake writes 103 subclass and equivalence axioms and ROBOT 101. The two extra
ones are `PCO:0000000 SubClassOf BFO:0000027` and `PCO:0001000 SubClassOf PCO:0000000`.
Before #712 (dev at 966bee2) the two files had the same 101.

There is also a small gap the other way. Where a set of three equivalent classes has such a
restriction as one member, ROBOT writes the other two as subclasses of each other and
owlmake does not (`crowd` and `throng` in the second example).

## What should happen

The module holds the axioms ROBOT writes. `om ubergraph` had the same problem while #713
was being fixed. It leaves such axioms out with `axioms_read` in `src/reason/whelk.rs`,
which `extract` could call for the same classification.

## Who is affected

Anyone who makes a subset module from an ontology that uses "at least" or "exactly". Of the
published files looked at, PCO, ENVO, OBI, IAO and Uberon have such axioms.

## How to reproduce

`pair.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/pair.owl>
Declaration(Class(:pair))
Declaration(Class(:group))
Declaration(Class(:cell))
Declaration(ObjectProperty(:has_member))
SubClassOf(:pair ObjectIntersectionOf(:group ObjectMinCardinality(2 :has_member :cell)))
)
```

`terms.txt`:

```
http://example.org/pair
http://example.org/group
http://example.org/cell
http://example.org/has_member
```

```
om extract -i pair.ofn --method subset -T terms.txt -o om.ofn
robot extract -i pair.ofn --method subset -T terms.txt -o robot.ofn
```

Only owlmake writes `SubClassOf(pair group)`.

For the second example, use `tests/fixtures/relation-graph/unions.ofn` with all its classes
and object properties as terms.
