# What the rule of a mirror needs is made before it: the folder it writes in, which it
# is not made from, and a file another rule makes in the build's own folder.
all: made/ro.txt

mirror-ro: base.txt | tmp stamp
	cat $< stamp/one > tmp/mirror-ro.owl
.PHONY: mirror-ro

mirror/%.owl: mirror-%
	mkdir -p mirror
	cp tmp/mirror-$*.owl $@
.PRECIOUS: mirror/%.owl

base.txt: word.txt
	cat word.txt > $@

tmp:
	mkdir -p $@

stamp:
	mkdir -p $@
	echo stamped > $@/one

made/%.txt: mirror/%.owl
	mkdir -p made
	cat $< > $@
.PRECIOUS: made/%.txt
