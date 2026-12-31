# The addresses a file lists, none where there is no such file.
URLS = $(strip $(shell test -f urls.txt && grep -v ^\# urls.txt))
NONE = $(strip $(shell test -f absent.txt && grep -v ^\# absent.txt))
AS_PRINTED = $(shell grep -v ^\# urls.txt)
ONCE := $(strip $(shell echo run >> runs.txt; sed "s,^, ," urls.txt | grep -v ^.\#))

out.txt:
	for url in $(URLS) ; do echo "url $${url##*/}" ; done > $@
	for url in $(NONE) ; do echo "none $${url##*/}" ; done >> $@
	echo "[$(URLS)] [$(NONE)] [$(ONCE)]" >> $@
	echo "[$(AS_PRINTED)]" >> $@

other.txt:
	echo "other" > $@
