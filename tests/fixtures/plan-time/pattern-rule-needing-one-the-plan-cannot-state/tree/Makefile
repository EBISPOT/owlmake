# UBERON's composites. `composite-%.txt` fits `tmp/composite-v.txt` too, by its last
# part, and what that needs is made by a rule that names a variable by `%`.
all: composite-v.txt
COLLECTED_v_SOURCES = a.txt b.txt
.SECONDEXPANSION:
.PRECIOUS: tmp/collected-%.txt tmp/composite-%.txt
tmp/collected-%.txt: bridge/collected-%-hdr.txt $$(COLLECTED_$$*_SOURCES)
	cat $^ > $@
tmp/composite-%.txt: tmp/collected-%.txt merges.txt
	cat $^ > $@
composite-%.txt: tmp/composite-%.txt
	(echo released; cat $<) > $@
.PHONY: all
