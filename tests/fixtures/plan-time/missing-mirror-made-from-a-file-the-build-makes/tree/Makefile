# A mirror that only a pattern rule names, made from a file another rule makes. A run that
# takes the module as new makes that file and leaves the mirror unmade, and the module as it is.
MIR = true
IMPORTS = a

out.txt:
	$(MAKE) kept.txt
	echo "# got.txt is gone and its source is newer" >> runs.txt
	touch -d '1 minute ago' imports/a_import.owl kept.txt
	rm got.txt
	$(MAKE) -W imports/a_import.owl kept.txt
	echo "# the module is not taken as new" >> runs.txt
	$(MAKE) kept.txt
	ls mirror imports > $@
	cat runs.txt >> $@

kept.txt: imports/a_import.owl
	cat $< > $@
	echo made $@ >> runs.txt

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_import.owl

ifeq ($(MIR),true)
mirror/%.owl: got.txt
	cat $< > $@
	echo made $@ >> runs.txt
endif

got.txt: a.ofn
	cat $< > $@
	echo made $@ >> runs.txt
