# `materialize --term` with a prefix nobody declared materializes nothing, where ROBOT materializes every property

Suggested priority: low

Found while fixing #931.

## What happens

`materialize --term nope:x`, where no prefix `nope` is known, asserts nothing and says nothing. ROBOT 1.9.11 leaves out the term it cannot read. With no term left it materializes every property, as it does without `--term`. A full address that is no property of the ontology asserts nothing in both tools.

## What should happen

Either what ROBOT does, or a message that the prefix is not known. Doing nothing without a word is the worst of the three.

## Who is affected

Repositories whose recipe names a property by a prefix that is not declared, also through a spelling mistake. Their ontology has fewer axioms than with ROBOT.

## How to reproduce

`edit.ofn`:

```
Prefix(:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/t.owl>
Declaration(ObjectProperty(:r))
SubClassOf(:A :B)
SubClassOf(:B ObjectSomeValuesFrom(:r :C))
SubClassOf(:A ObjectSomeValuesFrom(:r :D))
SubClassOf(:D :C)
EquivalentClasses(:E ObjectIntersectionOf(:A ObjectSomeValuesFrom(:r :D)))
)
```

```
om materialize -i edit.ofn --reasoner elk --term nope:x -o out.ofn
```

ROBOT writes six SubClassOf axioms, owlmake five.
