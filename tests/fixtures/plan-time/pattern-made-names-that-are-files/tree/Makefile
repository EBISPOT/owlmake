# Files on the way to a target, each of the shape of a pattern rule. The build
# removes the ones it makes, and none that was there before it: `tmp/y-a.r`, which
# nothing can make, and `tmp/y-b.r`, which it makes again on every run.
all: a.q b.q c.q
	cat $^ > out.txt
.PHONY: all again
again:
%.q: tmp/y-%.r
	cat $< > $@
tmp/y-%.r: z-%.p again
	cat $< > $@
