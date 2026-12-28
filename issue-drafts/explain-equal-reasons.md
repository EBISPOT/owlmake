# Where two explanations are equally short, `explain` can give another one than ROBOT

Suggested priority: low

Found while fixing #861.

## What happens

If C0 is under C2 by way of C1 and just as well by way of D, `explain` gives the way through D. ROBOT 1.9.11 gives the way through C1, the same in two runs. Both are right.

## What should happen

Where ROBOT always makes the same choice, owlmake should make it too, so that a report kept in a repository does not change. It is not known yet what decides ROBOT's choice.

## Who is affected

People who compare the reports of `explain` from both tools. Of 8 small ontologies, the one with two equal explanations differs. The reports for the other 7 are the same.

## How to reproduce

`two.ofn`:

```
Prefix(ex:=<http://example.org/>)
Ontology(
Declaration(Class(ex:C0))
Declaration(Class(ex:C1))
Declaration(Class(ex:C2))
Declaration(Class(ex:D))
SubClassOf(ex:C0 ex:C1)
SubClassOf(ex:C0 ex:D)
SubClassOf(ex:D ex:C2)
SubClassOf(ex:C1 ex:C2)
)
```

```
om --prefix "ex: http://example.org/" explain -i two.ofn --reasoner ELK --axiom "ex:C0 SubClassOf ex:C2" --explanation out.md
```
