# A release makes the import modules its files are made from, and no other: the mirror of
# an import that no rule on the way names is not fetched.
ONT = x
SRC = x-edit.ofn
MIR = true
IMP = true
IMPORTS = a b
ASSETS = x.owl y.owl
RELEASE_ASSETS = $(ASSETS)

out.txt:
	$(MAKE) y.owl
	echo "# y.owl is made" >> runs.txt
	$(MAKE) x.owl y.owl
	echo "# x.owl is made" >> runs.txt
	$(MAKE) all_imports
	ls imports mirror > $@
	cat runs.txt >> $@

x.owl: $(SRC) imports/a_import.owl
	cat $^ > $@
y.owl: $(SRC)
	cat $< > $@

.PHONY: all_imports
all_imports: imports/a_import.owl imports/b_import.owl

ifeq ($(IMP),true)
imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
endif
.PRECIOUS: imports/%_import.owl mirror/%.owl

ifeq ($(MIR),true)
.PHONY: mirror-a mirror-b
mirror-a: upstream/a.ofn | tmp
	cp upstream/a.ofn tmp/mirror-a.owl
	echo fetched a >> runs.txt
mirror-b: upstream/b.ofn | tmp
	cp upstream/b.ofn tmp/mirror-b.owl
	echo fetched b >> runs.txt
mirror/%.owl: mirror-%
	cp tmp/mirror-$*.owl $@
endif

tmp:
	mkdir -p $@
