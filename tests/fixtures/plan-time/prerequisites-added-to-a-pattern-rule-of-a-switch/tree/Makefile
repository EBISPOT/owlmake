# The pattern rule is another one under each value of the switch. The plan is
# written with it on, where nothing is there to make `b.txt` from, and the build
# runs with it off, where each is made with what its own rule adds.
MIR = true
all: a.txt b.txt
.PHONY: all
ifeq ($(MIR),true)
%.txt: src/%.txt
	cat $^ > $@
else
%.txt:
	echo "kept $* with $^" > $@
endif
a.txt b.txt: extra.md
