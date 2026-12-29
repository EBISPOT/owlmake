# Beside the standard pattern rule for a component: a table of its name makes it.
$(COMPONENTSDIR)/%.owl: $(COMPONENTSDIR)/%.tsv $(SRC)
	$(ROBOT) merge -i $(SRC) template --template $< annotate --ontology-iri $(ONTBASE)/$@ -o $@
