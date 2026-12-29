TSV = none.tsv
out.txt: rest.txt
	$(MAKE) check TSV=data.tsv
	echo done > $@
check: $(TSV)
	echo "checked $(TSV) of $<" >> checked.txt
rest.txt: $(TSV)
	cat $< > $@
