# A mirror with a rule under each value of `MIR`. The one for `true` tests the switches in its
# recipe as well, so with the imports off it runs and fetches nothing. A mirror that such a rule
# leaves as it is keeps its age, and one that is there is left alone where nothing it is made from
# is newer, whatever its recipe does.
IMP = false
MIR = false
IMPORTS = a

out.txt:
	$(MAKE) MIR=true mirror/a.owl
	echo old > mirror/a.owl
	echo module > imports/a_import.owl
	touch -d '1 hour ago' mirror/a.owl
	$(MAKE) MIR=true mirror/a.owl
	$(MAKE) IMP=true mirror/a.owl
	touch -d '2 hours ago' mirror/a.owl
	touch -d '3 hours ago' up/a.ofn
	$(MAKE) MIR=true mirror/a.owl
	$(MAKE) IMP=true MIR=true imports/a_import.owl
	touch -d '1 hour ago' mirror/a.owl imports/a_import.owl
	touch up/a.ofn
	$(MAKE) MIR=true imports/a_import.owl
	touch -d '1 minute ago' imports/a_import.owl
	$(MAKE) IMP=true MIR=true imports/a_import.owl
	cat runs.txt mirror/a.owl imports/a_import.owl > $@

imports/a_import.owl: mirror/a.owl
	cp $< $@
	echo cut >> runs.txt

ifeq ($(MIR),true)
mirror/a.owl: up/a.ofn
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cp up/a.ofn $@; fi
	echo asked for $@ >> runs.txt
else
mirror/a.owl:
	@echo "Not refreshing $@"
endif
