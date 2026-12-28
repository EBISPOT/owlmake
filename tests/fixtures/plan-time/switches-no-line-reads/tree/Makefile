# No line reads IMP, MIR, PAT or COMP, so a run that names them builds what any run does:
# the module that is not there, the one older than its terms, the mirror older than its
# source, and what is made from it.
IMPORTS = a b c

out.txt: ages.txt all_imports from-mirror.txt
	cat order.log from-mirror.txt > $@

# The mirror of b is older than its source, and the module of c older than its terms.
ages.txt:
	touch -t 200101010000 c.ofn mirror/b.owl imports/c_import.owl
	echo set > $@

all_imports: $(patsubst %, imports/%_import.owl, $(IMPORTS))

from-mirror.txt: mirror/b.owl
	echo $@ >> order.log
	cp $< $@

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	echo $@ >> order.log
	cp $< $@

imports/%_terms.txt: terms/%.txt
	cat $^ | sort | uniq > $@

.PRECIOUS: mirror/%.owl
mirror/%.owl: %.ofn
	echo $@ >> order.log
	cp $< $@
