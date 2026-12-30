# IMP and MIR are off by default. The rule of the module stands under IMP and that of the
# mirror under MIR, and the recipe that fetches the mirror asks for both as it runs. A run
# that turns both on fetches the mirror and cuts the module from it.
IMP = false
MIR = false
IMPORTS = a
TMPDIR = tmp
MIRRORDIR = mirror

out.txt:
	$(MAKE) IMP=true all_imports
	cat imports/a_import.owl > $@
	$(MAKE) IMP=true MIR=true all_imports
	cat imports/a_import.owl mirror/a.owl runs.txt >> $@

.PHONY: all_imports mirror-a
all_imports: imports/a_import.owl
ifeq ($(IMP),true)
imports/a_import.owl: mirror/a.owl
	cp $< $@
	echo "module $@" >> runs.txt
endif

mirror-a:
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cp up.ofn $(TMPDIR)/mirror-a.owl; fi
	echo "stage" >> runs.txt
ifeq ($(MIR),true)
$(MIRRORDIR)/%.owl: mirror-%
	cp $(TMPDIR)/mirror-$*.owl $@
endif
.PRECIOUS: $(MIRRORDIR)/%.owl
