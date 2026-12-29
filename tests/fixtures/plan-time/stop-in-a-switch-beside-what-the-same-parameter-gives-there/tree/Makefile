# The parameter that a build must be given under a value of a switch gives a variable its value
# there as well. One switch is on unless a build says otherwise, and one is off.
FAST = true
SLOW = false

ifeq ($(FAST),true)
ifndef X
$(error X is unset)
endif
ifdef X
QUICK = quick
endif
endif

ifeq ($(SLOW),true)
ifndef Y
$(error Y is unset)
endif
ifdef Y
LONG = long
endif
endif

out.txt:
	$(MAKE) said.txt
	mv said.txt first.txt
	$(MAKE) said.txt FAST=true X=a
	mv said.txt second.txt
	$(MAKE) said.txt SLOW=true Y=b
	mv said.txt third.txt
	$(MAKE) said.txt FAST=true X=a SLOW=true Y=b
	cat first.txt second.txt third.txt said.txt > $@

said.txt:
	echo "$(X) $(QUICK) $(Y) $(LONG)" > $@
