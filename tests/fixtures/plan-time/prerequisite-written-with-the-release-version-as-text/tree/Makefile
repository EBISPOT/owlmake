# The prerequisite is text, and the rule that makes it is named with the version: it does
# so for one version alone.
VERSION = 3

out.txt: rel/3/a.txt
	cat $< > $@

rel/$(VERSION)/%.txt:
	mkdir -p $(@D)
	echo "$(VERSION) $*" > $@
