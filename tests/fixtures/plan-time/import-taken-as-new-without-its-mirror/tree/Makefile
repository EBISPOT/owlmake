# A module that the run takes as new (`-W`) stands, unless its mirror is missing and
# is a file that only pattern rules name and that a phony target makes. The module of
# `a` is then made again. The mirror of `b` is named by a rule of its own, and is made
# without the module.
MIR = true
IMPORTS = a b

out.txt:
	$(MAKE) imports/a_import.owl imports/b_import.owl
	cp runs.txt $@
	rm mirror/a.owl mirror/b.owl
	$(MAKE) -W imports/a_import.owl imports/a_import.owl
	echo "# a is made" >> runs.txt
	$(MAKE) -W imports/b_import.owl imports/b_import.owl
	echo "# b stands" >> runs.txt
	$(MAKE) -W imports/a_import.owl imports/a_import.owl
	echo "# a stands beside its mirror" >> runs.txt
	rm mirror/a.owl
	$(MAKE) -W imports/a_import.owl all_imports
	echo "# a is made" >> runs.txt
	cat runs.txt >> $@

.PHONY: all_imports
all_imports: imports/a_import.owl imports/b_import.owl

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	cat $^ > $@
	echo made $@ >> runs.txt

imports/%_terms.txt: terms/%.txt
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_terms.txt

ifeq ($(MIR),true)
.PHONY: mirror-a mirror-b
mirror-a: upstream/a.ofn | tmp
	cp upstream/a.ofn tmp/mirror-a.owl
	echo fetched a >> runs.txt
mirror-b: upstream/b.ofn | tmp
	cp upstream/b.ofn tmp/mirror-b.owl
	echo fetched b >> runs.txt
mirror/%.owl: mirror-% | mirror
	cp tmp/mirror-$*.owl $@
.PRECIOUS: mirror/%.owl
kept.txt: mirror/b.owl
	cp $< $@
endif

tmp mirror:
	mkdir -p $@
