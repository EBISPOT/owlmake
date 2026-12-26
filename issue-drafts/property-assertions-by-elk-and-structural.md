# `reason --axiom-generators PropertyAssertion` differs from ROBOT with ELK and with the structural reasoner

Suggested priority: low

Found while fixing #813.

## What happens

- With `--reasoner elk`, the default, owlmake asserts the relations between individuals that the ontology entails. ROBOT asserts none: it warns "Error generating Property assertions (property values) axioms" and goes on, because ELK does not support it.
- With `--reasoner structural`, ROBOT asserts in the ontology the relations its imports state. owlmake leaves them out.

With `hermit`, `whelk` and `jfact` the two are the same.

## What should happen

The file ROBOT writes, and a warning with ELK that no relation was asserted. Whether to copy ROBOT here with ELK is a choice: what owlmake adds is entailed, but a file differs from the one ROBOT makes.

## Who is affected

A repository with individuals that asks for `PropertyAssertion`. The default generators do not include it, so few do.

## How to reproduce

`props.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/props.owl>
    Declaration(ObjectProperty(:r))
    Declaration(ObjectProperty(:s))
    Declaration(NamedIndividual(:i))
    Declaration(NamedIndividual(:j))
    SubObjectPropertyOf(:r :s)
    ObjectPropertyAssertion(:r :i :j)
    )

`edit.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/edit.owl>
    Import(<http://example.org/props.owl>)
    Declaration(NamedIndividual(:i))
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/props.owl" uri="props.ofn"/>
    </catalog>

Then:

    om reason -i props.ofn --reasoner elk --axiom-generators PropertyAssertion -o elk.ofn
    om reason -i edit.ofn --reasoner structural --axiom-generators PropertyAssertion -o structural.ofn

ROBOT 1.9.11 differs in these places:

- `elk.ofn`: no `ObjectPropertyAssertion(<http://example.org/s> <http://example.org/i> <http://example.org/j>)`, which owlmake writes.
- `structural.ofn`: `ObjectPropertyAssertion(<http://example.org/r> <http://example.org/i> <http://example.org/j>)`, which owlmake leaves out.
