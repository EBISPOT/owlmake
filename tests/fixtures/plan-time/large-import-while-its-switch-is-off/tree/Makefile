# The rules ODK 1.6.1 generates for an import marked `is_large` beside one that is not.
# The rule that fetches the mirror of `big` stands under `IMP_LARGE`, and the name it makes
# is phony whatever the switch is. `refresh-imports-excluding-large` cleans the mirrors away
# first, so it always fails: nothing fetches the mirror the module of `big` is cut from.
ONT = x
SRC = x-edit.ofn
MIR = true
IMP = true
IMP_LARGE = true

out.txt:
	$(MAKE) refresh-imports-excluding-large || echo "refresh-imports-excluding-large failed" >> runs.txt
	mkdir -p mirror tmp
	ls imports mirror tmp >> runs.txt
	cp kept.txt mirror/big.owl
	$(MAKE) all_imports IMP_LARGE=false
	cat imports/big_import.owl imports/small_import.owl >> runs.txt
	$(MAKE) mirror-big IMP_LARGE=false
	$(MAKE) refresh-imports MIR=false IMP_LARGE=false
	cat imports/big_import.owl imports/small_import.owl >> runs.txt
	cp runs.txt $@

.PHONY: all_imports refresh-imports refresh-imports-excluding-large clean mirror-big mirror-small
all_imports: imports/big_import.owl imports/small_import.owl

refresh-imports:
	$(MAKE) IMP=true MIR=true PAT=false IMP_LARGE=true clean all_imports

refresh-imports-excluding-large:
	$(MAKE) IMP=true MIR=true PAT=false IMP_LARGE=false clean all_imports

clean:
	rm -rf mirror/* tmp/*

mirror tmp:
	mkdir -p $@

ifeq ($(IMP),true)
imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo cut $@ >> runs.txt
endif

ifeq ($(MIR),true)
ifeq ($(IMP_LARGE),true)
mirror-big: | tmp
	echo fetching big >> runs.txt
	cp big.txt tmp/$@.owl
endif

mirror-small: | tmp
	echo fetching small >> runs.txt
	cp small.txt tmp/$@.owl

.PRECIOUS: mirror/%.owl
mirror/%.owl: mirror-% | mirror
	if [ -f tmp/mirror-$*.owl ]; then if cmp -s tmp/mirror-$*.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." && cp tmp/mirror-$*.owl $@; fi; fi
endif
