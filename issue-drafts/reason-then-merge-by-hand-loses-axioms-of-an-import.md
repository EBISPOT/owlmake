# Run by hand, `reason` followed by `merge` in one command loses axioms that an import states

Suggested priority: high

Found while fixing #783.

## What happens

`om reason … merge` on an ontology with imports can write a file without some of the axioms its imports state. No message says so. There are two ways:

1. `reason` takes away the ontology's redundant `SubClassOf` axioms (B is a D, where B is a C and C is a D). It takes them out of the imports too. ROBOT looks only at the ontology itself.
2. The reasoner infers an axiom that an import already states. In ROBOT the ontology and the import then each have it. `remove` or `rename` after that changes the ontology's copy, and `merge` still finds the import's. owlmake keeps one copy and says that it is the ontology's, so the import's is lost.

On the BioAssay ontology, `om reason -i bao_core.owl merge` loses 7 `SubClassOf` axioms in the first way.

A recipe with the same commands is right, because the build reads the imports again for `merge`.

Likely places, both in `src/cmd/reason.rs`: the list `to_remove` does not leave out the axioms in `imported_components`; and `insert_axiom` takes an axiom out of `imported_components` without noting it in `also_imported`.

## What should happen

The merged file has every axiom of the imports, as ROBOT writes it.

## Who is affected

Anyone who runs `reason` and `merge` in one command by hand, on an ontology whose imports are not merged yet. The axioms lost in the first way still follow from the others. Those lost in the second way do not.

## How to reproduce

`edit.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/edit.owl>
    Import(<http://ex.org/part.owl>)
    Declaration(Class(:A))
    SubClassOf(:A :B)
    )

`part.ofn`:

    Prefix(:=<http://ex.org/>)
    Ontology(<http://ex.org/part.owl>
    Declaration(Class(:B))
    Declaration(Class(:C))
    Declaration(Class(:D))
    SubClassOf(:B :C)
    SubClassOf(:C :D)
    SubClassOf(:B :D)
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://ex.org/part.owl" uri="part.ofn"/>
    </catalog>

Then:

    om reason -i edit.ofn merge -o reasoned.ofn
    om reason -i edit.ofn remove --term http://ex.org/B merge -o removed.ofn
    om reason -i edit.ofn rename --mapping http://ex.org/B http://ex.org/BB merge -o renamed.ofn

ROBOT 1.9.11 writes `SubClassOf(<http://ex.org/B> <http://ex.org/D>)` in `reasoned.ofn`, and both that and `SubClassOf(<http://ex.org/B> <http://ex.org/C>)` in the other two. owlmake writes none of these.
