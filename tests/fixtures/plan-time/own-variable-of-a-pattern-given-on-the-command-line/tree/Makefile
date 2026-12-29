# A line gives the targets of a pattern a value of their own for X, and a command line gives it
# another there too. One from the environment stands nowhere: the configuration assigns X.
X = all
%.txt: X = own

out.md: a.txt
	cat $< > $@
	echo "$(X)" >> $@

%.txt:
	echo "$* $(X)" > $@
