# Two release files and two import modules, one of which cannot be made. The first file
# needs both. Under `-k` the other module and the file that needs it alone are made.
ONT = x
SRC = x-edit.ofn
MIR = true
IMP = true
IMPORTS = a b
ASSETS = x.owl y.owl
RELEASE_ASSETS = $(ASSETS)

out.txt:
	-$(MAKE) x.owl y.owl
	echo "# under -k" >> runs.txt
	-$(MAKE) -k x.owl y.owl
	ls imports mirror > $@
	cat runs.txt y.owl >> $@

x.owl: $(SRC) imports/a_import.owl imports/b_import.owl
	cat $^ > $@
	echo made $@ >> runs.txt
y.owl: $(SRC) imports/b_import.owl
	cat $^ > $@
	echo made $@ >> runs.txt

ifeq ($(IMP),true)
imports/a_import.owl: mirror/a.owl
	echo cutting $@ >> runs.txt
	false
	cat $< > $@
imports/b_import.owl: mirror/b.owl
	echo cutting $@ >> runs.txt
	cat $< > $@
endif

ifeq ($(MIR),true)
mirror/a.owl: a.ofn
	cat $< > $@
mirror/b.owl: b.ofn
	cat $< > $@
endif
