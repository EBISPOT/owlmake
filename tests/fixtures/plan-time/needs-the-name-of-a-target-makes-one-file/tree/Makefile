# The file that a pattern gives for the name of a target may be one the target needs besides.
X ?= a

all: a.out

%.out: %.txt b.txt
	cat $^ > $@
	echo "$(words $^) of $+" >> $@

%.both: $(X).txt %.txt b.txt
	cat $^ > $@
	echo "$^" >> $@
