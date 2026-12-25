## Customize Makefile settings for tiny

# A variable given to one standard target, one line of which makes another
# recipe of the standard one.
$(ONT)-full.owl: private REASONER = HERMIT
custom_reports: SPARQL_EXPORTS_ARGS = -s ../sparql/labels.sparql $(REPORTDIR)/labels.tsv

# Of a pattern's targets, and one of them otherwise.
reports/%.count: WHAT = lines of $*
reports/edges.count: WHAT = edges
reports/nodes.count reports/edges.count: reports/%.count: ../sparql/%.sparql | $(REPORTDIR)
	echo "$(WHAT)" > $@
	wc -l < $< >> $@

# Rules run each time their target is.
.PHONY: tell
tell:: $(SRC)
	echo "$(ONT)"
tell::
	echo "told"

stamps::
	date > $@
