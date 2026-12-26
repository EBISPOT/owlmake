# `reason --reasoner structural` differs from ROBOT in two rare cases

Suggested priority: low

Found while fixing #813.

## What happens

1. With `--include-indirect true`, owlmake asserts the indirect superclasses and then removes them again as redundant. ROBOT keeps them.
2. After `reason --create-new-ontology true` and a `remove`, a class whose only superclass was removed is put under `owl:Thing`. ROBOT asserts nothing of it.

## What should happen

The file ROBOT writes in each case.

## Who is affected

Only someone who names the structural reasoner, which is not the default and which no standard build uses.

## How to reproduce

`three.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/three.owl>
    Declaration(Class(:P))
    Declaration(Class(:Q))
    Declaration(Class(:V))
    SubClassOf(:P :Q)
    SubClassOf(:Q :V)
    )

`edit.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/edit.owl>
    Import(<http://example.org/part.owl>)
    Declaration(Class(:A))
    SubClassOf(:A :C)
    )

`part.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/part.owl>
    Declaration(Class(:C))
    Declaration(Class(:C2))
    Declaration(Class(:D))
    EquivalentClasses(:C :C2)
    SubClassOf(:C :D)
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/part.owl" uri="part.ofn"/>
    </catalog>

Then:

    om reason -i three.ofn --reasoner structural --include-indirect true -o 1.ofn
    om reason -i edit.ofn --create-new-ontology true remove --term http://example.org/D reason --reasoner structural -o 2.ofn

ROBOT 1.9.11 differs in these places:

- `1.ofn`: `SubClassOf(<http://example.org/P> <http://example.org/V>)`, which owlmake leaves out.
- `2.ofn`: no `SubClassOf(<http://example.org/C> owl:Thing)` and none of `C2`, which owlmake writes.
