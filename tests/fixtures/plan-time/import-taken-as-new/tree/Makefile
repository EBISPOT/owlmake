# A module that the run takes as new (`-W`) is newer than what it is made from, and
# stands, there or not, also where it is the goal. Its term list and its mirror are
# made all the same. So stands a mirror while no rule fetches it; one that a rule
# fetches and stages is made from no file, and is put in place again.
MIR = true
IMPORTS = a b

out.txt:
	$(MAKE) imports/a_import.owl imports/b_import.owl
	cp runs.txt $@
	echo http://e.org/a/2 >> terms/a.txt
	echo "# another" >> upstream/a.ofn
	touch -d '1 minute' terms/a.txt upstream/a.ofn
	$(MAKE) -W imports/a_import.owl imports/a_import.owl
	cat imports/a_import.owl imports/a_terms.txt mirror/a.owl runs.txt >> $@
	echo "# another" >> upstream/b.ofn
	touch -d '2 minutes' upstream/b.ofn
	$(MAKE) -W mirror/b.owl mirror/b.owl
	cat mirror/b.owl tmp/mirror-b.owl runs.txt >> $@
	$(MAKE) -W mirror/b.owl imports/b_import.owl
	cat imports/b_import.owl mirror/b.owl runs.txt >> $@
	$(MAKE) MIR=false -W mirror/b.owl mirror/b.owl
	rm imports/a_import.owl mirror/b.owl
	$(MAKE) -W imports/a_import.owl imports/a_import.owl
	$(MAKE) MIR=false -W mirror/b.owl mirror/b.owl
	ls imports mirror >> $@
	cat runs.txt >> $@

imports/a_import.owl: mirror/a.owl imports/a_terms.txt
	cat $^ > $@
	echo made $@ >> runs.txt
imports/b_import.owl: mirror/b.owl imports/b_terms.txt
	cat $^ > $@
	echo made $@ >> runs.txt

imports/%_terms.txt: terms/%.txt
	cat $< > $@
	echo made $@ >> runs.txt

ifeq ($(MIR),true)
.PHONY: mirror-a mirror-b
mirror-a: upstream/a.ofn | tmp
	cp upstream/a.ofn tmp/mirror-a.owl
	echo fetched a >> runs.txt
mirror-b: upstream/b.ofn | tmp
	cp upstream/b.ofn tmp/mirror-b.owl
	echo fetched b >> runs.txt
mirror/%.owl: mirror-%
	cp tmp/mirror-$*.owl $@
.PRECIOUS: mirror/%.owl
endif

tmp:
	mkdir -p $@
