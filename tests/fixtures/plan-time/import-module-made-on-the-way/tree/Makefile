# A module only a pattern reaches is a file on the way to another: made when that is out
# of date, removed after it, and no reason to make it again while it is not there. A
# module a rule names stays. So it is with the term list each is made from.
IMPORTS = a b

out.txt:
	$(MAKE) a-count.txt named.txt
	ls imports > $@
	$(MAKE) a-count.txt named.txt
	echo http://e.org/b/2 >> terms/b.txt
	touch -d '1 minute' terms/b.txt
	$(MAKE) a-count.txt named.txt
	$(MAKE) imports/a_import.owl
	ls imports >> $@

named.txt: imports/b_import.owl
	cat $< > $@
	echo made $@ >> runs.txt
imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	cat $< > $@
	echo made $@ >> runs.txt
imports/%_terms.txt: terms/%.txt
	cat $< > $@
	echo made $@ >> runs.txt
%-classes.txt: imports/%_import.owl
	cat $< > $@
	echo made $@ >> runs.txt
%-count.txt: %-classes.txt
	wc -l < $< > $@
	echo made $@ >> runs.txt
