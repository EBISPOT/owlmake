# The recipe of the module writes `imports/a_part.tmp.owl` on its way and does not move it, so the
# file stays beside the module. One that it moves goes.
ROBOT = robot
IMPORTS = a
IMP = true

out.txt: imports/a_import.owl
	ls imports > $@
	cat $< >> $@

ifeq ($(IMP),true)
imports/a_import.owl: mirror/a.owl
	if [ $(IMP) = true ]; then $(ROBOT) annotate -i $< --version-iri http://example.org/a/1 --output imports/a_part.tmp.owl && \
		$(ROBOT) annotate -i imports/a_part.tmp.owl --version-iri http://example.org/a/2 --output $@.tmp.owl && mv $@.tmp.owl $@; fi
endif

mirror/a.owl: up/a.ofn
	$(ROBOT) convert -i $< -o $@
