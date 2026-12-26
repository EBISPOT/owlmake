# `om ubergraph` leaves out a link from "A or B" that only an `only` restriction asks about

Suggested priority: low

Found while fixing #743.

## What happens

Take a class that is stated to be "next to a river or next to a lake", where rivers and
lakes are both water bodies. `relation-graph` says that the class is next to a water body
where the ontology asks what is next to a water body, for example in a definition.
`om ubergraph` does the same, except where the question stands inside an `only`
restriction: a class defined as "stops only at what is next to a water body". There it
leaves the link out.

"At most one" restrictions are likely to do the same, as they are read the same way. That
was not tried.

An `only` restriction is read as a class of its own (`read_expression` in
`src/reason/whelk.rs`), and what stands inside it is not seen by the rule that decides
which restrictions a union is followed to (`recognize_what_is_asked` in
`src/reason/el.rs`). `extract --method subset` uses the same classification.

## What should happen

The graph holds the same links `relation-graph` writes for the same ontology.

## Who is affected

An ontology that states a class to be below a union of restrictions, and defines another
by an `only` restriction whose inside is such a restriction to a wider class. None of the
38 published ontologies compared for #743 is one: their graphs are the same as
`relation-graph` 2.3.4 writes.

## How to reproduce

`only-asks.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/only-asks.owl>
Declaration(Class(:river))
Declaration(Class(:lake))
Declaration(Class(:water-body))
Declaration(Class(:shore))
Declaration(Class(:coastal-walk))
Declaration(ObjectProperty(:next_to))
Declaration(ObjectProperty(:stops_at))
SubClassOf(:river :water-body)
SubClassOf(:lake :water-body)
SubClassOf(:shore ObjectUnionOf(ObjectSomeValuesFrom(:next_to :river) ObjectSomeValuesFrom(:next_to :lake)))
EquivalentClasses(:coastal-walk ObjectAllValuesFrom(:stops_at ObjectSomeValuesFrom(:next_to :water-body)))
)
```

```
om ubergraph --offline -i only-asks.ofn -o out
grep shore out/properties-redundant.nt
```

In the ODK image:

```
robot convert -i only-asks.ofn -o only-asks.ttl
relation-graph --ontology-file only-asks.ttl --output-subclasses true --disable-owl-nothing true --output-file only-asks.nt
grep shore only-asks.nt
```

Only `relation-graph` writes `shore next_to water-body`.
