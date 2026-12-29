# Two lines keep `f.y`, each under a switch of its own, so it goes in a run that turns both
# off and in no other. What a recipe that fails leaves of `x.txt` stays where a line under a
# switch calls it precious, and goes in a run that turns that off.
IMP = true
MIR = true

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
	cat runs.txt > $@

.DELETE_ON_ERROR:
ifeq ($(IMP),true)
.PRECIOUS: f.y x.txt
endif
ifeq ($(MIR),true)
.PRECIOUS: f.y
endif

%.t: %.y
	cat $< > $@
%.y: %.x
	cat $< > $@
x.txt: x.in
	echo half > $@
	false
