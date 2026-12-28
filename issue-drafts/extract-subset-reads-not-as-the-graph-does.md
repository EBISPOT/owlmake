# `extract --method subset` differs from ROBOT in two ways when an ontology uses "not"

Suggested priority: low

Found while fixing #778 and #780.

## What happens

`om ubergraph` and `om extract --method subset` find what follows from an ontology in the
same way. The programs they stand in for do not: `relation-graph`, as Ubergraph runs it, is
told to leave impossible classes alone (`--disable-owl-nothing true`), and ROBOT's subset
method is not. So the graph is right and the module differs from ROBOT 1.9.11:

- A shore is next to a river or next to a lake, both are water bodies, and a desert is
  stated to be "not next to a water body". ROBOT writes that a shore is next to a water
  body, because the "not" asks about it. owlmake does not write it.
- A ghost is stated to be "not a ghost", so none can exist, and a poltergeist is "noisy and
  a ghost". owlmake adds that a poltergeist is a ghost. ROBOT does not.

Over 900 small random ontologies with a question inside an "only" restriction, 45 modules
differ from ROBOT's, and those looked at do so in the first way. Over 600 with other
expressions in them, 33 differ, all in the second way.

## What should happen

The module holds the axioms ROBOT writes, and `om ubergraph` stays as it is.

## Who is affected

The first way needs a class stated to be "one restriction or another" and a "not" about the
restriction to a wider class. The second needs a class that contradicts itself, which a
release build refuses.

## How to reproduce

`shore.ofn`, with every class and `next_to` in it listed by IRI in `shore.txt`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/shore.owl>
Declaration(Class(:river))
Declaration(Class(:lake))
Declaration(Class(:water-body))
Declaration(Class(:shore))
Declaration(Class(:desert))
Declaration(ObjectProperty(:next_to))
SubClassOf(:river :water-body)
SubClassOf(:lake :water-body)
SubClassOf(:shore ObjectUnionOf(ObjectSomeValuesFrom(:next_to :river) ObjectSomeValuesFrom(:next_to :lake)))
SubClassOf(:desert ObjectComplementOf(ObjectSomeValuesFrom(:next_to :water-body)))
)
```

`ghost.ofn`, with its three classes listed in `ghost.txt`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/ghost.owl>
Declaration(Class(:ghost))
Declaration(Class(:poltergeist))
Declaration(Class(:noisy))
SubClassOf(:ghost ObjectComplementOf(:ghost))
SubClassOf(:poltergeist ObjectIntersectionOf(:noisy :ghost))
)
```

```
om extract -i shore.ofn --method subset --term-file shore.txt -o shore.om.ofn
om extract -i ghost.ofn --method subset --term-file ghost.txt -o ghost.om.ofn
grep SubClassOf shore.om.ofn ghost.om.ofn
```

and the same with `robot` in place of `om`.
