# The rule of the module stands under IMP and that for any mirror under MIR, and both are off
# by default. A run that turns both on has a rule that names the mirror, so it stays when the
# build is done, whether the build is planned from the configuration or from its file.
IMP = false
MIR = false
IMPORTS = a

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
	cp up.ofn tmp/mirror-a.owl
ifeq ($(MIR),true)
mirror/%.owl: mirror-%
	cp tmp/mirror-$*.owl $@
endif
