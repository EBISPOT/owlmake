# IMP and MIR are off by default, and the recipe that fetches a mirror asks for both as it
# runs. A run that turns both on fetches the mirrors and cuts the modules from them, for `a`
# by the rule for any mirror and for `b` by one that there is none of with MIR off. A run
# that turns one on fetches nothing.
IMP = false
MIR = false
IMPORTS = a b
TMPDIR = tmp
MIRRORDIR = mirror

out.txt:
	$(MAKE) all_imports
	$(MAKE) MIR=true all_imports || echo "MIR=true alone fetches nothing" >> runs.txt
	$(MAKE) MIR=true mirror/b.owl || echo "nor for b" >> runs.txt
	cat mirror/a.owl mirror/b.owl > $@
	$(MAKE) IMP=true all_imports
	cat imports/a_import.owl imports/b_import.owl >> $@
	$(MAKE) IMP=true MIR=true all_imports
	cat imports/a_import.owl imports/b_import.owl runs.txt >> $@

.PHONY: all_imports mirror-a mirror-b
all_imports: imports/a_import.owl imports/b_import.owl
imports/a_import.owl imports/b_import.owl: imports/%_import.owl: mirror/%.owl
	if [ $(IMP) = true ]; then cp $< $@; fi
	echo "module $@" >> runs.txt

mirror-a mirror-b: mirror-%:
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cp up-$*.ofn $(TMPDIR)/mirror-$*.owl; fi
	echo "stage $*" >> runs.txt

ifeq ($(MIR),true)
$(MIRRORDIR)/%.owl: mirror-%
	cp $(TMPDIR)/mirror-$*.owl $@
$(MIRRORDIR)/b.owl: mirror-b
	cp $(TMPDIR)/mirror-b.owl $@
else
$(MIRRORDIR)/a%owl:
	@echo "Not refreshing $@"
endif
.PRECIOUS: $(MIRRORDIR)/%.owl
