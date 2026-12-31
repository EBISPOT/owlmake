# Under `MIR=false` and `BRI=false` there is no rule for a file these conditionals
# guard. Where it is not there, a pattern rule that needs it makes nothing: the
# file it would make stands, or the next rule that fits the name makes it.
MIR = true
BRI = true

all: made/kept.txt out.txt made/other.txt made/there.txt second.txt

ifeq ($(MIR),true)
mirror/kept.owl:
	mkdir -p mirror && echo fetched > $@
mirror/there.owl:
	mkdir -p mirror && echo fetched > $@
mirror/other.owl:
	mkdir -p mirror && echo fetched > $@
endif

ifeq ($(BRI),true)
bridge/map.txt:
	mkdir -p bridge && echo mapped > $@
endif

made/%.txt: mirror/%.owl
	cat $< > $@
made/%.txt: src/%.txt
	sed 's/^/from /' $< > $@

# By way of a file that stands.
merged/%.txt: made/%.txt
	mkdir -p merged && cat $< > $@
out.txt: merged/kept.txt
	cat $< > $@

# The first of these needs one file whatever the name, and that file has a rule
# only while the switch is on.
second-%.txt: bridge/map.txt
	cat $< > $@
second-%.txt: src/%.txt
	cat $< > $@
second.txt: second-other.txt
	cat $< > $@
.PHONY: all
