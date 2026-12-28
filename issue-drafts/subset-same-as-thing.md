# `extract --method subset` puts a class that is only declared below a class that is the same as `owl:Thing`

Suggested priority: low

Found while fixing #965.

## What happens

If an ontology states that `a` is the same as `owl:Thing`, or that `owl:Thing` is below
`a`, every class is below `a`. owlmake writes that for a class that is declared and that no
axiom names. ROBOT 1.9.11 writes nothing for such a class.

It can also write a link to `a` that ROBOT leaves out. Of the modules of 3,600 small random
ontologies, 59 still differ from ROBOT's, and 39 of those are of ontologies that say this.

#715 is about the same thing in `om ubergraph`.

## What should happen

The module should have what ROBOT writes. It is best decided together with #715.

## Who is affected

Probably nobody today: an ontology seldom says this.

## How to reproduce

`thing.ofn`:

```
Prefix(:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/o>
Declaration(Class(:a))
Declaration(Class(:unused))
EquivalentClasses(:a owl:Thing)
)
```

```
printf 'http://example.org/a\nhttp://example.org/unused\n' > t.txt
om extract -i thing.ofn --method subset -T t.txt -o m.ofn
```

owlmake writes `SubClassOf(:unused :a)`. ROBOT does not.
