# `V` is 2 but where a run gives `X=a`, which leaves it to the run's environment. The
# conditional tells 3 from no value nowhere, and the name of a rule holds the value.
X ?= z
ifneq ($(X),a)
V = 2
endif
ifeq ($(V),1)
W = one
else
W = other
endif
all: t0 t1 t2 t3
t$(V):
	echo "rule $(W)" > $@
t%:
	echo "pattern $(W)" > $@
