# Whether a build that gives X no value stops is said by a switch, which no plan states.
MIR = true

ifeq ($(MIR),true)
ifndef X
$(error X is unset)
endif
endif

out.txt:
	echo $(X) > $@
