# A conditional compares a default that is the release version with a text.
VERSION = 2026-01-01
LABEL ?= $(VERSION)

ifeq ($(LABEL),2027-01-01)
WHICH = the next one
else
WHICH = this one
endif

out.txt:
	echo "$(LABEL): $(WHICH)" > $@
