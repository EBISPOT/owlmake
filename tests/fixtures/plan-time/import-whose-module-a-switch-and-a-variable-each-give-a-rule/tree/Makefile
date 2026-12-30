# A module has one rule under the switch of the imports and another under a variable of its
# own, each in place of the one there is without. What the second needs has rules under that
# variable alone.
IMP = true
MIR = true
W_REFRESH ?= false
IMPORTS = w

out.txt:
	$(MAKE) imports/w_import.owl
	$(MAKE) IMP=false imports/w_import.owl
	cp imports/w_import.owl first.txt
	$(MAKE) W_REFRESH=true IMP=true MIR=false imports/w_import.owl
	cat first.txt imports/w_import.owl runs.txt > $@

ifeq ($(IMP),true)
imports/%_import.owl: mirror/%.owl
	echo made $@ from $^ >> runs.txt
	cat $^ > $@
imports/w_import.owl: mirror/w.owl
	echo to be replaced
	false
endif

mirror/w.owl: | mirror
	echo "skipped $@"
mirror:
	mkdir -p $@

ifeq ($(W_REFRESH),true)
labels.txt: terms.txt
	sed 's/^/label of /' $< > $@
imports/w_import.owl: labels.txt
	echo made $@ from $^ >> runs.txt
	cat $< > $@
else
imports/w_import.owl:
	@echo the committed $@ is used
endif
