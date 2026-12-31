# The one module of every import is made where the release first needs it. One that cannot be
# made leaves the files made before it, and under `-k` those that do not need it.
ONT = x
SRC = x-edit.ofn
MIR = true
IMP = true
IMPORTS = a b
IMPORT_ROOTS = imports/merged_import
IMPORT_FILES = $(foreach n,$(IMPORT_ROOTS), $(n).owl)
ASSETS = x.owl y.owl z.owl
RELEASE_ASSETS = $(ASSETS)

out.txt:
	-$(MAKE) $(ASSETS)
	echo "# under -k" >> runs.txt
	-$(MAKE) -k $(ASSETS)
	echo "# one that can be made" >> runs.txt
	touch ready.txt
	$(MAKE) $(ASSETS)
	echo "# a new source" >> runs.txt
	$(MAKE) -W a.ofn $(ASSETS)
	echo "# a new source, the switch off" >> runs.txt
	$(MAKE) IMP=false -W a.ofn $(ASSETS)
	cat runs.txt $(ASSETS) > $@

all_imports: $(IMPORT_FILES)
x.owl: $(SRC)
	cat $< > $@
	echo made $@ >> runs.txt
y.owl: $(SRC) imports/merged_import.owl
	cat $^ > $@
	echo made $@ >> runs.txt
z.owl: $(SRC)
	cat $< > $@
	echo made $@ >> runs.txt

ifeq ($(IMP),true)
mirror/merged.owl: mirror/a.owl mirror/b.owl
	cat $^ > $@
	echo made $@ >> runs.txt
imports/merged_import.owl: mirror/merged.owl
	echo cutting $@ >> runs.txt
	test -f ready.txt
	cat $< > $@
endif

ifeq ($(MIR),true)
mirror/a.owl: a.ofn
	cat $< > $@
	echo made $@ >> runs.txt
mirror/b.owl: b.ofn
	cat $< > $@
	echo made $@ >> runs.txt
endif
