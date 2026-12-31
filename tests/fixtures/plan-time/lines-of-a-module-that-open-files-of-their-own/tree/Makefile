# Each line of a recipe is a command of its own: a later one opens the file it names, though the
# line before it had another ontology in hand, and fails where the file is not there.
ROBOT = robot
IMPORTS = a

out.txt:
	$(MAKE) all || echo failed >> runs.txt
	rm imports/a_import.owl
	cp up/small.ofn later.owl
	$(MAKE) all
	cat runs.txt imports/a_import.owl imports/a_small.owl > $@

all: imports/a_import.owl

imports/a_import.owl: mirror/a.owl
	$(ROBOT) annotate -i $< --version-iri http://example.org/a/1 -o $@
	$(ROBOT) convert -i later.owl -o imports/a_small.owl

mirror/a.owl: up/a.ofn
	cp $< $@
