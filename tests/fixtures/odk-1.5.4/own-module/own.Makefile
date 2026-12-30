$(IMPORTDIR)/go_import.owl: $(MIRRORDIR)/go.owl $(IMPORTDIR)/go_terms_combined.txt
	if [ $(IMP) = true ]; then $(ROBOT) merge -i $< extract -T $(IMPORTDIR)/go_terms_combined.txt --method BOT -o $@.tmp.owl && mv $@.tmp.owl $@; fi
