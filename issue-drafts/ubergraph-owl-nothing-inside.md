# `om ubergraph` leaves out links of a class that is defined with `owl:Nothing`

Suggested priority: low

Found while fixing #780.

## What happens

An ontology can say outright that something can't exist, by naming `owl:Nothing` in an
expression. `relation-graph` still writes the links that follow from the rest of the
expression, and `om ubergraph` leaves some out:

- `a` is the same as "`d` and nothing": `relation-graph` writes that `a` is under `d`.
  `om ubergraph` does not. It reads "`d` and nothing" as nothing and forgets the `d`.
- `a` has a link `p` to nothing: `relation-graph` writes that `a` has a link `p` to every
  class an axiom names, since nothing is under each of them. `om ubergraph` writes none.

Of 300 small random ontologies with "not" and `owl:Nothing` in them, 285 give the same graph
as `relation-graph` 2.3.4 and 15 do not.

## What should happen

The graph holds the same links `relation-graph` writes.

## Who is affected

An ontology that uses `owl:Nothing` inside an "and" or as what a restriction leads to. That
is rare: a class is usually declared impossible with a disjointness, which gives the same
graph in both programs.

## How to reproduce

`nothing.ofn`:

```
Prefix(:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/nothing.owl>
Declaration(Class(:a))
Declaration(Class(:b))
Declaration(Class(:c))
Declaration(Class(:d))
Declaration(ObjectProperty(:p))
SubClassOf(:b :c)
EquivalentClasses(:a ObjectIntersectionOf(:d owl:Nothing))
)
```

```
om ubergraph --offline -i nothing.ofn -o out
grep 'org/a>' out/properties-redundant.nt
```

In the ODK image:

```
robot convert -i nothing.ofn -o nothing.ttl
relation-graph --ontology-file nothing.ttl --output-subclasses true --disable-owl-nothing true --output-file nothing.nt
grep 'org/a>' nothing.nt
```

Only `relation-graph` writes `a subClassOf d`. For the other case, put
`SubClassOf(:a ObjectSomeValuesFrom(:p owl:Nothing))` in place of the last axiom: only
`relation-graph` writes `a p a`, `a p b` and `a p c`.
