out.txt: $(firstword $(wildcard *.in)) $(lastword $(wildcard old/*.tsv))
	cat $^ > $@
	echo "$< of $(words $^), $(firstword $(wildcard *.none))" >> $@
