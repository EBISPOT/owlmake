TSV = none.tsv
ALL_TSV_FILES = $(wildcard data/*.tsv)
validate-tsv: $(TSV) rules.txt
	for FILE in $^ ; do echo "checked $$FILE" >> checked.txt ; done
out.txt: $(ALL_TSV_FILES)
	$(MAKE) validate-tsv TSV="$^"
	cat checked.txt > $@
