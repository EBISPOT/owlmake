# A mirror that cannot be made ends the build, and the module's term list is not made.
# Under `-k` the list is made all the same, and so is what comes after the module.
MIR = true
IMPORTS = a b

out.txt:
	-$(MAKE) imports/a_import.owl imports/b_import.owl
	echo "# under -k" >> runs.txt
	-$(MAKE) -k imports/a_import.owl imports/b_import.owl
	ls imports mirror > $@
	cat runs.txt >> $@

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	cat $^ > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_import.owl mirror/%.owl

imports/a_terms.txt imports/b_terms.txt: terms.txt
	cat $< > $@
	echo made $@ >> runs.txt

mirror/a.owl: a.ofn
	echo fetching $@ >> runs.txt
	false
	cat $< > $@
mirror/b.owl: b.ofn
	echo fetching $@ >> runs.txt
	cat $< > $@
