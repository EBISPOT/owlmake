# The recipe for `%.p` writes the `.q` file too, which has a pattern rule of its own. A `.q` file
# that was not there when the run looked at what a target needs is made by its own recipe.
out.txt: one.r deep.d last.f named.txt
	cat $^ > $@

%.r: %.p %.q
	cat $^ > $@

# It is so for what a file on the way needs in turn.
%.d: %.p %.e
	cat $^ > $@

%.e: %.q
	echo "e of `cat $<`" > $@

# `first.txt` is made before the run looks at `last.q`, which is there by then.
%.f: first.txt %.q
	cat $^ > $@

first.txt:
	echo first > $@
	echo 'last.q beside first.txt' > last.q

# So it is for files a rule names that are only on the way.
.INTERMEDIATE: x.txt y.txt
named.txt: x.txt y.txt
	cat $^ > $@

x.txt:
	echo x > $@
	echo 'y.txt beside x.txt' > y.txt

y.txt:
	echo 'y.txt of its own' > $@

%.p: %.a
	echo 'p of $*' > $@
	echo '$*.q beside $@' > $*.q

%.q: %.a
	echo '$@ of its own' > $@
