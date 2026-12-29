# Each target needs the same files and is made by the same command under either value of
# FAST. What the command opens is another file.
FAST = true

ifeq ($(FAST),true)
named.ofn: a.ofn b.ofn
	robot convert -i a.ofn -f ofn -o $@
else
named.ofn: a.ofn b.ofn
	robot convert -i b.ofn -f ofn -o $@
endif

ifeq ($(FAST),true)
%.out: a.ofn b.ofn
	robot convert -i a.ofn -f ofn -o $@
else
%.out: a.ofn b.ofn
	robot convert -i b.ofn -f ofn -o $@
endif

# A target it only waits for is no reason to make it again.
.PHONY: tick
tick:
	echo tick >> ticks.txt
ifeq ($(FAST),true)
waits.txt: tick
	echo made > $@
else
waits.txt: | tick
	echo made > $@
endif
