# With the structural reasoner, `reduce`, `materialize` and MIREOT extraction differ from ROBOT where owl:Thing or owl:Nothing equals a class

Suggested priority: low

Found while fixing #847.

## What happens

The ontology states that `owl:Thing` is below a class that is below `owl:Thing`, or the same with `owl:Nothing`.

1. `reduce --reasoner structural` removes an axiom ROBOT keeps.
2. `extract --method MIREOT` does not declare `owl:Thing`.
3. `materialize --reasoner structural` writes a file where a class equals `owl:Nothing`.

## What should happen

1. ROBOT keeps the axiom.
2. ROBOT declares `owl:Thing`.
3. ROBOT stops: the ontology is not coherent.

## Who is affected

Hardly anyone. These statements are normally mistakes.

## How to reproduce

`top.ofn`:

    Prefix(:=<http://example.org/>)
    Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
    Ontology(<http://example.org/top.owl>
    SubClassOf(:P :Q)
    SubClassOf(:P :W)
    SubClassOf(:Q :Q)
    SubClassOf(:W owl:Thing)
    SubClassOf(owl:Thing :W)
    )

`bottom.ofn`:

    Prefix(:=<http://example.org/>)
    Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
    Ontology(<http://example.org/bottom.owl>
    SubClassOf(:X owl:Nothing)
    SubClassOf(owl:Nothing :X)
    SubClassOf(:X :Q)
    )

Then:

    om reduce -i top.ofn --reasoner structural -o 1.ofn
    om extract -i top.ofn --method MIREOT --lower-term http://example.org/P -o 2.ofn
    om materialize -i bottom.ofn --reasoner structural -o 3.ofn

ROBOT 1.9.11 differs in these places:

- `1.ofn`: has `SubClassOf(P W)`, which owlmake leaves out.
- `2.ofn`: has `Declaration(Class(owl:Thing))`.
- `3.ofn`: is not written.
