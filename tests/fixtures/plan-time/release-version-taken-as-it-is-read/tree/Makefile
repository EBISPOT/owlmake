# What the configuration takes the version for as it is read is the run's: in an
# immediate assignment, one added to, a command, a function, a target's own variable.
VERSION ?= 3
FOLDER := releases/$(VERSION)
LIST := a
LIST += b-$(VERSION)
ASKED := $(shell echo asked $(VERSION))
DOTS := $(subst .,_,$(VERSION))
CHOICE := $(if $(VERSION),v$(VERSION),none)

all: a.txt b.txt

a.txt:
	echo "$(FOLDER) $(LIST) $(ASKED) $(DOTS) $(CHOICE)" > $@

b.txt: NAME := own-$(VERSION)
b.txt:
	echo "$(NAME) $(VERSION)" > $@
