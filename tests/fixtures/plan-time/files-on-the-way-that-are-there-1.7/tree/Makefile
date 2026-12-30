ODK_VERSION_MAKEFILE = v1.7

# A line says that files are on the way to others, and each is there before the run or a recipe
# of the run leaves it. One that the run comes to for a target that needs it is a file like any
# other: it is made again where it is old, and stays. One that it comes to behind another that
# is not there is on the way: it is made again only with what needs it, after everything else
# that is needed, and goes when the build is done.
out.txt:
	touch -d '20 minutes ago' behind.a fresh.a direct.a named.a left.a late.txt
	for name in behind direct left; do cp $$name.a $$name.b; touch -d '1 hour ago' $$name.b; done
	for name in fresh named; do cp $$name.a $$name.b; touch -d '10 minutes ago' $$name.b; done
	for name in direct; do cp $$name.a $$name.c; touch -d '50 minutes ago' $$name.c; done
	echo "looks at late.txt" >> runs.txt
	$(MAKE) behind.d fresh.d direct.d named.b
	$(MAKE) again left.d
	ls *.b *.c *.d > $@
	cat runs.txt *.d >> $@

.INTERMEDIATE: behind.b fresh.b direct.b named.b left.b
.PHONY: again
again:
	cp left.a left.b
	touch -d '1 hour ago' left.b
behind.d: soon.txt
soon.txt: late.txt
	echo "$@" >> runs.txt
	touch $@
%.d: %.c
	echo "$@" >> runs.txt
	cat $< > $@
%.c: %.b
	echo "$@" >> runs.txt
	cat $< > $@
%.b: %.a
	echo "$@" >> runs.txt
	cat $< > $@
