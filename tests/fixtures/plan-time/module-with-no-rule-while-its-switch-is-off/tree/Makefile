# IMP is off by default and the rule of the module stands under it, so a run that does not
# turn it on has no rule for the module. With none there `all_imports` fails.
IMP = false
IMPORTS = a

out.txt:
	$(MAKE) all_imports || echo "no rule makes the module" >> runs.txt
	$(MAKE) IMP=true all_imports
	$(MAKE) all_imports
	echo "it is there now" >> runs.txt
	cat imports/a_import.owl runs.txt > $@

.PHONY: all_imports
all_imports: imports/a_import.owl
ifeq ($(IMP),true)
imports/a_import.owl: mirror/a.owl
	cp $< $@
	echo "made $@" >> runs.txt
endif
