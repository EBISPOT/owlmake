TODAY ?= $(shell date +%Y-%m-%d)
VERSION = $(TODAY)
GHVERSION = v$(VERSION)
out.txt:
	$(MAKE) tag.txt GHVERSION="v$(TODAY)"
	cat tag.txt > $@
tag.txt:
	echo "$(firstword $(GHVERSION))" > $@
