# A line with no names has the build keep every file there is. One that nothing but patterns
# names and that is there when the run starts is a file like any other all the same: where it is
# older than what it is made from it is made again, and what is made from it. One that the build
# names is on the way to others: behind one that is not there it is made only with what needs it.
.SECONDARY:

out.txt:
	touch -d '20 minutes ago' old.a named.a
	cp old.a old.b
	cp named.a named.b
	touch -d '1 hour ago' old.b named.b
	echo there > old.d
	echo there > named.d
	touch -d '10 minutes ago' old.d named.d
	$(MAKE) all
	$(MAKE) all
	ls *.b *.c *.d > $@
	cat runs.txt *.d >> $@

.PHONY: all uses
all: old.d named.d
uses: named.b
%.d: %.c
	echo "$@" >> runs.txt
	cat $< > $@
%.c: %.b
	echo "$@" >> runs.txt
	cat $< > $@
%.b: %.a
	echo "$@" >> runs.txt
	cat $< > $@
