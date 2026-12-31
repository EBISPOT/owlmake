# A release version that has the shell of a line run a command is one in that line. A step that
# takes it as text is refused by name, and a run may name another.
VERSION ?= `echo 7`

out.txt: kept.txt
	echo "$(VERSION)" > $@

kept.txt: a.txt
	cp $< copy-$(VERSION).txt
	touch $@
