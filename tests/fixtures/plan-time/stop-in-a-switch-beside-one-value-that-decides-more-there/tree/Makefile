# One value of X decides more under the value of the switch that asks for it, and nothing under
# the other.
MIR = true

ifeq ($(MIR),true)
ifndef X
$(error X is unset)
endif
ifeq ($(X),a)
SAID = made and a
said.txt: more.txt
endif
endif

out.txt:
	$(MAKE) said.txt
	mv said.txt first.txt
	$(MAKE) said.txt X=a
	mv said.txt second.txt
	$(MAKE) said.txt X=b
	mv said.txt third.txt
	$(MAKE) said.txt MIR=true X=a
	mv said.txt fourth.txt
	$(MAKE) said.txt MIR=true X=b
	cat first.txt second.txt third.txt fourth.txt said.txt > $@

said.txt: src.txt
	echo "$(X) $(SAID)" | cat - $^ > $@
