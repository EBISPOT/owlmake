# Lines inside conditionals say which files are on the way to others by the names of the files
# a pattern names. `f.y` is one under ONE, and `g.y` under either of ONE and TWO; a rule names
# each, so it stays in a run that has no such line for it. `h.y` is precious and stays always,
# and only a pattern rule names `n.y`, which goes in every run.
ONE = true
TWO = false

out.txt:
	$(MAKE) all
	ls *.y > $@
	rm -f *.y *.z
	$(MAKE) ONE=false all
	ls *.y >> $@
	rm -f *.y *.z
	$(MAKE) ONE=false TWO=true all
	ls *.y >> $@
	rm -f *.y *.z
	$(MAKE) TWO=true all
	ls *.y >> $@

.PHONY: all
all: f.z g.z h.z n.z
ifeq ($(ONE),true)
.INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard *.x))
endif
ifeq ($(TWO),true)
.INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard g*.x))
endif
.PRECIOUS: h.y

f.z: f.y
g.z: g.y
h.z: h.y
%.z: %.y
	cp $< $@
%.y: %.x
	cp $< $@
