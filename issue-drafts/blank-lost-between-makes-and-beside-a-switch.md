# The blank a value ends with is still lost in three rare places: a value handed to `$(MAKE)`, and a prerequisite or a test that a switch also decides

Suggested priority: low

## What happens

After `A = a # note` the variable `A` holds `a` and a blank. Recipes keep that blank since #498. Three
places do not.

1. A recipe that hands the value to a make it starts, `$(MAKE) x.txt T="$(A)"`. The second make takes `T`
   as `a`, without the blank.
2. A prerequisite made of the value and more text, `out.txt: $(A).txt`, in a target that a switch changes
   as well, in a Makefile whose recipes give a make they start other values, or where more than three
   variables are used that way. owlmake takes it as the one name `a.txt`.
3. A recipe's `if` that tests a switch and such a value together, where both end with a blank. owlmake
   takes the branch for the values without them.

## What should happen

1. The second make has `a` and a blank, as it does under GNU Make.
2. GNU Make reads two names, `a` and `.txt`. A run that names the value (`A=a`) has no blank and needs
   `a.txt`. owlmake gets both right where only the target's prerequisites differ. In the cases above its
   plan has no way to state the two builds, so it holds the one a run that names the value makes, for
   every run.
3. GNU Make compares the values with their blanks, so the test fails unless the run names both.

## Who is affected

Probably nobody today: I made these up and know of no repository that has one. In the second case GNU Make itself nearly always stops, because no file is called
`.txt`.

## How to reproduce

    A = a # note
    T = none
    out.txt:
    	$(MAKE) -s x.txt T="$(A)"
    	cp x.txt $@
    x.txt:
    	echo "[$(subst a,b,$(T))]" > $@

`make` (GNU Make 4.3) writes `[b ]`. `om make` writes `[b]`.

For the second, with files `a`, `.txt` and `a.txt`:

    A = a # note
    MIR = true
    ifneq ($(MIR),false)
    X = $(A).txt
    else
    X = b.txt
    endif
    out.txt: $(X)
    	cat $^ > $@

`make` writes what `a` and `.txt` hold. `om make` writes what `a.txt` holds.

For the third:

    MIR = true # note
    A = a # note
    ifneq ($(MIR),false)
    X = on
    else
    X = off
    endif
    out.txt:
    	if [ "$(MIR)" = true ] && [ "$(subst x,y,$(A))" = a ]; then echo "both $(X)" > $@; else echo "neither $(X)" > $@; fi

`make` writes `neither on`. `om make` writes `both on`.
