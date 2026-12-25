first.txt: src.txt $(EXTRA)
	cat $^ > $@
EXTRA = axioms.txt
second.txt: src.txt $(EXTRA)
	cat $^ > $@
out.txt: first.txt second.txt
	cat $^ > $@
