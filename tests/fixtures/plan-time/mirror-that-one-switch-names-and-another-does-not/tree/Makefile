# With MIR off a rule of its own says that the mirror is not made, and with it on a rule for any
# mirror makes it. That of the module, which names the mirror, stands under IMP. So a run that
# turns both on has a rule that names the mirror, which stays when the build is done.
IMP = false
MIR = false
IMPORTS = a
TMPDIR = tmp

out.txt:
	$(MAKE) IMP=true MIR=true all_imports
	ls mirror imports > $@

.PHONY: all_imports mirror-a
all_imports: imports/a_import.owl
ifeq ($(IMP),true)
imports/a_import.owl: mirror/a.owl
	cp $< $@
endif
mirror-a:
	if [ $(MIR) = true ]; then cp up.ofn $(TMPDIR)/mirror-a.owl; fi
ifeq ($(MIR),true)
mirror/%.owl: mirror-%
	cp $(TMPDIR)/mirror-$*.owl $@
else
mirror/a.owl:
	@echo "Not refreshing $@"
endif
