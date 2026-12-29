# Two parameters and a switch decide which lines a run reads, B under one value of the switch
# alone in one place, and three of the lines run the same command.
FAST = true
$(if $(A),$(info a is $(shell echo $(A))),$(info no a))
ifeq ($(FAST),true)
$(info fast)
else
ifeq ($(B),1)
$(info slow, and b)
endif
$(if $(C),$(info slow, and c is $(C)))
endif
ifeq ($(B),1)
$(info b, and $(shell echo $(A)))
else
$(info not b, and $(shell echo $(A)))
endif
$(info at last $(shell echo $(A)))

out.txt:
	echo hi > $@
