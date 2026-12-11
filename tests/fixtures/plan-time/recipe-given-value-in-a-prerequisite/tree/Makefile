TSV =
out.txt:
	$(MAKE) check TSV=data.tsv
	cat checked.txt > $@
check: $(TSV)
	echo "checked $(TSV)" > checked.txt
