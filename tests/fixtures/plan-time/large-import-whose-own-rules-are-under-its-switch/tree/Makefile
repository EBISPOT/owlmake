# The rules ODK 1.7 generates for an import marked `is_large` beside one that is not. The
# rule of the mirror of `big` and that of its module stand under `IMP_LARGE`, and the
# target that fetches the mirror under no switch of its own. With the switch off a file of
# the two that is there is left as it is, and one that is not has no rule.
ONT = x
SRC = x-edit.ofn
MIR = true
IMP = true
IMP_LARGE = true

out.txt:
	$(MAKE) imports/big_import.owl IMP_LARGE=false || echo "big_import.owl has no rule" >> runs.txt
	$(MAKE) mirror/merged.owl IMP_LARGE=false || echo "merged.owl was not made" >> runs.txt
	mkdir -p mirror tmp
	ls mirror tmp >> runs.txt
	cp kept.txt imports/big_import.owl
	$(MAKE) refresh-imports-excluding-large
	ls imports mirror tmp >> runs.txt
	cp kept.txt mirror/big.owl
	$(MAKE) mirror/merged.owl IMP_LARGE=false
	cat mirror/merged.owl >> runs.txt
	$(MAKE) refresh-imports MIR=false IMP_LARGE=false
	cat imports/big_import.owl imports/small_import.owl >> runs.txt
	cp runs.txt $@

.PHONY: all_imports refresh-imports refresh-imports-excluding-large clean download-mirror-big download-mirror-small
all_imports: imports/big_import.owl imports/small_import.owl

refresh-imports:
	$(MAKE) IMP=true MIR=true PAT=false IMP_LARGE=true clean all_imports

refresh-imports-excluding-large:
	$(MAKE) IMP=true MIR=true PAT=false IMP_LARGE=false clean all_imports

clean:
	rm -rf mirror/* tmp/*

mirror tmp:
	mkdir -p $@

ifeq ($(MIR),true)
download-mirror-big: | tmp
	echo fetching big >> runs.txt
	cp big.txt tmp/$@.owl

ifeq ($(IMP_LARGE),true)
mirror/big.owl: download-mirror-big | mirror
	if [ -f tmp/download-mirror-big.owl ]; then cp tmp/download-mirror-big.owl $@; fi
endif
.PRECIOUS: mirror/big.owl

download-mirror-small: | tmp
	echo fetching small >> runs.txt
	cp small.txt tmp/$@.owl

mirror/small.owl: download-mirror-small | mirror
	if [ -f tmp/download-mirror-small.owl ]; then cp tmp/download-mirror-small.owl $@; fi
.PRECIOUS: mirror/small.owl

mirror/merged.owl: mirror/big.owl mirror/small.owl
	cat $^ > $@
.PRECIOUS: mirror/merged.owl
endif

ifeq ($(IMP),true)
ifeq ($(IMP_LARGE),true)
imports/big_import.owl: mirror/big.owl
	cat $< > $@
	echo cut $@ >> runs.txt
endif

imports/small_import.owl: mirror/small.owl
	cat $< > $@
	echo cut $@ >> runs.txt
endif
