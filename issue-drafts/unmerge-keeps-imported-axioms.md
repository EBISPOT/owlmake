# `unmerge` leaves in the axioms that the subtracted ontology only imports

Suggested priority: medium

## What happens

`om unmerge -i base.ofn -i part.ofn` takes out the axioms `part.ofn` states itself. If `part.ofn` imports another ontology, the axioms of that import stay in the result.

## What should happen

ROBOT takes out the axioms of the subtracted ontology and those of everything it imports, directly or not. owlmake already reads those imports (an import that cannot be found is an error), but does not use them.

## Who is affected

Anyone who subtracts an ontology that has imports: an edit file, or a component or module that imports another. The result has more axioms than ROBOT's. A subtracted file without imports is not affected.

## How to reproduce

`base.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/base.owl>
    SubClassOf(:A :B)
    SubClassOf(:B :C)
    SubClassOf(:C :D)
    )

`part.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/part.owl>
    Import(<http://ex.org/below.owl>)
    SubClassOf(:A :B)
    )

`below.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/below.owl>
    SubClassOf(:B :C)
    )

`catalog-v001.xml`:

    <?xml version="1.0"?>
    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
      <uri name="http://ex.org/below.owl" uri="below.ofn"/>
    </catalog>

Then:

    om unmerge -i base.ofn -i part.ofn -o out.ofn

ROBOT 1.9.11 leaves only `SubClassOf(:C :D)`. owlmake leaves `SubClassOf(:B :C)` as well.

This was found while working on #708. In 60 generated cases that subtract an ontology with imports, 57 differ from ROBOT for this reason. All 60 match when the imported files are named on the command line too. The place in the code is `src/cmd/unmerge.rs`, where the comment says "Only the document's own axioms are subtracted".
