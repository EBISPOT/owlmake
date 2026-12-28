# A run that fetches the mirrors makes the one of a plain rule as it makes any file: where
# it is not there, or is older than what its rule is made from. The one a phony rule
# fetches is fetched by every run.
IMP = true
MIR = true
IMPORTS = a b

out.txt:
	$(MAKE) modules
	echo again >> runs.txt
	$(MAKE) modules
	echo '# a new term' >> terms/a.txt
	$(MAKE) MIR=true modules
	cat runs.txt imports/a_import.owl imports/b_import.owl > $@

.PHONY: modules
modules: imports/a_import.owl imports/b_import.owl

ifeq ($(IMP),true)
imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
endif

ifeq ($(MIR),true)
mirror/a.owl: terms/a.txt
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cat upstream/a.ofn $< > $@; fi
	echo made $@ >> runs.txt

.PHONY: mirror-b
mirror-b:
	cat upstream/b.ofn > tmp/mirror-b.owl
	echo fetched b >> runs.txt

mirror/%.owl: mirror-%
	if cmp -s tmp/mirror-$*.owl $@; then echo identical; else cp tmp/mirror-$*.owl $@; fi
endif
