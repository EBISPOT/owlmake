# A mirror of the repository's own, whose command reads `OBOBASE`: the plan is
# written under its value, and so is every standard target that reads it.
$(MIRRORDIR)/foodon.owl: download-mirror-foodon
	@if [ -f $(TMPDIR)/download-mirror-foodon.owl ]; then \
	        $(ROBOT) remove --input $(TMPDIR)/download-mirror-foodon.owl \
	                        --base-iri $(OBOBASE)/FOODON --axioms external --trim false \
	                 convert --format ofn --output $@ ; \
	fi

# The download of another mirror, from an address of the repository's own: the
# mirror is still made from what it writes.
download-mirror-go: | $(TMPDIR)
	odk-helper download --output $(TMPDIR)/$@.owl --reference $(MIRRORDIR)/go.owl http://example.org/go.owl
