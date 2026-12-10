ifdef WHO
MSG = set
else
MSG = unset
endif
ifeq ($(MODE),fast)
SPEED = fast
else
SPEED = slow
endif
out.txt:
	echo "$(MSG) $(SPEED)" > $@
