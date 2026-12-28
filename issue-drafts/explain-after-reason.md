# `explain` after `reason` in one chain credits axioms to the wrong ontologies

Suggested priority: low

Found while fixing #847.

## What happens

1. `reason` asserts in the ontology some axioms that an import states too. `explain` then lists the ontology alone for them.
2. After `reason --create-new-ontology true`, `explain` still explains by the axioms of the imports.

## What should happen

1. ROBOT lists every ontology that states the axiom.
2. ROBOT no longer finds the imports and writes `No explanations found.`

## Who is affected

Someone who runs `reason` and `explain --mode unsatisfiability` in one command, on an ontology with imports. The explanations themselves are right in the first case.

## How to reproduce

`edit.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/edit.owl>
    Import(<http://example.org/part.owl>)
    Declaration(Class(:A))
    SubClassOf(:A :X)
    )

`part.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/part.owl>
    Declaration(Class(:X))
    Declaration(Class(:Y))
    Declaration(Class(:Z))
    Declaration(Class(:D))
    Declaration(Class(:E))
    SubClassOf(:X :Y)
    SubClassOf(:X :Z)
    SubClassOf(:Y :D)
    SubClassOf(:Z :E)
    DisjointClasses(:D :E)
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/part.owl" uri="part.ofn"/>
    </catalog>

Then:

    om reason -i edit.ofn --reasoner structural explain --reasoner hermit --mode unsatisfiability --unsatisfiable root --explanation 1.md
    om reason -i edit.ofn --reasoner structural --create-new-ontology true explain --reasoner hermit --mode unsatisfiability --unsatisfiable root --explanation 2.md

ROBOT 1.9.11 differs in these places:

- `1.md`: four axioms name both ontologies, `[part.owl,edit.owl]`, where owlmake writes `[edit.owl]`.
- `2.md`: `No explanations found.` and nothing else.
