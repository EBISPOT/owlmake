# After a `filter` that keeps the imports, `merge` fails by hand, and in a recipe it merges imports that ROBOT leaves out

Suggested priority: medium

Found while fixing #782. It has the same cause as #703 (labels in `export` and `report` after such a filter), so the two may be one piece of work.

## What happens

`filter --select "self imports"` makes a new ontology that says it imports what the old one did. In ROBOT the new ontology has not read those imports, and no command after it does.

owlmake looks for the imports again:

1. Run by hand, `filter --select "self imports" … merge` looks for the import without the catalog, tries to download it, and fails with `unresolved import`.
2. In a recipe, the same `merge` finds the import and puts all of it into the result.
3. In a recipe, the file that such a `filter` writes gives no type to a term that an import declares. Functional syntax does not declare it. By hand this is right since #782.

## What should happen

What ROBOT does: the import line stays until the `merge`, and the merged file has the filtered axioms alone.

## Who is affected

A repository whose recipe filters an ontology, keeps its imports with `--select imports`, and goes on in the same command. The merged file has much more in it than ROBOT's.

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
    SubClassOf(:B :C)
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://ex.org/part.owl" uri="part.ofn"/>
    </catalog>

Then:

    om filter -i edit.ofn --term http://ex.org/A --select "self imports" --trim false merge -o by-hand.ofn

ROBOT 1.9.11 writes a file with one axiom besides its declarations, `SubClassOf(<http://ex.org/A> <http://ex.org/B>)`. owlmake writes none and fails.

For the recipe:

`Makefile`:

    all: merged.ofn kept.ofn
    merged.ofn:
    	robot filter -i edit.ofn --term http://ex.org/A --select "self imports" --trim false merge -o merged.ofn
    kept.ofn:
    	robot filter -i edit.ofn --term http://ex.org/A --select "self imports" --trim false -o kept.ofn

    om make --plan-only --regenerate
    om make merged.ofn
    om make kept.ofn

In `merged.ofn` owlmake also has `Declaration(Class(<http://ex.org/C>))` and `SubClassOf(<http://ex.org/B> <http://ex.org/C>)`. In `kept.ofn` it leaves out `Declaration(Class(<http://ex.org/B>))`.
