# With the mirrors' rules off, the mirror that `pat/a_import.owl` would be made from has no
# rule and is not there, so the pattern rule does not apply and the file stands. The rule's
# recipe does nothing then, and it is the rule for the name all the same: with a mirror
# there it runs, and leaves the file as it is.
# The last make takes `a.ofn` as new, so that it makes the same whichever file of the tree
# is the older.
IMP = true
MIR = true
IMPORTS = a

out.txt:
	$(MAKE) MIR=false x.txt
	$(MAKE) MIR=false IMP=false y.txt
	mkdir mirror && cp a.ofn mirror/a.owl
	$(MAKE) MIR=false z.txt
	$(MAKE) -W a.ofn z.txt
	cat x.txt y.txt z.txt > $@

x.txt y.txt z.txt: pat/a_import.owl
	cp $< $@

pat/%_import.owl: mirror/%.owl
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cp $< $@; fi
imports/%_import.owl: mirror/%.owl
	cp $< $@

ifeq ($(MIR),true)
mirror/%.owl: %.ofn
	mkdir -p mirror && cp $< $@
.PRECIOUS: mirror/%.owl
endif
ifeq ($(IMP),true)
other.txt: a.ofn
	cp $< $@
endif
