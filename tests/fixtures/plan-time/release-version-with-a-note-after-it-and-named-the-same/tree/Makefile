# The version ends with the blank before the note. A run that names one gives none.
VERSION = 2026-01-01 # the release
IRI = http://example.org/$(VERSION)/x.owl
NOW := v$(VERSION).
export RELEASED = on $(VERSION)
told = <$(1)>

out.txt:
	echo "[$(VERSION)]" $(VERSION)b $(VERSION) > $@
	echo '$(IRI) $(NOW) $(subst -,/,$(VERSION))|$(strip $(VERSION))|' >> $@
	echo "$(call told,$(VERSION)) [$$RELEASED]" >> $@
	if [ "$(VERSION)" = 2026-01-01 ]; then echo bare >> $@; else echo other >> $@; fi
	echo '|V|' | sed 's/V/$(VERSION)/' >> $@
	$(MAKE) below.txt
	cat below.txt >> $@

below.txt:
	echo "[$(VERSION)]" > $@
