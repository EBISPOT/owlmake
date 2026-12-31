# A default that a line adds to, which a conditional tests and a recipe reads.
V ?= 0
V += 2
ifeq ($(V),1)
W = one
else
W = other
endif

out.txt:
	echo "w=$(W) v=$(V)" > $@
