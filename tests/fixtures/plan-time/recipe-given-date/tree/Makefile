TODAY ?= $(shell date +%Y-%m-%d)
VERSION = $(TODAY)
TAG = v$(VERSION)
out.txt:
	$(MAKE) tag.txt TAG="v$(TODAY)"
	cat tag.txt > $@
tag.txt:
	echo "release $(strip $(TAG)) of $(VERSION)" > $@
