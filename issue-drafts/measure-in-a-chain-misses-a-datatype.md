# In a recipe, `measure` after another command does not count `xsd:string`

Suggested priority: low

## What happens

`robot annotate … measure …` in a recipe gives smaller numbers than ROBOT when the ontology has a plain text value: `datatypes_count` is 1 and not 2, `signature_entity_count` one less, and the lines for the `xsd` prefix are missing. Run by hand, the same line gives ROBOT's numbers.

This is apart from #719, whose differences show by hand as well.

## What should happen

The same table in a recipe as by hand.

## Who is affected

A repository that measures an ontology in the same chain that made it, and compares or commits the table. Found while fixing #703.

## How to reproduce

Compared with GNU Make 4.3 and ROBOT 1.9.11. `Makefile`:

```make
out.tsv: edit.ofn
	robot annotate -i $< -a rdfs:comment x measure --metrics extended -o $@
```

`edit.ofn`:

```
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Prefix(e:=<http://example.org/>)
Ontology(<http://example.org/edit.owl>
Declaration(Class(e:A))
Declaration(Class(e:B))
AnnotationAssertion(rdfs:label e:A "a")
SubClassOf(e:A e:B)
)
```

`make out.tsv` gives `datatypes_count 2` and `signature_entity_count 6`; `om make out.tsv` gives 1 and 5.
