# A mirror is read as it stands where the pattern rule that would make it has nothing to
# make it from. One whose file is there, or that another rule makes, is made by it.
MIR = true
IMPORTS = c d e

out.txt:
	$(MAKE) imports/c_import.owl imports/d_import.owl imports/e_import.owl
	echo "# up to date" >> runs.txt
	$(MAKE) imports/c_import.owl mirror/c.owl
	echo "# made again" >> runs.txt
	$(MAKE) -B imports/c_import.owl mirror/c.owl
	cat imports/c_import.owl imports/d_import.owl imports/e_import.owl runs.txt > $@

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_import.owl

mirror/%.owl: %.fetched
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: mirror/%.owl

e.fetched: e.source
	cat $< > $@
	echo made $@ >> runs.txt
