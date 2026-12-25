V = the build's
W := now
X = false
KIND = of the build

out.txt: own.txt plain.txt added.txt at-once.txt last.txt parts.txt some.gen other.gen half.txt here.txt now.txt
	cat $^ > $@

own.txt: V = its own
own.txt:
	echo "$(V)" > $@

plain.txt:
	echo "$(V), $(LEFT)" > $@

added.txt: V += and more; and # this
added.txt: V += still
added.txt: W += $(LATER)
added.txt: LATER = later
added.txt:
	echo "$(V); $(W)" > $@

# Set as it is read; the other when the recipe is.
at-once.txt: V := $(W) at once
last.txt: V = $(W) at last
W := later
at-once.txt last.txt:
	echo "$(V)" > $@

# One made of another, and one of the target being made.
parts.txt: PART = a part
parts.txt: V = $(PART) of $@
parts.txt:
	echo "$(V)" > $@

# For each target of a pattern, unless it has one itself; `LEFT` is a caller's
# to give any other target.
%.gen: LEFT = of the pattern
other.gen: LEFT = of the target
%.gen: %.src
	echo "$(LEFT): $$(cat $<)" > $@

# What is set as it is read is made of what the lines before give the target by
# name, and of nothing a pattern gives it.
%.txt: KIND = of the pattern
now.txt: HELD := [$(KIND)]
now.txt: HELD += [$(W)]
now.txt: NEXT += [$(W)]
W := last
now.txt:
	echo "$(HELD) $(NEXT) $(KIND)" > $@

ifeq ($(X),true)
half.txt: V = on
else
half.txt: V = off
endif
half.txt:
	echo "$(V)" > $@

# What it needs is made as for any target, since the line keeps it to itself.
here.txt: private V = here
here.txt: needed.txt
	echo "$(V)" > $@
	cat $< >> $@
needed.txt:
	echo "needed, $(V)" > $@
