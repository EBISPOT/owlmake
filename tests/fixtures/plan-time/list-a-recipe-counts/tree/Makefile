TSV =
COUNTED =
BESIDE =
CUT =
TWICE =
checked.txt: $(TSV)
	echo "$< of $^" > $@
counted.txt: $(COUNTED)
	echo "there are $(words $^)" > $@
beside.txt: $(BESIDE)
	cat data/a.tsv $^ $(MORE) > $@
cut.txt: $(CUT)
	echo "the names $(notdir $^)" > $@
twice.txt: $(TWICE)
	echo "each time $+" > $@
