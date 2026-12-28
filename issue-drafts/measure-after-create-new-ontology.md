# `measure` counts axioms of former imports after `reason --create-new-ontology true`

Suggested priority: low

Found while fixing #970.

## What happens

After `reason --create-new-ontology true` the ontology imports nothing. `measure --metrics extended` then gives a `logical_axiom_count_incl` that counts the logical axioms the former imports state and the new ontology does not. ROBOT 1.9.11 counts those of the new ontology alone. It is the same by hand and in a build. Every other metric agrees.

## What should happen

`logical_axiom_count_incl` is the number of logical axioms of the new ontology, since it has no imports.

## Who is affected

Repositories that measure an ontology in the same command as such a `reason`, where an import states more than subclass axioms between named classes. One number is too high.

## How to reproduce

`edit.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/edit.owl>
Import(<http://example.org/part.owl>)
Declaration(Class(:A))
SubClassOf(:A :M)
SubClassOf(:A :N)
)
```

`part.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/part.owl>
Declaration(Class(:M))
Declaration(Class(:N))
Declaration(Class(:P))
Declaration(Class(:Q))
SubClassOf(:M :P)
SubClassOf(:P :Q)
Declaration(NamedIndividual(:i))
ClassAssertion(:P :i)
)
```

`catalog-v001.xml`:

```
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
<uri name="http://example.org/part.owl" uri="part.ofn"/>
</catalog>
```

```
om reason -i edit.ofn --reasoner ELK --create-new-ontology true measure --metrics extended -o m.tsv
```

`logical_axiom_count_incl` is 7 in owlmake and 6 in ROBOT 1.9.11.
