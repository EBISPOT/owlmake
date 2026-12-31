X = false
WORD = no
PAT = false

# Only recipes read it, and each half gives it a value of its own.
ifeq ($(X),true)
V = on
else
V = off
endif

all: out.txt plain.gen half.txt

half.txt:
	echo $(V) > $@

out.txt: base.txt
	cp $< $@

base.txt:
	echo base > $@

%.gen: %.other
	sed 's/^/other /' $< > $@

# What only `X=true` has a rule for: one more thing a bare build makes, what
# that is made from, and two pattern rules.
ifeq ($(X),true)
all: extra.txt seeded.gen

extra.txt: mid.txt base.txt last.fin
	cat $^ > $@

mid.txt: in.txt
	echo $(V) > $@
	cat $< >> $@

%.gen: %.seed
	sed 's/^/seed /' $< > $@

%.fin: %.raw
	cp $< $@
endif

ifeq ($(WORD),yes)
said.txt:
	echo yes > $@
endif

# `kept.txt` has a rule while `PAT` is false and none under `PAT=true`.
ifneq ($(PAT),false)
patterns.txt: in.txt
	cp $< $@
else
kept.txt: in.txt
	cp $< $@
endif
