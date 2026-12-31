# What fetches a mirror asks for both switches as it runs, as the recipe of a module asks for
# IMP. With both off and no mirror there, a rule says that the mirror is not refreshed: one
# for any mirror, and one of its own for `b`. The build goes to its end and makes no module.
IMP = true
MIR = true
IMPORTS = a b
TMPDIR = tmp
MIRRORDIR = mirror

out.txt:
	$(MAKE) IMP=false MIR=false all_imports
	ls imports mirror > $@
	$(MAKE) IMP=false all_imports || echo "IMP=false fetches nothing" >> runs.txt
	$(MAKE) MIR=false all_imports || echo "MIR=false has nothing to cut from" >> runs.txt
	$(MAKE) all_imports
	ls imports mirror >> $@
	cat runs.txt >> $@

.PHONY: all_imports mirror-a mirror-b
all_imports: imports/a_import.owl imports/b_import.owl
imports/%_import.owl: mirror/%.owl
	if [ $(IMP) = true ]; then cp $< $@; fi
	echo "module $@" >> runs.txt
.PRECIOUS: imports/%_import.owl mirror/%.owl

mirror-a mirror-b: mirror-%:
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cp up.ofn $(TMPDIR)/mirror-$*.owl; fi
	echo "stage $*" >> runs.txt

ifeq ($(MIR),true)
$(MIRRORDIR)/%.owl: mirror-%
	cp $(TMPDIR)/mirror-$*.owl $@
else
$(MIRRORDIR)/%.owl:
	@echo "Not refreshing $@ because the mirrors are off (MIR=$(MIR))."
$(MIRRORDIR)/b.owl:
	@echo "Not refreshing $@."
endif
