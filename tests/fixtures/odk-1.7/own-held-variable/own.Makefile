# A mirror of the repository's own, whose command reads `OBOBASE`: the plan is
# written under its value, and so is every standard target that reads it.
$(MIRRORDIR)/foodon.owl: download-mirror-foodon
	@if [ -f $(TMPDIR)/download-mirror-foodon.owl ]; then \
	        $(ROBOT) remove --input $(TMPDIR)/download-mirror-foodon.owl \
	                        --base-iri $(OBOBASE)/FOODON --axioms external --trim false \
	                 convert --format ofn --output $@ ; \
	fi
