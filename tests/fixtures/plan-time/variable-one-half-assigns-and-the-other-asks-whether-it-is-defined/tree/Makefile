# `V` is a switch where a run gives `X=a`, and the run's to give in any other: there a
# conditional asks whether the run gives it. What the switch makes of `out.txt` is what
# it is in a run that gives nothing, and not what it is in one that gives `V=3`.
X ?= z
ifeq ($(X),a)
V = 1
else
ifdef V
U = set
endif
endif
ifeq ($(V),1)
W = one
else
W = other
endif
out.txt:
	echo "w=$(W) u=$(U)" > $@
