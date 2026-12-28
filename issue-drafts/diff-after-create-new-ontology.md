# By hand, `diff` after `reason --create-new-ontology true` lists what the former imports state

Suggested priority: low

Found while fixing #970.

## What happens

`diff` after `reason --create-new-ontology true` in one command compares the new ontology together with everything its former imports state. The report lists the declarations and axioms of the imports as axioms of the left ontology. As a step of a build the same command gives the right report.

## What should happen

The report lists what the new ontology holds itself, as in a build and in ROBOT 1.9.11.

## Who is affected

Anyone who runs that chain by hand or in a script on an ontology with imports. Builds are not affected.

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
om reason -i edit.ofn --reasoner ELK --create-new-ontology true diff --right edit.ofn -o d.txt
```

The report starts `10 axioms in left ontology but not in right ontology:`. ROBOT 1.9.11 has 4.
