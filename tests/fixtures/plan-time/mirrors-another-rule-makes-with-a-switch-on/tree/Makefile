# The configuration has the switch off. A run that turns it on makes each of these mirrors
# by the rule there is then: `a` by a rule of its own in place of a pattern's, `b` by the
# one of the other half. `c` has none then, and is the file it is.
MIR = false
IMPORTS = a b c

out.txt:
	$(MAKE) MIR=true imports/a_import.owl imports/b_import.owl imports/c_import.owl
	cat imports/*_import.owl runs.txt > $@

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_import.owl mirror/%.owl

mirror/%.owl: %.other
	cat $< > $@
	echo other to $@ >> runs.txt

ifeq ($(MIR),true)
.PHONY: fetch
fetch:
	echo fetched >> runs.txt
mirror/a.owl: fetch
	cat upstream.ofn > $@
	echo upstream to $@ >> runs.txt
mirror/b.owl: upstream.ofn
	cat $< > $@
	echo upstream to $@ >> runs.txt
else
mirror/b.owl: other.ofn
	cat $< > $@
	echo other to $@ >> runs.txt
mirror/c.owl: other.ofn
	cat $< > $@
	echo other to $@ >> runs.txt
endif
