# One value of a switch stops every build, whatever else a run says.
MIR = true

ifeq ($(MIR),false)
$(error the mirrors are always made here)
endif

GO = false
ifeq ($(GO),true)
HOW = asked
else
HOW = not asked
endif

out.txt: src.txt
	echo "$(MIR) $(HOW): $$(cat $<)" > $@
