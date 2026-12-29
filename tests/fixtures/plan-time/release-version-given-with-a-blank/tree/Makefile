# A run gives the version a value that ends with a blank. It is that wherever a recipe writes it.
# A target that takes it as one word, where a shell reads two, says so.
VERSION = 1
LABEL = v$(VERSION)

out.txt:
	echo "$(VERSION)." > $@
	echo "[$(LABEL)] of $(VERSION)." >> $@
	if [ "$(VERSION)" = "2 " ]; then echo "two and a blank" >> $@; fi

word.txt:
	echo of-$(VERSION) > of-$(VERSION)
	cp of-$(VERSION) $@
