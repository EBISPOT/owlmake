# The modules of both pipelines are made with labels of the repository's own,
# by rules that read the tables there are a second time.
DOSDP_LABEL_ONTOLOGY = $(TMPDIR)/labels.owl

$(DOSDP_LABEL_ONTOLOGY): $(EDIT_PREPROCESSED)
	$(ROBOT) remove -i $< --select "annotation-properties" -o $@

$(DOSDP_OWL_FILES_DEFAULT): $(DOSDP_LABEL_ONTOLOGY) $(DOSDP_TSV_FILES_DEFAULT) $(ALL_PATTERN_FILES)
	$(DOSDPT) generate --catalog=$(CATALOG) --infile=$(PATTERNDIR)/data/default/ \
		--template=$(PATTERNDIR)/dosdp-patterns --batch-patterns="$(DOSDP_PATTERN_NAMES_DEFAULT)" \
		--ontology=$< --obo-prefixes=true --outfile=$(PATTERNDIR)/data/default

$(DOSDP_OWL_FILES_AUTOMATIC): $(DOSDP_LABEL_ONTOLOGY) $(DOSDP_TSV_FILES_AUTOMATIC) $(ALL_PATTERN_FILES)
	$(DOSDPT) generate --catalog=$(CATALOG) --infile=$(PATTERNDIR)/data/automatic/ \
		--template=$(PATTERNDIR)/dosdp-patterns --batch-patterns="$(DOSDP_PATTERN_NAMES_AUTOMATIC)" \
		--ontology=$< --obo-prefixes=true --outfile=$(PATTERNDIR)/data/automatic
