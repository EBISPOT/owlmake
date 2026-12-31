# The shell of the recipes is a script of the repository's. What it does with a line is its own
# to say, so it is given every one: an ontology command, a copy, a test and a line that prints,
# and the commands whose output a line takes.
SHELL = ./stamp.sh
ROBOT = robot
N := $(shell cat up/note.txt)
WHO ?= nobody

out.txt: x.owl y.txt
	echo "made for $(WHO) by $(N)" > $@
	@cat y.txt >> $@; echo "it's line $$STAMPED" >> $@
	grep -h IRI x.owl | sort >> $@
	-cat missing >> $@
	cat lines.txt | wc -l | tr -d ' ' >> $@

x.owl: up/ro.ofn
	$(ROBOT) annotate -i $< --ontology-iri http://x.org/$(shell cat up/note.txt | tr a-z A-Z) -o $@
	cp $@ z.owl

y.txt:
	if [ -f up/note.txt ]; then echo yes > $@; else echo no > $@; fi
	mkdir -p made && touch made/t.txt && mv made/t.txt made/u.txt
	@echo "saying so" && true
