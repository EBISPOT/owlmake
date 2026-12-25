.PHONY: all
all: a.txt b.txt c.txt d.txt e.txt f.txt g.txt

a.txt:
	$(MAKE) -f Makefile in.txt
	cp in.txt $@
b.txt:
	$(MAKE) -sfMakefile in.txt && cp in.txt $@
c.txt:
	$(MAKE) --file=./Makefile again.txt -B WORD=c
	cp again.txt $@
d.txt:
	$(MAKE) --makefile Makefile in.txt; cp in.txt $@
e.txt:
	$(MAKE) -f $(CURDIR)/Makefile in.txt
	cp in.txt $@
# A line its shell reads whole.
f.txt:
	for name in in again; do $(MAKE) -s -f Makefile $$name.txt; done; cat in.txt > $@
# A value the recipe gives, which decides a prerequisite.
g.txt:
	$(MAKE) -f Makefile picked.txt FROM=other.csv
	cp picked.txt $@

FROM = one.csv
WORD ?= none
picked.txt: $(FROM)
	cp $< $@
in.txt:
	echo in > $@
again.txt:
	echo $(WORD) > $@
