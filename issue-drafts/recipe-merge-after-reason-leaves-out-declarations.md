# In a recipe, `merge` after `reason`, `reduce` or `materialize` leaves out the declaration of a property that no file declares

Suggested priority: medium

## What happens

An import uses an annotation property that nothing declares. A recipe runs `reason`, `reduce` or `materialize` and then `merge` in one chain, and writes RDF/XML. The merged file uses the property and does not declare it. ROBOT declares it. So does owlmake when the same command is run by hand, and when the recipe has `merge` alone.

The cause is in `src/build/mod.rs`. `over_closure` notes on the ontology which entities its imports have (`imports_closure`), so that the writer leaves those to the imports. After the merge the ontology imports nothing, and the note is still there. With the note cleared after the merge, the file below is ROBOT's.

## What should happen

The file ROBOT writes: once the imports are merged in, the ontology states the type of every property it uses.

## Who is affected

A repository with a recipe that reasons and then merges in one chain, where an import uses a property without declaring it. A program that reads the file no longer finds the property's type. In the BioAssay Ontology, `materialize merge` in a recipe leaves out three such properties.

## How to reproduce

`e.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/e.owl>
    Import(<http://ex.org/i.owl>)
    Declaration(Class(:A))
    SubClassOf(:A :B)
    )

`i.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/i.owl>
    Declaration(Class(:B))
    AnnotationAssertion(:undeclared :B "x")
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://ex.org/i.owl" uri="i.ofn"/>
    </catalog>

`Makefile`:

    b.owl:
    	robot reason -i e.ofn merge -o $@

Then:

    om make --plan-only --regenerate
    om make b.owl
    om reason -i e.ofn merge -o by-hand.owl

`by-hand.owl` and the file ROBOT 1.9.11 writes have `<owl:AnnotationProperty rdf:about="http://ex.org/undeclared"/>`. `b.owl` does not.
