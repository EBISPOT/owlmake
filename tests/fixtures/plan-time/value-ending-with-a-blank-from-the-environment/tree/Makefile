# The blank a run's value ends with is part of it, for a conditional that does not strip
# it and in what a step is given.
MODE ?= slow
ifeq ($(MODE),fast)
HOW = quickly
else ifeq ($(strip $(MODE)),fast)
HOW = quickly, but for a blank
else
HOW = slowly
endif
ifeq ($(PART),)
PARTS = whole
else
PARTS = in parts
endif
out.txt:
	echo "$(HOW), $(PARTS) [$(MODE)] [$(PART)]" > $@
