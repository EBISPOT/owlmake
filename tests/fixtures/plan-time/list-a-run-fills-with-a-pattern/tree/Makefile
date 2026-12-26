TSV =
validate-tsv: $(TSV) | tmp
	for FILE in $< ; do echo "checked $$FILE" >> checked.txt ; done
	echo "all=$^ tsv=$(TSV)" >> checked.txt
tmp:
	mkdir -p $@
