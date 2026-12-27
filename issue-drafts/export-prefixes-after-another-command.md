# A recipe that runs `export-prefixes` after another ROBOT command does not build

Suggested priority: low

## What happens

`robot merge -i edit.ofn export-prefixes -o out.json` writes the file with ROBOT 1.9.11, and with owlmake when it is typed by hand. In a recipe, owlmake fails the target, with the Makefile in the tree and from the plan alone:

```
UNKNOWN ARG ERROR unknown command or option: export-prefixes
```

`export-prefixes` as the only command of the line works.

## What should happen

The recipe should write the file that the line writes by hand.

## Who is affected

Few: the command writes the same file without the one before it, so a line has little reason to join them. The build stops and says why.

## How to reproduce

```
out.json:
	robot merge -i edit.ofn export-prefixes -o $@
```

beside any small ontology `edit.ofn`, then `om make out.json`.
