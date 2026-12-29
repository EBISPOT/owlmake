# A run's command line names the folder an ontology command reads from.
SHARED ?= /nowhere/shared
VERSION = 2020-01-01
all: one-classes.txt two-classes.txt

one.ow%: $(SHARED)/$(VERSION)/a.ofn
	robot convert -i $< -o $@

two.ow%: b.ofn $(SHARED)/$(VERSION)/a.ofn
	robot merge -i $< -i $(SHARED)/$(VERSION)/a.ofn -o $@

%-classes.txt: %.owl
	grep -o 'example.org/.#[ab]' $< | sort -u > $@
