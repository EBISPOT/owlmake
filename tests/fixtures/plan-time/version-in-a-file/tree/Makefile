VERSION := $(shell cat version.txt)

out.txt: dated.txt
	echo "$(VERSION) of $$(cat dated.txt)" > $@

dated.txt:
	echo "releases/$(VERSION)/x.owl" > $@
