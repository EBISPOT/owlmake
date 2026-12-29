# What X decides is another thing under each value of a switch, beside the line that stops a
# build which gives it none. A plan states what a switch changes and what a parameter does, and
# not what the two change together.
MIR = true

ifeq ($(MIR),true)
ifndef X
$(error X is unset)
endif
ifeq ($(X),a)
SAID = made and a
endif
endif

out.txt:
	echo "$(X) $(SAID)" > $@
