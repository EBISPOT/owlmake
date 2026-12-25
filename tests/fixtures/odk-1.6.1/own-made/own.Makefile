# The component and its stamp, which the standard build makes by pattern
# rules, are what the repository makes its primary release from.
$(ONT).owl: $(COMPONENTSDIR)/extra.owl
	$(ROBOT) merge -i $< -o $@

# The standard recipe over a first prerequisite of its own.
$(ONT).json: $(ONT)-base.owl
	$(ROBOT) annotate --input $< --ontology-iri $(URIBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) \
		convert --check false -f json -o $@.tmp.json &&\
		mv $@.tmp.json $@

# One target for each table there is, made by a pattern rule, and named by two
# targets that each read the listing.
TEMPLATES = $(patsubst %.tsv, $(TEMPLATEDIR)/%.owl, $(notdir $(wildcard $(TEMPLATEDIR)/*.tsv)))

$(TEMPLATEDIR)/%.owl: $(TEMPLATEDIR)/%.tsv $(SRC)
	$(ROBOT) merge -i $(SRC) template --template $< --output $@ && \
	$(ROBOT) annotate --input $@ --ontology-iri $(ONTBASE)/components/$*.owl -o $@

.PHONY: templates list-templates
templates: $(TEMPLATES)

list-templates: $(TEMPLATES)
	echo $^

# A report of its own is what it releases of its reports, and the standard
# ones are made by a pattern rule of its own, which takes the place of the
# standard one because it has the same prerequisites.
REPORTS = basic-report

$(REPORTDIR)/%-obo-report.tsv: % | $(REPORTDIR)
	$(ROBOT) report -i $< --fail-on none -o $@
