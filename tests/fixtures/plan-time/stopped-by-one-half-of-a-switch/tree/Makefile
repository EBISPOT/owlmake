# A build that gives X no value stops under one value of a switch, and under the other builds
# something else than one that does. A plan states what a run it is not stopped in builds, and
# has no run of that kind to say the second of.
MIR = true

ifeq ($(MIR),true)
ifndef X
$(error X is unset)
endif
endif

ifdef X
SAID = given
else
SAID = none
endif

out.txt:
	echo "$(X) $(SAID)" > $@
