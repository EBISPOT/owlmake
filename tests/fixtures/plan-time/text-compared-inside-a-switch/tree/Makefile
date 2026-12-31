FAST = false
KIND = small
MODE = plain
ifeq ($(FAST),true)
KIND = big
SIZE = one
ifeq ($(SIZE),two)
MODE = double
endif
endif
ifeq ($(KIND),big)
MODE += and big
endif
out.txt:
	echo $(MODE) > $@
