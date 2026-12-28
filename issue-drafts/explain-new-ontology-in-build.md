# In a build, `explain` after `reason --create-new-ontology true` misses what the imports explain

Suggested priority: medium

Found while fixing #927.

## What happens

A recipe runs `reason --create-new-ontology true` and then `explain` in one command. As a build the report is `No explanations found.` The same command run by hand gives the explanations, and so does ROBOT 1.9.11, by hand and under make.

In a build owlmake hands the ontology from `reason` to `explain` in a file. The file does not say what the ontology had imported, and `explain` needs that. Whether other commands after such a `reason` are affected has not been checked.

## What should happen

A build should write the same report as the command run by hand.

## Who is affected

Repositories whose recipe has this chain on an ontology with imports. Of 1420 runs of `explain` on small ontologies, 216 have the right report by hand and a wrong one in a build. All 216 have `--create-new-ontology true`.

## How to reproduce

`edit.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/edit.owl>
Import(<http://example.org/part.owl>)
Declaration(Class(:A))
SubClassOf(:A :X)
)
```

`part.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/part.owl>
Declaration(Class(:X))
Declaration(Class(:Y))
Declaration(Class(:Z))
Declaration(Class(:D))
Declaration(Class(:E))
SubClassOf(:X :Y)
SubClassOf(:X :Z)
SubClassOf(:Y :D)
SubClassOf(:Z :E)
DisjointClasses(:D :E)
)
```

`catalog-v001.xml`:

```
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
<uri name="http://example.org/part.owl" uri="part.ofn"/>
</catalog>
```

`Makefile`:

```
report.md: edit.ofn
	robot reason -i edit.ofn --reasoner structural --create-new-ontology true explain --reasoner hermit --mode unsatisfiability --unsatisfiable all --explanation $@
```

```
om make report.md
```
