# With jfact, `reason` refuses an ontology ROBOT accepts and accepts one ROBOT refuses

Suggested priority: low

Found while fixing #928.

## What happens

- `reason --reasoner jfact` stops at `SubDataPropertyOf(owl:topDataProperty :g)`, with the message that OWL 2 DL does not allow it there. ROBOT 1.9.11 with jfact writes the ontology.
- `reason --reasoner jfact` writes an ontology that holds the value `"70000"^^xsd:short`, which is too large for its type. ROBOT stops with `Value out of range`.

## What should happen

The first should be accepted, as ROBOT does. For the second a message that names the value would do more than ROBOT's.

## Who is affected

Repositories that reason with jfact and have either of these. Both are rare.

## How to reproduce

`top.ofn`:

```
Prefix(:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/t.owl>
Declaration(DataProperty(:g))
SubDataPropertyOf(owl:topDataProperty :g)
DataPropertyAssertion(:g :a "1")
)
```

`short.ofn`:

```
Prefix(:=<http://example.org/>)
Prefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)
Ontology(<http://example.org/t.owl>
Declaration(DataProperty(:g))
DataPropertyAssertion(:g :a "70000"^^xsd:short)
)
```

```
om reason -i top.ofn --reasoner jfact -o top-out.ofn
om reason -i short.ofn --reasoner jfact -o short-out.ofn
```
