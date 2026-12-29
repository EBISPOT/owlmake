# Which lines a run reads is decided by what it gives VERBOSE and DEBUG, and nothing else is.
$(info first)
ifeq ($(VERBOSE),1)
$(info verbose: $(shell echo v))
$(shell echo verbose >> log.txt)
else
$(info quiet)
endif
ifdef DEBUG
$(info debug $(DEBUG) and $(shell echo d))
endif
$(info last: $(shell echo l))

out.txt:
	echo hi > $@
