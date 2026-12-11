## Customize Makefile settings for spelled

# A script of the ontology directory, and one beside it, each run by its path.
reports/own-terms.txt: $(SRC)
	./list-terms.sh $< > $@

reports/coverage.txt: $(SRC)
	./$(SCRIPTSDIR)/coverage.sh $< > $@

# A file moved into place under a name spelled from the directory itself.
spelled-labels.tsv: $(SRC)
	$(ROBOT) export -i $< --header "ID|LABEL" --export $(TMPDIR)/labels.tsv
	mv $(TMPDIR)/labels.tsv ./spelled-labels.tsv

.PHONY: own_reports
own_reports: reports/own-terms.txt reports/coverage.txt spelled-labels.tsv

# The release that generated the build file, as a rule of the repository reads it.
reports/odk-version.txt:
	echo $(ODK_VERSION_MAKEFILE) > $@
