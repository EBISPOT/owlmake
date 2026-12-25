## Customize Makefile settings for patt

# A second rule for the standard pattern `$(REPORTDIR)/%-obo-report.tsv: % | $(REPORTDIR)`,
# with a prerequisite of its own: make keeps both, and uses this one for a name
# whose own file is not there.
$(REPORTDIR)/%-obo-report.tsv: %.owl
	$(ROBOT) report -i $< --fail-on none --print 5 -o $@
