all: forced.txt checked.txt named.txt grouped.txt always.txt ran.txt kept.txt after.txt
	cat $^ > out.txt

# A file that needs a phony target is made again on every run, whether that
# target has a recipe, groups others, or shares its name with a file.
forced.txt: .FORCE
	echo fresh > $@
.FORCE:
checked.txt: check
	echo fresh > $@
check:
	echo checked > check.log
named.txt: stamp
	echo fresh > $@
stamp:
	echo stamped > stamp.log
grouped.txt: group
	echo fresh > $@
group: check

# So is one that needs a target whose rule makes no file of its name.
always.txt: FORCE
	echo fresh > $@
FORCE:
ran.txt: run
	echo fresh > $@
run:
	echo ran > run.log

# An order-only prerequisite never makes a file out of date.
kept.txt: | .FORCE
	echo fresh > $@

# What is made from a file made again is made again.
after.txt: forced.txt
	cat forced.txt > $@

.PHONY: all .FORCE check stamp group
