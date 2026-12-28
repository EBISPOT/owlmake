# One module holds what is imported of every product, and no rule makes one of a product
# alone: `imports/a_import.owl` is a file of the repository, and there is no other.
IMP = true
MIR = true
IMPORTS = a b
IMPORT_ROOTS = imports/merged_import
IMPORT_FILES = $(foreach n,$(IMPORT_ROOTS),$(n).owl)

out.txt:
	$(MAKE) refresh-a
	$(MAKE) refresh-b || echo no module of b >> runs.txt
	$(MAKE) refresh-merged
	cat runs.txt imports/a_import.owl imports/merged_import.owl > $@

.PHONY: refresh-%
refresh-%:
	$(MAKE) --assume-new=imports/$*_terms.txt IMP=true MIR=true imports/$*_import.owl

ifeq ($(IMP),true)
imports/merged_import.owl: mirror/merged.owl imports/a_terms.txt imports/b_terms.txt
	cat $^ > $@
	echo made $@ >> runs.txt
endif

ifeq ($(MIR),true)
.PHONY: mirror-a mirror-b
mirror-a mirror-b: mirror-%:
	cat upstream/$*.ofn > tmp/$@.owl
	echo fetched $* >> runs.txt

mirror/merged.owl: mirror/a.owl mirror/b.owl
	cat $^ > $@

mirror/%.owl: mirror-%
	if cmp -s tmp/mirror-$*.owl $@; then echo identical; else cp tmp/mirror-$*.owl $@; fi
endif
