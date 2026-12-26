# `materialize` writes superclasses that follow from a definition in an imported ontology, where ROBOT leaves them out

Suggested priority: medium

## What happens

`om materialize` adds the superclasses it infers to the ontology. When an imported ontology holds a definition (an equivalence) of a class, and the ontology itself also says something about that class, owlmake adds the superclasses that follow from the import's definition.

## What should happen

ROBOT leaves out a superclass that already follows from the import. owlmake does the same when the import states it as a subclass axiom, but not when it follows from an equivalence in the import.

## Who is affected

An ontology that is materialized while it still has its imports. Where the build merges the imports first, as most do, there is no difference.

## How to reproduce

`root.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/root.owl>
    Import(<http://ex.org/below.owl>)
    Declaration(Class(:A)) Declaration(Class(:B)) Declaration(Class(:C)) Declaration(ObjectProperty(:r))
    SubClassOf(:A :B)
    )

`below.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/below.owl>
    Declaration(Class(:A)) Declaration(Class(:B)) Declaration(Class(:C)) Declaration(ObjectProperty(:r))
    EquivalentClasses(:A ObjectIntersectionOf(:B ObjectSomeValuesFrom(:r :C)))
    )

`catalog-v001.xml`:

    <?xml version="1.0"?>
    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
      <uri name="http://ex.org/below.owl" uri="below.ofn"/>
    </catalog>

Then:

    om materialize -i root.ofn --reasoner ELK --term http://ex.org/r -o out.ofn

ROBOT 1.9.11 writes `SubClassOf(:A :B)` only. owlmake adds `SubClassOf(:A ObjectSomeValuesFrom(:r :C))`.

This was found while working on #708. In 30 generated ontologies with imports, 29 come out different, all with axioms that ROBOT does not write. `reason` on the same 30 matches ROBOT.
