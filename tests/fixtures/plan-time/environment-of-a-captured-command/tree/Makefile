ODK_VERSION_MAKEFILE = v1.6.1
SHOWN = echo $$PLAIN/$$MADE/$$SIMPLE/$$OTHER/$$LATE/$$OWN/$$GIVEN/$$GONE/$$ENVD/$$DEF

export PLAIN = plain
export MADE = made-$(OTHER)
OTHER = other
export SIMPLE := simple
# Each of these runs in the environment the run was started with.
EARLY := $(shell $(SHOWN))
SCRIPT := $(shell sh show.sh)
BANG != $(SHOWN)
export LATE = late
unexport GONE
export AT = $@
export DEF ?= def
ENVD = own
# So does a command that makes an exported variable.
export SELF = $(shell echo $$SELF-$$PLAIN)
export DAY = $(shell echo $$SELF+)
LAZY = $(shell $(SHOWN))

out.txt: a.txt b.txt c.txt d.txt
	cat $^ > $@

a.txt: OWN = own
a.txt: export TARGETS = $@
a.txt:
	echo "early $(EARLY)" > $@
	echo "script $(SCRIPT)" >> $@
	echo "bang $(BANG)" >> $@
	echo "lazy $(LAZY)" >> $@
	echo "at $(shell echo $$AT/$$TARGETS)" >> $@

b.txt: export OWN = $(shell echo b-$$PLAIN-$$OWN)
b.txt: PLAIN = b-plain
b.txt:
	echo "$(LAZY)" > $@
	echo "$(shell echo $$SELF/$$DAY/$$AT)/$(shell sh show.sh)" >> $@

# A backtick's command is the shell's, and has what the line has.
c.txt:
	echo "$(LAZY) `echo $$PLAIN`" > $@

d.txt:
	echo "$(shell sh flags.sh)" > $@
	echo "$$MAKEOVERRIDES" >> $@
