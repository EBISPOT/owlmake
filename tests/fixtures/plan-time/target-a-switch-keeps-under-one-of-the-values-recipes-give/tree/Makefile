# Of the values the recipes give, the switch keeps the file under one alone: under another its
# rule stands in both halves, and a run that gives that value makes the file with the switch off.
MIR = true
F = a
.PHONY: all go

all: t.txt
go:
	$(MAKE) MIR=true F=b t.txt
	$(MAKE) F=c t.txt

ifeq ($(F),b)
t.txt: u.txt
	cat $< > $@
u.txt:
	echo u > $@
else ifeq ($(F),c)
ifeq ($(MIR),true)
t.txt:
	echo of c > $@
endif
endif
