# `MIR=false` takes away the rules that stand under the switch. A mirror whose own rule
# stands outside it is made by that rule, which fetches it in every build.
MIR = true
IMP = true
IMPORTS = c cu

out.txt:
	$(MAKE) MIR=false imports/c_import.owl imports/cu_import.owl cu.txt
	cat imports/c_import.owl imports/cu_import.owl cu.txt runs.txt > $@

cu.txt: mirror/cu.owl
	cat $< > $@
	echo made $@ >> runs.txt

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_import.owl

.PHONY: download-mirror-cu
download-mirror-cu:
	cat upstream.ofn > tmp/cu.owl
	echo fetched cu >> runs.txt
mirror/cu.owl: download-mirror-cu
	cp tmp/cu.owl $@
	echo made $@ >> runs.txt

ifeq ($(MIR),true)
.PHONY: mirror-c
mirror-c:
	cat upstream.ofn > tmp/mirror-c.owl
	echo fetched c >> runs.txt
mirror/%.owl: mirror-%
	cp tmp/mirror-$*.owl $@
	echo made $@ >> runs.txt
.PRECIOUS: mirror/%.owl
endif
