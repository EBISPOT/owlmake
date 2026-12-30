# The recipes of these mirrors start a make that reads another file, or one in another
# directory: `a` with the mirrors on, `b` and `c` by the rules there are with them off. Each
# is a build of its own, with a plan file of its own.
MIR = true
IMP = true
IMPORTS = a b c

out.txt: imports/a_import.owl
	$(MAKE) MIR=false imports/b_import.owl imports/c_import.owl
	cat imports/*_import.owl runs.txt > $@

imports/%_import.owl: mirror/%.owl
	cat $< > $@
.PRECIOUS: imports/%_import.owl mirror/%.owl

ifeq ($(MIR),true)
mirror/a.owl: own.ofn
	$(MAKE) -f sub.mk part.ofn
	cat part.ofn > $@
mirror/b.owl mirror/c.owl: own.ofn
	cat $< > $@
	echo own to $@ >> runs.txt
else
mirror/b.owl: other.ofn
	$(MAKE) -f other.mk part-b.ofn
	cat part-b.ofn > $@
mirror/c.owl: small.ofn
	cd diffs && $(MAKE) part.ofn
	cat diffs/part.ofn > $@
endif
