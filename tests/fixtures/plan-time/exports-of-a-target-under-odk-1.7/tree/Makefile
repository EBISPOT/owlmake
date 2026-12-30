# The make of ODK 1.7 keeps what a line for a target says of the environment of its recipe where
# a line below says nothing of it, has `unexport` among the words of such a line, and exports a
# target's own value where it is a line for a pattern that exports the variable.
ODK_VERSION_MAKEFILE = v1.7

TOP = top
export ALL = all
export HIDDEN = every
export NAMED

# A later line that says nothing leaves the first in force.
kept.part: export TOP = one
kept.part: TOP = two
kept.part: TOP += three

# `unexport` keeps the variable from the processes, and so do the lines after it.
taken.part: unexport ALL = mine
taken.part: ALL = mine still

# A line for a pattern exports the variable, and one for the target gives the value.
%.part: export STEM = of the pattern
patterned.part: STEM = its own
%.part: private HIDDEN = of the pattern

# A default where the variable has a value leaves it exported.
defaulted.part: NAMED ?= default

# Each command runs in an environment of its own, in which the other runs once more.
export VB = $(shell echo "[$$VC]")
nested.part: export VC = $(shell echo "<$$VB>")

# What a line above gives the target is in the environment of a command that runs at once.
export EARLY = everyone's
at-once.part: EARLY = the target's
at-once.part: SEEN := $(shell echo "sees $$EARLY")

FILES = kept.part taken.part patterned.part defaulted.part nested.part at-once.part

out.txt: $(FILES)
	cat $(FILES) > $@

$(FILES):
	echo "$@: TOP=$${TOP-none} ALL=$${ALL-none} STEM=$${STEM-none} HIDDEN=$${HIDDEN-none} NAMED=$${NAMED-none}" > $@
	echo "  VB=$${VB-none} VC=$${VC-none} SEEN=$(SEEN) reads $(TOP), $(ALL), $(STEM), $(HIDDEN)" >> $@
