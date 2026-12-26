# `-B` makes a module and its mirror again however new they are, whichever target needs
# them. With the mirrors' rules off, the mirror stands and the module is made from it.
MIR = true
IMPORTS = a

out.txt:
	$(MAKE) kept.txt
	echo "# up to date" >> runs.txt
	$(MAKE) kept.txt
	echo "# -B" >> runs.txt
	$(MAKE) -B kept.txt
	echo "# -B, the module" >> runs.txt
	$(MAKE) -B imports/a_import.owl
	echo "# -B, the mirrors' rules off" >> runs.txt
	$(MAKE) -B MIR=false kept.txt
	cp runs.txt $@

kept.txt: imports/a_import.owl
	cat $< > $@
	echo made $@ >> runs.txt

imports/a_import.owl: mirror/a.owl
	cat $< > $@
	echo made $@ >> runs.txt

ifeq ($(MIR),true)
mirror/a.owl: upstream/a.ofn
	cat $< > $@
	echo made $@ >> runs.txt
endif
