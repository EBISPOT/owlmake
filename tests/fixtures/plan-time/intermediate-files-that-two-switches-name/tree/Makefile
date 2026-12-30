# One line names a file on the way to others by itself, under one switch, and another by the
# files a pattern names, under a second. A run that turns either off has the other still.
IMP = true
MIR = true

out.txt:
	$(MAKE) IMP=false all
	ls *.y > $@
	rm -f *.y *.z
	$(MAKE) MIR=false all
	ls *.y >> $@
	rm -f *.y *.z
	$(MAKE) IMP=false MIR=false all
	ls *.y >> $@

.PHONY: all
all: f.z g.z
ifeq ($(IMP),true)
.INTERMEDIATE: f.y
endif
ifeq ($(MIR),true)
.INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard f*.x))
endif
f.z: f.y
	cp $< $@
g.z: g.y
	cp $< $@
%.y: %.x
	cp $< $@
