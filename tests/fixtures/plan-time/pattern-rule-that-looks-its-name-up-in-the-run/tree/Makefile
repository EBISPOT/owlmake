# A variable named by the text a `%` stands for is one the run may give a value, where the
# Makefile gives it none. A file that is among what a rule needs twice is needed once.
.SECONDEXPANSION:
TAXON_human = NCBITaxon:9606

all: human-view.txt

%-view.txt: src/one.txt $$(PARTS_$$*)
	echo "$(TAXON_$*) of $^" > $@
