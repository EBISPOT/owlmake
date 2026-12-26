# Working out a build can take hours when several pattern targets rewrite one file and that file is missing

Suggested priority: medium

## What happens

Several targets of one pattern rule may each need a file and also write it. If that file is not in the tree, owlmake tries every order of those targets while it looks for a way to make it, so each further target makes the search many times longer: 0.4 seconds with seven targets, 1.5 with eight, 13 with nine. Nothing is printed meanwhile, so the command looks as if it hangs.

FYPO's own Makefile has this shape: nine `fixpattern_…` targets read and rewrite `components/fypo-eqs.owl`. Its rules laid over a small standard repository without that file did not finish in 400 seconds, neither from the Makefile nor from the plan alone.

## What should happen

owlmake says at once that nothing makes the missing file, as GNU Make does.

## Who is affected

A repository whose Makefile has eight or more such targets, when the file they share is missing. With the file there, planning takes 0.2 seconds. FYPO is the one repository seen with such rules; whether its own tree holds the file was not checked.

## How to reproduce

```make
names = a b c d e f g h i

all: $(addprefix fix_,$(names))

copy_%.txt: eqs.txt
	cat eqs.txt > $@

fix_%: copy_%.txt
	cat $< > eqs.new && mv eqs.new eqs.txt
```

With no `eqs.txt`, `om make --regenerate --plan-only all` takes about 13 seconds in a debug build. `make all` (GNU Make 4.3) stops at once: "No rule to make target 'fix_a', needed by 'all'". Create `eqs.txt` and owlmake takes 0.2 seconds. The time goes into `missing` in `src/plan/stems.rs`, which follows every target that writes the file.
