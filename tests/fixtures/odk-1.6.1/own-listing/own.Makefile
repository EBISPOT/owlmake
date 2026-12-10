## Customize Makefile settings

# A target of the repository's own that takes its file names from a pattern
# the standard rules read too: the pattern files there are.
$(TMPDIR)/pattern-names.txt: $(ALL_PATTERN_FILES) | $(TMPDIR)
	cat $^ > $@

.PHONY: pattern-names
pattern-names: $(TMPDIR)/pattern-names.txt
