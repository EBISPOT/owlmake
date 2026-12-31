# A list the rest of the rules read, and a standard variable with another value.
TERM_FILES = $(TMPDIR)/terms.txt $(TMPDIR)/labels.txt
REPORTS = basic-report

$(TMPDIR)/terms.txt: $(SRC) | $(TMPDIR)
	grep '^Declaration' $< | sort > $@
