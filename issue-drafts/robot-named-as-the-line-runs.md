# A `robot` whose path is only put together as the line runs, or is an argument of its own, runs the machine's program

Suggested priority: low

Found while fixing #887.

## What happens

A program called `robot` is owlmake's own ontology command wherever a recipe names it by a path. owlmake finds such names in the text of the line before the shell runs it. Three ways of writing one cannot be seen there, and then the program at that path runs, with nothing said.

## What should happen

owlmake's command runs, or the line is refused by name.

## Who is affected

A repository that commits a `bin/robot` or `bin/owltools` and calls it in one of these ways. If the committed file is the usual launcher, which starts `java -jar robot.jar`, owlmake still answers, because it answers for that `java` too. A bare `robot` is always owlmake's.

## How to reproduce

Commit a `bin/robot` that prints `MACHINE`, and in `src/ontology`:

```make
a:
	B=../../bin; for t in robot; do $$B/$$t --version; done > $@
b:
	sh -c '$$1 --version' x ../../bin/robot > $@
c:
	for r in ../../bin/robot; do $$r --version; done > $@
```

`om make` writes `MACHINE` for each.

In `b` the path is a whole argument. owlmake leaves those alone on purpose, since it may be a file the command reads or writes (`cp ../../bin/robot x`). The names are found by `programs` in `src/build/held_fetch.rs`.
