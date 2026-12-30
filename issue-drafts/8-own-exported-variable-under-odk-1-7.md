# Under ODK 1.7, a variable a target exports for itself reaches its recipe otherwise than GNU Make 4.4.1 gives it

Suggested priority: low

## What happens

Two cases, each with `ODK_VERSION_MAKEFILE = v1.7`.

**1. A later line gives the variable again, without `export`.**

```make
VB = top
t1: export VB = one
t1: VB = two
t1:
	@echo "VB=$$VB"
```

GNU Make 4.4.1 prints `VB=two`: the variable stays exported. owlmake prints `VB=`, which is what GNU Make 4.3 prints, and what owlmake should print for ODK 1.6.1.

**2. Two exported variables are each made by a command that reads the other, and one is the target's own.**

```make
export VB = $(shell echo "[$$VC]")
t: export VC = $(shell echo "<$$VB>")
t:
	@echo "$$VC|$$VB"
```

GNU Make 4.4.1 prints `<[]>|[<>]`, and owlmake `<[]>|[<[]>]`. Where both are given to every target, the two agree.

## What should happen

A build follows the make of the ODK image it stands in for (#648), which is 4.4.1 for ODK 1.7.

## Who is affected

A repository on ODK 1.7 with such lines. None is known. The recipe gets another value and nothing is said.

## Compared with

GNU Make 4.4.1 from `obolibrary/odkfull:v1.7`, and 4.3. Found with random Makefiles for issue #1116, where 353 of 360 runs print what make 4.4.1 does and 7 are refused by name. The random Makefiles leave case 1 out, and case 2 came up in one of 91 whose commands run a script.
