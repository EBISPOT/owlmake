# A file the run takes as new needs no rule and need not be there. Named as a goal, there is
# nothing to be done for it.
MIR = true
IMPORTS = a

out.txt: a.ofn
	$(MAKE) -W gone.txt gone.txt
	$(MAKE) -W gone.txt ./gone.txt
	$(MAKE) MIR=false -W mirror/a.owl mirror/a.owl
	-$(MAKE) gone.txt && echo made > made.txt
	test ! -e gone.txt && test ! -e made.txt && test ! -e mirror && cp a.ofn $@

imports/a_import.owl: mirror/a.owl
	cat $< > $@

ifeq ($(MIR),true)
mirror/a.owl: a.ofn
	mkdir -p mirror
	cat $< > $@
endif
