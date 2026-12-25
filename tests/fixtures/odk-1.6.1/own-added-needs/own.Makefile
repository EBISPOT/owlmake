# Each of these adds prerequisites, and no recipe, to a target the standard build
# makes by a pattern rule: a report, a subset and an import module.
$(REPORTDIR)/$(SRC)-obo-report.tsv: notes.txt
$(SUBSETDIR)/slim.owl: $(SRC) | $(TMPDIR)
$(IMPORTDIR)/go_import.owl: $(SRC)
# The files of a folder, whichever there are.
$(SUBSETDIR)/slim.tsv: $(wildcard notes/*.txt)

notes.txt:
	echo "Checked by hand" > $@

# And this one to a target its own pattern rule makes from them all.
$(TMPDIR)/%.list: $(SUBSETDIR)/%.tsv | $(TMPDIR)
	cat $^ > $@
$(TMPDIR)/slim.list: notes.txt $(SUBSETDIR)/slim.tsv
test: $(TMPDIR)/slim.list

# The files of a folder again, for a pattern rule with nothing of its own to need:
# what it reads first is the first of them.
$(TMPDIR)/%.first: | $(TMPDIR)
	cp $< $@
$(TMPDIR)/notes.first: $(wildcard notes/*.txt)
test: $(TMPDIR)/notes.first
