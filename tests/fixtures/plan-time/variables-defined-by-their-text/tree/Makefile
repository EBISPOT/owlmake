# `ifdef` asks for the text a variable was assigned, and not for what it comes to.
EMPTY =
REFERS = $(EMPTY)
REFERS_ON = $(REFERS)$(UNSET)
CALLS = $(strip $(EMPTY))
PRINTS = $(shell cat nowhere.txt 2> /dev/null)
AT_ONCE := $(EMPTY)
ADDED =
ADDED += $(EMPTY)
override HELD = $(EMPTY)
NAME = REFERS
SAID = defined:
define LINES
$(EMPTY)
endef

ifdef EMPTY
SAID += EMPTY
endif
ifdef REFERS # what it refers to is empty
SAID += REFERS
endif
ifndef REFERS_ON
SAID += none
else ifdef REFERS_ON
SAID += REFERS_ON
endif
ifdef CALLS
SAID += CALLS
endif
ifdef PRINTS
SAID += PRINTS
endif
ifdef AT_ONCE
SAID += AT_ONCE
endif
ifdef ADDED
SAID += ADDED
endif
ifdef HELD
SAID += HELD
endif
ifdef LINES
SAID += LINES
endif
ifdef $(NAME)
SAID += by-name
endif
ifdef $(NAME)_ON
SAID += by-part-of-a-name
endif
ifdef $(EMPTY)
SAID += nothing
endif

out.txt:
	echo "$(SAID)" > $@
