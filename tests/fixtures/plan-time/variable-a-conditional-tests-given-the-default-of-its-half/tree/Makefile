X ?= z
V ?= 0
ifneq ($(X),a)
V += 1
endif
ifeq ($(V),1)
W = one
else
W = other
endif
out.txt:
	echo "w=$(W)" > $@
