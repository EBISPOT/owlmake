X ?= z
V ?= 0
ifeq ($(X),a)
V += 1
else
V := 2
endif
out.txt:
	echo "v=$(V)" > $@
