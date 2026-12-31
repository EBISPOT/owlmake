FAST = false
ifeq ($(FAST),true)
VERSION ?= fast
else
VERSION = slow
endif

out.txt:
	echo "$(VERSION)" > $@
