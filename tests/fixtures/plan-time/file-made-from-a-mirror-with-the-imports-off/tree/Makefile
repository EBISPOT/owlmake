# A file that a rule outside the switch's conditional makes from a mirror is made whatever
# `IMP` and `MIR` are, from the mirror that is there. The module stands. A file of a pattern
# rule stands where the mirror is not there and `MIR=false` has no rule for it, and is made
# again with the mirrors on.
IMP = true
MIR = true
IMPORTS = a

out.txt:
	$(MAKE) IMP=false MIR=false tmp/all.txt imports/local-b.txt
	cat imports/local-b.txt >> runs.txt
	echo b upstream again >> upstream/b.txt
	$(MAKE) IMP=false imports/local-b.txt
	cat tmp/all.txt imports/local-b.txt runs.txt > $@

tmp/all.txt: mirror/a.owl base.txt
	cat $^ > $@
	echo made $@ >> runs.txt

imports/local-%.txt: mirror/%.txt
	cat $< > $@
	echo made $@ >> runs.txt

ifeq ($(IMP),true)
imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
endif

ifeq ($(MIR),true)
mirror/a.owl: upstream/a.ofn
	cat $< > $@
	echo made $@ >> runs.txt

mirror/%.txt: upstream/%.txt
	cat $< > $@
	echo made $@ >> runs.txt
endif
