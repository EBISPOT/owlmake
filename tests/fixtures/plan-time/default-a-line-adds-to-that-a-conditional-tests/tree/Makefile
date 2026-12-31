# A default that a line adds to, which a conditional tests and a recipe reads.
MODE ?= fast
MODE += once
ifeq ($(MODE),fast)
W = quick
else
W = other
endif

out.txt:
	echo "$(W) [$(MODE)]" > $@
