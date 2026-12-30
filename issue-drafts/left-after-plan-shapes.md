# Rare Makefile lines that make builds and owlmake still refuses or leaves out

Left after the fixes to #1061, #1112 and #741, in place of those three issues.

Suggested priority: low

## What happens

Each case was run on e1b6289: the plan written, the Makefile taken away, and the command line given to `om make`. GNU Make 4.3 ran the same line in a copy with the Makefile. Unless a case says otherwise, `om make` exits 2 and builds nothing, and make exits 0.

Cases 1 to 7 are limits that CLAUDE.md sets, so changing one is the owner's choice. Cases 8 to 13 are limits it does not set. Cases 14 and 15 are not refused: the result differs. Case 16 is not about owlmake.

### Limits that CLAUDE.md sets

**1. An option and its value in one variable** (#1061)

```make
LABEL = -l true
rep.tsv: in.ofn
	robot report -i $< $(LABEL) --fail-on none -o $@
```

- `om make LABEL='-l false' rep.tsv`: "`LABEL=-l false` asks for a build this plan does not describe: the build gives `LABEL` the value `-l true`, and the plan is written under that. A run may name `LABEL` with that value and no other."
- make writes the report with `-l false`.
- CLAUDE.md: owlmake reads the options of an ontology command itself, so a variable there is one the plan is written under.

**2. A function that makes something else for each name** (#1061)

```make
X ?= a
out.txt: $(notdir $(X).tsv)
	cp $< $@
```

- `om make X=b`: "`X=b`, from the command line, asks for a build this plan does not describe: the plan was written with `X` as `a`, and part of its shape was decided under that."
- make copies `b.tsv`.
- CLAUDE.md: such a function "holds the variable to its default".

**3. A pattern over file names in a folder the run names** (#1061)

```make
RES ?= data
out.txt: $(wildcard $(RES)/*.txt)
	cat $^ > $@
```

- `om make RES=other`: the message of case 2, for `RES` and `data`.
- make reads the files of `other`.
- CLAUDE.md: "A pattern over file names that reads the variable is written under the default."

**4. More parameters compared together than a plan has cases for** (#1112)

```make
ifeq ($(A)$(B),11)
…
ifneq ($(strip $(LOUD)$(LONG)),)
```

- `A`, `LOUD` and `LONG` take any value. `om make B=1 all`: the message of case 2, for `B` and `0`.
- make builds the half for `B=1`.
- CLAUDE.md: where there are too many ways to part the text, one of the variables is held to its default. The Makefile is the fixture `parameters-compared-together-in-more-ways-than-are-combined`.

**5. Another value for a variable that holds a message** (#1112)

```make
WHO ?= you
A = $(info a $(WHO))a.txt
out.txt: $(A)
	cat $< > $@
```

- `om make A=b.txt`: "`A=b.txt` asks for a build this plan does not describe: the build gives `A` a value it works out as it runs, which no command line gives, and the plan is written under that." `WHO=me` works. The same message comes for `HELLO=` where `HELLO = $(info hello $(WHO))` stands on a line as `$(HELLO)`.
- make copies `b.txt` and prints no message.
- CLAUDE.md: a variable the configuration assigns and the build reads is one the plan is written under.

**6. Messages known only to the run** (#1112)

```make
$(info flags $(MAKEFLAGS))
$(info goals $(MAKECMDGOALS))
$(info in $(notdir $(CURDIR)))
$(info files $(words $(wildcard *.a)))
$(if $(shell cat f),$(info full),$(info empty))
```

- Not refused. Writing the plan warns once for each line, for example: "warning: a build from the plan does not print what `$(info goals $(MAKECMDGOALS))` says: `$(MAKECMDGOALS)`, a variable make sets itself and the configuration does not: a plan has no value for it". The build then prints none of the five. The files are the same.
- make prints all five.
- CLAUDE.md: "A message no plan can state (`$(info $(MAKEFLAGS))`) is left out, and ingest says so".

**7. A `::` rule with no recipe, in two forms** (#741)

```make
x.txt:: a
x.txt:: b
	echo two >> $@
%.txt: %.in
	cat $^ >> $@
```

- `om make x.txt`: "no plan can state how `x.txt` is made: `x.txt` has 2 double-colon rules, one of them with no recipe, and the recipe the pattern rule for `%.txt` gives it names all that rule needs".
- make runs `cat x.in a >> x.txt`, then `echo two >> x.txt`.
- With `cp $< $@` as the recipe it works, unless a line gives the target a variable of its own (`x.txt: V = own`). The message is then: "… one of them with no recipe, which the pattern rule for `%.txt` gives one, and the line `x.txt: … V = …` gives the target a variable of its own". make builds that too.
- CLAUDE.md says both are refused, but that sentence was written with the fix (7cec0a6). It describes what was built. The owner has not decided it.

### Limits that CLAUDE.md does not set

**8. The format of `robot convert` in a variable** (#1061)

```make
FMT = ofn
out.owl: in.ofn
	robot convert -i $< --format $(FMT) -o $@
```

- `om make FMT=owl out.owl`: "`FMT=owl` asks for a build this plan does not describe: the build gives `FMT` the value `ofn`, and the plan is written under that. A run may name `FMT` with that value and no other."
- make writes RDF/XML.
- CLAUDE.md says a run may give the one word of an option that says how an ontology command does its work, and names "a format" among them. For `robot report`, `--format $(RF)` and `--fail-on $(LEVEL)` do take the run's value.

**9. A parameter tested only under another value of a switch** (#1061)

```make
FAST = false
X ?= z
all: out.txt
ifeq ($(FAST),true)
ifeq ($(X),a)
out.txt: b.txt
endif
endif
out.txt:
	echo $(X) $^ > $@
b.txt:
	echo b > $@
```

- `om make FAST=true X=a all`, and `om make X=a all` too: the message of case 2, for `X` and `z`. `FAST=true` alone works.
- make writes `a b.txt` for the first and `a` for the second.

**10. A target named by a variable whose default stops the build** (#1061)

```make
X ?= $(error set X)
all: other.txt
$(X).out:
	echo made $@ > $@
other.txt:
	echo o > $@
```

- No plan is written: "the build configuration stops a build by the value of `X` (`$(error …)`), and another part of the plan is decided under that value in a way no plan states".
- `make X=q q.out` builds. `make all` stops with `*** set X.  Stop.`

**11. A folder given as `.` or with `./` in front** (#1061)

```make
RES ?= data
%.out: $(RES)/%.txt
	echo from folder $< > $@
%.out: %.txt
	echo from here $< > $@
```

- `om make RES=. a.out`: "`RES=.` asks for a build this plan does not describe: two rules for `{stem}.out` need the same files under it, and are then one, the later. The plan states them as the two they are otherwise."
- make uses the later rule.
- With `out.txt: $(RES)/a.txt` and `echo $< > $@`, `om make RES=./other` says: "target `out.txt`: `RES=./other` opens the name of `{param:RES}/a.txt`, which goes by the name without the `./`, and a step prints one of the two: give `RES` without it". make builds it. `RES=other` works in both.

**12. A name with a `%` asked for by itself** (#1112)

```make
out.txt %.log: a.txt
	cp $< $@
```

- `om make '%.log'`: "no rule to make target `%.log`". `out.txt` is built as make builds it.
- make copies `a.txt` to a file called `%.log`, and prints "mixed implicit and normal rules: deprecated syntax".

**13. Another value for a variable a recipe adds to** (met while fixing #741)

```make
q: a
	$(eval A += more)echo $(A) > $@
```

- `om make A=1`: "`A=1` asks for a build this plan does not describe: the build reads `A` where it does not assign it, and there it has no value, and where it does, and there it has a value it works out as it runs. The plan is written under both, and a command line gives the one value in both places." With two `::` rules for `q`, the target `q` is refused in the same way.
- make builds it.

### Not refused, and the result differs

**14. `-k`, where a `::` rule other than the first fails** (#741)

```make
all: x y
y: x
	cp x y
x:: b
	echo two >> $@
x:: a
	false
```

- `om make -k all` does not make `y` and says "`x` failed earlier in this run". `make -k all` makes `y` from the half-made `x`. Both exit 2. With `-k y`, neither makes `y`.
- #741 suggests leaving this as it is: make's manual says what depends on a failed target cannot be remade.

**15. A recipe line `true` in a dry run** (#1061)

- `make -n` prints `true`. `om make -n` does not, and it gives no message. The files built are the same.
- CLAUDE.md: "Nothing in a plan should be inert", so no plan holds the line.

### For the ODK, not owlmake

**16. `ROBOT_JAVA_ARGS` in `obolibrary/odkfull:v1.7`** (#1112)

- #1112 says it has no effect on `make` there, since that image's `robot` reads `JAVA_OPTS`. I copied this from the issue and did not measure it.

## What should happen

Cases 8 to 13 should build what make builds. Case 8 is the one CLAUDE.md already describes as working.

Cases 1 to 7 are for the owner: build them, or keep the limit. Cases 14 and 15 can stay as they are.

## Who is affected

Only a repository whose Makefile has such a line and whose command line gives the value. None is known. The refused ones say so by name and write no wrong file.

## Compared with

GNU Make 4.3. Make 4.4.1, which the ODK 1.7 image has, was not run.
