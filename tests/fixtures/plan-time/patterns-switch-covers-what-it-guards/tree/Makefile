PAT = true

.PHONY: pattern_checks

out.txt: products.txt patterns/README.md pattern_checks
	cat products.txt patterns/README.md > $@

patterns/README.md: data.txt
	cp $< $@

ifeq ($(PAT),true)
products.txt: data.txt
	cp $< $@

pattern_checks: data.txt
	cp $< checked.txt

out.txt: tables_checked

tables_checked: data.txt
	cp $< tables.txt
endif
