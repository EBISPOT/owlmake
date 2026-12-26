# A pattern rule may compute from the text its `%` stands for: by a function, or by the
# name of a variable that text is part of. It makes every name of its shape, and the
# Makefile mentions two.
.SECONDEXPANSION:
TAXON_human = NCBITaxon:9606
TAXON_mouse = NCBITaxon:10090
PARTS_human = src/two.txt
PARTS_mouse = $(PARTS_human) \
	src/three.txt

all: human-view.txt parts-mouse.txt

%-view.txt: src/one.txt
	echo "taxon '$(TAXON_$*)', number '$(TAXON_$*:NCBITaxon:%=%)', $@" > $@

by-%.tsv: src/one.txt
	echo "$(subst _,:,$*) $(*:_x=.y) $(word 2,$(subst _, ,$*))" > $@

parts-%.txt: src/one.txt $$(PARTS_$$*)
	cat $^ > $@
	echo "$^ | $< | $(notdir $^)" >> $@

only-%.txt: $$(PARTS_$$*) src/one.txt
	cat $^ > $@
	echo "$<" >> $@

given-%.txt: src/one.txt $$(PARTS_$$*)
	printf '%s\n' $(foreach part,$^,-i $(part)) $(addsuffix .x,$(PARTS_$*)) > $@

in/%.d: src/one.txt
	mkdir -p $(@D)
	echo "$(@D) $(@F) $(notdir $*) $(dir $*) $(basename $@) $(patsubst a%,b%,$*) [$(filter a%,$*)]" > $@
