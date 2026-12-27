ifndef .DEFAULT_GOAL
EARLY = none yet
endif
first.txt:
	echo first > $@
ifeq ($(.DEFAULT_GOAL),first.txt)
LATE = then the first
endif
.DEFAULT_GOAL :=
.PHONY: all
all: out.txt
out.txt:
	echo "$(EARLY), $(LATE)" > $@
