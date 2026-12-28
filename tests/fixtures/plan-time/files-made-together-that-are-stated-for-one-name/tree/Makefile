# One recipe makes `%.g` and `%.h`, and looks up a variable by the name it is for. `all` names
# `one.g`, and a run asks for `one.c`, which needs `one.h` too: that one goes when it is made.
WORD_one = first

all: one.g

%.g %.h: %.a
	echo g $(WORD_$*) > $*.g
	echo h of $* > $*.h

%.c: %.g %.h
	cat $^ > $@
