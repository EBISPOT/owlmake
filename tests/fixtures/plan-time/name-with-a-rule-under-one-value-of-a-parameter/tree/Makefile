# A line names `f.g` and `f.k` under one value of MODE alone. Under any other they are names
# like the rest, which the pattern rules make.
out.txt: f.a
	cp $< $@

ifeq ($(MODE),own)
f.g:
	echo own > $@
.SECONDARY: f.k
endif

%.g: %.a
	cat $^ > $@

%.h: %.g %.k
	cat $^ > $@

%.k: %.a
	cp $< $@
