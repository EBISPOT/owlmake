ifeq ($(strip $(IMP)),true)
$(IMPORTDIR)/go_import.owl: $(MIRRORDIR)/go.owl
	$(ROBOT) merge -i $< -o $@
endif
