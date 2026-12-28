# A `reason` that asserts nothing leaves out declarations ROBOT writes

Suggested priority: low

Found while fixing #846.

## What happens

ROBOT declares in its output some entities that only an import names, when `reason` found nothing to assert. owlmake does not declare them.

## What should happen

The file ROBOT writes. An ontology nothing was asserted in is written as it was read, so it gets the declarations `convert` gives it.

One thing to find out first: ROBOT does not do this in every case. In a second ontology like the one below, it declared the entities with `--reasoner emr` and not with `--reasoner elk`, the same way in three runs. We do not know why.

## Who is affected

Someone who runs `reason` with only `--axiom-generators EquivalentClass` or `PropertyAssertion`, on an ontology with imports where there is nothing to infer. Only declarations differ.

## How to reproduce

`edit.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/edit.owl>
    Import(<http://example.org/part.owl>)
    Declaration(Class(:A))
    SubClassOf(:A :P)
    )

`part.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/part.owl>
    Declaration(Class(:P))
    SubClassOf(:P :Q)
    ClassAssertion(:P :lone)
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/part.owl" uri="part.ofn"/>
    </catalog>

Then:

    om reason -i edit.ofn --reasoner elk --axiom-generators EquivalentClass -o out.ofn

ROBOT 1.9.11 also declares the class `Q` and the individual `lone`.
