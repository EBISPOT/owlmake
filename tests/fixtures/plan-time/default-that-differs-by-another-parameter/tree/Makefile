# What a variable is where a run names none is another value in each half, and
# LATE has none yet where EARLY is made of it.
ifdef WHO
MSG = hello $(WHO)
TITLE ?= named
KIND = a
else
MSG = nobody
TITLE ?= unnamed
KIND = b
endif
EARLY := [$(LATE)]
LATE ?= later
out.txt:
	echo "$(MSG), $(TITLE), $(KIND)" > $@
	echo "$(EARLY) $(LATE)" >> $@
