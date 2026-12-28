# A file that a rule outside the switch's conditional makes from a mirror is made whatever
# `IMP` and `MIR` are, from the mirror that is there. The module stands.
IMP = true
MIR = true
IMPORTS = a

out.txt:
	$(MAKE) IMP=false MIR=false tmp/all.txt
	cat tmp/all.txt runs.txt > $@

tmp/all.txt: mirror/a.owl base.txt
	cat $^ > $@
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
endif
