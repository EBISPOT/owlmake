# A folder outside the repository that a run names, in the names a pattern rule makes and in what
# functions make of a name. A mirror is made from such a file as any other is.
RES ?= /nowhere/res

out.txt: a.cp b.cp mirror/ro.owl
	cat $^ > $@
	echo $(notdir $(filter %.cp,$^)) >> $@

%.cp: $(RES)/%.txt k.txt
	cat $^ > $@
	echo "$* $(notdir $<)" >> $@

mirror/ro.owl: $(RES)/ro.txt
	mkdir -p mirror
	cp $< $@
