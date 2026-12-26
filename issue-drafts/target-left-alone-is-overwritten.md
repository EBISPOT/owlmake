# A recipe that writes its file only when it is missing overwrites one that is there

Suggested priority: medium

Found while fixing #794.

## What happens

A recipe writes an ontology to another file, and then writes its own target inside an `if` that is not taken. The target should stay as it was. owlmake replaces it with the ontology of the command before the `if`, and says the build succeeded.

## What should happen

The target is written only where the `if` is taken. Where it is not, the file that is there stays, as it does with make.

## Who is affected

A repository whose recipe makes a file only if it does not exist yet, after another ontology command of the same recipe. Nothing tells the user that the file was replaced. No repository we know of has such a recipe; it turned up in made-up recipes run beside make and ROBOT 1.9.11.

## How to reproduce

`Makefile`, beside a small ontology `edit.ofn` and an `out.owl` that is older than it and holds the text `as it was`:

```make
out.owl: edit.ofn
	robot annotate -i $< -a rdfs:comment one -o kept.owl
	if [ ! -f $@ ]; then robot annotate -i $< -a rdfs:comment two -o $@; fi
```

After `make`, `out.owl` still holds `as it was`. After `om make` it is an ontology with the comment `one`, which belongs in `kept.owl` alone.
