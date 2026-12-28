# In a build, `query --use-graphs true` in the middle of a chain copies the imports into the file

Suggested priority: medium

Found while fixing #798.

## What happens

A recipe runs `query --use-graphs true` and then another command, and writes the ontology. The file `om make` writes has the axioms of the imports in it and no `Import` line. The same line run by hand writes the right file.

## What should happen

The build writes what the line writes by hand, which is what ROBOT writes: the ontology's own axioms and its `Import` line.

## Who is affected

A repository whose recipe queries an ontology that has imports with `--use-graphs true` and goes on with the same chain. Its product silently grows by all its imports. Where the query is the last command of the chain, nothing is wrong.

## How to reproduce

`edit.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/edit.owl>
    Import(<http://example.org/part.owl>)
    Declaration(Class(:A))
    SubClassOf(:A :B)
    )

`part.ofn`:

    Prefix(:=<http://example.org/>)
    Ontology(<http://example.org/part.owl>
    Declaration(Class(:B))
    Declaration(Class(:C))
    SubClassOf(:B :C)
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://example.org/part.owl" uri="part.ofn"/>
    </catalog>

`all.rq`:

    SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> }

`Makefile` (the second line starts with a tab):

    out.ofn: edit.ofn
    	robot query -i $< --use-graphs true --query all.rq all.csv convert -o $@

Then:

    om make out.ofn

`out.ofn` has `SubClassOf(B C)` and no `Import`. By hand, and with ROBOT 1.9.11, it has the `Import` and not that axiom.

`Op::Query` in `src/build/mod.rs` lends the ontology its closure with `resolve_import_closure` and does not take it back. Of four such chains measured, three differed.
