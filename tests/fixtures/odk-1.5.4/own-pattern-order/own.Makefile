## Customize Makefile settings for coho

# Variables of the standard build that one of its pattern rules reads: the rule is
# another, and stands where it did.
REPORT_FAIL_ON = ERROR
OBO_FORMAT_OPTIONS = --clean-obo "simple"

# A standard pattern rule defined again, as it is and with another recipe: make puts
# each behind the pattern rules there are.
check_rdfxml_%: %
	@check-rdfxml  $<

$(SUBSETDIR)/%.tsv: $(SUBSETDIR)/%.owl
	$(ROBOT) export -i $< --include classes --header "ID" --format tsv --export $@

# A pattern of the repository's own, between those and one more for a standard pattern.
$(REPORTDIR)/%-lines.tsv: % | $(REPORTDIR)
	wc -l < $< > $@

validate_profile_%: $(REPORTDIR)/%-lines.tsv
	test -s $<
