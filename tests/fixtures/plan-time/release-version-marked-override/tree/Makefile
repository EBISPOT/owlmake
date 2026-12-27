override VERSION = 1.0
NAMED := release-$(VERSION)

out.txt: rel/$(VERSION)/notes.txt
	cat $< > $@
	echo "$(NAMED) $(VERSION) [$$VERSION]" >> $@

rel/$(VERSION)/notes.txt:
	mkdir -p $(@D)
	echo "notes of $(VERSION)" > $@
