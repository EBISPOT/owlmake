# `mirror-z` has its rule with `MIR=true` alone, and the plan is written with `MIR=false`, where the
# mirror has another. A run that turns the switch on may ask for the name, which fetches the copy and
# does not put it in place.
MIR = false
IMPORTS = z
TMPDIR = tmp
MIRRORDIR = mirror

out.txt:
	$(MAKE) MIR=true mirror-z
	ls mirror tmp > $@

all: imports/z_import.owl

imports/z_import.owl: mirror/z.owl
	cp $< $@

ifeq ($(MIR),true)
.PHONY: mirror-z
mirror-z:
	cat up/z.ofn > $(TMPDIR)/$@.owl
	echo fetched >> runs.txt

$(MIRRORDIR)/%.owl: mirror-%
	if [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." && cp $(TMPDIR)/mirror-$*.owl $@; fi; fi
else
$(MIRRORDIR)/%.owl:
	@echo "Not refreshing $@ because the mirrorring pipeline is disabled (MIR=$(MIR))."
endif
