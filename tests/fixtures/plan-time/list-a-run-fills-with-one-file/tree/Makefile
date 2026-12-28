TMPDIR = tmp
TSV=
.PHONY: validate-tsv
validate-tsv: $(TSV) | $(TMPDIR)
	for FILE in $< ; do \
		sh check.sh $$FILE > $(TMPDIR)/validate.txt; \
		if [ -s $(TMPDIR)/validate.txt ]; then cat $(TMPDIR)/validate.txt && exit 1; fi ; \
	done
$(TMPDIR):
	mkdir -p $@
