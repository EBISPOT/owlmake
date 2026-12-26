# In a recipe, `robot --prefix … export` and `report` ignore the prefix and write full addresses

Suggested priority: medium

## What happens

`robot --prefix "ex: http://example.org/" export …` shortens `http://example.org/A` to `ex:A`. In a recipe, owlmake writes the full address. The same goes for `report`, and for `explain`, which then fails on an axiom written with the prefix. It does not matter whether the command stands alone or follows another one.

It is right when the same line is run by hand, and in a recipe when `--prefix` stands after the command's name (`robot export --prefix …`).

## What should happen

The prefix goes to every command of the line, as in ROBOT.

## Who is affected

A repository whose recipes give `--prefix` ahead of `export`, `report` or `explain`, for ids outside OBO. The build says nothing; the table or the report names things differently. Found while fixing #703.

## How to reproduce

Compared with GNU Make 4.3 and ROBOT 1.9.11. `Makefile`:

```make
out.csv: edit.ofn
	robot --prefix "ex: http://example.org/" export -i $< --header "ID|LABEL" --export $@
```

`edit.ofn`:

```
Ontology(<http://example.org/edit.owl>
Declaration(Class(<http://example.org/A>))
)
```

`make out.csv` writes `ex:A`, `om make out.csv` writes `http://example.org/A`.
