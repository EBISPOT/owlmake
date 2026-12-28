# The rules of this repository, a file for each part of them.
PART = terms
include $(PART).mk $(wildcard labels.mk)
-include $(CURDIR)/local.mk not-there.mk
include extra/licences.mk

test: $(TERM_FILES)
