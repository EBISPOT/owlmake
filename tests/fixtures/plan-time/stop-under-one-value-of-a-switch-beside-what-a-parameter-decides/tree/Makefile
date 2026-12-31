# A build that gives X no value stops under one value of a switch, and under the other builds
# something else than one that does.
MIR = true

ifeq ($(MIR),true)
ifndef X
$(error X is unset)
endif
endif

ifdef X
SAID = given
else
SAID = none
endif

out.txt:
	$(MAKE) said.txt X=
	mv said.txt first.txt
	$(MAKE) said.txt X=a
	mv said.txt second.txt
	$(MAKE) said.txt X=a MIR=true
	cat first.txt second.txt said.txt > $@

said.txt:
	echo "$(X) $(SAID)" > $@
