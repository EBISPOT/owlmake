# A value a run gives decides what a pattern rule needs and what its recipe says.
MODE ?= slow
DEEP ?= 1

ifeq ($(MODE),fast)
NEEDS = a.in
else
NEEDS = b.in c.in
endif
ifeq ($(DEEP),2)
HOW = twice
else
HOW = once
endif

out.txt: p.txt
	cat $< > $@

%.txt: $(NEEDS)
	echo "$* $(MODE) $(HOW)" > $@
	cat $^ >> $@

%.in:
	echo "$*" > $@
