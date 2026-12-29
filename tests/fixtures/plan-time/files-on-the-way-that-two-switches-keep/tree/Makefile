# Two lines keep `f.y`, each under a switch of its own, so it goes in a run that turns both
# off and in no other. What a recipe that fails leaves of `x.txt` stays where a line under a
# switch calls it precious, and goes in a run that turns that off. `g.y` stays in every run:
# a line outside the switches keeps it, and the one that DEEP takes away goes with MIR as well.
IMP = true
MIR = true
DEEP = true

out.txt:
	echo "#" >> runs.txt
	-$(MAKE) f.t x.txt
	ls *.t *.y x.* >> runs.txt
	rm -f f.t f.y x.txt
	echo "# IMP=false" >> runs.txt
	-$(MAKE) IMP=false f.t x.txt
	ls *.t *.y x.* >> runs.txt
	rm -f f.t f.y x.txt
	echo "# MIR=false" >> runs.txt
	-$(MAKE) MIR=false f.t x.txt
	ls *.t *.y x.* >> runs.txt
	rm -f f.t f.y x.txt
	echo "# IMP=false MIR=false" >> runs.txt
	-$(MAKE) IMP=false MIR=false f.t x.txt
	ls *.t *.y x.* >> runs.txt
	rm -f f.t f.y x.txt
	echo "# IMP=false MIR=false DEEP=false" >> runs.txt
	$(MAKE) IMP=false MIR=false DEEP=false g.t f.t
	ls *.t *.y >> runs.txt
	cat runs.txt > $@

.DELETE_ON_ERROR:
.PRECIOUS: g.y
ifeq ($(IMP),true)
.PRECIOUS: f.y x.txt g.y
endif
ifeq ($(MIR),true)
.PRECIOUS: f.y
ifeq ($(DEEP),true)
.PRECIOUS: g.y
endif
endif

%.t: %.y
	cat $< > $@
%.y: %.x
	cat $< > $@
x.txt: x.in
	echo half > $@
	false
