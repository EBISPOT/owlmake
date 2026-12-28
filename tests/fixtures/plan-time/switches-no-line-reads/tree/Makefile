# No line reads IMP, MIR, PAT or COMP, so a run that names them builds what any run does:
# the module and the mirror that are not there (a), the mirror whose source is made on the
# way, its module and what else is made from it (b), and the module whose terms are (c).
IMPORTS = a b c

out.txt: all_imports from-mirror.txt
	cat from-mirror.txt $(patsubst %, imports/%_import.owl, $(IMPORTS)) > $@

all_imports: $(patsubst %, imports/%_import.owl, $(IMPORTS))

from-mirror.txt: mirror/b.owl
	cp $< $@

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	cp $< $@

imports/%_terms.txt: terms/%.txt
	cat $^ | sort | uniq > $@

# No rule makes mirror/c.owl: it is a file.
mirror/a.owl: a.fetched
	cp $< $@

mirror/b.owl: b.fetched
	cp $< $@

a.fetched:
	cp a.ofn $@

b.fetched:
	cp b.ofn $@

terms/a.txt terms/b.txt terms/c.txt:
	echo http://example.org/$(notdir $(basename $@)) > $@
