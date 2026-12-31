# With a switch off another rule makes each of these mirrors: `a` and `d` a pattern rule
# that stands outside the conditional, `b` the rule in the other half, `c` the rest of the
# recipe that tests the switch, and `e` another rule for each value of two switches. A run
# makes the mirror by it: `a` and `d` are there, and are made again in every run.
MIR = true
IMP = true
BIG = true
IMPORTS = a b c d e

out.txt:
	$(MAKE) MIR=false imports/a_import.owl imports/b_import.owl
	$(MAKE) IMP=false imports/c_import.owl
	$(MAKE) BIG=false imports/d_import.owl
	$(MAKE) MIR=false BIG=false imports/e_import.owl
	cat imports/*_import.owl runs.txt > $@

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_import.owl mirror/%.owl

.PHONY: fetch
fetch:
	echo fetched >> runs.txt
mirror/%.owl: fetch
	cat upstream.ofn > $@
	echo upstream to $@ >> runs.txt

ifeq ($(MIR),true)
mirror/a.owl: own.ofn
	cat $< > $@
	echo own to $@ >> runs.txt
mirror/b.owl: own.ofn
	cat $< > $@
	echo own to $@ >> runs.txt
mirror/e.owl: own.ofn
	cat $< > $@
	echo own to $@ >> runs.txt
else
mirror/b.owl: other.ofn
	cat $< > $@
	echo other to $@ >> runs.txt
ifeq ($(BIG),true)
mirror/e.owl: own.ofn other.ofn
	cat other.ofn > $@
	echo other to $@ >> runs.txt
else
mirror/e.owl: small.ofn
	cat $< > $@
	echo small to $@ >> runs.txt
endif
endif

mirror/c.owl: own.ofn
	if [ $(IMP) = true ]; then cat own.ofn > $@; else cat other.ofn > $@; fi
	echo $(IMP) to $@ >> runs.txt

ifeq ($(BIG),true)
mirror/d.owl: own.ofn
	cat $< > $@
	echo own to $@ >> runs.txt
endif
