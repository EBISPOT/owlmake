TMPDIR = tmp
TSV=
ALL_TSV_FILES=$(wildcard data/*.tsv)
$(TMPDIR):
	mkdir -p $@
validate-tsv: $(TSV) | $(TMPDIR)
	for FILE in $< ; do \
		sh check.sh $$FILE > $(TMPDIR)/validate.txt; \
		if [ -s $(TMPDIR)/validate.txt ]; then cat $(TMPDIR)/validate.txt && exit 1; fi ; \
	done
validate-all-tsv: $(ALL_TSV_FILES)
	$(MAKE) validate-tsv TSV="$^"
