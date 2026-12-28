# `measure` can name another class as the most used one when a class expression repeats an operand

Suggested priority: low

Found while fixing #966.

## What happens

Where two classes are used equally often, `most_freq_concept` gives one of them. If an
axiom has a union that names the same class twice or three times, owlmake may give the
other one of the two than ROBOT 1.9.11 does. In 102 small random ontologies this was so
in one.

## What should happen

owlmake should give the class ROBOT gives. The order the classes are counted in seems to
come from the axioms' hash codes, and owlmake's code for an axiom with a repeated operand
seems to differ. That is a guess from the one case, and was not checked further.

## Who is affected

Almost nobody: it takes a tie, and a repeated operand in the source file.

## How to reproduce

`dup.ofn`:

```
Ontology(<http://example.org/m.owl>
SubClassOf(<http://example.org/xy=1&z=2> <http://example.org/x>)
SubClassOf(<http://example.org//y=1&z=2> ObjectIntersectionOf(ObjectUnionOf(<http://example.org/x?y=1&z=2> <http://example.org/x> <http://example.org/xy=1&z=2>) ObjectUnionOf(<http://example.org//y=1&z=2> <http://example.org//y=1&z=2> <http://example.org//y=1&z=2>) ObjectUnionOf(<http://example.org/x?y=1&z=2> <http://example.org/x> <http://example.org/x>)))
)
```

```
om measure -i dup.ofn --metrics all -o m.tsv
grep most_freq m.tsv
```

ROBOT gives `http://example.org/x`, owlmake gives `http://example.org//y=1&z=2`.
