# With IMP on, one more line adds to the variable, so what is added to a value of the
# environment is another text under each value of the switch.
IMP = true
LIST ?= first
LIST += second
ifeq ($(IMP),true)
LIST += third
endif
out.txt:
	echo "[$(LIST)]" > $@
