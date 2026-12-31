TSV = none.tsv
ALL_TSV_FILES = $(wildcard data/*.tsv)
validate-tsv: $(TSV)
	for FILE in $< ; do echo "checked $$FILE" >> checked.txt ; done
	echo "first=$<" >> checked.txt
out.txt: $(ALL_TSV_FILES)
	$(MAKE) validate-tsv TSV="$^"
	cat checked.txt > $@
