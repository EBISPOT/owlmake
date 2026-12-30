# With MIR off a rule for any mirror says that it is not refreshed, and makes none. What a
# recipe makes without the mirror is made, for an import and for a file of the build's own,
# and what reads the mirror fails. `c` has such a rule of its own, `d` one that writes a line
# elsewhere, and the recipe of `e` asks for the switch as it runs.
MIR = true
IMPORTS = a b c d

out.txt:
	-sh keep-what-is-said.sh MIR=false all_imports
	-sh keep-what-is-said.sh MIR=false from-e.txt from-f.txt
	-$(MAKE) MIR=false imports/b_import.owl
	ls imports > $@
	grep Not said.txt >> $@
	cat runs.txt >> $@

all_imports: imports/a_import.owl imports/c_import.owl imports/d_import.owl
imports/a_import.owl imports/c_import.owl imports/d_import.owl: imports/%_import.owl: mirror/%.owl
	echo "made $@" >> runs.txt
	echo "Ontology(<http://example.org/$*>)" > $@
imports/b_import.owl: mirror/b.owl
	cat $< > $@
from-e.txt from-f.txt: from-%.txt: mirror/%.owl
	echo "made $@" >> runs.txt
	echo $* > $@

mirror/e.owl:
	if [ $(MIR) = true ]; then cat up.ofn > $@; fi

ifeq ($(MIR),true)
mirror/a.owl mirror/b.owl mirror/c.owl mirror/d.owl mirror/f.owl: up.ofn
	cat $< > $@
else
mirror/%.owl:
	@echo "Not refreshing $@ because the mirrors are off (MIR=$(MIR))."
mirror/c.owl:
	@echo "Not refreshing $@."
mirror/d.owl:
	@echo "Not refreshing $@."
	echo "looked at $@" >> runs.txt
endif
