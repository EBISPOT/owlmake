ifeq ($(MODE),fast)
SPEED = fast
else
SPEED = slow
endif
out.txt: in$(MODE).txt
	echo "$(SPEED)" > $@
