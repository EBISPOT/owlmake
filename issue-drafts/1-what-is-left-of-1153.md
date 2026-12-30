Which rare Makefile lines owlmake still refuses, after the fixes to cases 8 to 15 of #1153

(To stand in the place of the text of #1153. Its cases keep their numbers.)

Suggested priority: low

## What happens

Cases 8 to 15 were worked on in the branch `claude/issue-1153-rare-makefile-lines`. The Makefiles they were filed with now build as make builds them, but for two dry runs under case 15. Open are the seven limits `CLAUDE.md` sets (1 to 7), what is left of cases 9, 10, 11, 13 and 15 beyond the lines they were filed with, and case 16, which is not about owlmake.

Unless a case says otherwise, `om make` exits 2, says why by name and builds nothing, and make exits 0.

### Limits that CLAUDE.md sets: the owner's choice

Cases 1 to 7 were run again after the work, and are as they were.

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

### Left of the cases that were fixed

**9. What else a switch and a parameter decide together**

What a target is built by and what a bare build makes are now stated for both together. Not so: the value of a variable, what is exported, and whether a file made on the way is kept.

```make
FAST = false
X ?= z
V = none
all: v.txt
ifeq ($(FAST),true)
ifeq ($(X),a)
V = fast-a
else
V = fast
endif
endif
v.txt:
	echo $(V) > $@
```

- `om make FAST=true X=a all`: "`X=a`, from the command line, asks for a build this plan does not describe: the plan was written with `X` as `z`, and part of its shape was decided under that." So with `X=a` alone.
- The same with `export E = given` in place of the `V` lines, and with `k.gen: b.txt` there beside a rule `%.gen: %.src`.

**10. A target named by a variable every run gives, where the name decides more**

With `X ?= $(error set X)` or `ifndef X` around an `$(error …)`, `$(X).out: a.txt` is now planned. No plan is written where

- the target is a pattern: `$(X)/%.out: a.txt`;
- a recipe takes the folder off a name, or the name off a folder: `$(@D)`, `$(@F)` or `$(notdir $@)` of `$(X).out`. With `$(X)/z.txt` they work;
- a function walks a list that has it: `$(addsuffix .x,$(X) k)`;
- the rule has no recipe and there are pattern rules, or a line gives a pattern a variable (`%.out: V = 1`).

A run is refused by name where its value gives the target the name of another one, as `X=z` does with `z.txt: z.out` and a rule `%.out: a.txt`, where make takes the rule for `$(X).out`. So is `X=` with nothing after it, which names the target `.out`.

**11. A folder given as `./other` to a recipe that looks for it in a file's name**

```make
DIR ?= data
out.txt: $(DIR)/a.txt
	echo $(patsubst $(DIR)/%,%,$<) > $@
```

- `om make DIR=./other` refuses the target `out.txt` and says to give `DIR=other`. make writes `other/a.txt`, since it takes the `./` off the file's name and not off the variable. `DIR=other` works.
- `$(subst $(DIR)/,,$<)` holds `DIR` to its default for every value.

**13. A recipe that adds to a variable whose default is another variable**

```make
X ?= x
A ?= $(X)
q: a
	$(eval A += more)echo $(A) > $@
```

- `om make A=1 q` and `om make X=2 q` are refused by name. With `A ?= x`, or with `A` given no default, it works.

**15. Three lines a dry run leaves out**

The files built are the same. `make -n` prints these and `om make -n` does not:

- a line of a recipe that is a comment alone (`	# one`);
- `true` beside another command on one line: `cp a z.txt && true` is said as `cp a z.txt`;
- a line that does nothing or only prints, in the recipe of a file one of owlmake's own engines makes (a mirror, an import module, the pattern products).

### For the ODK, not owlmake

**16. `ROBOT_JAVA_ARGS` in `obolibrary/odkfull:v1.7`** (#1112)

- #1112 says it has no effect on `make` there, since that image's `robot` reads `JAVA_OPTS`. I copied this from the issue and did not measure it.

## What should happen

Cases 1 to 7 are for the owner: build them, or keep the limit. What is left of 9, 10, 11 and 13 should build what make builds, or stay refused by name. Case 15 can stay as it is.

## Who is affected

Only a repository whose Makefile has such a line and whose command line gives the value. None is known.

## Compared with

GNU Make 4.3 and 4.4.1, both run in a copy with the Makefile, against `om make` from the plan alone. Case 16 was not measured.

---
_Generated by [Claude Code](https://claude.ai/code)_
