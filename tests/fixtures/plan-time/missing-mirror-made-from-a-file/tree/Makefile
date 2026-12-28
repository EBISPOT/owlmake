# A mirror that only a pattern rule names is a file on the way to the module, and goes
# once the module is made. While it is not there, the module is made again only where
# what the mirror is made from is newer; what the mirror needs besides is made each time.
MIR = true
IMPORTS = a

out.txt:
	$(MAKE) imports/a_import.owl
	echo "# up to date" >> runs.txt
	$(MAKE) imports/a_import.owl
	$(MAKE) kept.txt
	$(MAKE) -W imports/a_import.owl imports/a_import.owl
	echo "# newer upstream" >> runs.txt
	touch -d '1 minute ago' imports/a_import.owl kept.txt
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
mirror/%.owl: upstream/%.ofn | mirror-%
	cat $< > $@
	echo made $@ >> runs.txt
.PHONY: mirror-a
mirror-a:
	echo named $@ >> runs.txt
endif
