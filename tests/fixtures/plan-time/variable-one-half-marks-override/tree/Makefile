X ?= z
ifeq ($(X),a)
override V = 1
else
V = 2
endif
out.txt:
	echo "v=$(V)" > $@
