# The rule of the mirror stands under MIR, which is off by default, and its recipe asks for IMP
# as it runs. Nothing else reads IMP, so a run may give it any value, with the mirrors off as
# this one has them and with the mirrors on.
IMP = true
MIR = false
IMPORTS = a

out.txt: imports/a_import.owl
	cat $< > $@
	touch -d '1 hour ago' mirror/a.owl
	$(MAKE) MIR=true mirror/a.owl
	cat mirror/a.owl >> $@

ifeq ($(MIR),true)
mirror/a.owl: up.ofn
	echo "looks at $@" >> runs.txt
	if [ $(IMP) = true ]; then cp up.ofn $@; fi
endif
imports/a_import.owl: mirror/a.owl
	cp $< $@
	echo "module" >> runs.txt
