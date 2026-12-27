TODAY ?= $(shell date +%Y-%m-%d)
VERSION ?= v$(TODAY)
.PHONY: say-$(VERSION)

all: rel/$(VERSION)/a.txt days/$(TODAY).txt say-$(VERSION)

rel/$(VERSION)/a.txt: a.src
	mkdir -p $(dir $@) && cat $< > $@
	echo $@ >> $@

days/$(TODAY).txt:
	mkdir -p $(dir $@) && echo $@ > $@

say-$(VERSION): rel/$(VERSION)/b.txt
	echo $@ $^ > said.txt

rel/$(VERSION)/%.txt: %.src
	mkdir -p $(dir $@) && echo $* $^ > $@
