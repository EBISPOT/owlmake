# The name that fetches the mirror of `z` has a recipe under each value of MIR, and so has the
# mirror: the one the standard build has for any mirror, and one of its own that copies what
# the other recipe left.
MIR = true
IMPORTS = z
TMPDIR = tmp
MIRRORDIR = mirror

out.txt:
	$(MAKE) MIR=false imports/z_import.owl
	cat imports/z_import.owl > $@
	$(MAKE) imports/z_import.owl
	cat imports/z_import.owl >> $@
	$(MAKE) MIR=false mirror/z.owl
	cat mirror/z.owl runs.txt >> $@

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo "made $@" >> runs.txt
.PRECIOUS: imports/%_import.owl mirror/%.owl

.PHONY: mirror-z
ifeq ($(MIR),true)
mirror-z: | $(TMPDIR)
	cat up/z.ofn > $(TMPDIR)/$@.owl
	echo "fetched z" >> runs.txt
$(MIRRORDIR)/%.owl: mirror-% | $(MIRRORDIR)
	if [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." && cp $(TMPDIR)/mirror-$*.owl $@; fi; fi
else
mirror-z:
	cat up/other.ofn > $(TMPDIR)/mirror-z.owl
	echo "fetched another z" >> runs.txt
$(MIRRORDIR)/z.owl: mirror-z
	cp $(TMPDIR)/mirror-z.owl $@
	echo "placed $@" >> runs.txt
endif

$(TMPDIR) $(MIRRORDIR):
	mkdir -p $@
