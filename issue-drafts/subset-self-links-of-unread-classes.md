# `extract --method subset` relates a class to itself where ROBOT does not, when only an unreadable axiom names the class

Suggested priority: low

## What happens

A reflexive property relates every class to itself. ROBOT's subset method writes that link
only for a class that is named by an axiom its reasoner can read. owlmake writes it for a
class named by any axiom at all. The reasoner cannot read an "at least two" restriction or
the inverse of a property, so a class that is named only in one of those gets a link in
owlmake and none in ROBOT.

Over the ontology below, owlmake writes 6 such axioms that ROBOT 1.9.11 does not write.
The rest of the subclass axioms are the same.

## What should happen

The module holds the axioms ROBOT writes. `om ubergraph` needs the same rule and has it
(`held_classes` in `src/reason/whelk.rs`); the subset method uses `classes_in_axioms`.

## Who is affected

Only an ontology with a reflexive property. RO, PO and the base files of CL, Uberon, GO and
MONDO have none.

## How to reproduce

`tests/fixtures/relation-graph/reflexive.ofn`, with every class and object property in it
listed in `terms.txt`:

```
om extract -i reflexive.ofn --method subset -T terms.txt -o om.ofn
robot extract -i reflexive.ofn --method subset -T terms.txt -o robot.ofn
```

Only owlmake relates `counted`, `counter` and `inverse-filler` to themselves, each by
`overlaps` and by `near`.
