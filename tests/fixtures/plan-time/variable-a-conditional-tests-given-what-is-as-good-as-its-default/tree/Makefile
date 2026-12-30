# `V` is 1 where a run gives `X=a`, and 2 by default in any other run. A conditional
# compares it with 1 alone and nothing else reads it, so a run without `X=a` may name any
# other value.
ifeq ($(X),a)
V += 1
else
V ?= 2
endif
ifeq ($(V),1)
W = one
else
W = other
endif
out.txt:
	echo "w=$(W)" > $@
