FAST = false
ifeq ($(FAST),true)
VERSION := fast-$(shell cat version.txt)
else
VERSION := $(shell cat version.txt)
endif

out.txt:
	echo "$(VERSION)" > $@
