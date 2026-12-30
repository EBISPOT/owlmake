# Every run names a target by `X`, and by the same value a file that a pattern rule makes.
# `other.out` has a rule of its own, which no run may name: which of the two makes it, no
# plan states.
X ?= $(error set X)

out.txt: $(X).out $(X).in
	cat $^ > $@

two.txt: k.in $(X).out
	cat $^ > $@

$(X).out: a.txt
	cp $< $@

other.out: a.txt
	echo other > $@

%.in: a.txt
	sed 's/^/$* of /' $< > $@
