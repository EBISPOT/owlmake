# The shell of the recipes is one that runs a script of the repository's, which is named by its
# path from the root: the plan names it from the directory the build runs in.
SHELL = bash $(CURDIR)/stamp.sh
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
