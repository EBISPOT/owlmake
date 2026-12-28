# What a pattern rule computes from its name may be what its recipe assigns, and the recipes
# run after it read that.
TAXON_human = NCBITaxon:9606

all: human-said.txt last.txt

%-said.txt: src/one.txt
	$(eval TAXON := $(TAXON_$*))
	echo "$* is [$(TAXON)], from $<" > $@

last.txt: src/one.txt
	echo "the last was [$(TAXON)]" > $@
