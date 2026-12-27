# Whether a run gives a variable a value is a case of it.
MODE ?= plain

out.txt:
	echo "$(if $(LABEL),--label $(LABEL),--no-label) $(or $(LABEL),$(MODE),nothing) $(and $(LABEL),$(MODE))" > $@
	echo "$(if $(wildcard data/*.tsv),$(MODE) files,$(LABEL) none)" >> $@
