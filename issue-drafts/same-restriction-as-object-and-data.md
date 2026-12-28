# Two restrictions that look the same are written once in RDF where one is about an object property and one about a data property

Suggested priority: low
Found while fixing #962.

## What happens

A class has `DataSomeValuesFrom(ex:p ex:p)` and `ObjectSomeValuesFrom(ex:p ex:p)` as parents. In RDF/XML and Turtle owlmake writes one restriction, so one of the two is gone.

## What should happen

ROBOT 1.9.11 writes the restriction twice.

## Who is affected

Files that use one address for an object property and a data property, and for a class and a datatype. OWL 2 DL does not allow either, and no real file is known.

## How to reproduce

`in.ofn`:

    Prefix(ex:=<http://example.org/>)
    Ontology(<http://example.org/o>
    SubClassOf(ex:A DataSomeValuesFrom(ex:p ex:c))
    SubClassOf(ex:A ObjectSomeValuesFrom(ex:p ex:c))
    )

Then `om convert -i in.ofn -o out.owl`, and the same with `robot`.
