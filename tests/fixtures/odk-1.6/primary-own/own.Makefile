## Customize Makefile settings for prim

# The artefact the primary product is made from: a release artefact of the
# repository's own, named as the primary release.
prim-zfin.owl: $(SRC) $(OTHER_SRC)
	$(ROBOT) merge --input $< \
		reason --reasoner ELK --equivalent-classes-allowed asserted-only --exclude-tautologies structural \
		relax \
		annotate --ontology-iri $(ONTBASE)/$@ $(ANNOTATE_ONTOLOGY_VERSION) --output $@.tmp.owl && mv $@.tmp.owl $@

# The release that generated the build file, as a rule of the repository reads it.
reports/odk-version.txt:
	echo $(ODK_VERSION_MAKEFILE) > $@
