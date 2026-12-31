# None of these is exported. A process has the ones the environment of the run
# names, with these values, and `ABSENT` it has not at all.
NAME = mine
ABSENT = mine
YIELDS ?= mine
PATH := $(CURDIR)/bin:$(PATH)
TZ = UTC+5

X = false
ifeq ($(X),true)
PLACE = there
else
PLACE = here
endif

all: out.txt own.txt own-absent.txt

out.txt:
	echo "[$$NAME] [$$ABSENT] [$$YIELDS] [$$PLACE] [$$TZ]" > $@
	greet >> $@

own.txt: NAME = its own
own.txt:
	echo "[$$NAME]" > $@

own-absent.txt: ABSENT = its own
own-absent.txt:
	echo "[$$ABSENT]" > $@
