# A recipe that gives `export`, `report`, `measure` or `validate-profile` an `--input` of its own after another command is run, where ROBOT refuses it

Suggested priority: low

## What happens

ROBOT refuses an `--input` on a command that follows another one in a chain, `merge` and `unmerge` aside: "CHAINED INPUT ERROR do not use an --input option for chained commands". In a recipe, owlmake refuses it too for `annotate` and the like, but not for `export`, `report`, `measure` and `validate-profile`. It runs them on the file they name, exits 0 and writes a file that has nothing to do with the commands before it.

It is the same with the Makefile in the tree and from the plan alone.

## What should happen

The target fails with the same error, as it does for the other commands (#562).

## Who is affected

Nobody whose recipe works with ROBOT. Someone writing such a recipe with owlmake gets a report on another file than they may think, and one that fails under ROBOT. Found while fixing #760.

## How to reproduce

Compared with GNU Make 4.3 and ROBOT 1.9.11.

`Makefile`:

```make
out.tsv: a.ofn b.ofn
	robot merge -i a.ofn export -i b.ofn --header ID --export $@
```

`a.ofn`, and `b.ofn` with `b` and `B` in place of `a` and `A`:

```
Ontology(<http://x.org/a.owl>
Declaration(Class(<http://x.org/A>))
)
```

`make out.tsv` stops with exit status 2 and writes nothing. `om make out.tsv` exits 0 and writes the classes of `b.ofn`. The same goes for `report -i b.ofn --fail-on none -o $@`, `measure -i b.ofn -o $@` and `validate-profile --profile EL -i b.ofn -o $@`.
