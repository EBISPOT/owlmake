# `om ubergraph` writes some links from "A or B" that `relation-graph` does not

Suggested priority: low

## What happens

Take a class that is stated to be "next to a river or next to a lake", where rivers and
lakes are both water bodies. `relation-graph` says that the class is next to a water body
only when "next to a water body" is itself part of a definition, or of an "or", somewhere
in the ontology. `om ubergraph` says it as well when that expression only stands inside
another restriction, in a property's domain, or after a "not". It also writes such a link
where a property's range is a union, to what the members of the union have in common.

The links are true. They are just not in the graph `relation-graph` writes.

Over the 36 published files compared for #713 (`relation-graph` 2.3.4), this gives 33
extra links in `envo-base.owl`, of 74,670, all `RO:0002220` (adjacent to) `BFO:0000040`
(material entity). No other file has any.

The reasoner gives an expression a name of its own when it stands inside another one
(`flatten` in `src/reason/el.rs`), and the name works in both directions. The rule for
unions then finds it. `extract --method subset` uses the same rule.

## What should happen

The graph holds the same links `relation-graph` writes for the same ontology.

## Who is affected

An ontology that states a class to be below a union of restrictions. Of the files
compared, only ENVO shows it.

## How to reproduce

`nested.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/nested.owl>
Declaration(Class(:river))
Declaration(Class(:lake))
Declaration(Class(:water-body))
Declaration(Class(:shore))
Declaration(Class(:ferry-route))
Declaration(ObjectProperty(:next_to))
Declaration(ObjectProperty(:ends_at))
SubClassOf(:river :water-body)
SubClassOf(:lake :water-body)
SubClassOf(:shore ObjectUnionOf(ObjectSomeValuesFrom(:next_to :river) ObjectSomeValuesFrom(:next_to :lake)))
SubClassOf(:ferry-route ObjectSomeValuesFrom(:ends_at ObjectSomeValuesFrom(:next_to :water-body)))
)
```

```
om ubergraph --offline -i nested.ofn -o out
grep shore out/properties-redundant.nt
```

In the ODK image:

```
robot convert -i nested.ofn -o nested.ttl
relation-graph --ontology-file nested.ttl --output-subclasses true --disable-owl-nothing true --output-file nested.nt
grep shore nested.nt
```

Only `om ubergraph` writes `shore next_to water-body`.
