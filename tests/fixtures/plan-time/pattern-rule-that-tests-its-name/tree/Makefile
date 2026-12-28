# A recipe may test the text a `%` stands for, and what the rule computes from it. The
# test is one for each name, and the Makefile mentions one of them.
TAXON_human = NCBITaxon:9606
PARTS_human = src/two.txt

all: mouse-kind.txt

%-kind.txt: src/one.txt
	if [ "$*" = human ]; then echo "a person" > $@; else echo "$* is no person" > $@; fi

%-known.txt: src/one.txt
	if [ "$(TAXON_$*)" = NCBITaxon:9606 ]; then echo "known: $*" > $@; else cat $< > $@; fi

%-words.txt: src/one.txt
	echo "$(join $* b,.x .y) $(suffix $*.owl in.d/$*/x) $(notdir $(PARTS_$*))" > $@
