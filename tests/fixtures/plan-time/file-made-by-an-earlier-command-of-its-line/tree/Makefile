# A command of a recipe line opens a file an earlier command of the line wrote.
# `NORM` is the rule a curated OBO file is put in one form by; its name has no
# extension, so what it is written in is what the file moved onto it is.
# The release whose tools wrote `expect`: they shorten `rdfs:seeAlso` to `seeAlso`.
ODK_VERSION_MAKEFILE = v1.6
ROBOT = robot
SRC = edit.obo

copied.obo: $(SRC)
	cp $(SRC) tmp/staged.obo && $(ROBOT) convert -i tmp/staged.obo --check false -o $@

update: added.ofn
	$(ROBOT) merge -i $(SRC) -i $< --collapse-import-closure false \
		convert -f obo --check false -o tmp/$(SRC)
		mv tmp/$(SRC) $(SRC)
		$(MAKE) NORM
		mv NORM $(SRC)

NORM: $(SRC)
	owltools --use-catalog $(SRC) --merge-axiom-annotations -o -f obo $@.norm && $(ROBOT) convert -i $@.norm -o $@.tmp.obo && mv $@.tmp.obo $@
