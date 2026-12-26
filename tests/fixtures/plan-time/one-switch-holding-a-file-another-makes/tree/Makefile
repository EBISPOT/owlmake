MIR = true
ifeq ($(MIR),true)
MERGE = true
mirror/one.txt: one.src
	cp $< $@
endif

# `MIR=false` leaves `MERGE` without a value, and so this file without a rule, though
# no conditional on `MIR` stands around it.
ifeq ($(strip $(MERGE)),true)
mirror/merged.txt: mirror/one.txt extra.txt
	cat $^ > $@
endif

out.txt: mirror/merged.txt
	cp $< $@
