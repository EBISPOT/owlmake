# What X decides is one thing under one value of a switch and another under the other, beside the
# line that stops a build which gives it none. A plan states what a value of a switch makes of a
# target once, for every value of X.
MIR = true

ifeq ($(MIR),true)
ifndef X
$(error X is unset)
endif
ifeq ($(X),a)
SAID = made and a
endif
else
ifeq ($(X),a)
SAID = kept and a
endif
endif

out.txt:
	echo "$(X) $(SAID)" > $@
