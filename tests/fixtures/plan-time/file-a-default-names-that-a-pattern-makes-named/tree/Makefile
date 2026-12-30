# The default of `X` names a file that a pattern rule makes, and so may a run. `z.in` has a
# rule of its own, and `b.in` one that gives it more to need.
X ?= deepX
Y ?= b

out.txt: $(X).in
	cat $< > $@

two.txt: $(X).in $(Y).in
	cat $^ > $@

rest.txt: deepX.in | $(Y).in
	cat $< $| > $@

%.in: a.txt
	sed 's/^/$* of /' $< > $@

z.in: b.txt
	cp $< $@

b.in: b.txt
