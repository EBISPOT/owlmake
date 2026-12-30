Two builds come out differently from make where a target's `private` default is all that gives a variable, and the run gives it a value

## What happens

**Under ODK 1.7, a default that is `private` and exported at once.**

```make
ODK_VERSION_MAKEFILE = v1.7
c.txt: private export NAME ?= mine
c.txt:
	echo "[$$NAME]" > $@
```

`om make c.txt NAME=cli` writes `[cli]`, and `NAME=env om make c.txt` writes `[env]`. GNU Make 4.4.1 writes `[]` for both: the recipe finds no `NAME` in its environment. A run that gives no `NAME` is the same in both. Without `ODK_VERSION_MAKEFILE` owlmake writes what GNU Make 4.3 writes.

**In every build, a default of another target's below it.**

```make
c.txt: private NAME ?= mine
a.txt: NAME ?= own
a.txt c.txt:
	echo "[$$NAME] [$(NAME)]" > $@
```

| Run | GNU Make writes to `a.txt` | `om make` |
|---|---|---|
| `NAME=env make a.txt` | `[] [own]` | `[] [env]` |
| `NAME=env make a.txt NAME=cli` | `[cli] [cli]` | `[] [cli]` |
| `make a.txt NAME=cli`, under ODK 1.7 | `[cli] [cli]` | `[] [cli]` |

The first line hides the run's value from every target, so the default of `a.txt` counts. All of these exit 0 and say nothing.

## What should happen

owlmake builds what make builds, or refuses the run by name.

## Who is affected

A repository with a `private` default for one target, of a variable that nothing gives every target, in a run that gives the variable. None is known.

Suggested priority: low

## Compared with

GNU Make 4.3, and GNU Make 4.4.1 from `obolibrary/odkfull:v1.7`, against `om make` from the plan alone. The same on dev at 680f4da7 and on the branch for #465. Of 768 builds with such a default under GNU Make 4.4.1, 20 are of these two kinds.
