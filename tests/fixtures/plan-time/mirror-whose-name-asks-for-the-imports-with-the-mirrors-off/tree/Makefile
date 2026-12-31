# `MIR` is off, so nothing fetches the mirror unless a run turns it on. The recipe that does then
# asks for `IMP` as well, so a run may name that switch with either value, whatever it says of the
# other. With the imports off the recipe runs and fetches nothing.
IMP = true
MIR = false
IMPORTS = a
TMPDIR = tmp
MIRRORDIR = mirror

all: imports/a_import.owl

imports/a_import.owl: mirror/a.owl
	cp $< $@
	echo cut >> runs.txt

ifeq ($(MIR),true)
.PHONY: mirror-a
mirror-a:
	if [ $(IMP) = true ]; then cp up/a.ofn $(TMPDIR)/mirror-a.owl; fi
endif

$(MIRRORDIR)/%.owl: mirror-%
	if [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." && cp $(TMPDIR)/mirror-$*.owl $@; fi; fi
