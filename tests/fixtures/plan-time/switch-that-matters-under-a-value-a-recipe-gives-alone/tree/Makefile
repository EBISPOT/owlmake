# The switch decides something under the value a recipe gives and nothing otherwise, so a run
# that gives no such value may give the switch either.
MIR = false
F = a
.PHONY: all go

all: t.txt
go:
	$(MAKE) MIR=true F=b t.txt

ifeq ($(MIR),true)
t.txt: a.in
endif
ifeq ($(F),b)
t.txt: u.txt
	cat $^ > $@
u.txt:
	echo u > $@
else
t.txt: a.in
	cp $< $@
endif
