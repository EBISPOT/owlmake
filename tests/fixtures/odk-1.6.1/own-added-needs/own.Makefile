# Each of these adds prerequisites, and no recipe, to a target the standard build
# makes by a pattern rule: a report, a subset and an import module.
$(REPORTDIR)/$(SRC)-obo-report.tsv: notes.txt
$(SUBSETDIR)/slim.owl: $(SRC) | $(TMPDIR)
$(IMPORTDIR)/go_import.owl: $(SRC)

notes.txt:
	echo "Checked by hand" > $@

# And this one to a target its own pattern rule makes from them all.
$(TMPDIR)/%.list: $(SUBSETDIR)/%.tsv | $(TMPDIR)
	cat $^ > $@
$(TMPDIR)/slim.list: notes.txt $(SUBSETDIR)/slim.tsv
test: $(TMPDIR)/slim.list
