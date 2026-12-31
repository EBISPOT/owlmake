FAST = false
DEEP ?= false
MODE = plain
all: out.txt late.txt block.txt recipe.txt
ifeq ($(FAST),true)
ifeq ($(DEEP),true)
MODE = deep
endif
# Nothing assigns LATE.
ifeq ($(LATE),true)
late.txt: late.in
endif
# The block gives BLOCK its default.
BLOCK ?= true
ifeq ($(BLOCK),true)
block.txt: block.in
else
block.txt: other.in
endif
# A recipe reads KEPT as well.
KEPT = $(DEEP)
endif
out.txt:
	echo $(MODE) > $@
late.txt block.txt:
	echo $@ of $^ > $@
recipe.txt:
	echo $(DEEP) $(KEPT) > $@
