# Two conditionals that each compare two parameters together. Between them there are more
# combinations than a plan is written under, so a run may give another value to all of the
# parameters but one.
A ?= 0
B ?= 0
LOUD ?=
LONG ?=

.PHONY: all
all: out.txt said.txt

out.txt:
ifeq ($(A)$(B),11)
	echo both > $@
else
	echo $(A) and $(B) > $@
endif

said.txt:
ifneq ($(strip $(LOUD)$(LONG)),)
	echo "$(LOUD)-$(LONG)" > $@
else
	echo nothing said > $@
endif
