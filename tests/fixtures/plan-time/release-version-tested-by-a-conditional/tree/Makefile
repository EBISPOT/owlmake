# Which of two recipes there is depends on the version, so the plan is one release's.
VERSION ?= 3

all: a.txt

ifeq ($(VERSION),3)
a.txt:
	echo "three" > $@
else
a.txt:
	echo "$(VERSION)" > $@
endif
