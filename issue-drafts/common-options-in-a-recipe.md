# A recipe line that gives a ROBOT command `--strict`, `--input-format` or `--xml-entities` does not build

Suggested priority: medium

## What happens

ROBOT lets every command take `--strict`, `--input-format` and `--xml-entities`. owlmake takes them when the line is typed by hand, but a target whose recipe has one fails, for example:

```
[FAIL] s1.owl: cannot run target `s1.owl`: unsupported option `convert --strict`
```

`robot --input-format ofn convert …`, with the option ahead of the command, fails by hand too: "`--input-format` is no ontology command".

Seven lines of this kind were compared with ROBOT 1.9.11 under GNU Make 4.3. ROBOT builds all seven; owlmake builds none of them in a recipe, with the Makefile in the tree or from the plan alone.

## What should happen

The line should do in a recipe what it does by hand, and `--input-format` should be read ahead of a command as well.

## Who is affected

A repository whose own rules use one of these options. The files the ODK generates do not. The build stops and names the option, so nothing wrong is written.

## How to reproduce

Put these in a Makefile beside any small ontology `edit.ofn`, and run `om make` on each:

```
s1.owl:
	robot convert -i edit.ofn --strict -o $@
f1.owl:
	robot convert -i edit.ofn --input-format ofn -o $@
f2.owl:
	robot --input-format ofn convert -i edit.ofn -o $@
x2.owl:
	robot convert -i edit.ofn --xml-entities -o $@
```
