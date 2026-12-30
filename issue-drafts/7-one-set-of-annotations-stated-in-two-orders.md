# Two axioms with the same annotations in different orders are both written in the first one's order

Suggested priority: low.

## What happens

Two annotations of an axiom can differ only in what they are annotated with. owlmake writes them in the order of the document. It keeps one order for each set of such annotations, so where two axioms have exactly the same set and state it in two orders, both are written in the order of the first.

## What should happen

Each axiom in its own order, as ROBOT writes it. For that the order would have to be kept with the axiom and not with the set.

## Who is affected

Nobody known. It takes two axioms that share a whole set of annotated annotations and state it differently.

## Compared with

ROBOT 1.9.11, on one document made for it.
