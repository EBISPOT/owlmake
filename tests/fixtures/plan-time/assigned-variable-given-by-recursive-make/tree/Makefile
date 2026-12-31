TSV = none.tsv
out.txt:
	$(MAKE) check TSV=data.tsv
	echo done > $@
check: $(TSV) rules.txt
	echo "checked $(TSV) of $^" > checked.txt
