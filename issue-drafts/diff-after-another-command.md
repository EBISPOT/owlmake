# `diff` after another command compares the wrong ontology when the line also gives `--left`

Suggested priority: low

## What happens

In `robot merge -i a.ofn diff --left b.ofn --right a.ofn`, ROBOT 1.9.11 compares the ontology `merge` made with `a.ofn` and ignores `--left`: "Ontologies are identical". owlmake reads `b.ofn` for the left side and lists the differences between `b.ofn` and `a.ofn`. It is the same by hand and in a recipe.

Without `--left` the two agree.

## What should happen

An ontology handed on by the command before it should be the left side, whatever `--left` says.

## Who is affected

Few: the line has to give `--left` to a `diff` that already has a left side. The report is then about another pair of files than ROBOT's.

## How to reproduce

Take two small ontologies, `a.ofn` and `b.ofn`, that differ in one axiom, and run the line above with ROBOT and with owlmake. `--left b.ofn --right b.ofn` shows it the other way round: ROBOT lists the differences and owlmake says there are none.
