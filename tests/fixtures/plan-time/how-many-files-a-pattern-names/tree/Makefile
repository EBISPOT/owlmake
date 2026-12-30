out.txt: $(wildcard *.in)
	echo $(words $^) of them, $(words $(wildcard *.in) more) with one more > $@
	if [ $(words $(filter-out a.in,$^)) -gt 1 ]; then echo several >> $@; fi
