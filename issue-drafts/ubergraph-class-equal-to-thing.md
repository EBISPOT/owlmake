# `om ubergraph` and `relation-graph` differ when every class is stated to be under one class

Suggested priority: low

## What happens

When an ontology says that everything is an entity (`owl:Thing` is a subclass of
`entity`), or says the same thing indirectly, the two programs write different links. An
indirect way to say it is a reflexive property with a range or a domain.

- owlmake links classes to `entity` through each property. `relation-graph` leaves those
  links out, because it treats `entity` as `owl:Thing`.
- `relation-graph` writes that `owl:Thing` is under `entity`. owlmake does not, and writes
  that each other class is, also those that are only declared.
- With a reflexive property, `relation-graph` also leaves out some links that do follow
  from the ontology, among them links of a class to itself. It did so in the same way in
  three runs.

Of the 34 small ontologies that were compared, the 9 that state or imply this are the only
ones that still differ for this reason.

## What should happen

This needs a decision. The first two differences could be matched. The links
`relation-graph` leaves out look like an error in that program, and copying it may not be
wanted.

## Who is affected

Probably nobody today. The published base files of CL and Uberon, RO, and PO do not do
this: apart from classes defined as unions, their graphs are the same in both programs.

## How to reproduce

`thing.ofn`:

```
Prefix(:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/thing.owl>
Declaration(Class(:entity))
Declaration(Class(:finger))
Declaration(Class(:hand))
Declaration(ObjectProperty(:part_of))
SubClassOf(owl:Thing :entity)
SubClassOf(:finger ObjectSomeValuesFrom(:part_of :hand))
)
```

```
om ubergraph --offline -i thing.ofn -o out
cat out/properties-redundant.nt
```

In the ODK image:

```
robot convert -i thing.ofn -o thing.ttl
relation-graph --ontology-file thing.ttl --output-subclasses true --disable-owl-nothing true --output-file thing.nt
```

Only owlmake writes `finger part_of entity`. Only `relation-graph` writes
`owl:Thing rdfs:subClassOf entity`.
