# For a name in a folder, `$@` is the name and `$<` a file in that folder. What a recipe
# spells itself with `$*`, which holds the folder too, is another file: for `sub/note-x.txt`,
# `note-$*.txt` is `note-sub/x.txt`.
.SECONDEXPANSION:
ID_human = 9606

all: note-a.txt

note-%.txt:
	mkdir -p note-$(*D) && echo "made $* $@ $(@D) $(@F) $(*F)" > note-$*.txt

copy-%.txt: from-%.src
	mkdir -p copy-$(*D)
	cp from-$*.src $@ || cp $< $@
	echo "by hand copy-$*.txt from-$*.src x$*y" >> $@

sub-%.txt: src/$$*.src
	echo "$< src/$*.src $*" > $@

hand-%.txt: b-$$*.src
	cat b-$*.src $< $^ > $@

look-%.txt:
	echo "$(ID_$*) $(notdir $*) look-$*.txt $(subst -,+,look-$*.txt) $(subst -,+,$@)" > $@

both-%.txt:
	if [ "$*" = human ]; then echo "both-$*.txt" > $@; else echo "no both-$*.txt $@" > $@; fi

%.tail: from-%.src
	echo "$*.tail $@ from-$*.src $<" > $@
