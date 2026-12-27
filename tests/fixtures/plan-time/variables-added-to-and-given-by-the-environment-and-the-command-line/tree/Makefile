# One target reads five variables that lines add to. A command line gives one its whole
# value, and what the environment gives one has the added text after it.
FIRST ?= first
FIRST += added
SECOND ?= second
SECOND += added
SECOND += twice
THIRD ?=
THIRD += added
FOURTH += added
include more.mk
out.txt:
	echo "[$(FIRST)] [$(SECOND)] [$(THIRD)] [$(FOURTH)] [$(FIFTH)]" > $@
