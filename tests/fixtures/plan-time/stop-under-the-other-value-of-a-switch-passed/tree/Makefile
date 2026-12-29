# A line stops the build of a run that gives X no value, under one value of the switch alone.
MIR = true

ifeq ($(MIR),true)
ifndef X
$(error X is unset, and the mirrors are on)
endif
HOW = made
else
HOW = kept
endif

out.txt:
	echo "[$(X)] $(MIR) $(HOW)" > $@
