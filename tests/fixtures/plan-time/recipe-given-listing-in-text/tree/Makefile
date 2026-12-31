ALL_TSV_FILES = $(wildcard data/*.tsv)
TSV = none.tsv
LABEL = files <$(TSV)>

# TSV has a value of its own, and nothing assigns GIVEN: recipes give both the names of
# files, which these recipes read as text and as prerequisites.
said: $(TSV)
	echo "needs $(TSV)" >> said.txt
	echo '$(LABEL), named $(patsubst data/%.tsv,%,$(TSV))' >> said.txt

looped:
	for FILE in $(GIVEN) ; do echo "loop $$FILE" >> said.txt ; done
	cat $(GIVEN) >> said.txt

passed-on:
	$(MAKE) said TSV="$(TSV)"
	echo "passed on $(TSV)" >> said.txt

out.txt: $(ALL_TSV_FILES)
	$(MAKE) said TSV="$^"
	$(MAKE) looped GIVEN="$(sort $(ALL_TSV_FILES))"
	$(MAKE) passed-on TSV="$^"
	cat said.txt > $@
