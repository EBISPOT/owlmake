# A recipe gives the make it starts another value of X, and there the pattern rules need other
# files and say something else. Another recipe that does so is a pattern rule's.
X = a

ifeq ($(X),b)
SAID = two
else
SAID = one
endif

out.txt: q.out
	$(MAKE) p.sub X=b
	cat p.sub $< > $@

%.sub: $(X).in
	echo "$(SAID) $(X)" > $@
	cat $< >> $@

%.out:
	$(MAKE) $*.sub X=b
	cat $*.sub > $@

%.in:
	echo "$*" > $@
