# What a line adds to is the default, or what the environment gives in its place. A
# command line replaces both. What is read above such a line is not what is read below it.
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
	echo "[$(ABOVE)] [$(LIST)] [$(MADE)] [$(NONE)] [$(AGAIN)]" > $@
	if [ "$(NONE)" = "own alone" ]; then echo "to a shell too" >> $@; fi
own.txt: LIST += of its own
own.txt:
	echo "[$(LIST)]" > $@
