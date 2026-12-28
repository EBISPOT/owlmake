# `explain` finds no reason for a statement about a class that can have no members

Suggested priority: low

Found while fixing #927.

## What happens

Where C is stated to be below owl:Nothing, C is below every class. Asked why C is below D, `explain` with ELK writes `No explanations found.` The same happens with whelk, structural and emr.

## What should happen

ROBOT 1.9.11 with ELK gives the axiom that puts C below owl:Nothing. owlmake does so with hermit and jfact.

## Who is affected

People who ask `explain --axiom` about a class that is unsatisfiable. The report says that nothing explains the statement, which is wrong.

## How to reproduce

`edit.ofn`:

```
Prefix(:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/t.owl>
Declaration(Class(:D))
SubClassOf(:C owl:Nothing)
)
```

```
om explain -i edit.ofn --reasoner elk --axiom "http://example.org/C SubClassOf http://example.org/D" --explanation out.md
```
