## Customize Makefile settings for outside

# The query the mirror of `genes` is made with, written from a template. Only
# the mirror reads it, and it lies outside the ontology directory.
../sparql/construct-genes.sparql: ../sparql/construct-genes.sparql.template
	sed 's/{{GRAPH}}/genes/' $< > $@

$(MIRRORDIR)/genes.owl: ../sparql/construct-genes.sparql | $(MIRRORDIR)
	$(ROBOT) query -I http://example.org/genes.owl --query $< $@

# A report nothing else needs, written outside the ontology directory.
../../docs/outside-terms.md: $(SRC)
	$(ROBOT) export -i $< --header "ID|LABEL" --export $@
