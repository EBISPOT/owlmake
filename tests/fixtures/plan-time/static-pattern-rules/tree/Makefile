.SECONDEXPANSION:

INPUTS = $(wildcard in/*.in)
LISTED = $(patsubst in/%.in,listed/%.txt,$(INPUTS))
NAMED = one.out sub/two.out

out.txt: $(LISTED) $(NAMED) odd kept.txt own.res
	cat $^ > $@

# One rule for each of the targets it lists, `$*` what the `%` stands for in it.
$(LISTED): listed/%.txt: in/%.in | listed
	echo "$* made from $<" > $@
	cat $< >> $@

listed:
	mkdir -p $@

# The text of a target's name goes into each prerequisite whole, folder and all.
# `odd` does not fit, so the recipe makes it from nothing.
$(NAMED) odd: %.out: %.in more-%.txt $$($$(*F)_TOO)
	mkdir -p $(@D)
	echo "[$@] [$<] [$^] [$*]" > $@

one_TOO = too.txt

# What a later rule adds is needed too, and the recipe is still the first's.
one.out: added.txt

# It is a rule of its own target, ahead of any pattern rule.
%.txt: %.never
	false
kept.txt: %.txt: %.src ; cat $< > $@

# Made by no recipe of its own, it is made by a pattern rule as any target is.
own.res: %.res: %.src2
%.res: %.src1
	cat $^ > $@
