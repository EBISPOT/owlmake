out.txt:
	$(MAKE) inner.txt WHO=$(WHO)
	cat inner.txt > $@
inner.txt:
	echo "inner=$(WHO)" > $@
