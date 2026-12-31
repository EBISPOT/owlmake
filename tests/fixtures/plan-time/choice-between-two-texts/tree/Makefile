# Which text each gives is known when the recipe is about to run, and only the commands
# of the text taken run.
MADE := $(if $(shell cat flag.txt),$(shell echo set >> runs.txt; echo set),$(shell echo unset >> runs.txt; echo unset))

out.txt: flag.txt
	echo "$(MADE) $(if $(wildcard data/*.tsv),some,none) $(or $(shell cat flag.txt),empty) $(and $(wildcard data/a.tsv),$(shell cat flag.txt),both)" > $@
	echo $(addprefix in-,$(if $(wildcard data/a.tsv),a b,c)) $(if $(shell cat flag.txt),$(shell echo yes >> runs.txt; echo yes),$(shell echo no >> runs.txt; echo no)) >> $@
