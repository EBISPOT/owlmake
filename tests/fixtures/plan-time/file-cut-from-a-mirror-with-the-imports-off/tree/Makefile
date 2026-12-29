# `IMP=false` takes away the rules that stand under the switch and no others. A file cut
# from a mirror and a module, each with a rule outside it, are made. A release file that
# needs one the switch does cover is not.
ONT = x
SRC = x-edit.ofn
MIR = true
IMP = true
IMPORTS = a b
ASSETS = x.owl y.owl
RELEASE_ASSETS = $(ASSETS)

out.txt:
	$(MAKE) IMP=false x.owl
	echo "# a file the switch covers" >> runs.txt
	-$(MAKE) IMP=false y.owl
	echo "# the switch on" >> runs.txt
	$(MAKE) y.owl
	ls imports mirror > $@
	cat runs.txt x.owl >> $@

x.owl: $(SRC) cut.txt imports/a_import.owl
	cat $^ > $@
	echo made $@ >> runs.txt
y.owl: $(SRC) cut-too.txt
	cat $^ > $@
	echo made $@ >> runs.txt

cut.txt: mirror/a.owl
	cat $< > $@
	echo made $@ >> runs.txt
imports/a_import.owl: mirror/a.owl
	cat $< > $@
	echo made $@ >> runs.txt

ifeq ($(IMP),true)
cut-too.txt: mirror/a.owl
	cat $< > $@
	echo made $@ >> runs.txt
imports/b_import.owl: mirror/b.owl
	cat $< > $@
	echo made $@ >> runs.txt
endif

ifeq ($(MIR),true)
mirror/a.owl: a.ofn
	cat $< > $@
	echo made $@ >> runs.txt
mirror/b.owl: a.ofn
	cat $< > $@
	echo made $@ >> runs.txt
endif
