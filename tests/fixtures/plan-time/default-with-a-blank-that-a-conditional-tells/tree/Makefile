# A default ends with a blank in one half, and a conditional tells it from the same text without
# one: a run that names that text there has another build.
X ?= z
ifeq ($(X),a)
V ?= 1 # one
else
V = 2
endif
ifeq ($(V),1)
W = one
else
W = other
endif

out.txt:
	echo "w=$(W) v=$(V)." > $@
