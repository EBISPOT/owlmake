X ?= z
ifeq ($(X),a)
V ?= 1
else
V += 2
endif
ifeq ($(V),1)
W = one
else
W = other
endif
out.txt:
	echo "w=$(W)" > $@
