# The recipes of the modules, and those that fetch the mirrors, ask for IMP as they run, and
# the rules of the mirrors stand under MIR. With MIR off nothing makes the mirror of `a`, so a
# pattern rule makes no module from it and the one there stands, under `-B` as well. With MIR
# on and IMP off the recipe that fetches the mirror of `b` fetches nothing, and the one that
# puts it in place fails, though there is a mirror of an earlier build.
IMP = true
MIR = true
IMPORTS = a b
TMPDIR = tmp
MIRRORDIR = mirror

out.txt:
	$(MAKE) MIR=false imports/a_import.owl
	$(MAKE) -B MIR=false all_a
	cat imports/a_import.owl > $@
	$(MAKE) IMP=false MIR=true imports/b_import.owl || echo "no mirror of b was fetched" >> runs.txt
	cat imports/b_import.owl >> $@
	$(MAKE) imports/a_import.owl imports/b_import.owl
	cat imports/a_import.owl imports/b_import.owl runs.txt >> $@

.PHONY: all_a mirror-a mirror-b
all_a: imports/a_import.owl
imports/%_import.owl: mirror/%.owl
	if [ $(IMP) = true ]; then cat $< > $@; fi
	echo "module $@" >> runs.txt
.PRECIOUS: imports/%_import.owl mirror/%.owl

ifeq ($(MIR),true)
mirror-a mirror-b: mirror-%:
	if [ $(IMP) = true ]; then cat up-$*.ofn > $(TMPDIR)/mirror-$*.owl; fi
$(MIRRORDIR)/%.owl: mirror-%
	cp $(TMPDIR)/mirror-$*.owl $@
endif
