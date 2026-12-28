VERSION = 2026-01-01
KEPT = a.tmp
PRODUCTS = b
FORMATS = tmp
MADE = $(foreach p,$(PRODUCTS), $(foreach f,$(FORMATS), $(p).$(f)))
CLEANFILES = $(MADE) $(KEPT)
GHVERSION = v$(VERSION)

out.txt:
	cat $(CLEANFILES) > $@
	echo "of $(GHVERSION) and $(VERSION)" >> $@
