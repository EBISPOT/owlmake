FAST = false
TODAY ?= $(shell date +%Y-%m-%d)
VERSION = v$(TODAY)
ifeq ($(FAST),true)
TODAY = 2020-01-01
endif

out.txt:
	echo "$(VERSION) $(TODAY)" > $@
