# The version ends with the blank before the note, so it is not `3` to the first
# conditional, and is to the second, which strips it.
VERSION = 3 # the release

ifeq ($(VERSION),3)
HALF = the release
else
HALF = another
endif
ifeq ($(strip $(VERSION)),3)
STRIPPED = the release
else
STRIPPED = another
endif

out.txt:
	echo "[$(HALF)] [$(STRIPPED)]" > $@
