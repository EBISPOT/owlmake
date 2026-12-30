# The rule of the mirror stands under MIR, which is off by default, and its recipe asks for IMP
# as it runs. Nothing else reads IMP, so a run with the mirrors off may give it any value, and
# one that turns them on with the imports off has the recipe do nothing.
IMP = true
MIR = false
IMPORTS = a

out.txt:
	$(MAKE) IMP=false all
	$(MAKE) MIR=true IMP=false all || echo "there is no mirror" >> runs.txt
	$(MAKE) MIR=true all
	cat imports/a_import.owl runs.txt > $@

.PHONY: all
all: started.txt
ifeq ($(MIR),true)
all: imports/a_import.owl
mirror/a.owl: up.ofn
	echo "looks at $@" >> runs.txt
	if [ $(IMP) = true ]; then cp up.ofn $@; fi
endif
started.txt:
	echo "started" >> runs.txt
	touch $@
imports/a_import.owl: mirror/a.owl
	cp $< $@
	echo "module" >> runs.txt
