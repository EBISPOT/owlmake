# `reduce` with jfact keeps the statement that a class is below owl:Thing

Suggested priority: low

Found while fixing #930.

## What happens

`reduce --reasoner jfact` keeps `SubClassOf(P owl:Thing)`. ROBOT 1.9.11 removes it.

## What should happen

owlmake should remove it, as it does with elk, hermit, whelk and structural.

## Who is affected

Repositories that run `reduce` with jfact on an ontology that states such axioms. The result says the same thing in more lines.

## How to reproduce

`edit.ofn`:

```
Prefix(:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/t.owl>
SubClassOf(:P owl:Thing)
SubClassOf(:Q owl:Thing)
SubClassOf(:R :Q)
)
```

```
om reduce -i edit.ofn --reasoner jfact -o out.ofn
```

owlmake writes three axioms. ROBOT writes one, `SubClassOf(:R :Q)`.
