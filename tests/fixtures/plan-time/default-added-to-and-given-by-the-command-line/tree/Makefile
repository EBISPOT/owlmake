# A command line gives the variable its whole value, in place of the default and of what
# the lines below it add.
LIST ?= first
ABOVE := $(LIST)
LIST += second
include more.mk
MADE ?= $(ORDER)
MADE += added
ORDER = as it is last
NONE ?=
NONE += alone
AGAIN ?= first
AGAIN := $(AGAIN) second
out.txt:
	echo "[$(ABOVE)] [$(LIST)]" > $@
own.txt: LIST += of its own
own.txt:
	echo "[$(LIST)]" > $@
made.txt:
	echo "[$(MADE)] [$(NONE)]" > $@
again.txt:
	echo "[$(AGAIN)]" > $@
