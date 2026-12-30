WHO ?= nobody
NAMES = $(patsubst data/%.src,made-%.txt,$(wildcard data/*.src))
include parts/names.mk

every: $(NAMES) part.txt
	echo $^ > every.txt

part.txt: sub.mk
	echo part of $(WHO) in $(PLACE) at $(MAKELEVEL) > $@
	$(MAKE) -f $(firstword $(MAKEFILE_LIST)) own.txt
	$(MAKE) side.txt

own.txt:
	echo own of $(WHO) > $@

made-%.txt: data/%.src
	cat $< > $@
