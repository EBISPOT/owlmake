# A line gives the targets of a pattern a value of their own for X, which the environment of a
# run gives another everywhere else.
X ?= all
%.txt: X = own

out.md: a.txt
	cat $< > $@
	echo "$(X)" >> $@

%.txt:
	echo "$* $(X)" > $@
