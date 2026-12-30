# Conditionals that compare a parameter with text on either side of it, one of them with a
# text made of the release version: a run may give any value.
VERSION = 3
MODE ?= a
KIND ?=

.PHONY: all
all: out.txt kind.txt

out.txt:
ifeq (x$(MODE),xv$(VERSION))
	echo released $(MODE) > $@
else
	echo $(MODE) beside $(VERSION) > $@
endif

ifeq (x$(KIND),x)
kind.txt:
	echo of no kind > $@
else ifeq "$(KIND)-1" "b-1"
kind.txt: b.txt
	cat b.txt > $@
else
kind.txt:
	echo $(KIND) > $@
endif

ifeq (y$(KIND),xb)
all: never.txt
endif
