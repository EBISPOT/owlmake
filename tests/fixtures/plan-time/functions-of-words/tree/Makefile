NAMES = x/a.owl y.d/b c.tar.gz
MORE = 1 2 3 4

out.txt:
	echo "$(join $(NAMES),$(MORE))" > $@
	echo "$(suffix $(NAMES))" >> $@
	echo "$(findstring b,$(NAMES)) [$(findstring q,$(NAMES))]" >> $@
	echo "$(if $(findstring .owl,$@),ontology,$(if $(filter %.txt,$@),text,other))" >> $@
	echo "[$(if ,yes,no)] [$(if $(NAMES),yes)] [$(or ,, second )] [$(and a,,c)] [$(and a, last )]" >> $@
	echo "$(foreach n,$(NAMES),$(if $(suffix $(n)),$(basename $(n)),none:$(n)))" >> $@
	echo "$(call if,$(NAMES),called,not) $(call join,a b,1 2)" >> $@
