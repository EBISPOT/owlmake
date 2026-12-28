# With the imports' rules off, a module that is there stands, and nothing makes one that is
# not: a run that asks for it fails.
IMP = true
IMPORTS = a b

out.txt:
	$(MAKE) IMP=false imports/a_import.owl
	echo "a stands" > runs.txt
	-$(MAKE) IMP=false imports/b_import.owl && echo "b is there" >> runs.txt
	$(MAKE) imports/b_import.owl
	ls imports > $@
	cat runs.txt >> $@

ifeq ($(IMP),true)
imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
endif
.PRECIOUS: imports/%_import.owl
