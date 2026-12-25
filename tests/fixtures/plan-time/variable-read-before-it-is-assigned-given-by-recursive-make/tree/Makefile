first.txt: src.txt $(EXTRA)
	cat $^ > $@
EXTRA = axioms.txt
second.txt: src.txt $(EXTRA)
	cat $^ > $@
out.txt:
	$(MAKE) second.txt EXTRA=
	mv second.txt none.txt
	$(MAKE) first.txt second.txt EXTRA=other.txt
	mv first.txt other-first.txt
	mv second.txt other-second.txt
	$(MAKE) first.txt second.txt
	cat none.txt other-first.txt other-second.txt first.txt second.txt > $@
