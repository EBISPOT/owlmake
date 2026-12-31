.PHONY: tidy

out.txt: once.txt stamp tidy a.res b.res
	cat once.txt stamp a.res b.res > $@

# One with a prerequisite is made as any other target is.
once.txt:: in.txt
	cp $< $@

# One with none is made each time it is reached, though `stamp` is there.
stamp::
	echo stamped > $@

# Each of these is run, in the order they are written.
tidy:: in.txt
	echo "first $< $^" >> tidied.txt
tidy::
	echo "second $< $^" >> tidied.txt
ifeq ($(MORE),true)
tidy::
	echo more >> tidied.txt
endif

# The first is used only where what it needs is there: `a.mid` is made by a
# pattern rule, so `a.res` is the second's, and `b.mid` is there.
%.res:: %.mid
	sed 's/^/from mid: /' $< > $@
%.res: %.src
	sed 's/^/from src: /' $< > $@
%.mid: %.raw
	cp $< $@
