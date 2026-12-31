# Each rule fits what it needs itself: `x-%` by the last part of a name in a
# folder, and `%.r` by the whole of it. Make uses a rule once on the way to a
# name, so each of these is a file.
all: x-a.txt b.r list.txt
	cat $^ > out.txt
.PHONY: all
x-%.txt: cache/x-%.txt
	cat $< > $@
%.r: z-%.r
	cat $< > $@

# One that a rule names besides is looked for afresh, and is a file all the same.
list.txt: cache/x-b.txt
	cat $< > $@
