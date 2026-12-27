# A `robot` named by a path inside quotes or `$(…)` runs the machine's program, not owlmake's

Suggested priority: medium

Found while fixing #874.

## What happens

A program called `robot` is owlmake's own ontology command wherever a recipe names it, by a path as well. Some ways of writing it are missed, and then the program at that path runs. In a repository that commits `bin/robot` this needs Java and ROBOT again, and nothing says so.

## What should happen

`../../bin/robot` is owlmake's command in each of these lines, or the line is refused by name.

## Who is affected

A repository that commits `bin/robot` or `bin/owltools`, as EFO does, and calls it by its path in one of these ways. A bare `robot` is always owlmake's.

## How to reproduce

Commit a `bin/robot` that prints `MACHINE`, and in `src/ontology`:

```make
a:
	sh -c '../../bin/robot --version' > $@
b:
	echo "v $$(../../bin/robot --version)" > $@
c:
	"../../bin/robot" --version > $@
d:
	R="true; ../../bin/robot --version" sh -c 'eval "$$R"' > $@
e:
	echo "true; ../../bin/robot --version" | sh > $@
```

`om make` writes `MACHINE` for each. `a`, `b` and `c` have always done so. `d` and `e` do since #874: the path stands in quoted text there, which owlmake no longer changes, and only the program that is given the text knows that it is a command.

The names are replaced by `rewrite_tools` in `src/build/recipe.rs`.
