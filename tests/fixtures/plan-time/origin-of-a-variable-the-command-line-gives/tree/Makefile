# Where each variable has its value from is the run's to say, on a recipe line, in a
# conditional and at once.
GIVEN ?= default
ASSIGNED = own
override KEPT = own
AT_ONCE := $(origin UNSET) $(origin GIVEN)
ifeq ($(origin GIVEN),file)
SAID = by no one
else
SAID = by the run
endif
ifeq ($(origin UNSET),undefined)
UNSET = made here
endif
ifeq ($(origin ASSIGNED),command line)
out.txt: given.txt
endif

out.txt:
	echo "$(origin GIVEN), $(origin ASSIGNED), $(origin KEPT), $(origin NOWHERE), $(origin UNSET)" > $@
	echo "$(origin @), $(origin MAKE)" >> $@
	echo "$(AT_ONCE)" >> $@
	echo "$(GIVEN) is given $(SAID), and UNSET is $(UNSET)" >> $@
	echo "$(if $(filter environment command,$(origin NOWHERE)),NOWHERE is given)" >> $@

given.txt:
	echo "$(ASSIGNED)" > $@
