FAST = false
DEEP = false
VERSION = 3
ifeq ($(FAST),true)
VERSION = fast
ifeq ($(DEEP),true)
VERSION = both
endif
endif

out.txt:
	echo "$(VERSION)" > $@
