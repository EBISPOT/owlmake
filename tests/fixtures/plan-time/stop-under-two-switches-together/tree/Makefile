# A line stops the build where both switches are on and X is not `good`. Under either value of
# each it says something else.
MIR = true
IMP = true

ifeq ($(MIR),true)
ifeq ($(IMP),true)
ifneq ($(X),good)
$(error X is $(X))
endif
endif
endif

out.txt:
	echo "[$(X)] $(MIR) $(IMP)" > $@
