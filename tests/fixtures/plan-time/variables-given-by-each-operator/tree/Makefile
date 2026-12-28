# A command line gives a variable a value by each of the operators a line of a Makefile does.
# FIVE and SIX are in the environment as well, which `?=` leaves as they are: SIX has its own
# value here, and the makes a recipe starts are handed down the one of the environment.
ONE = own
TWO ?= own
THREE = own
FOUR = own
FIVE ?= own
SIX = own
SEVEN = own
MIR = true

ifeq ($(MIR),true)
EIGHT = on
else
EIGHT = off
endif

out.txt:
	echo "$(ONE), $(TWO), $(THREE), $(FOUR), $(FIVE), $(SIX), $(SEVEN), $(EIGHT)" > $@
	echo "$${MAKEFLAGS#s}" >> $@
	$(MAKE) sub.txt THREE+=still "SEVEN := none"
	cat sub.txt >> $@

sub.txt:
	echo "$(ONE), $(TWO), $(THREE), $(FOUR), $(FIVE), $(SIX), $(SEVEN), $(EIGHT)" > $@
