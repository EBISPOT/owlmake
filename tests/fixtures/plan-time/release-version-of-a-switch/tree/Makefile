FAST = false
VERSION = 3
ifeq ($(FAST),true)
VERSION = fast
endif
NAMED := release-$(VERSION)

out.txt: rel/$(VERSION)/notes.txt
	cat $< > $@
	echo "$(NAMED) $(VERSION)" >> $@

rel/$(VERSION)/notes.txt:
	mkdir -p $(@D)
	echo "notes of $(VERSION)" > $@
