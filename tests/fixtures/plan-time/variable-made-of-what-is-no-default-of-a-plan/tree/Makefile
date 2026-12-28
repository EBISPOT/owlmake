IMP = true
ifeq ($(IMP),true)
KIND = on
else
KIND = off
endif
OF_A_SWITCH = $(KIND) it is
OF_A_COMMAND = $(shell echo said) $(WHO)
OF_THE_TARGET = $@ $(WHO)
OF_FILES = $(wildcard *.tmp) $(WHO)
IN_A_FUNCTION = a $(WHO)
WHO = alice

out.txt:
	echo $(OF_A_SWITCH) $(OF_A_COMMAND) $(OF_THE_TARGET) $(OF_FILES) > $@
	echo $(words $(IN_A_FUNCTION)) >> $@
