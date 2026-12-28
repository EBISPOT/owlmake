# A line that is a command alone runs where the run reads it: under one value of the switch
# whose conditional it stands in, or of two.
MIR = true
IMP = true
$(shell echo first >> log.txt)
ifeq ($(MIR),true)
$(shell echo mirrors >> log.txt)
ifeq ($(IMP),true)
$(shell echo mirrors and imports >> log.txt)
else
$(shell echo mirrors and no imports >> log.txt)
endif
else
$(shell echo $(shell echo no; echo inner >> log.txt) mirrors >> log.txt)
ifeq ($(IMP),true)
$(shell echo imports and no mirrors >> log.txt)
else
$(shell echo neither >> log.txt)
endif
endif
$(shell echo last >> log.txt)

out.txt:
	cp log.txt $@
