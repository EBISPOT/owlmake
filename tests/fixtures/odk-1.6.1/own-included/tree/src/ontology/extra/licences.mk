# A rule of its own, and what it adds to a target of the standard build.
$(IMPORTDIR)/licences.txt: $(SRC)
	grep 'terms:license' $< > $@

all_imports: $(IMPORTDIR)/licences.txt
