EMPTY =
MODE = $(EMPTY)
ifeq ($(MODE),true)
SAID = on
endif
ifdef MODE
SAID += defined
endif
out.txt:
	echo "$(SAID)" > $@
