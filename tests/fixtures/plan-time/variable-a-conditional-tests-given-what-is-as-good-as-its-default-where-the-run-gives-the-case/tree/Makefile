# `V` is 2 by default where a run gives `X=a`, and 1 where it gives neither. A conditional
# compares it with 1 alone and nothing else reads it, so a run that gives `X=a` may name any
# other value.
ifneq ($(X),a)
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
