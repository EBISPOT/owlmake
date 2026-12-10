V := $(shell touch ran-in-assignment.txt; echo v)

other.txt:
	echo other > $@

out.txt:
	echo $(shell touch ran-in-recipe-shell.txt; echo hi) > $@
	echo `touch ran-in-recipe-backticks.txt; echo there` >> $@
	echo $(V) >> $@
