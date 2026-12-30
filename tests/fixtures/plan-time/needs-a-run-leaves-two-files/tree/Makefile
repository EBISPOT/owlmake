# Two of the names a target needs are one file where a run gives `X` the name of the other.
X ?= a

out.txt: $(X).txt b.txt
	cat $^ > $@
	echo "all: $+" >> $@
	echo "newer: $?" >> $@
	echo "how many: $(words $^)" >> $@
	echo "the others:$(foreach file,$(wordlist 2,$(words $^),$^), $(file))" >> $@
	echo $(addprefix -i ,$^) >> $@
	if [ $(words $^) = 1 ]; then echo one file >> $@; else echo two files >> $@; fi

last.txt: b.txt | $(X).txt
	echo "$^ and [$|]" > $@
