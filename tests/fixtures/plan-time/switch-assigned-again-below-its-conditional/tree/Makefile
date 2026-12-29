# A conditional reads MIR above the line that gives it another value. The recipe has the last.
MIR = true

ifeq ($(MIR),true)
SAID = on
else
SAID = off
endif

MIR = no

out.txt:
	echo "$(SAID) $(MIR)" > $@
	$(MAKE) sub.txt MIR=true
	cat sub.txt >> $@

sub.txt:
	echo "$(SAID) $(MIR)" > $@
