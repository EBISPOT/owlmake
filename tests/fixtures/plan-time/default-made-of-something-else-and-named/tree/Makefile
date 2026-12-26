# Each default is made of something else: another variable, what a command prints,
# the files a pattern names, the target, a variable of the target's own.
WHO ?= nobody
PLAIN = plain
GREETING ?= hello $(WHO)
KIND ?= $(PLAIN)
STAMP ?= $(shell cat stamp.txt)
TABLES ?= $(wildcard tables/*.tsv)
PART ?= $@.part
SIZED ?= size $(SIZE)
MODE ?= $(SPEED)
out.txt: greeting.txt kind.txt stamp.txt.out tables.txt part.txt small.txt large.txt mode.txt
	cat $^ > $@
greeting.txt:
	echo "$(GREETING)" > $@
	echo "in the environment [$$GREETING]" >> $@
kind.txt:
	echo "$(KIND)" > $@
stamp.txt.out:
	echo "$(STAMP)" > $@
tables.txt:
	echo "$(TABLES)" > $@
part.txt:
	echo "$(PART)" > $@
small.txt: SIZE = small
large.txt: SIZE = large
small.txt large.txt:
	echo "$(SIZED)" > $@
ifeq ($(MODE),fast)
mode.txt:
	echo "in a hurry" > $@
else
mode.txt:
	echo "taking its time: $(MODE)" > $@
endif
