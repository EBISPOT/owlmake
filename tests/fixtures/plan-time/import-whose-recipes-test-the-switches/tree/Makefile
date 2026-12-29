# The recipes of a module and of its mirror test the switches, and the rules stand under
# every value of them. With `IMP=false` both recipes run and do nothing: the module stands,
# no mirror is fetched, and what needs the module is made again all the same.
MIR = true
IMP = true
IMPORTS = a b

out.txt:
	$(MAKE) IMP=false kept.txt
	echo "# again" >> runs.txt
	$(MAKE) IMP=false kept.txt
	echo "# a module that is not there" >> runs.txt
	$(MAKE) IMP=false later.txt
	echo "# a file cut from a mirror that is not there" >> runs.txt
	-$(MAKE) IMP=false cut.txt
	echo "# the switch on" >> runs.txt
	$(MAKE) -B kept.txt cut.txt
	echo "# a new source, the switch off" >> runs.txt
	$(MAKE) -W a.ofn IMP=false kept.txt
	echo "# a new source, the mirrors off" >> runs.txt
	$(MAKE) -W a.ofn MIR=false kept.txt
	ls imports mirror > $@
	cat runs.txt kept.txt >> $@

kept.txt: imports/a_import.owl
	cat $< > $@
	echo made $@ >> runs.txt
later.txt: imports/b_import.owl
	echo made $@ >> runs.txt
cut.txt: mirror/a.owl
	cat $< > $@
	echo made $@ >> runs.txt

imports/%_import.owl: mirror/%.owl
	if [ $(IMP) = true ]; then cat $< > $@ && echo made $@ >> runs.txt; fi

mirror/%.owl: %.ofn
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cat $< > $@ && echo made $@ >> runs.txt; fi
.PRECIOUS: mirror/%.owl
