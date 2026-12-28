out.txt: $(LATER)
	echo "all=$^ later=$(LATER)" > $@
LATER = data/b.tsv
second.txt: $(EMPTY)
	echo "all=$^ empty=$(EMPTY)" > $@
EMPTY =
