# `one.n` is not there, so the second rule makes `one.h`: for `out.txt`, and for `one.c`, which
# only a run names.
out.txt: one.d
	cp $< $@

%.h: %.n
	cp $< $@

%.h: %.a
	echo 'h of $*' > $@

%.d: %.h
	sed 's/^/d of /' $< > $@

%.c: %.h
	sed 's/^/c of /' $< > $@
