# The configuration has both switches off, and the recipe that gets the source of the mirror
# tests them both. A run that turns the two on makes the mirror from it, and the module.
IMP = false
MIR = false
IMPORTS = a

out.txt: imports/a_import.owl
	cat $< runs.txt > $@

.PHONY: mirror-a
imports/a_import.owl: mirror/a.owl
	if [ $(IMP) = true ]; then cat $< > $@; fi

mirror-a:
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cat upstream/a.ofn > tmp/mirror-a.owl && echo "got a" >> runs.txt; fi

ifeq ($(MIR),true)
mirror/%.owl: mirror-%
	cp tmp/mirror-$*.owl $@
else
mirror/%.owl:
	@echo "Not refreshing $@"
endif
