# Only a value the plan is not written under makes a recipe write the file on the way to
# its own target: of a switch, and of a variable the run gives.
X = false
WHO ?= nobody

ifeq ($(X),true)
switched.txt: in.txt
	cp in.txt switched.side.txt
	cp in.txt $@
else
switched.txt: in.txt
	cp in.txt $@
endif
from-switched.txt: switched.txt switched.side.txt
	cat $^ > $@

ifeq ($(WHO),bob)
given.txt: in.txt
	cp in.txt given.side.txt
	cp in.txt $@
else
given.txt: in.txt
	cp in.txt $@
endif
from-given.txt: given.txt given.side.txt
	cat $^ > $@
