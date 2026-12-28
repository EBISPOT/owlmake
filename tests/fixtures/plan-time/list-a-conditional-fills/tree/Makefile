ifeq ($(MODE),fast)
TSV = data/a.tsv
endif
out.txt: $(TSV)
	echo "from=$^" > $@
GIVEN =
ifeq ($(MODE),fast)
GIVEN = data/b.tsv
endif
second.txt: $(GIVEN)
	echo "from=$^" > $@
