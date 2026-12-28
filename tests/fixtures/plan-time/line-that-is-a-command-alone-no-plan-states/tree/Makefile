# The line makes another folder under each value of the switch, each named by a command
# that runs as the build starts under that value alone.
MIR = true
ifeq ($(MIR),true)
DIR := $(shell echo one)
else
DIR := $(shell echo two)
endif
$(shell mkdir -p $(DIR))

out.txt:
	echo 1 > $@
