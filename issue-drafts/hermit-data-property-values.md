# `reason --axiom-generators PropertyAssertion` with hermit leaves out inferred values of data properties

Suggested priority: low

Found while fixing #846.

## What happens

With `--reasoner hermit`, owlmake asserts the object relations it infers between individuals, and no data property value.

## What should happen

ROBOT asserts the inferred values too. With `--reasoner jfact` ROBOT asserts none, so nothing is wrong there.

## Who is affected

Someone who materializes individuals with hermit, in an ontology where a data property has a parent property.

## How to reproduce

`values.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/values.owl>
    Declaration(DataProperty(:d))
    Declaration(DataProperty(:e))
    Declaration(Class(:A))
    SubDataPropertyOf(:d :e)
    ClassAssertion(:A :i)
    DataPropertyAssertion(:d :i "v")
    )

Then:

    om reason -i values.ofn --reasoner hermit --axiom-generators PropertyAssertion -o out.ofn

ROBOT 1.9.11 also writes `DataPropertyAssertion(<http://example.org/e> <http://example.org/i> "v")`.
