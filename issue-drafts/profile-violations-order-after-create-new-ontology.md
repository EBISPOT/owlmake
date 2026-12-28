# `validate-profile` after `reason --create-new-ontology true` lists some violations in another order than ROBOT

Suggested priority: low

Found while fixing #970.

## What happens

After `reason --create-new-ontology true`, `validate-profile` finds the violations ROBOT 1.9.11 finds, and lists some of them in another order. On some ontologies it happens by hand and in a build, on others only in a build where `repair`, `materialize` or `query --update` stands between the two. #692 is the same symptom for RDF/XML documents with imports, so the cause may be shared.

## What should happen

The report has the lines in ROBOT's order.

## Who is affected

Repositories that compare such a report with a committed one. The verdict and the violations are right.

## How to reproduce

`ok.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/ok.owl>
Import(<http://example.org/mid.owl>)
Declaration(Class(:A))
Declaration(Class(:B))
SubClassOf(:A :B)
SubClassOf(:B :M)
)
```

`mid.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/mid.owl>
Declaration(Class(:M))
Declaration(Class(:N))
Declaration(Class(:P))
Declaration(Class(:Q))
SubClassOf(:M :P)
SubClassOf(:P :Q)
)
```

`catalog-v001.xml`:

```
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
<uri name="http://example.org/mid.owl" uri="mid.ofn"/>
</catalog>
```

```
om reason -i ok.ofn --reasoner ELK --create-new-ontology true repair validate-profile --profile EL -o p.txt
```

The violations for `SubClassOf(A B)` are lines 3 and 4 of ROBOT's report and lines 5 and 6 of owlmake's. The one for `SubClassOf(N owl:Thing)` is line 9 there and line 11 here.
