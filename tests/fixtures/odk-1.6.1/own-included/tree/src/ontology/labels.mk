$(TMPDIR)/labels.txt: $(SRC) | $(TMPDIR)
	grep 'rdfs:label' $< | sort > $@
