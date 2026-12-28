# A run that fetches the mirrors makes the one of a plain rule as it makes any file: where
# it is not there, or is older than what its rule is made from. The one a phony rule
# fetches is fetched by every run, also where the last thing its recipe does is a `convert`.
ROBOT = robot
TMPDIR = tmp
MIRRORDIR = mirror
IMP = true
MIR = true
IMPORTS = a b c

out.txt:
	$(MAKE) modules
	echo again >> runs.txt
	$(MAKE) modules
	echo '# a new term' >> terms/a.txt
	$(MAKE) MIR=true modules
	cat runs.txt imports/a_import.owl imports/b_import.owl imports/c_import.owl > $@

.PHONY: modules
modules: imports/a_import.owl imports/b_import.owl imports/c_import.owl

ifeq ($(IMP),true)
imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
endif

ifeq ($(MIR),true)
mirror/a.owl: terms/a.txt
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cat upstream/a.ofn $< > $@; fi
	echo made $@ >> runs.txt

.PHONY: mirror-b mirror-c
mirror-b:
	cat upstream/b.ofn > $(TMPDIR)/mirror-b.owl
	echo fetched b >> runs.txt

mirror-c:
	echo fetched c >> runs.txt
	$(ROBOT) convert -i upstream/c.ofn -o $(TMPDIR)/mirror-c.owl

mirror/%.owl: mirror-%
	if [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." &&\
		cp $(TMPDIR)/mirror-$*.owl $@; fi; fi
endif
