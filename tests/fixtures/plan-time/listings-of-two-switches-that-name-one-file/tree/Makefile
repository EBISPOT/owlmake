# Two lines name one file by a listing each, and each stands under a switch of its own. A run
# that turns either off has the other line still: `f.y` goes in both, and `k.b`, which the
# lines call precious, stays.
IMP = true
MIR = true

out.txt:
	$(MAKE) IMP=false all
	ls f.* g.* k.* l.* > $@
	rm -f *.y *.b *.z *.c
	$(MAKE) MIR=false all
	ls f.* g.* k.* l.* >> $@
	rm -f *.y *.b *.z *.c
	$(MAKE) IMP=false MIR=false all
	ls f.* g.* k.* l.* >> $@

.PHONY: all
all: f.z g.z k.c l.c

ifeq ($(IMP),true)
.INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard *.x))
.PRECIOUS: $(patsubst %.a,%.b,$(wildcard *.a))
endif
ifeq ($(MIR),true)
.INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard f*.x))
.PRECIOUS: $(patsubst %.a,%.b,$(wildcard k*.a))
endif

f.z: f.y
g.z: g.y
%.z: %.y
	cp $< $@
%.y: %.x
	cp $< $@
%.c: %.b
	cp $< $@
%.b: %.a
	cp $< $@
