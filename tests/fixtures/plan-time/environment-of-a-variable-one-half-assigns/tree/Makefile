# One half assigns `V`, so what the environment of a run holds for it is not read there, and
# the other adds to it.
X ?= z
V ?= 0
ifeq ($(X),a)
V += 1
else
V = 2
endif
ifdef V
W = one
else
W = other
endif

out.txt: $(V).in
	echo "w=$(W)" > $@

2.in 3.in:
	echo $@ > $@
