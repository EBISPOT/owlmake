MODE ?= fast
ifeq ($(MODE),fast)
SPEED = quick
else
SPEED = steady at $(MODE)
endif
out.txt:
	echo "$(SPEED)" > $@
