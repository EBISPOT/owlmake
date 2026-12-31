# What a target needs is a list a run fills. A recipe counts its names, and takes the first or
# the last of them; a target needs those of one kind, or all but some. One that the run gives
# twice is there twice where the recipe asks for each as it is given.
TSV =
SKIP = b.txt last.dat
all: said.txt texts.txt others.txt given.txt

said.txt: $(TSV)
	echo "$(words $^) from $(firstword $^) to $(lastword $^)" > $@
	if [ $(words $^) -gt 1 ]; then echo several >> $@; fi

texts.txt: $(filter %.txt,$(TSV))
	cat $^ > $@

others.txt: $(filter-out $(SKIP),$(TSV))
	echo $(words $^) $^ > $@

given.txt: $(TSV)
	echo "$(words $+): $+" > $@

%.dat:
	echo "$@" > $@
