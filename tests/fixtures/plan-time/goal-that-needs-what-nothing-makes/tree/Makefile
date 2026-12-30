# What a bare build needs may be a name that nothing makes, beside a file on the way. The bare
# build fails then, and the plan is written all the same: any other target is built from it. A
# file on the way that was there, and that the build failed to make, stays.
.PHONY: all other
all: first.c none.c
other: kept.d

out.txt:
	$(MAKE) all || echo "nothing makes none.c" >> runs.txt
	$(MAKE) other || echo "nothing makes kept.b" >> runs.txt
	$(MAKE) first.d
	ls first.* kept.* > $@

.INTERMEDIATE: first.c kept.c
%.d: %.c
	cp $< $@
	echo $@ >> runs.txt
%.c: %.b
	cp $< $@
	echo $@ >> runs.txt
