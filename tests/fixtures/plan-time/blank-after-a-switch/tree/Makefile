# A run that names a switch with the value it has here builds the same half, and what
# reads the switch has the value the run gives: no blank after it.
MIR = true # whether to mirror
IMP = true # whether to import
ifneq ($(MIR),false)
HALF = mirrored
else
HALF = as they are
endif
out.txt:
	echo "[$(MIR)] [$(subst t,T,$(IMP))] $(HALF)" > $@
ifneq ($(IMP),false)
	echo "[$(IMP)]" >> $@
endif
	if [ "$(MIR)" = true ]; then echo "is true" >> $@; else echo "is [$(MIR)]" >> $@; fi
