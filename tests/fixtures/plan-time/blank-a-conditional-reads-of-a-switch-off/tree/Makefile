# The value a run gives has no blank after it: with `MIR=true` the conditional that
# compares the value as it is takes its other half, and the one that strips it does not.
MIR = true # whether to mirror
ifeq ($(MIR),true)
out.txt:
	echo "fetched [$(MIR)]" > $@
else
out.txt:
	echo "as it is [$(MIR)]" > $@
endif
ifeq ($(strip $(MIR)),true)
out.txt: mirror.txt
mirror.txt:
	echo mirrored > $@
endif
