# `V` is a switch where a run gives `X=a`, whose text `U` holds, and the run's to give in any
# other: there the conditional is all that reads it.
X ?= z
ifeq ($(X),a)
V = 1
U := $(V)
endif
ifeq ($(V),1)
W = one
else
W = other
endif
out.txt:
	echo "w=$(W) u=$(U)" > $@
