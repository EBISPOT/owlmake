# A target declared `.PHONY` whose recipe writes a file of its own name gets no file

Suggested priority: medium

Found while fixing #938.

## What happens

A Makefile declares a file `.PHONY` to have it made again on every run. Where the recipe writes that file with an ontology command, `om make` writes nothing, says nothing about it and succeeds. An older file of that name stays as it was. It is the same with the Makefile in the tree and from `owlmake.yaml` alone.

## What should happen

The file is written, as GNU Make 4.4.1 with ROBOT 1.9.11 does. `.PHONY` only says that the target is always out of date.

## Who is affected

A repository that marks a component, a mirror or a subset `.PHONY` to force it. All three recipes tried differ: `convert -o`, `annotate -o`, and `convert -f ofn` to a name with no ending. With a prerequisite `FORCE` in place of `.PHONY`, the file is written. It is also written where a command that can fail follows the one that writes it.

## How to reproduce

```
.PHONY: o.ofn
o.ofn: a.ofn
	robot convert -i a.ofn -o o.ofn
```

`om make o.ofn` with any ontology as `a.ofn`, then look for `o.ofn`.

`run_read_steps` and `write_artefact` in `src/build/mod.rs` leave out the write at the end of the recipe for every phony target. The plan already says, with `side_effect_only`, which recipes write no file of the target's name.
