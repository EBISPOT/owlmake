# A recipe that runs commands on an ontology and then `touch $@` stops the build: "cannot infer ontology format from path"

Suggested priority: high

## What happens

A rule that checks something and marks it done with `touch $@` fails when the check follows another ROBOT command in the same chain. owlmake tries to write the ontology to the marker file, and its name ends in `.txt`:

    building checked.txt: writing ./checked.txt: cannot infer ontology format from path: ./checked.txt: unknown format: txt

The same happens with `touch $@` on a line of its own, after `report`, after `-o kept.owl`, and for `merge … reason … verify`. It works where the check is the only command (`robot verify -i $< …`), and with `echo done > $@` in place of `touch $@`.

## What should happen

The marker file is made, empty, and nothing else is written to it.

## Who is affected

Any repository with a check of its own that merges or reasons first and leaves a marker file. The build stops at that target. Found while fixing #703.

## How to reproduce

Compared with GNU Make 4.3 and ROBOT 1.9.11. `Makefile`:

```make
checked.txt: edit.ofn
	robot annotate -i $< -a rdfs:comment x verify --queries bad.rq && touch $@
```

`edit.ofn`:

```
Ontology(<http://example.org/edit.owl>
Declaration(Class(<http://example.org/A>))
)
```

`bad.rq`:

```
SELECT ?s WHERE { ?s a <http://example.org/None> }
```

`make checked.txt` exits 0. `om make checked.txt` exits 2 with the message above.
