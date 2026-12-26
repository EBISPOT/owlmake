## Customize Makefile settings for tiny

# A recipe that gives a variable of the standard build another value for the
# recipes run after it, the standard release's among them.
.PHONY: with_hermit
with_hermit:
	$(eval REASONER := HERMIT)

# Recipes that add to one list, and one that reads it.
$(REPORTDIR)/nodes.txt $(REPORTDIR)/edges.txt: $(SRC) | $(REPORTDIR)
	$(eval COUNTED += $@)
	grep -c "$(notdir $@)" $< > $@ || true

$(REPORTDIR)/counted.txt: $(REPORTDIR)/nodes.txt $(REPORTDIR)/edges.txt
	echo "$(COUNTED), reasoned with $(REASONER)" > $@
