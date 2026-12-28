# The configuration leaves the mirrors' rules off, and neither the mirror nor the module
# is there. A run that turns the rules on makes both, and the release of them.
ONT = x
SRC = x-edit.ofn
MIR = false
IMPORTS = a
ASSETS = x.owl
RELEASE_ASSETS = $(ASSETS)

out.txt:
	$(MAKE) MIR=true x.owl
	cat runs.txt x.owl > $@

x.owl: $(SRC) imports/a_import.owl
	cat $^ > $@

imports/a_import.owl: mirror/a.owl
	cat $< > $@
	echo made $@ >> runs.txt

ifeq ($(MIR),true)
mirror/a.owl: upstream/a.ofn
	cat $< > $@
	echo made $@ >> runs.txt
endif
