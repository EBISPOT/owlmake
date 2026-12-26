# OWL/XML can list the declarations it adds in another order than ROBOT

Suggested priority: low

## What happens

An OWL/XML file declares each entity that the ontology or its imports name and that none of them declares. When an ontology has imports, two of these declarations can be in the other order than in ROBOT's file. The content is the same.

The order is that of a hash table (`missing_declarations` in `src/io/entities.rs`). Two entities can fall into one place of the table. owlmake then puts them in alphabetical order, and ROBOT seems to keep the order in which it met them.

## What should happen

The order ROBOT writes.

## Who is affected

A repository that writes OWL/XML from an ontology whose imports are not merged. The other formats are not affected.

## How to reproduce

`root.ofn`:

    Ontology(<http://ex.org/root.owl>
    Import(<http://ex.org/part.owl>)
    )

`part.ofn`:

    Prefix(h:=<http://ex.org/headers/>)
    Ontology(<http://ex.org/part.owl>
    Import(<http://ex.org/below.owl>)
    Annotation(h:part "named by this header alone")
    )

`below.ofn`:

    Prefix(h:=<http://ex.org/headers/>)
    Ontology(<http://ex.org/below.owl>
    Annotation(h:size "3"^^<http://ex.org/size>)
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://ex.org/part.owl" uri="part.ofn"/>
    <uri name="http://ex.org/below.owl" uri="below.ofn"/>
    </catalog>

Then:

    om convert -i root.ofn -o out.owx

ROBOT 1.9.11 writes the declaration of the datatype `http://ex.org/size` before that of `http://ex.org/headers/part`. owlmake writes it after.
